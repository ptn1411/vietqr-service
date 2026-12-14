use std::collections::{HashMap, VecDeque};
use std::io::{Cursor, Write};
use std::sync::{Arc, OnceLock, RwLock};

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use anyhow::{bail, Context, Result};
use flate2::write::ZlibEncoder;
use flate2::{Compression, Decompress, FlushDecompress, Status};
use image::imageops::FilterType;
use image::{
    DynamicImage, GenericImageView, ImageDecoder, ImageReader, Limits, Pixel, Rgba, RgbaImage,
};
use qrcode::{Color, EcLevel, QrCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::core::canvas::{CenterLogo, QrRenderOptions, BRANDING_FONT_BYTES, PTN_LOGO_BYTES};
use crate::core::emvco::{
    bank_display_name, format_bank_account_spaced, format_vnd_amount, qr_center_badge_brand_color,
    sanitize_vietqr_memo, sanitize_vietqr_name, strip_vietnamese_accents,
};
use crate::core::png_encoder::encode_rgb_png;

/// A solid central cross preserves each data module; the corners carry artwork.
const SUB: usize = 3;

/// Canonical sub-pixel grid width for exported Halftone JSON presets (45 modules * 3 = 135).
pub const CANONICAL_PRESET_GRID_W: usize = 135;

/// Maximum number of precomputed presets kept in the in-memory cache.
const MAX_CACHED_PRESETS: usize = 256;
const MAX_GRID_BYTES: usize = 24 * 1024 * 1024;
const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
const MAX_SOURCE_EDGE: u32 = 4096;
const MAX_SOURCE_PIXELS: u64 = 4 * 1024 * 1024;
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_RENDER_PIXELS: usize = 12_000_000;
const PRESET_VERSION: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DitherMethod {
    #[default]
    FloydSteinberg,
    Atkinson,
    Bayer4x4,
    Threshold,
}

impl DitherMethod {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("atkinson") | Some("atk") => DitherMethod::Atkinson,
            Some("bayer") | Some("bayer4") | Some("ordered") => DitherMethod::Bayer4x4,
            Some("threshold") | Some("thresh") | Some("binary") => DitherMethod::Threshold,
            _ => DitherMethod::FloydSteinberg,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DitherMethod::FloydSteinberg => "floyd",
            DitherMethod::Atkinson => "atkinson",
            DitherMethod::Bayer4x4 => "bayer",
            DitherMethod::Threshold => "threshold",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HalftoneColorMode {
    #[default]
    Custom,
    BankBrand,
    PhotoRgb,
}

impl HalftoneColorMode {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("bank") | Some("brand") | Some("auto") => HalftoneColorMode::BankBrand,
            Some("photo") | Some("image") | Some("rgb") | Some("multicolor") => {
                HalftoneColorMode::PhotoRgb
            }
            _ => HalftoneColorMode::Custom,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            HalftoneColorMode::Custom => "custom",
            HalftoneColorMode::BankBrand => "bank",
            HalftoneColorMode::PhotoRgb => "photo",
        }
    }
}

