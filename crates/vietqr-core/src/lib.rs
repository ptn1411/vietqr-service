//! Create VietQR bank-transfer payloads and PNGs without a web server.
#![forbid(unsafe_code)]

pub mod emvco;
pub mod png_encoder;

pub use emvco::build_vietqr_payload;

use anyhow::Result;
use qrcode::{Color, EcLevel, QrCode};

/// Render a black-and-white VietQR PNG with a four-module quiet zone.
///
/// The amount is in VND. Pass zero to leave the amount open. Account numbers
/// are strings so that leading zeroes are preserved. The optional name is
/// caller-supplied; neither this function nor the payload builder verifies it.
pub fn render_vietqr_png(
    bank_code: &str,
    account: &str,
    amount: i64,
    memo: Option<&str>,
    account_name: Option<&str>,
) -> Result<Vec<u8>> {
    let payload = build_vietqr_payload(bank_code, account, amount, memo, account_name)?;
    let qr = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M)?;
    let scale = 6;
    let quiet = 4 * scale;
    let width = (qr.width() + 8) * scale;
    let mut pixels = vec![255; width * width];
    for y in 0..qr.width() {
        for x in 0..qr.width() {
            if qr[(x, y)] == Color::Dark {
                let start_x = quiet + x * scale;
                let start_y = quiet + y * scale;
                for row in start_y..start_y + scale {
                    let start = row * width + start_x;
                    pixels[start..start + scale].fill(0);
                }
            }
        }
    }
    Ok(png_encoder::encode_branded_qr_png(
        &pixels,
        width as u32,
        width as u32,
        (0, 0, 0),
    ))
}
