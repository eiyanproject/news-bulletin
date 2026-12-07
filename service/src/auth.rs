//! Deny-by-default access. One middleware guards every route (including the
//! fallback) except the short public list below. The same list is written in
//! docs/api.md; a test keeps the two equal.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::AppError;
use crate::AppState;

/// Exact public paths. Keep in step with docs/api.md.
pub const PUBLIC_PATHS: &[&str] = &["/healthz", "/readyz", "/metrics"];
/// Public prefixes: static assets of the app shell only.
pub const PUBLIC_PREFIXES: &[&str] = &["/assets/"];

const CF_JWT_HEADER: &str = "cf-access-jwt-assertion";
/// Headers only Cloudflare's edge adds. A request carrying one came through the
/// public hostname, so its source address (the proxy) says nothing about the caller.
const CF_MARKER_HEADERS: &[&str] = &["cf-access-jwt-assertion", "cf-connecting-ip", "cf-ray"];

pub fn is_public(path: &str) -> bool {
    if PUBLIC_PATHS.contains(&path) {
        return true;
    }
    PUBLIC_PREFIXES.iter().any(|p| {
        path.starts_with(p)
            && path.len() > p.len()
            && !path.contains("..")
            && !path.contains('%')
            && !path.contains("//")
    })
}

/// Why a Cloudflare Access token was refused. Logged by name only; never
/// shown to the client and never carries token contents.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Denial {
    NotConfigured,
    Malformed,
    UnknownKey,
    BadSignature,
    Expired,
    WrongAudience,
    WrongIssuer,
    Other,
}

/// Checks a Cloudflare Access token. `Ok(())` only for a token that is valid
/// for this app (signature, issuer, audience, expiry). Anything else denies.
pub trait TokenVerifier: Send + Sync {
    fn verify(&self, token: &str) -> Result<(), Denial>;
    /// Are the Access settings present? `/readyz` reports `false`.
    fn configured(&self) -> bool;
}

/// Used when `CF_ACCESS_*` are not set (fails closed: no token is ever valid).
pub struct DenyAllVerifier;
impl TokenVerifier for DenyAllVerifier {
    fn verify(&self, _token: &str) -> Result<(), Denial> {
        Err(Denial::NotConfigured)
    }
    fn configured(&self) -> bool {
        false
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
struct Cidr {
    net: IpAddr,
    prefix: u8,
}

/// Trusted source networks (LAN, Tailscale), from `TRUSTED_NETWORKS`.
/// Empty means nobody is trusted by address.
#[derive(Debug, Default, PartialEq)]
pub struct TrustedNetworks(Vec<Cidr>);

impl TrustedNetworks {
    /// Comma-separated CIDRs or single addresses, e.g. `192.168.1.0/24,100.64.0.0/10`.
    pub fn parse(list: &str) -> Result<Self, String> {
        let mut out = Vec::new();
        for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (addr, prefix) = match item.split_once('/') {
                Some((a, p)) => (a, Some(p)),
                None => (item, None),
            };
            let ip: IpAddr = addr
                .parse()
                .map_err(|_| "TRUSTED_NETWORKS has an entry that is not an address".to_string())?;
            let max = if ip.is_ipv4() { 32 } else { 128 };
            let prefix = match prefix {
                None => max,
                Some(p) => p
                    .parse::<u8>()
                    .ok()
                    .filter(|p| *p <= max)
                    .ok_or_else(|| "TRUSTED_NETWORKS has an invalid prefix length".to_string())?,
            };
            out.push(Cidr { net: ip.to_canonical(), prefix });
        }
        Ok(TrustedNetworks(out))
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        self.0.iter().any(|c| match (c.net, ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let mask = if c.prefix == 0 { 0 } else { u32::MAX << (32 - c.prefix) };
                u32::from(n) & mask == u32::from(a) & mask
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let mask = if c.prefix == 0 { 0 } else { u128::MAX << (128 - c.prefix) };
                u128::from(n) & mask == u128::from(a) & mask
            }
            _ => false,
        })
    }
}