/// Parses a `#RRGGBB`, `RRGGBB`, or `#RGB` hex color string into `(r, g, b)`.
pub fn parse_hex_rgb(s: &str) -> Option<(u8, u8, u8)> {
    let clean = s.trim().trim_start_matches('#');
    if !clean.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        Some((r, g, b))
    } else if clean.len() == 3 {
        let r = u8::from_str_radix(&clean[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&clean[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&clean[2..3], 16).ok()? * 17;
        Some((r, g, b))
    } else {
        None
    }
}

#[inline]
pub fn format_hex_rgb(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

/// Clamps a foreground RGB color so its perceptual luminance stays dark enough (`Y <= 120`)
/// to improve contrast against a light background while preserving hue and saturation.
#[inline]
pub fn clamp_dark_rgb(rgb: (u8, u8, u8)) -> (u8, u8, u8) {
    let (r, g, b) = (rgb.0 as f32, rgb.1 as f32, rgb.2 as f32);
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    let max_luma = 120.0f32;
    if luma > max_luma && luma > 1.0 {
        let factor = max_luma / luma;
        (
            (r * factor).round() as u8,
            (g * factor).round() as u8,
            (b * factor).round() as u8,
        )
    } else {
        rgb
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HalftoneParams {
    pub dither: DitherMethod,
    pub contrast: f32,
    pub brightness: f32,
    pub color_mode: HalftoneColorMode,
    pub fg_color: (u8, u8, u8),
    pub bg_color: (u8, u8, u8),
}

impl Default for HalftoneParams {
    fn default() -> Self {
        Self {
            dither: DitherMethod::FloydSteinberg,
            contrast: 1.25,
            brightness: 0.0,
            color_mode: HalftoneColorMode::Custom,
            fg_color: (15, 23, 42),
            bg_color: (255, 255, 255),
        }
    }
}

// ---------------------------------------------------------------------------
// Precomputed Halftone JSON Preset & In-Memory Registry
// ---------------------------------------------------------------------------

/// Portable pre-dithered grid. Exporting it does not populate the process-local cache.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HalftonePresetJson {
    pub preset_id: String,
    pub version: u8,
    pub grid_w: usize,
    pub dither: String,
    pub contrast: f32,
    pub brightness: f32,
    pub colormode: String,
    pub fg: String,
    pub bg: String,
    /// Hex-encoded bitpack (optionally zlib-compressed with `z:` prefix) of `grid_w * grid_w` dark bits.
    pub bits_pack: String,
    /// Optional zlib-compressed hex-encoded RGB buffer (`grid_w * grid_w * 3` bytes) for `photo` mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rgb_pack: Option<String>,
}

/// Decoded, ready-to-render Halftone matrix kept in RAM for zero-allocation O(1) lookup.
#[derive(Debug, Clone)]
pub struct CompiledHalftonePreset {
    pub preset_id: String,
    pub grid_w: usize,
    pub params: HalftoneParams,
    pub dark_grid: Vec<bool>,
    pub rgb_grid: Option<Vec<(u8, u8, u8)>>,
}

// Only an explicit import mutates this process-local FIFO. Re-importing identical
// content shares its allocation without evicting other artwork or moving the key.
#[derive(Default)]
struct PresetStore {
    entries: HashMap<String, Arc<CompiledHalftonePreset>>,
    order: VecDeque<String>,
    grid_bytes: usize,
}

impl CompiledHalftonePreset {
    fn grid_bytes(&self) -> usize {
        self.dark_grid.len() + self.rgb_grid.as_deref().map_or(0, std::mem::size_of_val)
    }
}

impl PresetStore {
    fn register(&mut self, preset: Arc<CompiledHalftonePreset>) -> Arc<CompiledHalftonePreset> {
        let id = &preset.preset_id;
        if let Some(existing) = self.entries.get(id) {
            return Arc::clone(existing);
        }
        let bytes = preset.grid_bytes();
        while self.entries.len() >= MAX_CACHED_PRESETS || self.grid_bytes + bytes > MAX_GRID_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest) {
                self.grid_bytes -= old.grid_bytes();
            }
        }
        self.order.push_back(id.clone());
        self.entries.insert(id.clone(), Arc::clone(&preset));
        self.grid_bytes += bytes;
        preset
    }
}

fn preset_store() -> &'static RwLock<PresetStore> {
    static PRESETS: OnceLock<RwLock<PresetStore>> = OnceLock::new();
    PRESETS.get_or_init(|| RwLock::new(PresetStore::default()))
}

