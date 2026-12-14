use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Multipart, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;

use crate::core::canvas::{
    render_vietqr_with_options, CenterLogo, QrFooterOptions, QrRenderOptions, QrTemplate,
};
use crate::core::deeplink::{
    bank_app_launch_url_for_app, parse_ba_param, selectable_bank_app_deeplinks,
};
use crate::core::emvco::{
    build_vietqr_payload, normalize_bank_code_for_qr, sanitize_vietqr_memo, sanitize_vietqr_name,
};
use crate::core::halftone::{
    compile_and_register_preset_json, compile_preset_json, create_preset_json, get_compiled_preset,
    parse_hex_rgb, render_halftone_vietqr, render_halftone_with_preset, validate_artwork,
    DitherMethod, HalftoneColorMode, HalftoneParams, HalftonePresetJson,
};
use crate::server::web_hub::render_interactive_bank_pay_hub_html;
use crate::ui::STUDIO_HTML;

type ApiResult<T> = Result<T, StatusCode>;
const BAD: StatusCode = StatusCode::BAD_REQUEST;

// All entry points use the same payment aliases. Serde rejects duplicate fields
// (including alias collisions) instead of silently choosing one of two orders.
#[derive(Default, Deserialize)]
pub struct QrQueryParams {
    pub ba: Option<String>,
    pub app: Option<String>,
    pub bank: Option<String>,
    pub acc: Option<String>,
    #[serde(alias = "am")]
    pub amount: Option<i64>,
    #[serde(alias = "des", alias = "tn")]
    pub memo: Option<String>,
    #[serde(alias = "bn")]
    pub name: Option<String>,
    pub template: Option<String>,
    pub showinfo: Option<bool>,
    pub fullacc: Option<bool>,
    pub download: Option<bool>,
    pub footer1: Option<String>,
    pub footer2: Option<String>,
    #[serde(alias = "logo")]
    pub badge: Option<String>,
    pub scale: Option<usize>,
    pub square: Option<bool>,
    pub dither: Option<String>,
    pub contrast: Option<f32>,
    pub brightness: Option<f32>,
    pub colormode: Option<String>,
    #[serde(alias = "color")]
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub preset: Option<String>,
}

pub type PayQueryParams = QrQueryParams;

#[derive(Debug, Serialize)]
pub struct PayApiResponse {
    pub payload: String,
    pub qr_image_url: String,
    pub launch_url: Option<String>,
}

struct Payment {
    bank: String,
    acc: String,
    amount: i64,
    memo: Option<String>,
    name: Option<String>,
    payload: String,
}

impl QrQueryParams {
    fn payment(&self) -> ApiResult<Payment> {
        let (acc, bank) = match (&self.ba, &self.bank, &self.acc) {
            (Some(ba), None, None) => parse_ba_param(ba).ok_or(BAD)?,
            (None, Some(bank), Some(acc)) => {
                (acc.clone(), normalize_bank_code_for_qr(bank).to_owned())
            }
            _ => return Err(BAD),
        };
        let amount = self.amount.unwrap_or(0);
        let memo = self.memo.as_deref().map(|m| sanitize_vietqr_memo(m, 50));
        let name = self.name.as_deref().map(sanitize_vietqr_name);
        // Also validate for the HTML hub: never display a recipient the QR
        // builder would reject or substitute a demo account on parse failure.
        let payload = build_vietqr_payload(&bank, &acc, amount, memo.as_deref(), name.as_deref())
            .map_err(|_| BAD)?;
        Ok(Payment {
            bank,
            acc,
            amount,
            memo,
            name,
            payload,
        })
    }

    fn halftone(&self) -> ApiResult<HalftoneParams> {
        let contrast = self.contrast.unwrap_or(1.25);
        let brightness = self.brightness.unwrap_or(0.0);
        if !contrast.is_finite() || !brightness.is_finite() {
            return Err(BAD);
        }
        Ok(HalftoneParams {
            dither: DitherMethod::from_str_opt(self.dither.as_deref()),
            contrast,
            brightness,
            color_mode: HalftoneColorMode::from_str_opt(
                self.colormode.as_deref().or(self.fg.as_deref()),
            ),
            fg_color: self
                .fg
                .as_deref()
                .and_then(parse_hex_rgb)
                .unwrap_or((15, 23, 42)),
            bg_color: self
                .bg
                .as_deref()
                .and_then(parse_hex_rgb)
                .unwrap_or((255, 255, 255)),
        })
    }
}

pub fn app_router() -> Router {
    app_router_with_admin(
        &std::env::var("ADMIN_USER").unwrap_or_default(),
        &std::env::var("ADMIN_PASSWORD").unwrap_or_default(),
    )
}

