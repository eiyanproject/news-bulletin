//! Token verification tests. Keys are generated per test run (nothing secret is
//! committed); tokens are signed with the matching private key.

use std::sync::OnceLock;

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use rsa::pkcs8::{EncodePrivateKey, LineEnding};
use rsa::traits::PublicKeyParts;
use rsa::{Generate, PrivateKey};
use serde_json::json;

use super::*;

const TEAM: &str = "team.cloudflareaccess.com";
const AUD: &str = "aud-tag-123";

struct Pair {
    pem: String,
    jwks: String,
}

fn make_pair(kid: &str) -> Pair {
    let key = PrivateKey::generate();
    let pem = key.to_pkcs8_pem(LineEnding::LF).unwrap().to_string();
    let jwks = json!({"keys": [{
        "kid": kid, "kty": "RSA", "alg": "RS256", "use": "sig",
        "n": B64.encode(key.n().to_be_bytes()),
        "e": B64.encode(key.e().to_be_bytes()),
    }]})
    .to_string();
    Pair { pem, jwks }
}

fn good_pair() -> &'static Pair {
    static P: OnceLock<Pair> = OnceLock::new();
    P.get_or_init(|| make_pair("kid-good"))
}
fn other_pair() -> &'static Pair {
    static P: OnceLock<Pair> = OnceLock::new();
    P.get_or_init(|| make_pair("kid-good")) // same kid, different key: a forgery
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

fn sign(pair: &Pair, kid: &str, claims: serde_json::Value) -> String {
    let mut h = Header::new(Algorithm::RS256);
    h.kid = Some(kid.to_string());
    encode(&h, &claims, &EncodingKey::from_rsa_pem(pair.pem.as_bytes()).unwrap()).unwrap()
}

fn claims(exp_delta: i64, aud: serde_json::Value, iss: &str) -> serde_json::Value {
    json!({"exp": now() + exp_delta, "iat": now(), "aud": aud, "iss": iss, "email": "owner@example.com"})
}

fn verifier() -> CfAccessVerifier {
    let v = CfAccessVerifier::new(TEAM, AUD);
    assert_eq!(v.set_keys_from_json(good_pair().jwks.as_bytes()), Ok(1));
    v
}

fn iss() -> String {
    format!("https://{TEAM}")
}

#[test]
fn valid_token_passes() {
    let t = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
    assert_eq!(verifier().verify(&t), Ok(()));
    // Cloudflare may send aud as a plain string too.
    let t = sign(good_pair(), "kid-good", claims(600, json!(AUD), &iss()));
    assert_eq!(verifier().verify(&t), Ok(()));
}

#[test]
fn expired_token_is_refused() {
    let t = sign(good_pair(), "kid-good", claims(-3600, json!([AUD]), &iss()));
    assert_eq!(verifier().verify(&t), Err(Denial::Expired));
}

#[test]
fn wrong_audience_is_refused() {
    let t = sign(good_pair(), "kid-good", claims(600, json!(["someone-else"]), &iss()));
    assert_eq!(verifier().verify(&t), Err(Denial::WrongAudience));
}

#[test]
fn wrong_issuer_is_refused() {
    let t = sign(good_pair(), "kid-good", claims(600, json!([AUD]), "https://evil.cloudflareaccess.com"));
    assert_eq!(verifier().verify(&t), Err(Denial::WrongIssuer));
}