pub fn get_compiled_preset(preset_id: &str) -> Option<Arc<CompiledHalftonePreset>> {
    preset_store().read().ok()?.entries.get(preset_id).cloned()
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(s: &str) -> Result<Vec<u8>> {
    let clean = s;
    if clean.len() % 2 != 0 {
        bail!("Invalid hex length");
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    let bytes = clean.as_bytes();
    for chunk in bytes.chunks_exact(2) {
        let hi = (chunk[0] as char)
            .to_digit(16)
            .context("Invalid hex char")?;
        let lo = (chunk[1] as char)
            .to_digit(16)
            .context("Invalid hex char")?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

fn compress_to_hex(raw: &[u8]) -> Result<String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(raw)?;
    let compressed = encoder.finish()?;
    Ok(format!("z:{}", encode_hex(&compressed)))
}

// The validated grid, never the zlib stream, sets the output budget.
// One extra byte distinguishes too much output from an exactly filled grid.
fn unpack_exact(s: &str, expected: usize) -> Result<Vec<u8>> {
    let Some(hex) = s.strip_prefix("z:") else {
        if s.len() != expected * 2 {
            bail!("Incorrect preset buffer length");
        }
        return decode_hex(s);
    };
    if hex.len() > 2 * (expected + expected / 8 + 64) {
        bail!("Compressed preset buffer too large");
    }
    let compressed = decode_hex(hex)?;
    let mut out = vec![0u8; expected + 1];
    let mut decoder = Decompress::new(true);
    let status = decoder.decompress(&compressed, &mut out, FlushDecompress::Finish)?;
    if status != Status::StreamEnd
        || decoder.total_in() != compressed.len() as u64
        || decoder.total_out() != expected as u64
    {
        bail!("Preset stream does not match the declared grid");
    }
    out.truncate(expected);
    Ok(out)
}

fn pack_bits(bits: &[bool]) -> Vec<u8> {
    let mut packed = vec![0u8; bits.len().div_ceil(8)];
    for (i, &b) in bits.iter().enumerate() {
        if b {
            packed[i >> 3] |= 1 << (i & 7);
        }
    }
    packed
}

fn unpack_bits(packed: &[u8], total_bits: usize) -> Vec<bool> {
    let mut bits = vec![false; total_bits];
    for i in 0..total_bits {
        let byte_idx = i >> 3;
        if byte_idx < packed.len() {
            bits[i] = (packed[byte_idx] & (1 << (i & 7))) != 0;
        }
    }
    bits
}

fn compute_fnv1a_preset_id(packed_bits: &[u8], params: &HalftoneParams) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in packed_bits {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for b in [
        params.fg_color.0,
        params.fg_color.1,
        params.fg_color.2,
        params.bg_color.0,
        params.bg_color.1,
        params.bg_color.2,
        params.color_mode as u8,
        params.dither as u8,
    ] {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("ht_{:012x}", hash & 0xffffffffffff)
}

// Stable across platform width, compression settings and JSON field order.
// Include RGB as well as bits: two photos can have the same dithered mask.
fn content_id(
    grid_w: usize,
    packed_bits: &[u8],
    rgb: Option<&[u8]>,
    params: HalftoneParams,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"vietqr:halftone:v2");
    hash.update((grid_w as u32).to_be_bytes());
    hash.update(params.dither.as_str().as_bytes());
    hash.update([0]);
    hash.update(params.color_mode.as_str().as_bytes());
    hash.update([0]);
    hash.update(params.contrast.to_be_bytes());
    hash.update(params.brightness.to_be_bytes());
    let (r, g, b) = params.fg_color;
    hash.update([r, g, b]);
    let (r, g, b) = params.bg_color;
    hash.update([r, g, b]);
    hash.update(packed_bits);
    if let Some(raw) = rgb {
        hash.update(raw);
    }
    format!("ht_{}", encode_hex(&hash.finalize()))
}

fn check_tone(params: HalftoneParams) -> Result<()> {
    if !(0.2..=3.0).contains(&params.contrast) || !(-0.8..=0.8).contains(&params.brightness) {
        bail!("Invalid halftone contrast or brightness");
    }
    Ok(())
}

/// Export only. Public requests never implicitly register a shared preset.
pub fn create_preset_json(
    img_bytes: Option<&[u8]>,
    params: HalftoneParams,
    include_rgb: bool,
) -> Result<HalftonePresetJson> {
    check_tone(params)?;
    let grid_w = CANONICAL_PRESET_GRID_W;
    let rgba = match img_bytes {
        Some(bytes) => prepare_square_rgba(&decode_artwork(bytes)?, grid_w),
        None => get_or_build_default_rgba(grid_w),
    };
    let packed_bits = pack_bits(&dither_rgba_to_grid(&rgba, grid_w, params));
    let raw_rgb = (include_rgb || params.color_mode == HalftoneColorMode::PhotoRgb).then(|| {
        let grid = extract_photo_rgb_from_rgba(&rgba, grid_w);
        let mut raw = Vec::with_capacity(grid.len() * 3);
        for (r, g, b) in grid {
            raw.extend_from_slice(&[r, g, b]);
        }
        raw
    });
    Ok(HalftonePresetJson {
        preset_id: content_id(grid_w, &packed_bits, raw_rgb.as_deref(), params),
        version: PRESET_VERSION,
        grid_w,
        dither: params.dither.as_str().to_string(),
        contrast: params.contrast,
        brightness: params.brightness,
        colormode: params.color_mode.as_str().to_string(),
        fg: format_hex_rgb(params.fg_color),
        bg: format_hex_rgb(params.bg_color),
        bits_pack: compress_to_hex(&packed_bits)?,
        rgb_pack: raw_rgb.as_deref().map(compress_to_hex).transpose()?,
    })
}

/// Legacy convenience API for callers that explicitly request registration.
/// HTTP exports must use create_preset_json instead.
pub fn create_and_register_preset(
    img_bytes: Option<&[u8]>,
    params: HalftoneParams,
    include_rgb: bool,
) -> Result<HalftonePresetJson> {
    let json = create_preset_json(img_bytes, params, include_rgb)?;
    compile_and_register_preset_json(&json)?;
    Ok(json)
}

/// Validate and compile an inline preset without writing to shared storage.
pub fn compile_preset_json(json: &HalftonePresetJson) -> Result<Arc<CompiledHalftonePreset>> {
    if !matches!(json.version, 1 | PRESET_VERSION) || !(21..=600).contains(&json.grid_w) {
        bail!("Unsupported preset version or grid size");
    }
    if json.preset_id.len() > 67 || json.dither.len() > 16 || json.colormode.len() > 16 {
        bail!("Invalid preset metadata");
    }
    let params = HalftoneParams {
        dither: DitherMethod::from_str_opt(Some(&json.dither)),
        contrast: json.contrast,
        brightness: json.brightness,
        color_mode: HalftoneColorMode::from_str_opt(Some(&json.colormode)),
        fg_color: parse_hex_rgb(&json.fg).context("Invalid preset foreground")?,
        bg_color: parse_hex_rgb(&json.bg).context("Invalid preset background")?,
    };
    check_tone(params)?;
    if json.dither != params.dither.as_str() || json.colormode != params.color_mode.as_str() {
        bail!("Unsupported preset dither or color mode");
    }
    if params.color_mode == HalftoneColorMode::PhotoRgb && json.rgb_pack.is_none() {
        bail!("Missing photo color grid");
    }
    let total = json.grid_w * json.grid_w;
    let bits = unpack_exact(&json.bits_pack, total.div_ceil(8))?;
    let rgb = json
        .rgb_pack
        .as_deref()
        .map(|s| unpack_exact(s, total * 3))
        .transpose()?;
    let preset_id = content_id(json.grid_w, &bits, rgb.as_deref(), params);
    // Validate legacy exports, then rekey them too. A caller-provided name
    // is never a write key, even for version 1 (which omitted RGB from its hash).
    let valid = if json.version == 1 {
        json.preset_id == compute_fnv1a_preset_id(&bits, &params)
    } else {
        json.preset_id == preset_id
    };
    if !valid {
        bail!("Preset ID does not match preset content");
    }
    let rgb_grid = rgb.map(|raw| {
        raw.chunks_exact(3)
            .map(|chunk| clamp_dark_rgb((chunk[0], chunk[1], chunk[2])))
            .collect()
    });
    Ok(Arc::new(CompiledHalftonePreset {
        preset_id,
        grid_w: json.grid_w,
        params,
        dark_grid: unpack_bits(&bits, total),
        rgb_grid,
    }))
}

/// Import is the only server operation that writes to the ephemeral cache.
pub fn compile_and_register_preset_json(
    json: &HalftonePresetJson,
) -> Result<Arc<CompiledHalftonePreset>> {
    let compiled = compile_preset_json(json)?;
    let mut store = preset_store()
        .write()
        .map_err(|_| anyhow::anyhow!("Preset cache unavailable"))?;
    Ok(store.register(compiled))
}

// ---------------------------------------------------------------------------
// QR Function Pattern Protection
// ---------------------------------------------------------------------------

/// Keep all QR function modules solid, including timing, format, alignment
/// and (from version 7) both copies of the version information.
#[inline]
pub fn is_protected_qr_module(x: usize, y: usize, size: usize) -> bool {
    if !(21..=177).contains(&size) || size % 4 != 1 || x >= size || y >= size {
        return true;
    }
    let version = ((size - 17) / 4) as i16;
    (version >= 7 && ((x >= size - 11 && y < 6) || (y >= size - 11 && x < 6)))
        || qrcode::canvas::is_functional(
            qrcode::Version::Normal(version),
            size as i16,
            x as i16,
            y as i16,
        )
}

/// Overlay artwork at 25% opacity. The QR bit always supplies the majority
/// of the contrast, even when an entire region of the image is white/black.
#[inline]
fn tint(qr: (u8, u8, u8), art: (u8, u8, u8)) -> (u8, u8, u8) {
    let mix = |a: u8, b: u8| ((3 * u16::from(a) + u16::from(b)) / 4) as u8;
    (mix(qr.0, art.0), mix(qr.1, art.1), mix(qr.2, art.2))
}

// ---------------------------------------------------------------------------
// Single-Pass Image Preparation & Cached Default Artwork
// ---------------------------------------------------------------------------

static DEFAULT_CANONICAL_RGBA: OnceLock<RgbaImage> = OnceLock::new();

fn artwork_decoder(bytes: &[u8]) -> Result<impl ImageDecoder + '_> {
    if bytes.is_empty() || bytes.len() > MAX_SOURCE_BYTES {
        bail!("Empty artwork or file exceeds 2 MiB");
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_EDGE);
    limits.max_image_height = Some(MAX_SOURCE_EDGE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    reader.limits(limits.clone());
    let mut decoder = reader
        .into_decoder()
        .context("Invalid or unsupported artwork")?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 || pixels > MAX_SOURCE_PIXELS {
        bail!("Artwork dimensions outside the supported range");
    }
    // Account for the output buffer separately: max_alloc is advisory to
    // codecs, whereas both max edge length and the pixel count are strict.
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    Ok(decoder)
}

/// Check artwork headers and bounds before allocating an output image.
pub fn validate_artwork(bytes: &[u8]) -> Result<()> {
    artwork_decoder(bytes).map(drop)
}

/// Shared bounded decoder for user-supplied artwork and logos.
pub fn decode_artwork(bytes: &[u8]) -> Result<DynamicImage> {
    DynamicImage::from_decoder(artwork_decoder(bytes)?).context("Invalid artwork")
}

fn build_default_rgba(target_px: u32) -> RgbaImage {
    let mut img = RgbaImage::new(target_px, target_px);
    let center = target_px as f32 / 2.0;
    let max_r = center * 1.15;

    for y in 0..target_px {
        for x in 0..target_px {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt() / max_r;
            let ring = ((dist * std::f32::consts::PI * 6.0).cos() * 0.18) + (1.0 - dist * 0.65);
            let val = ring.clamp(0.12, 0.92);
            let r = (val * 225.0).round() as u8;
            let g = ((val * 245.0).min(255.0)).round() as u8;
            let b = ((val * 255.0).min(255.0)).round() as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }

    if let Ok(logo) = image::load_from_memory(PTN_LOGO_BYTES) {
        let logo_w = (target_px as f32 * 0.72).round() as u32;
        let ratio = logo.height() as f32 / logo.width().max(1) as f32;
        let logo_h = (logo_w as f32 * ratio).round().max(1.0) as u32;
        let resized = logo.resize_exact(logo_w, logo_h, FilterType::Triangle);
        let ox = (target_px.saturating_sub(logo_w)) / 2;
        let oy = (target_px.saturating_sub(logo_h)) / 2;
        for (lx, ly, p) in resized.pixels() {
            let ch = p.channels();
            let alpha = ch[3] as f32 / 255.0;
            if alpha > 0.05 {
                let dst = img.get_pixel_mut(ox + lx, oy + ly);
                let r = (dst.0[0] as f32 * (1.0 - alpha) + ch[0] as f32 * alpha).round() as u8;
                let g = (dst.0[1] as f32 * (1.0 - alpha) + ch[1] as f32 * alpha).round() as u8;
                let b = (dst.0[2] as f32 * (1.0 - alpha) + ch[2] as f32 * alpha).round() as u8;
                *dst = Rgba([r, g, b, 255]);
            }
        }
    }

    img
}

fn get_or_build_default_rgba(grid_w: usize) -> RgbaImage {
    let base =
        DEFAULT_CANONICAL_RGBA.get_or_init(|| build_default_rgba(CANONICAL_PRESET_GRID_W as u32));
    if grid_w == CANONICAL_PRESET_GRID_W {
        base.clone()
    } else {
        image::imageops::resize(base, grid_w as u32, grid_w as u32, FilterType::Triangle)
    }
}

/// Center-crops `img` to a square and resizes to `grid_w x grid_w` in a single pass.
fn prepare_square_rgba(img: &DynamicImage, grid_w: usize) -> RgbaImage {
    let (src_w, src_h) = img.dimensions();
    let side = src_w.min(src_h).max(1);
    let crop_x = (src_w.saturating_sub(side)) / 2;
    let crop_y = (src_h.saturating_sub(side)) / 2;
    let cropped = img.crop_imm(crop_x, crop_y, side, side);
    cropped
        .resize_exact(grid_w as u32, grid_w as u32, FilterType::Triangle)
        .to_rgba8()
}

fn extract_photo_rgb_from_rgba(rgba: &RgbaImage, grid_w: usize) -> Vec<(u8, u8, u8)> {
    let mut colors = vec![(15u8, 23u8, 42u8); grid_w * grid_w];
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let ch = pixel.0;
        let alpha = ch[3] as f32 / 255.0;
        let r = (ch[0] as f32 * alpha + 15.0 * (1.0 - alpha)).round() as u8;
        let g = (ch[1] as f32 * alpha + 23.0 * (1.0 - alpha)).round() as u8;
        let b = (ch[2] as f32 * alpha + 42.0 * (1.0 - alpha)).round() as u8;
        colors[(y as usize) * grid_w + (x as usize)] = clamp_dark_rgb((r, g, b));
    }
    colors
}

fn dither_rgba_to_grid(rgba: &RgbaImage, grid_w: usize, params: HalftoneParams) -> Vec<bool> {
    let contrast = params.contrast.clamp(0.2, 3.0);
    let brightness = params.brightness.clamp(-0.8, 0.8);

    let mut luma = vec![1.0f32; grid_w * grid_w];
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let ch = pixel.0;
        let alpha = ch[3] as f32 / 255.0;
        let r = ch[0] as f32 * alpha + 255.0 * (1.0 - alpha);
        let g = ch[1] as f32 * alpha + 255.0 * (1.0 - alpha);
        let b = ch[2] as f32 * alpha + 255.0 * (1.0 - alpha);

        let raw = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        let adjusted = ((raw - 0.5) * contrast + 0.5 + brightness).clamp(0.0, 1.0);
        luma[(y as usize) * grid_w + (x as usize)] = adjusted;
    }

    let mut dark_grid = vec![false; grid_w * grid_w];

    match params.dither {
        DitherMethod::Threshold => {
            for (i, &v) in luma.iter().enumerate() {
                dark_grid[i] = v < 0.5;
            }
        }
        DitherMethod::Bayer4x4 => {
            const BAYER: [[u8; 4]; 4] =
                [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
            for y in 0..grid_w {
                for x in 0..grid_w {
                    let threshold = (BAYER[y & 3][x & 3] as f32 + 0.5) / 16.0;
                    dark_grid[y * grid_w + x] = luma[y * grid_w + x] < threshold;
                }
            }
        }
        DitherMethod::Atkinson => {
            let w = grid_w as isize;
            for y in 0..w {
                for x in 0..w {
                    let idx = (y * w + x) as usize;
                    let old = luma[idx];
                    let new = if old < 0.5 { 0.0 } else { 1.0 };
                    dark_grid[idx] = new < 0.5;
                    let err = (old - new) / 8.0;
                    for (dx, dy) in [(1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (0, 2)] {
                        let nx = x + dx;
                        let ny = y + dy;
                        if nx >= 0 && nx < w && ny >= 0 && ny < w {
                            let nidx = (ny * w + nx) as usize;
                            luma[nidx] = (luma[nidx] + err).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
        DitherMethod::FloydSteinberg => {
            let w = grid_w as isize;
            for y in 0..w {
                let serpentine = y % 2 == 1;
                let dir: isize = if serpentine { -1 } else { 1 };
                for step in 0..w {
                    let x = if serpentine { w - 1 - step } else { step };
                    let idx = (y * w + x) as usize;
                    let old = luma[idx];
                    let new = if old < 0.5 { 0.0 } else { 1.0 };
                    dark_grid[idx] = new < 0.5;
                    let err = old - new;
                    for (dx, dy, weight) in [
                        (dir, 0, 7.0 / 16.0),
                        (-dir, 1, 3.0 / 16.0),
                        (0, 1, 5.0 / 16.0),
                        (dir, 1, 1.0 / 16.0),
                    ] {
                        let nx = x + dx;
                        let ny = y + dy;
                        if nx >= 0 && nx < w && ny >= 0 && ny < w {
                            let nidx = (ny * w + nx) as usize;
                            luma[nidx] = (luma[nidx] + err * weight).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
    }

    dark_grid
}

/// Center-crops, resizes, adjusts contrast/brightness, and dithers a `DynamicImage` to a binary `grid_w x grid_w` grid.
pub fn dither_image_to_grid(
    img: &DynamicImage,
    grid_w: usize,
    params: HalftoneParams,
) -> Vec<bool> {
    let rgba = prepare_square_rgba(img, grid_w);
    dither_rgba_to_grid(&rgba, grid_w, params)
}

#[allow(clippy::too_many_arguments)]
fn draw_centered_text(
    font: &FontRef,
    rgb_pixels: &mut [u8],
    width: usize,
    height: usize,
    center_y: f32,
    scale: PxScale,
    text: &str,
    color: (u8, u8, u8),
) {
    let scaled_font = font.as_scaled(scale);
    let mut text_width = 0.0f32;
    for ch in text.chars() {
        if !ch.is_control() {
            text_width += scaled_font.h_advance(font.glyph_id(ch));
        }
    }
    let start_x = ((width as f32 - text_width) / 2.0).max(0.0);
    let text_height = scaled_font.ascent() - scaled_font.descent();
    let offset_y = center_y - (text_height / 2.0);
    let (tr, tg, tb) = color;

    let mut cur_x = start_x;
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        let glyph_id = font.glyph_id(ch);
        let glyph =
            glyph_id.with_scale_and_position(scale, point(cur_x, scaled_font.ascent() + offset_y));
        cur_x += scaled_font.h_advance(glyph_id);
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let base_x = bounds.min.x.round() as i32;
            let base_y = bounds.min.y.round() as i32;
            outlined.draw(|x, y, coverage| {
                let cov = coverage.clamp(0.0, 1.0);
                if cov <= 0.08 {
                    return;
                }
                let px = base_x + x as i32;
                let py = base_y + y as i32;
                if px >= 0 && (px as usize) < width && py >= 0 && (py as usize) < height {
                    let idx = ((py as usize) * width + (px as usize)) * 3;
                    let r = rgb_pixels[idx] as f32;
                    let g = rgb_pixels[idx + 1] as f32;
                    let b = rgb_pixels[idx + 2] as f32;
                    rgb_pixels[idx] = (r * (1.0 - cov) + tr as f32 * cov).round() as u8;
                    rgb_pixels[idx + 1] = (g * (1.0 - cov) + tg as f32 * cov).round() as u8;
                    rgb_pixels[idx + 2] = (b * (1.0 - cov) + tb as f32 * cov).round() as u8;
                }
            });
        }
    }
}

/// Fast-path renderer using a precomputed `CompiledHalftonePreset` (skips image decode, resize, and dither!).
pub fn render_halftone_with_preset(
    opts: &QrRenderOptions,
    preset: &CompiledHalftonePreset,
    override_params: Option<HalftoneParams>,
) -> Result<Vec<u8>> {
    let clean_payload = opts.payload.trim();
    if clean_payload.is_empty() {
        bail!("QR payload cannot be empty");
    }

    let qr = QrCode::with_error_correction_level(clean_payload.as_bytes(), EcLevel::H)
        .context("Failed to generate Halftone QR code with Level H ECC")?;
    let n = qr.width();
    let sub_w = n * SUB;

    let ht = override_params.unwrap_or(preset.params);
    render_halftone_matrix(
        opts,
        &qr,
        n,
        sub_w,
        ht,
        &preset.dark_grid,
        preset.rgb_grid.as_deref(),
        preset.grid_w,
    )
}

/// Renders a standalone Halftone VietQR PNG image from `QrRenderOptions` and `HalftoneParams`.
pub fn render_halftone_vietqr(opts: &QrRenderOptions, ht: HalftoneParams) -> Result<Vec<u8>> {
    let clean_payload = opts.payload.trim();
    if clean_payload.is_empty() {
        bail!("QR payload cannot be empty");
    }

    let qr = QrCode::with_error_correction_level(clean_payload.as_bytes(), EcLevel::H)
        .context("Failed to generate Halftone QR code with Level H ECC")?;
    let n = qr.width();
    let sub_w = n * SUB;

    // Single-pass prepare_square_rgba or cached default artwork
    let rgba = match opts.logo {
        CenterLogo::ImageLogo(bytes) => prepare_square_rgba(&decode_artwork(bytes)?, sub_w),
        _ => get_or_build_default_rgba(sub_w),
    };

    let dither_grid = dither_rgba_to_grid(&rgba, sub_w, ht);
    let photo_rgb_grid = if ht.color_mode == HalftoneColorMode::PhotoRgb {
        Some(extract_photo_rgb_from_rgba(&rgba, sub_w))
    } else {
        None
    };

    render_halftone_matrix(
        opts,
        &qr,
        n,
        sub_w,
        ht,
        &dither_grid,
        photo_rgb_grid.as_deref(),
        sub_w,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_halftone_matrix(
    opts: &QrRenderOptions,
    qr: &QrCode,
    n: usize,
    sub_w: usize,
    ht: HalftoneParams,
    dither_grid: &[bool],
    photo_rgb_grid: Option<&[(u8, u8, u8)]>,
    src_grid_w: usize,
) -> Result<Vec<u8>> {
    check_tone(ht)?;
    if !(21..=600).contains(&src_grid_w)
        || dither_grid.len() != src_grid_w * src_grid_w
        || photo_rgb_grid.is_some_and(|rgb| rgb.len() != dither_grid.len())
    {
        bail!("Inconsistent halftone matrix dimensions");
    }
    let base_fg = match ht.color_mode {
        HalftoneColorMode::BankBrand => clamp_dark_rgb(qr_center_badge_brand_color(opts.bank_code)),
        HalftoneColorMode::Custom | HalftoneColorMode::PhotoRgb => clamp_dark_rgb(ht.fg_color),
    };
    // Keep even custom backgrounds light, and use RGB only for photo mode.
    let (r, g, b) = ht.bg_color;
    let bg = (r.max(224), g.max(224), b.max(224));
    let photo_rgb_grid = photo_rgb_grid.filter(|_| ht.color_mode == HalftoneColorMode::PhotoRgb);

    let sub_px = (opts.scale / 2).clamp(3, 6);
    let mod_px = SUB * sub_px;
    let quiet_mods = 4usize;
    let qr_area_px = (n + quiet_mods * 2) * mod_px;

    let footer_h = if opts.show_info { 132usize } else { 0usize };
    let canvas_w = qr_area_px;
    let canvas_h = qr_area_px + footer_h;

    let pixel_count = canvas_w
        .checked_mul(canvas_h)
        .filter(|&n| n <= MAX_RENDER_PIXELS)
        .context("Halftone output exceeds the render budget")?;
    let mut rgb_pixels = vec![255u8; pixel_count * 3];
    if bg != (255, 255, 255) {
        for chunk in rgb_pixels.chunks_exact_mut(3) {
            chunk.copy_from_slice(&[bg.0, bg.1, bg.2]);
        }
    }
    let qr_ox = quiet_mods * mod_px;
    let qr_oy = quiet_mods * mod_px;

    let exact_grid = src_grid_w == sub_w;

    for my in 0..n {
        for mx in 0..n {
            let qr_dark = qr[(mx, my)] == Color::Dark;
            let protected = is_protected_qr_module(mx, my, n);

            for sy in 0..SUB {
                let gy = my * SUB + sy;
                let src_y = if exact_grid {
                    gy
                } else {
                    (gy * src_grid_w / sub_w).min(src_grid_w - 1)
                };
                for sx in 0..SUB {
                    let gx = mx * SUB + sx;
                    let src_x = if exact_grid {
                        gx
                    } else {
                        (gx * src_grid_w / sub_w).min(src_grid_w - 1)
                    };
                    let src_idx = src_y * src_grid_w + src_x;

                    let fg = if protected {
                        base_fg
                    } else {
                        photo_rgb_grid.map_or(base_fg, |grid| grid[src_idx])
                    };
                    let qr_color = if qr_dark { fg } else { bg };
                    let color = if protected || sx == 1 || sy == 1 {
                        qr_color
                    } else {
                        let art_color = if dither_grid[src_idx] { fg } else { bg };
                        tint(qr_color, art_color)
                    };
                    if color != bg {
                        let (dr, dg, db) = color;
                        let start_px = qr_ox + mx * mod_px + sx * sub_px;
                        let start_py = qr_oy + my * mod_px + sy * sub_px;
                        for dy in 0..sub_px {
                            let row_offset = (start_py + dy) * canvas_w;
                            for dx in 0..sub_px {
                                let idx = (row_offset + start_px + dx) * 3;
                                rgb_pixels[idx] = dr;
                                rgb_pixels[idx + 1] = dg;
                                rgb_pixels[idx + 2] = db;
                            }
                        }
                    }
                }
            }
        }
    }

    if opts.show_info {
        let sep_y = qr_area_px;
        let pad_x = quiet_mods * mod_px;
        for x in pad_x..(canvas_w.saturating_sub(pad_x)) {
            let idx = (sep_y * canvas_w + x) * 3;
            rgb_pixels[idx] = 226;
            rgb_pixels[idx + 1] = 232;
            rgb_pixels[idx + 2] = 240;
        }

        if let Ok(font) = FontRef::try_from_slice(BRANDING_FONT_BYTES) {
            let name_str = opts
                .account_name
                .map(sanitize_vietqr_name)
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "CHU TAI KHOAN".to_string());
            let acc_formatted = format_bank_account_spaced(opts.account, opts.full_acc);
            let bank_short = opts.bank_code.trim().to_ascii_uppercase();
            let bank_full = strip_vietnamese_accents(bank_display_name(opts.bank_code));

            let line1 = format!("{bank_short} • {acc_formatted}");
            let mut line2 = name_str;
            if opts.amount > 0 {
                line2.push_str(" • ");
                line2.push_str(&format_vnd_amount(opts.amount));
            }
            let line3 = if let Some(memo) = opts.memo {
                let m = sanitize_vietqr_memo(memo, 34);
                if !m.is_empty() {
                    format!("ND: {m}")
                } else {
                    bank_full
                }
            } else {
                bank_full
            };

            let base_y = qr_area_px as f32 + 24.0;
            draw_centered_text(
                &font,
                &mut rgb_pixels,
                canvas_w,
                canvas_h,
                base_y,
                PxScale::from(18.0),
                &line1,
                base_fg,
            );
            draw_centered_text(
                &font,
                &mut rgb_pixels,
                canvas_w,
                canvas_h,
                base_y + 32.0,
                PxScale::from(16.0),
                &line2,
                (4, 120, 87),
            );
            draw_centered_text(
                &font,
                &mut rgb_pixels,
                canvas_w,
                canvas_h,
                base_y + 62.0,
                PxScale::from(13.5),
                &line3,
                (100, 116, 139),
            );
        }
    }

    Ok(encode_rgb_png(
        &rgb_pixels,
        canvas_w as u32,
        canvas_h as u32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_and_inline_compile_are_local_until_explicit_import() {
        let params = HalftoneParams {
            fg_color: (48, 12, 50),
            ..Default::default()
        };
        validate_artwork(PTN_LOGO_BYTES).unwrap();
        let exported = create_preset_json(Some(PTN_LOGO_BYTES), params, true).unwrap();
        let serialized = serde_json::to_vec(&exported).unwrap();
        let json: HalftonePresetJson = serde_json::from_slice(&serialized).unwrap();
        let inline = compile_preset_json(&json).unwrap();
        assert_eq!(inline.preset_id, json.preset_id);
        assert!(get_compiled_preset(&json.preset_id).is_none());

        let first = compile_and_register_preset_json(&json).unwrap();
        let again = compile_and_register_preset_json(&json).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        assert!(Arc::ptr_eq(
            &first,
            &get_compiled_preset(&json.preset_id).unwrap()
        ));
    }

    #[test]
    fn legacy_raw_grid_and_compressed_export_share_new_content_id() {
        let params = HalftoneParams::default();
        let mut legacy = create_preset_json(None, params, false).unwrap();
        let current_id = legacy.preset_id.clone();
        let bits = unpack_exact(&legacy.bits_pack, legacy.grid_w.pow(2).div_ceil(8)).unwrap();
        legacy.version = 1;
        legacy.bits_pack = encode_hex(&bits);
        legacy.preset_id = compute_fnv1a_preset_id(&bits, &params);
        assert_eq!(compile_preset_json(&legacy).unwrap().preset_id, current_id);
    }

    #[test]
    fn photo_color_is_part_of_content_address() {
        let params = HalftoneParams {
            color_mode: HalftoneColorMode::PhotoRgb,
            ..Default::default()
        };
        let bits = pack_bits(&[true; 21 * 21]);
        let a = content_id(21, &bits, Some(&[30; 21 * 21 * 3]), params);
        let b = content_id(21, &bits, Some(&[60; 21 * 21 * 3]), params);
        assert_ne!(a, b);
    }

    #[test]
    fn repeated_import_does_not_reorder_or_grow_fifo() {
        let mut store = PresetStore::default();
        let sample = |i: usize| {
            Arc::new(CompiledHalftonePreset {
                preset_id: format!("sample{i}"),
                grid_w: 21,
                params: HalftoneParams::default(),
                dark_grid: vec![false; 21 * 21],
                rgb_grid: None,
            })
        };
        let first = store.register(sample(0));
        for id in 1..MAX_CACHED_PRESETS {
            store.register(sample(id));
        }
        assert!(Arc::ptr_eq(&first, &store.register(sample(0))));
        store.register(sample(MAX_CACHED_PRESETS));
        assert!(!store.entries.contains_key(&first.preset_id));
        assert_eq!(store.entries.len(), MAX_CACHED_PRESETS);
        assert_eq!(store.grid_bytes, 21 * 21 * MAX_CACHED_PRESETS);
    }
}