/// Explicit configuration also allows isolated in-process tests without changing global environment.
pub fn app_router_with_admin(username: &str, password: &str) -> Router {
    let admin = Arc::new(AdminState::new(username, password));
    Router::new()
        .route("/", get(studio_handler))
        .route(
            "/api/qr.png",
            get(qr_png_get_handler).post(qr_png_post_handler),
        )
        .route("/qr.png", get(qr_png_get_handler))
        .route("/img", get(qr_png_get_handler).post(qr_png_post_handler))
        .route("/api/admin/login", post(admin_login_handler))
        .route("/api/admin/logout", post(admin_logout_handler))
        .route("/api/halftone/preset", post(halftone_export_preset_handler))
        .route("/api/halftone/import", post(halftone_import_preset_handler))
        .route("/api/banks", get(banks_list_handler))
        .route("/api/pay", get(pay_api_handler))
        .route("/qr/pay", get(pay_hub_html_handler))
        .layer(axum::middleware::map_response(private_response))
        .with_state(admin)
}

async fn private_response(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

async fn studio_handler() -> Html<&'static str> {
    Html(STUDIO_HTML)
}

async fn banks_list_handler() -> impl IntoResponse {
    Json(selectable_bank_app_deeplinks())
}

// Only bounded work is moved off Tokio's network threads. Permits stay with
// the actual worker even when the request times out or its client disconnects.
async fn render_job(
    job: impl FnOnce() -> ApiResult<Response> + Send + 'static,
) -> ApiResult<Response> {
    static IN_FLIGHT: Semaphore = Semaphore::const_new(28);
    static WORKERS: Semaphore = Semaphore::const_new(4);
    let permit = IN_FLIGHT
        .try_acquire()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let worker = WORKERS
        .acquire()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    tokio::task::spawn_blocking(move || {
        let _permits = (permit, worker);
        job()
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
}

#[derive(Default)]
struct ImageRequest {
    params: QrQueryParams,
    artwork: Option<Bytes>,
    preset_json: Option<Bytes>,
}

fn assign<T>(slot: &mut Option<T>, value: T) -> ApiResult<()> {
    if slot.is_some() {
        return Err(BAD);
    }
    *slot = Some(value);
    Ok(())
}

fn parse_flag(text: &str) -> ApiResult<bool> {
    match text.to_ascii_lowercase().as_str() {
        "1" | "true" => Ok(true),
        "0" | "false" => Ok(false),
        _ => Err(BAD),
    }
}

async fn read_form(mut multipart: Multipart) -> ApiResult<ImageRequest> {
    let mut form = ImageRequest::default();
    let params = &mut form.params;
    while let Some(field) = multipart.next_field().await.map_err(|e| e.status())? {
        let key = field.name().ok_or(BAD)?.to_owned();
        let raw = field.bytes().await.map_err(|e| e.status())?;
        if matches!(key.as_str(), "logo" | "halftone_img") {
            if raw.is_empty() {
                return Err(BAD);
            }
            assign(&mut form.artwork, raw)?;
            continue;
        }
        if key == "preset_json" {
            assign(&mut form.preset_json, raw)?;
            continue;
        }
        if raw.len() > 2048 {
            return Err(BAD);
        }
        let text = std::str::from_utf8(&raw).map_err(|_| BAD)?;
        match key.as_str() {
            "ba" => assign(&mut params.ba, text.to_owned())?,
            "bank" => assign(&mut params.bank, text.to_owned())?,
            "acc" => assign(&mut params.acc, text.to_owned())?,
            "amount" | "am" => assign(&mut params.amount, text.parse().map_err(|_| BAD)?)?,
            "memo" | "des" | "tn" => assign(&mut params.memo, text.to_owned())?,
            "name" | "bn" => assign(&mut params.name, text.to_owned())?,
            "template" => assign(&mut params.template, text.to_owned())?,
            "showinfo" => assign(&mut params.showinfo, parse_flag(text)?)?,
            "fullacc" => assign(&mut params.fullacc, parse_flag(text)?)?,
            "download" => assign(&mut params.download, parse_flag(text)?)?,
            "footer1" => assign(&mut params.footer1, text.to_owned())?,
            "footer2" => assign(&mut params.footer2, text.to_owned())?,
            "badge" => assign(&mut params.badge, text.to_owned())?,
            "scale" => assign(&mut params.scale, text.parse().map_err(|_| BAD)?)?,
            "square" => assign(&mut params.square, parse_flag(text)?)?,
            "dither" => assign(&mut params.dither, text.to_owned())?,
            "contrast" => assign(&mut params.contrast, text.parse().map_err(|_| BAD)?)?,
            "brightness" => assign(&mut params.brightness, text.parse().map_err(|_| BAD)?)?,
            "colormode" => assign(&mut params.colormode, text.to_owned())?,
            "fg" | "color" => assign(&mut params.fg, text.to_owned())?,
            "bg" => assign(&mut params.bg, text.to_owned())?,
            "preset" => assign(&mut params.preset, text.to_owned())?,
            _ => {}
        }
    }
    Ok(form)
}

async fn qr_png_get_handler(Query(params): Query<QrQueryParams>) -> ApiResult<Response> {
    render_job(move || {
        render_png(ImageRequest {
            params,
            ..Default::default()
        })
    })
    .await
}

async fn qr_png_post_handler(multipart: Multipart) -> ApiResult<Response> {
    let form = read_form(multipart).await?;
    render_job(move || render_png(form)).await
}

fn render_png(form: ImageRequest) -> ApiResult<Response> {
    let p = form.params;
    let payment = p.payment()?;
    let scale = p.scale.unwrap_or(8);
    if !(1..=16).contains(&scale) {
        return Err(BAD);
    }
    let is_square = p.square.unwrap_or(false);
    let template = if is_square {
        QrTemplate::QrOnly
    } else {
        QrTemplate::from_str_opt(p.template.as_deref())
    };
    let logo = if let Some(bytes) = form.artwork.as_deref() {
        validate_artwork(bytes).map_err(|_| BAD)?;
        CenterLogo::ImageLogo(bytes)
    } else if let Some(badge) = p.badge.as_deref() {
        let b = badge.trim();
        if matches!(
            b.to_ascii_lowercase().as_str(),
            "none" | "no" | "false" | "0"
        ) {
            CenterLogo::None
        } else {
            CenterLogo::TextBadge(b)
        }
    } else {
        CenterLogo::AutoBadge(&payment.bank)
    };
    let opts = QrRenderOptions {
        payload: &payment.payload,
        logo,
        template,
        scale,
        show_info: p.showinfo.unwrap_or(true),
        full_acc: p.fullacc.unwrap_or(true),
        bank_code: &payment.bank,
        account: &payment.acc,
        account_name: payment.name.as_deref(),
        amount: payment.amount,
        memo: payment.memo.as_deref(),
        footer: QrFooterOptions {
            line1: p.footer1.as_deref(),
            line2: p.footer2.as_deref(),
            is_square,
        },
    };

    let png = if template == QrTemplate::Halftone {
        let ht = p.halftone()?;
        let compiled = match (&p.preset, form.preset_json) {
            (Some(_), Some(_)) => return Err(BAD),
            (Some(id), None) => Some(get_compiled_preset(id).ok_or(StatusCode::NOT_FOUND)?),
            (None, Some(raw)) => {
                let preset = serde_json::from_slice(&raw).map_err(|_| BAD)?;
                Some(compile_preset_json(&preset).map_err(|_| BAD)?)
            }
            (None, None) => None,
        };
        if let Some(compiled) = compiled {
            let has_overrides = p.colormode.is_some() || p.fg.is_some() || p.bg.is_some();
            render_halftone_with_preset(&opts, &compiled, has_overrides.then_some(ht))
        } else {
            render_halftone_vietqr(&opts, ht)
        }
    } else {
        if form.preset_json.is_some() || p.preset.is_some() {
            return Err(BAD);
        }
        render_vietqr_with_options(opts)
    }
    .map_err(|_| BAD)?;

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    if p.download.unwrap_or(false) {
        let disposition = format!(
            "attachment; filename=\"vietqr-{}.png\"",
            payment.bank.to_ascii_lowercase()
        );
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_str(&disposition).map_err(|_| BAD)?,
        );
    }
    Ok((headers, png).into_response())
}

async fn pay_api_handler(Query(params): Query<PayQueryParams>) -> ApiResult<Response> {
    let p = params.payment()?;
    let mut qr_image_url = format!(
        "/api/qr.png?bank={}&acc={}&amount={}",
        urlencoding::encode(&p.bank),
        urlencoding::encode(&p.acc),
        p.amount
    );
    if let Some(memo) = &p.memo {
        qr_image_url.push_str("&memo=");
        qr_image_url.push_str(&urlencoding::encode(memo));
    }
    if let Some(name) = &p.name {
        qr_image_url.push_str("&name=");
        qr_image_url.push_str(&urlencoding::encode(name));
    }
    let launch_url = params.app.as_deref().and_then(|app_id| {
        bank_app_launch_url_for_app(
            None,
            app_id,
            &p.bank,
            &p.acc,
            p.amount,
            p.memo.as_deref(),
            p.name.as_deref(),
        )
    });
    Ok(Json(PayApiResponse {
        payload: p.payload,
        qr_image_url,
        launch_url,
    })
    .into_response())
}

async fn pay_hub_html_handler(Query(params): Query<PayQueryParams>) -> ApiResult<Html<String>> {
    let p = params.payment()?;
    Ok(Html(render_interactive_bank_pay_hub_html(
        &p.bank,
        &p.acc,
        p.amount,
        p.memo.as_deref(),
        p.name.as_deref(),
        params.app.as_deref(),
    )))
}

async fn halftone_export_preset_handler(multipart: Multipart) -> ApiResult<Response> {
    let form = read_form(multipart).await?;
    render_job(move || {
        let preset = create_preset_json(form.artwork.as_deref(), form.params.halftone()?, true)
            .map_err(|_| BAD)?;
        Ok(Json(preset).into_response())
    })
    .await
}

const SESSION_TTL: Duration = Duration::from_secs(900);
const MAX_SESSIONS: usize = 64;
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const MAX_LOGIN_FAILURES: usize = 30;

#[derive(Deserialize)]
pub struct AdminLoginRequest {
    pub username: String,
    pub password: String,
}

struct AdminState {
    credentials: Option<(String, String)>,
    sessions: Mutex<SessionStore>,
}

#[derive(Default)]
struct SessionStore {
    tokens: VecDeque<(String, Instant)>,
    failures: VecDeque<Instant>,
}

impl AdminState {
    fn new(username: &str, password: &str) -> Self {
        let enabled = !username.trim().is_empty() && password.trim().len() >= 12;
        Self {
            credentials: enabled.then(|| (username.trim().to_owned(), password.to_owned())),
            sessions: Mutex::default(),
        }
    }

    fn login(&self, req: AdminLoginRequest) -> ApiResult<Response> {
        let (user, password) = self
            .credentials
            .as_ref()
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        sessions.failures.retain(|t| t.elapsed() < LOGIN_WINDOW);
        if sessions.failures.len() >= MAX_LOGIN_FAILURES {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let matched = req.username.trim().as_bytes().ct_eq(user.as_bytes())
            & req.password.as_bytes().ct_eq(password.as_bytes());
        if !bool::from(matched) {
            sessions.failures.push_back(Instant::now());
            return Err(StatusCode::UNAUTHORIZED);
        }
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let mut token = String::with_capacity(64);
        for byte in bytes {
            use std::fmt::Write;
            write!(token, "{byte:02x}").expect("writing to String");
        }
        sessions
            .tokens
            .retain(|(_, start)| start.elapsed() < SESSION_TTL);
        if sessions.tokens.len() >= MAX_SESSIONS {
            sessions.tokens.pop_front();
        }
        sessions.tokens.push_back((token.clone(), Instant::now()));
        Ok(Json(serde_json::json!({
            "status": "ok",
            "username": user,
            "token": token,
            "expires_in": SESSION_TTL.as_secs(),
        }))
        .into_response())
    }

    fn authorize(&self, headers: &HeaderMap, revoke: bool) -> ApiResult<()> {
        let token = match (
            headers.get(header::AUTHORIZATION),
            headers.get("x-admin-token"),
        ) {
            (Some(auth), None) => auth.to_str().ok().and_then(|v| v.strip_prefix("Bearer ")),
            (None, Some(raw)) => raw.to_str().ok(),
            _ => None,
        }
        .ok_or(StatusCode::UNAUTHORIZED)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        sessions
            .tokens
            .retain(|(_, start)| start.elapsed() < SESSION_TTL);
        let index = sessions
            .tokens
            .iter()
            .position(|(t, _)| bool::from(t.as_bytes().ct_eq(token.as_bytes())))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        if revoke {
            sessions.tokens.remove(index);
        }
        Ok(())
    }
}

async fn admin_login_handler(
    State(admin): State<Arc<AdminState>>,
    request: Result<Json<AdminLoginRequest>, axum::extract::rejection::JsonRejection>,
) -> ApiResult<Response> {
    let Json(req) = request.map_err(|_| BAD)?;
    admin.login(req)
}

async fn admin_logout_handler(
    State(admin): State<Arc<AdminState>>,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    admin.authorize(&headers, true)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn halftone_import_preset_handler(
    State(admin): State<Arc<AdminState>>,
    headers: HeaderMap,
    request: axum::extract::Request,
) -> ApiResult<Response> {
    use axum::extract::FromRequest;
    admin.authorize(&headers, false)?;
    let Json(preset) = Json::<HalftonePresetJson>::from_request(request, &())
        .await
        .map_err(|e| e.status())?;
    render_job(move || {
        let compiled = compile_and_register_preset_json(&preset).map_err(|_| BAD)?;
        Ok(Json(serde_json::json!({
            "status": "ok",
            "preset_id": compiled.preset_id,
            "grid_w": compiled.grid_w,
        }))
        .into_response())
    })
    .await
}