enum Verdict {
    Allow,
    /// No credentials at all: 401.
    NoCredentials,
    /// Credentials present but refused, or Access unusable: 403.
    Refused(Denial),
}

/// The Host header without port, lower-cased. Only `Host` is read, never
/// `X-Forwarded-Host`.
fn request_host(req: &Request) -> Option<String> {
    let raw = req.headers().get(header::HOST)?.to_str().ok()?;
    let host = raw.rsplit_once(':').filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit())).map_or(raw, |(h, _)| h);
    Some(host.trim_end_matches('.').to_ascii_lowercase())
}

/// Decide whether the caller is valid. Any failure to decide is a denial.
fn judge(state: &AppState, req: &Request) -> Result<Verdict, String> {
    let headers = req.headers();
    let on_public_host = request_host(req).is_some_and(|h| h == *state.public_host);
    let via_cloudflare = on_public_host || CF_MARKER_HEADERS.iter().any(|h| headers.contains_key(*h));
    if !via_cloudflare {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())
            .ok_or_else(|| "no source address on request".to_string())?;
        return Ok(if state.trusted.contains(peer) { Verdict::Allow } else { Verdict::NoCredentials });
    }
    // Public-hostname path: only a valid Access token passes.
    if !state.verifier.configured() {
        return Ok(Verdict::Refused(Denial::NotConfigured));
    }
    match headers.get(CF_JWT_HEADER).map(|v| v.to_str()) {
        None => Ok(Verdict::NoCredentials),
        Some(Ok(token)) if !token.is_empty() => Ok(match state.verifier.verify(token) {
            Ok(()) => Verdict::Allow,
            Err(d) => Verdict::Refused(d),
        }),
        Some(_) => Ok(Verdict::Refused(Denial::Malformed)),
    }
}

pub async fn require_caller(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    if is_public(&path) {
        return next.run(req).await;
    }
    match judge(&state, &req) {
        Ok(Verdict::Allow) => next.run(req).await,
        Ok(Verdict::NoCredentials) => {
            tracing::warn!(path = %path, "request denied: no valid caller");
            AppError::Unauthenticated.into_response()
        }
        Ok(Verdict::Refused(reason)) => {
            tracing::warn!(path = %path, reason = ?reason, "request denied: Cloudflare Access token refused");
            AppError::Forbidden.into_response()
        }
        Err(detail) => {
            tracing::error!(path = %path, detail = %detail, "access check failed; denying");
            AppError::Unauthenticated.into_response()
        }
    }
}

pub fn shared<T: TokenVerifier + 'static>(v: T) -> Arc<dyn TokenVerifier> {
    Arc::new(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_list_is_exact() {
        assert!(is_public("/healthz") && is_public("/metrics") && is_public("/assets/app.js"));
        assert!(!is_public("/healthz/") && !is_public("/api/front") && !is_public("/assets/"));
        assert!(!is_public("/assets/../api/front") && !is_public("/assets/%2e%2e/x"));
    }

    #[test]
    fn cidr_matching() {
        let t = TrustedNetworks::parse("192.168.1.0/24, 100.64.0.0/10, fd7a::/16, 10.0.0.5").unwrap();
        assert!(t.contains("192.168.1.77".parse().unwrap()));
        assert!(!t.contains("192.168.2.1".parse().unwrap()));
        assert!(t.contains("100.100.1.1".parse().unwrap()));
        assert!(t.contains("fd7a::1".parse().unwrap()));
        assert!(t.contains("10.0.0.5".parse().unwrap()));
        assert!(!t.contains("10.0.0.6".parse().unwrap()));
        assert!(t.contains("::ffff:192.168.1.9".parse().unwrap()));
    }

    #[test]
    fn empty_trusts_nobody_and_bad_input_is_refused() {
        assert!(!TrustedNetworks::parse("").unwrap().contains("127.0.0.1".parse().unwrap()));
        assert!(TrustedNetworks::parse("nope").is_err());
        assert!(TrustedNetworks::parse("10.0.0.0/33").is_err());
    }
}
