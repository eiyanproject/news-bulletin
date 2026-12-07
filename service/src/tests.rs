//! Router tests: deny by default, generic errors, public list, JSON logs.

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::auth::{shared, DenyAllVerifier, TokenVerifier, TrustedNetworks, PUBLIC_PATHS, PUBLIC_PREFIXES};
use crate::error::AppError;
use crate::metrics::Metrics;
use crate::store::{JobStats, SourceHealth, Store};
use async_trait::async_trait;
use crate::{app, AppState};

const LAN: &str = "192.168.1.10:5000";
const STRANGER: &str = "203.0.113.9:5000";

struct AcceptToken(&'static str);
impl TokenVerifier for AcceptToken {
    fn verify(&self, t: &str) -> Result<bool, String> {
        Ok(t == self.0)
    }
}
struct BrokenVerifier;
impl TokenVerifier for BrokenVerifier {
    fn verify(&self, _: &str) -> Result<bool, String> {
        Err("jwks unavailable".into())
    }
}

/// A database that can be switched down, behind on migrations, or given job rows.
struct FakeStore {
    up: Mutex<bool>,
    migrated: Mutex<bool>,
    jobs: Mutex<JobStats>,
}
impl FakeStore {
    fn healthy() -> Arc<FakeStore> {
        Arc::new(FakeStore { up: Mutex::new(true), migrated: Mutex::new(true), jobs: Mutex::new(JobStats::default()) })
    }
}
#[async_trait]
impl Store for FakeStore {
    async fn ping(&self) -> Result<(), String> {
        if *self.up.lock().unwrap() { Ok(()) } else { Err("connection refused postgres://u:secret@db".into()) }
    }
    async fn migrations_current(&self) -> Result<bool, String> {
        Ok(*self.migrated.lock().unwrap())
    }
    async fn job_stats(&self) -> Result<JobStats, String> {
        self.ping().await?;
        Ok(self.jobs.lock().unwrap().clone())
    }
}

fn state(v: Arc<dyn TokenVerifier>) -> AppState {
    state_with(v, FakeStore::healthy(), true)
}

fn state_with(v: Arc<dyn TokenVerifier>, store: Arc<FakeStore>, access: bool) -> AppState {
    AppState {
        trusted: Arc::new(TrustedNetworks::parse("192.168.1.0/24,100.64.0.0/10").unwrap()),
        verifier: v,
        store,
        metrics: Arc::new(Metrics::default()),
        access_configured: access,
    }
}

fn extra() -> Router<AppState> {
    Router::new()
        .route("/api/boom", get(|| async { Err::<(), _>(AppError::internal("SELECT * FROM stories WHERE pw='x'")) }))
        .route("/api/panic", get(|| async { if true { panic!("stack trace at src/db.rs:1 SELECT 1") } }))
        .route("/api/ok", get(|| async { "fine" }))
}

fn router(v: Arc<dyn TokenVerifier>) -> Router {
    app::build_router_with(state(v), extra())
}

fn req(path: &str, from: Option<&str>, headers: &[(&str, &str)]) -> Request<Body> {
    let mut b = Request::builder().uri(path);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let mut r = b.body(Body::empty()).unwrap();
    if let Some(a) = from {
        r.extensions_mut().insert(ConnectInfo(a.parse::<SocketAddr>().unwrap()));
    }
    r
}

async fn call(r: Router, q: Request<Body>) -> (StatusCode, String) {
    let res = r.oneshot(q).await.unwrap();
    let s = res.status();
    let b = res.into_body().collect().await.unwrap().to_bytes();
    (s, String::from_utf8_lossy(&b).into_owned())
}

#[tokio::test]
async fn unregistered_route_is_not_reachable_without_valid_caller() {
    for p in ["/api/never-registered", "/anything", "/api/ok", "/"] {
        let (s, body) = call(router(shared(DenyAllVerifier)), req(p, Some(STRANGER), &[])).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{p}");
        assert!(body.contains(r#""code":"unauthenticated""#));
    }
    // No source address at all: deny, never pass.
    let (s, _) = call(router(shared(DenyAllVerifier)), req("/api/ok", None, &[])).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn trusted_network_passes_and_unknown_route_is_404_json() {
    let (s, b) = call(router(shared(DenyAllVerifier)), req("/api/ok", Some(LAN), &[])).await;
    assert_eq!((s, b.as_str()), (StatusCode::OK, "fine"));
    let (s, b) = call(router(shared(DenyAllVerifier)), req("/api/nope", Some(LAN), &[])).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b, r#"{"error":"Not found.","code":"not_found"}"#);
}

#[tokio::test]
async fn wrong_method_gets_json_405() {
    let mut q = req("/api/ok", Some(LAN), &[]);
    *q.method_mut() = axum::http::Method::POST;
    let (s, b) = call(router(shared(DenyAllVerifier)), q).await;
    assert_eq!(s, StatusCode::METHOD_NOT_ALLOWED);
    assert!(b.contains(r#""code":"method_not_allowed""#));
}

#[tokio::test]
async fn cloudflare_requests_ignore_source_address() {
    // Proxy sits inside the trusted range, but the request came via Cloudflare.
    let h = [("cf-connecting-ip", "198.51.100.7")];
    let (s, _) = call(router(shared(DenyAllVerifier)), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let h = [("cf-access-jwt-assertion", "good")];
    let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(STRANGER), &h)).await;
    assert_eq!(s, StatusCode::OK);
    let h = [("cf-access-jwt-assertion", "bad")];
    let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn verifier_failure_denies() {
    let h = [("cf-access-jwt-assertion", "good")];
    let (s, b) = call(router(shared(BrokenVerifier)), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(!b.contains("jwks"));
}

#[tokio::test]
async fn public_paths_need_no_caller() {
    for p in ["/healthz", "/metrics", "/readyz"] {
        let (s, _) = call(router(shared(DenyAllVerifier)), req(p, Some(STRANGER), &[])).await;
        assert_eq!(s, StatusCode::OK, "{p}");
    }
    // Public but unregistered: 404, not 200 and not a leak.
    let (s, _) = call(router(shared(DenyAllVerifier)), req("/assets/app.js", Some(STRANGER), &[])).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn forced_internal_errors_are_generic() {
    for p in ["/api/boom", "/api/panic"] {
        let (s, b) = call(router(shared(DenyAllVerifier)), req(p, Some(LAN), &[])).await;
        assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR, "{p}");
        assert_eq!(b, r#"{"error":"Something went wrong.","code":"internal"}"#);
        for leak in ["SELECT", "stories", "panicked", "src/", "stack"] {
            assert!(!b.contains(leak), "{p} leaked {leak}");
        }
    }
}

#[test]
fn public_list_in_code_equals_docs() {
    let doc = include_str!("../../docs/api.md");
    let block = doc
        .split("<!-- public-paths:start -->")
        .nth(1)
        .and_then(|s| s.split("<!-- public-paths:end -->").next())
        .expect("markers in docs/api.md");
    let mut documented: Vec<String> = block
        .lines()
        .filter_map(|l| l.trim().strip_prefix("- `"))
        .filter_map(|l| l.split('`').next())
        .map(str::to_string)
        .collect();
    documented.sort();
    let mut code: Vec<String> = PUBLIC_PATHS
        .iter()
        .chain(PUBLIC_PREFIXES.iter())
        .map(|s| s.to_string())
        .collect();
    code.sort();
    assert_eq!(documented, code);
}

#[derive(Clone)]
struct Buf(Arc<Mutex<Vec<u8>>>);
impl Write for Buf {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn logs_are_json_lines_and_hold_the_detail() {
    let buf = Buf(Arc::new(Mutex::new(Vec::new())));
    let b2 = buf.clone();
    let sub = crate::logging::subscriber(move || b2.clone());
    let _g = tracing::subscriber::set_default(sub);
    let (_, body) = call(router(shared(DenyAllVerifier)), req("/api/boom", Some(LAN), &[])).await;
    assert!(!body.contains("SELECT"));
    let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(!lines.is_empty());
    for l in &lines {
        let v: serde_json::Value = serde_json::from_str(l).expect("each log line is JSON");
        assert!(v.get("level").is_some() && v.get("timestamp").is_some());
    }
    assert!(text.contains("SELECT * FROM stories"), "detail is logged server-side");
}

fn lan(p: &str) -> Request<Body> {
    req(p, Some(LAN), &[])
}

#[tokio::test]
async fn healthz_and_readyz_are_200_when_healthy() {
    for p in ["/healthz", "/readyz"] {
        let (s, _) = call(router(shared(DenyAllVerifier)), lan(p)).await;
        assert_eq!(s, StatusCode::OK, "{p}");
    }
}

#[tokio::test]
async fn db_down_makes_readyz_503_but_healthz_stays_200() {
    let store = FakeStore::healthy();
    *store.up.lock().unwrap() = false;
    let r = app::build_router(state_with(shared(DenyAllVerifier), store, true));
    let (s, b) = call(r.clone(), req("/readyz", Some(STRANGER), &[])).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(b, r#"{"error":"Something went wrong.","code":"internal"}"#);
    assert!(!b.contains("secret") && !b.contains("postgres"));
    let (s, _) = call(r, req("/healthz", Some(STRANGER), &[])).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn pending_migrations_or_missing_access_config_make_readyz_503() {
    let store = FakeStore::healthy();
    *store.migrated.lock().unwrap() = false;
    let r = app::build_router(state_with(shared(DenyAllVerifier), store, true));
    assert_eq!(call(r, lan("/readyz")).await.0, StatusCode::SERVICE_UNAVAILABLE);
    let r = app::build_router(state_with(shared(DenyAllVerifier), FakeStore::healthy(), false));
    assert_eq!(call(r, lan("/readyz")).await.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn metrics_lists_red_series_and_build_info() {
    let r = router(shared(DenyAllVerifier));
    call(r.clone(), lan("/healthz")).await;
    call(r.clone(), lan("/api/boom")).await;
    call(r.clone(), req("/nope/123", Some(STRANGER), &[])).await;
    let (s, b) = call(r, lan("/metrics")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains(&format!(
        r#"news_bulletin_build_info{{version="{}",commit="{}"}} 1"#,
        crate::metrics::VERSION,
        crate::metrics::COMMIT
    )));
    assert!(b.contains(r#"news_bulletin_http_requests_total{method="GET",route="/healthz",status="200"} 1"#), "{b}");
    assert!(b.contains(r#"news_bulletin_http_requests_total{method="GET",route="/api/boom",status="500"} 1"#), "{b}");
    assert!(b.contains(r#"news_bulletin_http_request_errors_total{method="GET",route="/api/boom"} 1"#), "{b}");
    // raw paths never become labels
    assert!(b.contains(r#"route="unmatched",status="401""#), "{b}");
    assert!(!b.contains("/nope/123"));
    assert!(b.contains(r#"news_bulletin_http_request_duration_seconds_count{method="GET",route="/healthz"} 1"#));
    assert!(b.contains("news_bulletin_http_request_duration_seconds_bucket{method=\"GET\",route=\"/healthz\",le=\"+Inf\"} 1"));
}

#[tokio::test]
async fn consecutive_failure_gauge_follows_job_results() {
    let store = FakeStore::healthy();
    let r = app::build_router(state_with(shared(DenyAllVerifier), store.clone(), true));
    let set = |failures: i64, ok: Option<f64>| {
        *store.jobs.lock().unwrap() = JobStats {
            by_status: vec![("failed".into(), failures), ("succeeded".into(), 4)],
            sources: vec![SourceHealth { source: "nhk \"news\"".into(), last_success: ok, consecutive_failures: failures }],
        };
    };
    set(0, Some(1_700_000_000.0));
    let (_, b) = call(r.clone(), lan("/metrics")).await;
    assert!(b.contains(r#"news_bulletin_source_consecutive_failures{source="nhk \"news\""} 0"#), "{b}");
    assert!(b.contains(r#"news_bulletin_source_last_success_timestamp_seconds{source="nhk \"news\""} 1700000000"#), "{b}");
    assert!(b.contains(r#"news_bulletin_jobs{status="succeeded"} 4"#));
    assert!(b.contains(r#"news_bulletin_jobs{status="queued"} 0"#));
    set(2, Some(1_700_000_000.0)); // two jobs fail
    let (_, b) = call(r, lan("/metrics")).await;
    assert!(b.contains(r#"news_bulletin_source_consecutive_failures{source="nhk \"news\""} 2"#), "{b}");
    assert!(b.contains(r#"news_bulletin_jobs{status="failed"} 2"#));
}

#[tokio::test]
async fn metrics_survive_a_database_outage() {
    let store = FakeStore::healthy();
    *store.up.lock().unwrap() = false;
    let r = app::build_router(state_with(shared(DenyAllVerifier), store, true));
    let (s, b) = call(r, lan("/metrics")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("news_bulletin_job_metrics_up 0"));
    assert!(b.contains("news_bulletin_build_info"));
    assert!(!b.contains("news_bulletin_source_consecutive_failures{"));
    assert!(!b.contains("secret"));
}
