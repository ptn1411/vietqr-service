mod common;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use common::{assert_payment_qr, generate_dummy_logo_png, PAYMENT};
use tower::util::ServiceExt;
use vietqr_service::server::routes::{app_router, app_router_with_admin};

#[tokio::test]
async fn test_studio_endpoint_returns_html() {
    let app = app_router();
    let response = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(content_type.contains("text/html"));

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body_str = String::from_utf8_lossy(&body);
    assert!(body_str.contains("VietQR Studio"));
}

#[tokio::test]
async fn test_banks_endpoint_returns_json() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/banks")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let banks: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
    assert_eq!(banks.len(), 33);
}

#[tokio::test]
async fn test_qr_png_get_endpoint() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/qr.png?bank=TPB&acc=0012345678&amount=50000&memo=TEST&square=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(content_type, "image/png");

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert!(
        bytes.len() < 8192,
        "QR PNG should be < 8 KB, got {}",
        bytes.len()
    );

    let img = image::load_from_memory(&bytes).expect("valid PNG");
    assert_eq!(img.width(), img.height());
}

#[tokio::test]
async fn test_pay_api_endpoint() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/pay?bank=TPB&acc=0012345678&amount=50000&memo=DH1001&app=vcb")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert!(json["payload"].as_str().unwrap().starts_with("000201"));
    assert!(json["launch_url"]
        .as_str()
        .unwrap()
        .contains("/qr/pay?app=vcb"));
}

#[tokio::test]
async fn test_qr_pay_hub_html_endpoint() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/qr/pay?ba=0012345678@tpb&am=50000&tn=TEST%20ORDER")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains("Thanh to&aacute;n VietQR") || html.contains("Thanh toán VietQR"));
    assert!(html.contains("0012345678"));
    assert!(html.contains("TEST ORDER"));
}

#[tokio::test]
async fn test_qr_png_post_multipart_with_logo() {
    let app = app_router();

    // Build a multipart form boundary and body
    let boundary = "----WebKitFormBoundaryXyZ123";
    let mut body_bytes = Vec::new();

    // field: bank
    body_bytes.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"bank\"\r\n\r\nTPB\r\n")
            .as_bytes(),
    );
    // field: acc
    body_bytes.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"acc\"\r\n\r\n0012345678\r\n"
        )
        .as_bytes(),
    );
    // field: amount
    body_bytes.extend_from_slice(
        format!("--{boundary}\r\nContent-Disposition: form-data; name=\"amount\"\r\n\r\n50000\r\n")
            .as_bytes(),
    );
    for (key, value) in [("des", "ORDER 1001"), ("name", "TEST SHOP")] {
        body_bytes.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    // field: footer1
    body_bytes.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"footer1\"\r\n\r\nUNG HO TAC GIA\r\n").as_bytes());

    // field: logo (a real PNG with alpha)
    let dummy_png = generate_dummy_logo_png();
    body_bytes.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"logo\"; filename=\"logo.png\"\r\nContent-Type: image/png\r\n\r\n").as_bytes());
    body_bytes.extend_from_slice(&dummy_png);
    body_bytes.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method("POST")
        .uri("/api/qr.png")
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body_bytes))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(content_type, "image/png");

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid PNG with uploaded logo");
    assert_payment_qr(&img, PAYMENT);
    assert!(img.height() > img.width());
}

#[tokio::test]
async fn test_sepay_compatible_img_endpoint() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/img?bank=TPB&acc=0012345678&amount=50000&des=DONATION&template=compact")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(content_type, "image/png");

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid PNG from /img");
    assert!(img.width() > 0);
}

#[tokio::test]
async fn test_sepay_template_standee() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/img?bank=TPB&acc=0012345678&amount=50000&name=TEST%20SHOP&des=UNGHO&template=standee")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid Standee PNG");
    // Standee is tall vertical card (height > width)
    assert!(img.height() > img.width());
    assert!(img.height() as f32 / img.width() as f32 >= 1.3);
}

#[tokio::test]
async fn test_sepay_download_header() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/img?bank=TPB&acc=0012345678&download=true")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let disposition = response
        .headers()
        .get("content-disposition")
        .expect("Content-Disposition should be set")
        .to_str()
        .unwrap();
    assert!(disposition.contains("attachment"));
    assert!(disposition.contains("vietqr-tpb.png"));
    assert!(!disposition.contains("0012345678"));
}

#[tokio::test]
async fn test_sepay_template_qronly_and_showinfo() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/qr.png?bank=VCB&acc=0011001234567&template=qronly")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid QROnly PNG");
    assert_eq!(img.width(), img.height()); // QROnly is square 1:1
}

