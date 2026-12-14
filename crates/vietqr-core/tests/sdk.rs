use image::load_from_memory;
use vietqr_core::{build_vietqr_payload, render_vietqr_png};

#[test]
fn png_decodes_to_the_same_validated_payload() {
    let payload =
        build_vietqr_payload("VCB", "000123456789", 150_000, Some("DH123"), None).unwrap();
    assert!(payload.contains("000123456789"));
    let png = render_vietqr_png("VCB", "000123456789", 150_000, Some("DH123"), None).unwrap();
    let gray = load_from_memory(&png).unwrap().to_luma8();
    let mut decoder = quircs::Quirc::default();
    let code = decoder
        .identify(gray.width() as usize, gray.height() as usize, gray.as_raw())
        .next()
        .unwrap()
        .unwrap()
        .decode()
        .unwrap();
    assert_eq!(code.payload, payload.as_bytes());
}

#[test]
fn rejects_invalid_recipient_or_negative_amount() {
    assert!(render_vietqr_png("UNKNOWN", "000123", 0, None, None).is_err());
    assert!(render_vietqr_png("VCB", "", 0, None, None).is_err());
    assert!(render_vietqr_png("VCB", "000123", -1, None, None).is_err());
}
