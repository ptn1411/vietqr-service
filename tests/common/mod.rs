use image::{ImageBuffer, Rgba};

// Synthetic TPB transaction: 0012345678, 50000 VND, TEST SHOP, ORDER 1001.
// Independent byte lengths and CRC computed with Python binascii.crc_hqx(prefix, 0xffff).
// Do not regenerate these expected values with the production encoder.
pub const PAYMENT: &str = concat!(
    "000201010212",
    "38540010A00000072701240006970423011000123456780208QRIBFTTA",
    "53037045405500005802VN",
    "5909TEST SHOP62140810ORDER 10016304B049"
);

/// Check the actual rendered pixels with an independent QR decoder, not just PNG headers.
#[track_caller]
pub fn assert_payment_qr(img: &image::DynamicImage, expected: &str) {
    let gray = img.to_luma8();
    let mut decoder = quircs::Quirc::default();
    let codes: Vec<_> = decoder
        .identify(gray.width() as usize, gray.height() as usize, gray.as_raw())
        .filter_map(Result::ok)
        .filter_map(|code| code.decode().ok())
        .map(|data| data.payload)
        .collect();
    assert_eq!(codes.len(), 1, "expected exactly one scannable QR");
    assert_eq!(
        codes[0].as_slice(),
        expected.as_bytes(),
        "payment data changed"
    );
}

pub fn generate_dummy_logo_png() -> Vec<u8> {
    let mut img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(64, 64);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        let dx = x as f32 - 32.0;
        let dy = y as f32 - 32.0;
        if dx * dx + dy * dy <= 28.0 * 28.0 {
            *pixel = Rgba([220, 38, 38, 255]); // Vibrant Red circle
        } else {
            *pixel = Rgba([0, 0, 0, 0]); // Transparent
        }
    }
    let mut cursor = std::io::Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .expect("should encode dummy logo");
    cursor.into_inner()
}