#[test]
fn forged_signature_is_refused() {
    let t = sign(other_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
    assert_eq!(verifier().verify(&t), Err(Denial::BadSignature));
}

#[test]
fn tampered_payload_is_refused() {
    let t = sign(good_pair(), "kid-good", claims(-3600, json!([AUD]), &iss()));
    let fresh = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
    let (head, rest) = t.split_once('.').unwrap();
    let (_, sig) = rest.split_once('.').unwrap();
    let payload = fresh.split('.').nth(1).unwrap();
    let spliced = format!("{head}.{payload}.{sig}");
    assert!(verifier().verify(&spliced).is_err());
}

#[test]
fn unknown_key_id_is_refused() {
    let t = sign(good_pair(), "kid-rotated", claims(600, json!([AUD]), &iss()));
    assert_eq!(verifier().verify(&t), Err(Denial::UnknownKey));
}

#[test]
fn alg_none_and_hs256_are_refused() {
    let head = B64.encode(r#"{"alg":"none","typ":"JWT","kid":"kid-good"}"#);
    let body = B64.encode(claims(600, json!([AUD]), &iss()).to_string());
    assert!(verifier().verify(&format!("{head}.{body}.")).is_err());
    let mut h = Header::new(Algorithm::HS256);
    h.kid = Some("kid-good".into());
    let t = encode(&h, &claims(600, json!([AUD]), &iss()), &EncodingKey::from_secret(b"x").unwrap()).unwrap();
    assert!(verifier().verify(&t).is_err());
}

#[test]
fn missing_claims_and_garbage_are_refused() {
    let t = sign(good_pair(), "kid-good", json!({"aud": [AUD], "iss": iss()})); // no exp
    assert!(verifier().verify(&t).is_err());
    for junk in ["", "abc", "a.b.c", "....", "\u{0}"] {
        assert!(verifier().verify(junk).is_err(), "{junk:?}");
    }
}

#[test]
fn no_keys_loaded_denies_everything() {
    let v = CfAccessVerifier::new(TEAM, AUD);
    let t = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
    assert_eq!(v.verify(&t), Err(Denial::UnknownKey));
}

#[test]
fn bad_jwks_changes_nothing() {
    let v = verifier();
    assert!(v.set_keys_from_json(b"not json").is_err());
    assert!(v.set_keys_from_json(br#"{"keys":[]}"#).is_err());
    assert!(v.set_keys_from_json(br#"{"keys":[{"kty":"EC","kid":"a"}]}"#).is_err());
    let t = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
    assert_eq!(v.verify(&t), Ok(()));
}

#[test]
fn certs_url_uses_the_team_domain() {
    assert_eq!(verifier().certs_url(), "https://team.cloudflareaccess.com/cdn-cgi/access/certs");
}

// ---- end to end through the router, with the real verifier ----

mod through_router {
    use super::*;
    use crate::auth::{shared, TrustedNetworks};
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use tower::ServiceExt;

    async fn status(v: Arc<dyn TokenVerifier>, token: Option<&str>) -> StatusCode {
        let state = crate::AppState {
            trusted: Arc::new(TrustedNetworks::parse("100.64.0.0/10").unwrap()),
            verifier: v,
            ready: Arc::new(AtomicBool::new(true)),
            public_host: Arc::from("news.eiyanproject.com"),
        };
        let app = crate::app::build_router_with(state, Router::new().route("/api/ok", get(|| async { "fine" })));
        let mut b = Request::builder().uri("/api/ok").header("host", "news.eiyanproject.com");
        if let Some(t) = token {
            b = b.header("cf-access-jwt-assertion", t);
        }
        let mut r = b.body(Body::empty()).unwrap();
        // The tunnel's source address is inside the trusted range.
        r.extensions_mut().insert(ConnectInfo("100.64.0.9:4000".parse::<std::net::SocketAddr>().unwrap()));
        app.oneshot(r).await.unwrap().status()
    }

    fn real() -> Arc<dyn TokenVerifier> {
        Arc::new(verifier())
    }

    #[tokio::test]
    async fn valid_passes_and_bad_tokens_get_403() {
        let ok = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
        assert_eq!(status(real(), Some(&ok)).await, StatusCode::OK);
        let expired = sign(good_pair(), "kid-good", claims(-3600, json!([AUD]), &iss()));
        let wrong_aud = sign(good_pair(), "kid-good", claims(600, json!(["other"]), &iss()));
        let forged = sign(other_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
        for t in [expired, wrong_aud, forged, "garbage".to_string()] {
            assert_eq!(status(real(), Some(&t)).await, StatusCode::FORBIDDEN);
        }
        assert_eq!(status(real(), None).await, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn unset_access_settings_deny_even_a_good_looking_token() {
        let ok = sign(good_pair(), "kid-good", claims(600, json!([AUD]), &iss()));
        assert_eq!(status(shared(crate::auth::DenyAllVerifier), Some(&ok)).await, StatusCode::FORBIDDEN);
        assert_eq!(status(shared(crate::auth::DenyAllVerifier), None).await, StatusCode::FORBIDDEN);
    }
}
