use anyhow::{ensure, Context};
use axum::{
    extract::{DefaultBodyLimit, Request},
    http::{header, HeaderValue, Method},
    middleware,
    response::Response,
    routing::get,
    Router,
};
use std::net::{IpAddr, SocketAddr};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
use vietqr_service::server::routes::app_router;

fn optional_env(key: &str) -> anyhow::Result<Option<String>> {
    match std::env::var(key) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => anyhow::bail!("{key} must be valid Unicode"),
    }
}

fn bind_address(ip: Option<&str>, port: Option<&str>) -> anyhow::Result<SocketAddr> {
    let ip: IpAddr = ip
        .unwrap_or("127.0.0.1")
        .parse()
        .context("invalid BIND_ADDR")?;
    let port: u16 = port.unwrap_or("8090").parse().context("invalid PORT")?;
    Ok(SocketAddr::new(ip, port))
}

fn cors_origin(raw: &str) -> anyhow::Result<HeaderValue> {
    let url = url::Url::parse(raw).context("invalid CORS_ORIGIN")?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && !raw.contains('*')
            && url.origin().ascii_serialization() == raw,
        "CORS_ORIGIN must be a single HTTP(S) origin, without a path or trailing slash"
    );
    Ok(raw.parse()?)
}

async fn private_response(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("private, no-store"));
    response
}

fn service(origin: Option<HeaderValue>) -> Router {
    // No external dependencies to initialize. Readiness begins when Axum accepts requests.
    let mut app = app_router()
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(|| async { "ready" }))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024));
    if let Some(origin) = origin {
        app = app.layer(
            CorsLayer::new()
                .allow_origin(origin)
                .allow_methods([Method::GET, Method::POST])
                .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
        );
    }
    app.layer(middleware::map_response(private_response)).layer(
        TraceLayer::new_for_http().make_span_with(|req: &Request| {
            // Query strings may contain a bank account, amount or order reference.
            tracing::debug_span!("request", method = %req.method())
        }),
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "vietqr_service=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let addr = bind_address(
        optional_env("BIND_ADDR")?.as_deref(),
        optional_env("PORT")?.as_deref(),
    )?;
    let origin = optional_env("CORS_ORIGIN")?
        .as_deref()
        .map(cors_origin)
        .transpose()?;
    let app = service(origin);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let local_addr = listener.local_addr()?;
    if !local_addr.ip().is_loopback() {
        tracing::warn!("Serving plain HTTP beyond loopback; restrict access and terminate TLS at a trusted proxy");
    }
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let shutdown = async move {
        #[cfg(unix)]
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("Stopping VietQR Service; draining requests");
    };
    tracing::info!(
        "VietQR Service & Web Studio listening on http://{}",
        local_addr
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    #[test]
    fn bind_defaults_to_ipv4_loopback_and_accepts_explicit_interfaces() {
        assert_eq!(
            bind_address(None, None).unwrap().to_string(),
            "127.0.0.1:8090"
        );
        assert_eq!(
            bind_address(Some("::1"), Some("8080")).unwrap().to_string(),
            "[::1]:8080"
        );
        assert!(bind_address(None, Some("bad")).is_err());
    }

    #[tokio::test]
    async fn health_and_readiness_are_private_and_cors_is_opt_in() {
        let origin = "https://studio.example";
        for path in ["/healthz", "/readyz"] {
            for opt_in in [false, true] {
                let request = Request::builder()
                    .uri(path)
                    .header(header::ORIGIN, origin)
                    .body(Body::empty())
                    .unwrap();
                let app = service(opt_in.then(|| cors_origin(origin).unwrap()));
                let response = app.oneshot(request).await.unwrap();
                assert_eq!(response.status(), 200);
                assert_eq!(
                    response.headers()[header::CACHE_CONTROL],
                    "private, no-store"
                );
                assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
                let allowed = response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN);
                assert_eq!(
                    allowed.map(|v| v.to_str().unwrap()),
                    opt_in.then_some(origin)
                );
            }
        }
    }
}