#[tokio::test]
async fn test_sepay_ptn_full_color_template() {
    let app = app_router();
    let response = app
        .oneshot(
            Request::builder()
                .uri("/img?bank=TPB&acc=0012345678&amount=500000&name=TEST%20SHOP&des=UNGHO&template=ptn")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(content_type, "image/png");

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid PTN/SePay PNG");
    assert_eq!(img.width(), 540);
    assert_eq!(img.height(), 687);
}

#[tokio::test]
async fn test_api_endpoints_with_large_amount_and_special_char_memo() {
    let app = app_router();
    // 10 billion VND with special characters, emojis, and 100+ chars in memo
    let uri = "/api/pay?bank=TPB&acc=0012345678&amount=10000000000&app=vcb&memo=DH%2312345%20%40shop%20%28VIP%29%20Ca%20phe%20%E2%98%95%EF%B8%8F%20%26%20Mua%20hang%20sieu%20dai%20vuot%20qua%20gioi%20han%2050%20ky%20tu%20cua%20he%20thong%20vietqr";
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

    let payload = json["payload"].as_str().unwrap();
    assert!(payload.starts_with("000201010212"));
    assert!(payload.contains("541110000000000")); // 10 billion
    assert!(payload.contains("0012345678"));
    // Memo should be safely sanitized without emojis and truncated to <= 50 chars
    assert!(payload.contains("62540850DH12345 shop VIP Ca phe Mua hang sieu dai vuot qua"));
    assert!(json["launch_url"]
        .as_str()
        .unwrap()
        .contains("am=10000000000"));
}

#[tokio::test]
async fn test_sepay_img_endpoint_with_huge_amount_and_long_memo() {
    let app = app_router();
    // 500 billion VND with long special char description
    let uri = "/img?bank=TPB&acc=0012345678&amount=500000000000&name=TEST%20SHOP&des=Mua%20bat%20dong%20san%20so%201%20Ha%20Noi%20500%20ty%21%20%40%23%24%25%5E%26&template=ptn";
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(content_type, "image/png");

    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid high-amount PTN PNG");
    assert_eq!(img.width(), 540);
    assert_eq!(img.height(), 687);
}

#[tokio::test]
async fn payment_hub_uses_the_same_clean_text_in_copy_button_and_image_url() {
    use vietqr_service::server::web_hub::escape_html_text;
    assert_eq!(
        escape_html_text(r#"A&B "S" < M > 'L'"#),
        "A&amp;B &quot;S&quot; &lt; M &gt; &#39;L&#39;"
    );
    let app = app_router();
    let uri = "/qr/pay?ba=0012345678@tpb&am=50000&tn=ORDER%20%231001&bn=TEST%20%26%20SHOP";
    let response = get(&app, uri).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let html = std::str::from_utf8(&bytes).unwrap();
    assert!(html.contains("50.000 đ"));
    assert!(html.contains(r#"data-copy="ORDER 1001""#));
    assert!(html.contains("/api/qr.png?bank=TPB&amp;acc=0012345678&amp;amount=50000&amp;memo=ORDER%201001&amp;name=TEST%20SHOP"));
}

#[tokio::test]
async fn test_img_endpoint_with_badge_none() {
    let app = app_router();
    let uri = "/img?bank=TPB&acc=0012345678&amount=50000&badge=none&template=qronly";
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid clean QR PNG without logo");
    assert_eq!(img.width(), img.height());
}

#[tokio::test]
async fn test_img_endpoint_halftone_template() {
    let app = app_router();
    let uri = "/img?bank=TPB&acc=0012345678&amount=500000&template=halftone&dither=atkinson&contrast=1.35";
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let img = image::load_from_memory(&bytes).expect("valid Halftone QR PNG");
    assert!(img.height() > img.width());
}

async fn get(app: &axum::Router, uri: &str) -> axum::response::Response {
    app.clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn get_payment_image(app: &axum::Router, uri: &str) -> image::DynamicImage {
    let response = get(app, uri).await;
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(response.headers()["content-type"], "image/png");
    let cache = response.headers()["cache-control"].to_str().unwrap();
    assert!(cache.contains("no-store"), "{uri} should not be cached");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap()
}

#[tokio::test]
async fn all_templates_preserve_the_exact_payment() {
    let app = app_router();
    let params = "bank=TPB&acc=0012345678&amount=50000&des=ORDER%201001&name=TEST%20SHOP";
    for style in ["default", "compact", "qronly", "standee", "ptn", "halftone"] {
        let uri = format!("/img?{params}&template={style}");
        let img = get_payment_image(&app, &uri).await;
        eprintln!("checking {uri}");
        assert_payment_qr(&img, PAYMENT);
    }
    // Hiding the printed account details must not alter data in the QR itself.
    for style in ["standee", "ptn", "sepay"] {
        let uri = format!("/img?{params}&template={style}&showinfo=false");
        let img = get_payment_image(&app, &uri).await;
        assert_eq!(img.width(), img.height(), "hidden details: {style}");
        eprintln!("checking {uri}");
        assert_payment_qr(&img, PAYMENT);
    }
}

#[tokio::test]
async fn shinhan_json_image_and_bank_link_agree_on_account_and_amount() {
    let app = app_router();
    const SHINHAN: &str = concat!(
        "000201010212",
        "38540010A00000072701240006970424011000123456780208QRIBFTTA",
        "53037045405500005802VN",
        "5909TEST SHOP62140810ORDER 1001630435AB"
    );
    for fields in ["bank=SHBVN&acc=0012345678", "ba=0012345678@970424"] {
        let uri = format!("/api/pay?{fields}&app=vcb&am=50000&tn=ORDER%201001&bn=TEST%20SHOP");
        let response = get(&app, &uri).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["payload"], SHINHAN);
        let image = get_payment_image(&app, data["qr_image_url"].as_str().unwrap()).await;
        assert_payment_qr(&image, SHINHAN);
        let launch = data["launch_url"].as_str().unwrap();
        assert!(launch.contains("ba=0012345678@shbvn"));
        assert!(launch.contains("am=50000"));
        assert!(launch.contains("tn=ORDER%201001"));
    }
}

#[tokio::test]
async fn require_explicit_recipient_for_every_payment_view() {
    let app = app_router();
    for path in ["/img", "/qr.png", "/api/qr.png", "/api/pay", "/qr/pay"] {
        for partial in ["bank=TPB", "acc=0012345678"] {
            let uri = format!("{path}?{partial}");
            assert_eq!(
                get(&app, &uri).await.status(),
                StatusCode::BAD_REQUEST,
                "{uri}"
            );
        }
    }
    // No fixed amount is a valid static request, not a missing-recipient request.
    let static_qr = get_payment_image(&app, "/img?bank=SHBVN&acc=0012345678").await;
    assert_payment_qr(
        &static_qr,
        concat!(
            "000201010211",
            "38540010A00000072701240006970424011000123456780208QRIBFTTA",
            "53037045802VN6304342B"
        ),
    );
}

fn studio_login_request() -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/admin/login")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"username":"demo-studio","password":"fixture-only-pass-2026"}"#,
        ))
        .unwrap()
}

#[tokio::test]
async fn admin_without_configuration_is_disabled() {
    let app = app_router_with_admin("", "");
    let response = app.oneshot(studio_login_request()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn test_halftone_preset_import_requires_admin_and_get_render() {
    use vietqr_service::core::halftone::{get_compiled_preset, HalftonePresetJson};

    let app = app_router_with_admin("demo-studio", "fixture-only-pass-2026");
    let mut form = b"--test\r\nContent-Disposition: form-data; name=\"halftone_img\"; filename=\"sample.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
    form.extend_from_slice(&generate_dummy_logo_png());
    form.extend_from_slice(b"\r\n--test--\r\n");
    let export = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/halftone/preset")
                .header("content-type", "multipart/form-data; boundary=test")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export.status(), StatusCode::OK);
    let body = to_bytes(export.into_body(), usize::MAX).await.unwrap();
    let preset: HalftonePresetJson = serde_json::from_slice(&body).unwrap();
    let base = "/img?bank=TPB&acc=0012345678&amount=50000&des=ORDER%201001&name=TEST%20SHOP&template=halftone";
    let uri = format!("{base}&preset={}", preset.preset_id);

    // Export must not prime the registry: only an explicit import should allow rendering by ID.
    assert!(get_compiled_preset(&preset.preset_id).is_none());
    assert_eq!(get(&app, &uri).await.status(), StatusCode::NOT_FOUND);
    let import = || {
        Request::builder()
            .method("POST")
            .uri("/api/halftone/import")
            .header("content-type", "application/json")
    };
    let unauth = app
        .clone()
        .oneshot(import().body(Body::from(body.clone())).unwrap())
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert!(get_compiled_preset(&preset.preset_id).is_none());

    let login = app.clone().oneshot(studio_login_request()).await.unwrap();
    assert_eq!(login.status(), StatusCode::OK);
    let login_bytes = to_bytes(login.into_body(), usize::MAX).await.unwrap();
    let login_json: serde_json::Value = serde_json::from_slice(&login_bytes).unwrap();
    assert_eq!(login_json["expires_in"], 900);
    let auth = format!("Bearer {}", login_json["token"].as_str().unwrap());
    let imported = app
        .clone()
        .oneshot(
            import()
                .header("authorization", &auth)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(imported.status(), StatusCode::OK);
    let imported_bytes = to_bytes(imported.into_body(), usize::MAX).await.unwrap();
    let result: serde_json::Value = serde_json::from_slice(&imported_bytes).unwrap();
    assert_eq!(result["preset_id"], preset.preset_id);
    assert!(get_compiled_preset(&preset.preset_id).is_some());

    let image = get_payment_image(&app, &uri).await;
    assert!(image.height() > image.width());
    assert_payment_qr(&image, PAYMENT);
    let plain = get_payment_image(&app, base).await;
    assert!(
        image.to_rgb8() != plain.to_rgb8(),
        "registered artwork should affect the rendered PNG"
    );

    let logout = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/admin/logout")
                .header("authorization", auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
}
