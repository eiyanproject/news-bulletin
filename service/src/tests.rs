//! Router tests: deny by default, generic errors, public list, JSON logs.

use std::io::Write;
use std::net::SocketAddr;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::auth::{shared, Denial, DenyAllVerifier, TokenVerifier, TrustedNetworks, PUBLIC_PATHS, PUBLIC_PREFIXES};
use crate::error::AppError;
use crate::{app, AppState};

const LAN: &str = "192.168.1.10:5000";
const STRANGER: &str = "203.0.113.9:5000";

struct AcceptToken(&'static str);
impl TokenVerifier for AcceptToken {
    fn verify(&self, t: &str) -> Result<(), Denial> {
        if t == self.0 { Ok(()) } else { Err(Denial::BadSignature) }
    }
    fn configured(&self) -> bool {
        true
    }
}
struct BrokenVerifier;
impl TokenVerifier for BrokenVerifier {
    fn verify(&self, _: &str) -> Result<(), Denial> {
        Err(Denial::Other)
    }
    fn configured(&self) -> bool {
        true
    }
}

fn state(v: Arc<dyn TokenVerifier>) -> AppState {
    AppState {
        public_host: Arc::from("news.eiyanproject.com"),
        trusted: Arc::new(TrustedNetworks::parse("192.168.1.0/24,100.64.0.0/10").unwrap()),
        verifier: v,
        ready: Arc::new(AtomicBool::new(true)),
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
    assert_eq!(s, StatusCode::FORBIDDEN); // Access not configured: fail closed
    let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED); // via Cloudflare but no token
    let h = [("cf-access-jwt-assertion", "good")];
    let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(STRANGER), &h)).await;
    assert_eq!(s, StatusCode::OK);
    let h = [("cf-access-jwt-assertion", "bad")];
    let (s, b) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(b.contains(r#""code":"forbidden""#));
}

#[tokio::test]
async fn public_hostname_needs_a_token_even_without_cloudflare_headers() {
    // Caddy forwards Host unchanged; its address is in the trusted range.
    for host in ["news.eiyanproject.com", "News.EiyanProject.com:443", "news.eiyanproject.com."] {
        let h = [("host", host)];
        let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{host}");
        let h = [("host", host), ("cf-access-jwt-assertion", "good")];
        let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
        assert_eq!(s, StatusCode::OK, "{host}");
        let h = [("host", host), ("cf-access-jwt-assertion", "forged")];
        let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{host}");
    }
    // LAN host name from a trusted address still passes; X-Forwarded-Host is ignored.
    let h = [("host", "192.168.1.5:8080"), ("x-forwarded-host", "news.eiyanproject.com")];
    let (s, _) = call(router(shared(AcceptToken("good"))), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn unconfigured_access_denies_all_public_host_requests_but_not_lan() {
    let paths = ["/api/ok", "/api/nope", "/", "/api/boom"];
    for p in paths {
        for h in [
            vec![("host", "news.eiyanproject.com")],
            vec![("host", "news.eiyanproject.com"), ("cf-access-jwt-assertion", "good")],
            vec![("cf-ray", "abc")],
            vec![("cf-access-jwt-assertion", "good")],
        ] {
            let (s, _) = call(router(shared(DenyAllVerifier)), req(p, Some(LAN), &h)).await;
            assert_eq!(s, StatusCode::FORBIDDEN, "{p} {h:?}");
        }
    }
    let (s, _) = call(router(shared(DenyAllVerifier)), req("/api/ok", Some(LAN), &[])).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn readyz_reports_missing_access_settings() {
    let (s, b) = call(router(shared(DenyAllVerifier)), req("/readyz", Some(STRANGER), &[])).await;
    assert_eq!(s, StatusCode::SERVICE_UNAVAILABLE);
    assert!(b.contains(r#""cloudflare_access":"not_configured""#));
    let (s, b) = call(router(shared(AcceptToken("good"))), req("/readyz", Some(STRANGER), &[])).await;
    assert_eq!((s, b.as_str()), (StatusCode::OK, "ready"));
}

#[tokio::test]
async fn verifier_failure_denies() {
    let h = [("cf-access-jwt-assertion", "good")];
    let (s, b) = call(router(shared(BrokenVerifier)), req("/api/ok", Some(LAN), &h)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!b.contains("jwks"));
}

#[tokio::test]
async fn public_paths_need_no_caller() {
    for p in ["/healthz", "/metrics", "/readyz"] {
        let (s, _) = call(router(shared(AcceptToken("good"))), req(p, Some(STRANGER), &[])).await;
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

/// docs/exposure.md carries the bind default and the public paths in marked
/// blocks; they must equal the code.
#[test]
fn exposure_doc_matches_bind_config_and_public_paths() {
    let doc = include_str!("../../docs/exposure.md");
    let block = |name: &str| -> String {
        doc.split(&format!("<!-- {name}:start -->")).nth(1).and_then(|s| s.split(&format!("<!-- {name}:end -->")).next())
            .unwrap_or_else(|| panic!("marker {name} in docs/exposure.md")).to_string()
    };
    let ticks = |t: &str| -> Vec<String> {
        t.split('`').skip(1).step_by(2).map(str::to_string).collect()
    };
    assert_eq!(ticks(&block("bind-default")), vec![crate::config::DEFAULT_BIND_ADDR.to_string()]);
    assert_eq!(ticks(&block("public-hostname-default")), vec![crate::config::DEFAULT_PUBLIC_HOSTNAME.to_string()]);
    let mut documented = ticks(&block("exposure-public-paths"));
    documented.sort();
    let mut code: Vec<String> = PUBLIC_PATHS.iter().chain(PUBLIC_PREFIXES.iter()).map(|s| s.to_string()).collect();
    code.sort();
    assert_eq!(documented, code);
}
