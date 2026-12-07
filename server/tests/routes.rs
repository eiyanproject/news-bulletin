use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn get(path: &str) -> (StatusCode, String) {
    let res = news_bulletin_server::app()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn healthz_ok() {
    let (s, b) = get("/healthz").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("\"ok\""));
}

#[tokio::test]
async fn metrics_exposes_build_info() {
    let (s, b) = get("/metrics").await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("news_bulletin_build_info"));
}

#[tokio::test]
async fn unknown_routes_are_denied_with_empty_body() {
    for p in [
        "/",
        "/api/stories",
        "/.env",
        "/healthz/extra",
        "/%2e%2e/etc/passwd",
    ] {
        let (s, b) = get(p).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{p}");
        assert!(b.is_empty(), "{p}");
    }
}

#[tokio::test]
async fn unsupported_method_is_not_allowed() {
    let res = news_bulletin_server::app()
        .oneshot(Request::post("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
}
