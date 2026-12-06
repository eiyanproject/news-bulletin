//! News Bulletin API skeleton: `/healthz`, `/metrics`, and nothing else.
//! Every other path is denied with an empty 404 (default deny).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Serialize;

/// Shared request counters, exposed on `/metrics`.
#[derive(Default)]
pub struct Metrics {
    requests_total: AtomicU64,
    denied_total: AtomicU64,
}

#[derive(Serialize)]
struct Health {
    status: &'static str,
}

async fn healthz() -> Json<Health> {
    Json(Health { status: "ok" })
}

async fn metrics(State(m): State<Arc<Metrics>>) -> impl IntoResponse {
    let body = format!(
        "# HELP news_bulletin_build_info Build information.\n\
         # TYPE news_bulletin_build_info gauge\n\
         news_bulletin_build_info{{version=\"{}\"}} 1\n\
         # HELP news_bulletin_http_requests_total HTTP requests handled.\n\
         # TYPE news_bulletin_http_requests_total counter\n\
         news_bulletin_http_requests_total {}\n\
         # HELP news_bulletin_http_denied_total Requests to unknown routes (denied).\n\
         # TYPE news_bulletin_http_denied_total counter\n\
         news_bulletin_http_denied_total {}\n",
        env!("CARGO_PKG_VERSION"),
        m.requests_total.load(Ordering::Relaxed),
        m.denied_total.load(Ordering::Relaxed),
    );
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], body)
}

/// Default deny: any route not registered above lands here.
async fn deny(State(m): State<Arc<Metrics>>) -> StatusCode {
    m.denied_total.fetch_add(1, Ordering::Relaxed);
    StatusCode::NOT_FOUND
}

async fn count(State(m): State<Arc<Metrics>>, req: Request, next: Next) -> Response {
    m.requests_total.fetch_add(1, Ordering::Relaxed);
    next.run(req).await
}

pub fn app() -> Router {
    let m = Arc::new(Metrics::default());
    Router::new()
        .route("/healthz", get(healthz))
        .route("/metrics", get(metrics))
        .fallback(deny)
        .layer(middleware::from_fn_with_state(m.clone(), count))
        .with_state(m)
}
