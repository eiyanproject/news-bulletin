//! Deny-by-default access. One middleware guards every route (including the
//! fallback) except the short public list below. The same list is written in
//! docs/api.md; a test keeps the two equal.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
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

/// Checks a Cloudflare Access token. `Ok(true)` only for a token that is valid
/// for this app's audience. Any `Err` or `Ok(false)` denies.
pub trait TokenVerifier: Send + Sync {
    fn verify(&self, token: &str) -> Result<bool, String>;
}

/// Used until a real verifier exists (fails closed: no token is ever valid).
pub struct DenyAllVerifier;
impl TokenVerifier for DenyAllVerifier {
    fn verify(&self, _token: &str) -> Result<bool, String> {
        Ok(false)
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

/// Decide whether the caller is valid. Any failure to decide is a denial.
fn caller_is_valid(state: &AppState, req: &Request) -> Result<bool, String> {
    let headers = req.headers();
    let via_cloudflare = CF_MARKER_HEADERS.iter().any(|h| headers.contains_key(*h));
    if !via_cloudflare {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip())
            .ok_or_else(|| "no source address on request".to_string())?;
        return Ok(state.trusted.contains(peer));
    }
    match headers.get(CF_JWT_HEADER).map(|v| v.to_str()) {
        Some(Ok(token)) if !token.is_empty() => state.verifier.verify(token),
        _ => Ok(false),
    }
}

pub async fn require_caller(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    if is_public(&path) {
        return next.run(req).await;
    }
    match caller_is_valid(&state, &req) {
        Ok(true) => next.run(req).await,
        Ok(false) => {
            tracing::warn!(path = %path, "request denied: no valid caller");
            AppError::Unauthenticated.into_response()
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
