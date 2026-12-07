//! Router assembly. Layer order (outermost first): panic catcher, error
//! normaliser, access check. Every route and the fallback sit behind the
//! access check.

use std::any::Any;
use std::sync::atomic::Ordering;

use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{from_fn, from_fn_with_state, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tower_http::catch_panic::CatchPanicLayer;

use crate::auth::require_caller;
use crate::error::{error_response, AppError};
use crate::AppState;

/// The router with the built-in public routes only.
pub fn build_router(state: AppState) -> Router {
    build_router_with(state, Router::new())
}

/// Same, plus extra routes that will sit behind the access check.
pub fn build_router_with(state: AppState, routes: Router<AppState>) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .merge(routes)
        .fallback(not_found)
        .layer(from_fn_with_state(state.clone(), require_caller))
        .layer(from_fn(normalize_errors))
        .layer(CatchPanicLayer::custom(on_panic))
        .with_state(state)
}

async fn healthz() -> &'static str {
    "ok"
}

async fn readyz(State(state): State<AppState>) -> Response {
    if !state.ready.load(Ordering::Relaxed) {
        return error_response(StatusCode::SERVICE_UNAVAILABLE);
    }
    if !state.verifier.configured() {
        // Names the failing check only; no values. The public hostname is
        // denied until CF_ACCESS_TEAM_DOMAIN and CF_ACCESS_AUD are set.
        let mut res = Response::new(axum::body::Body::from(
            r#"{"error":"Not ready.","code":"not_ready","checks":{"cloudflare_access":"not_configured"}}"#,
        ));
        *res.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        res.headers_mut().insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        res.headers_mut().insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
        return res;
    }
    "ready".into_response()
}

async fn metrics() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        "# HELP news_bulletin_up The service is running.\n# TYPE news_bulletin_up gauge\nnews_bulletin_up 1\n",
    )
}

async fn not_found() -> AppError {
    AppError::NotFound
}

/// Any 4xx/5xx that is not already our JSON (e.g. axum's empty 405, extractor
/// rejections) is replaced by the generic JSON error for its status.
async fn normalize_errors(req: Request, next: Next) -> Response {
    let res = next.run(req).await;
    let status = res.status();
    let is_json = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if (status.is_client_error() || status.is_server_error()) && !is_json {
        return error_response(status);
    }
    res
}

fn on_panic(err: Box<dyn Any + Send + 'static>) -> Response {
    let detail = err
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| err.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "non-string panic".to_string());
    AppError::Internal(format!("handler panicked: {detail}")).into_response()
}
