//! Router assembly. Layer order (outermost first): panic catcher, error
//! normaliser, access check. Every route and the fallback sit behind the
//! access check.

use std::any::Any;
use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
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
        // Outermost, so it sees the final status (401s from the access check, 500s from panics).
        .layer(from_fn_with_state(state.clone(), track_metrics))
        .with_state(state)
}

/// Process is alive. Deliberately touches nothing else.
async fn healthz() -> &'static str {
    "ok"
}

/// Slow dependencies must not hang a probe.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Ready = database reachable, every migration applied, Access config present.
/// Failure reasons go to the log, never to the response.
async fn readyz(State(state): State<AppState>) -> Response {
    if !state.access_configured {
        tracing::warn!(detail = "access config missing", "not ready");
        return error_response(StatusCode::SERVICE_UNAVAILABLE);
    }
    let checks = async {
        state.store.ping().await?;
        match state.store.migrations_current().await? {
            true => Ok(()),
            false => Err("migrations pending".to_string()),
        }
    };
    match tokio::time::timeout(PROBE_TIMEOUT, checks).await {
        Ok(Ok(())) => "ready".into_response(),
        Ok(Err(detail)) => {
            tracing::warn!(detail = %detail, "not ready");
            error_response(StatusCode::SERVICE_UNAVAILABLE)
        }
        Err(_) => {
            tracing::warn!(detail = "readiness check timed out", "not ready");
            error_response(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// Always 200: if the database is unreadable the job series are omitted and
/// `news_bulletin_job_metrics_up` is 0, so a DB outage never blinds RED metrics.
async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    let jobs = match tokio::time::timeout(PROBE_TIMEOUT, state.store.job_stats()).await {
        Ok(Ok(j)) => Some(j),
        Ok(Err(detail)) => {
            tracing::warn!(detail = %detail, "job metrics unavailable");
            None
        }
        Err(_) => {
            tracing::warn!(detail = "job stats timed out", "job metrics unavailable");
            None
        }
    };
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
        state.metrics.render(jobs.as_ref()),
    )
}

async fn track_metrics(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = req.method().as_str().to_string();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string());
    let path = req.uri().path().to_string();
    let res = next.run(req).await;
    // MatchedPath is only visible on the request inside the router, so fall
    // back to the known fixed paths; anything else is one "unmatched" bucket.
    let route = route.unwrap_or_else(|| {
        if crate::auth::PUBLIC_PATHS.contains(&path.as_str()) {
            path
        } else {
            "unmatched".to_string()
        }
    });
    state
        .metrics
        .record(&method, &route, res.status().as_u16(), start.elapsed().as_secs_f64());
    res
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
