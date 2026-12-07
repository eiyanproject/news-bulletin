//! Cloudflare Access token verification (the public-hostname path).
//!
//! A token is accepted only if: its `kid` names a key in the team's JWKS, the
//! RS256 signature verifies, `iss` is `https://<team domain>`, `aud` contains
//! this app's audience tag, and `exp` is in the future (30 s leeway).
//! Everything else is a `Denial`. The keys live in memory; a background task
//! refreshes them, so `verify` never touches the network.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use tokio::sync::Notify;

use crate::auth::{Denial, TokenVerifier};

const REFRESH_EVERY: Duration = Duration::from_secs(3600);
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(60);
/// Floor between two fetches, so a flood of unknown `kid`s cannot hammer Cloudflare.
const MIN_BETWEEN_FETCHES: Duration = Duration::from_secs(60);
const MAX_JWKS_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}
#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    kty: String,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct Claims {}

pub struct CfAccessVerifier {
    issuer: String,
    audience: String,
    keys: RwLock<HashMap<String, DecodingKey>>,
    refresh_wanted: Notify,
}

impl CfAccessVerifier {
    pub fn new(team_domain: &str, audience: &str) -> Self {
        CfAccessVerifier {
            issuer: format!("https://{team_domain}"),
            audience: audience.to_string(),
            keys: RwLock::new(HashMap::new()),
            refresh_wanted: Notify::new(),
        }
    }

    pub fn certs_url(&self) -> String {
        format!("{}/cdn-cgi/access/certs", self.issuer)
    }

    /// Replace the key set from a JWKS document. Returns how many RSA keys
    /// were loaded. An empty or unparsable document changes nothing.
    pub fn set_keys_from_json(&self, body: &[u8]) -> Result<usize, String> {
        let jwks: Jwks = serde_json::from_slice(body).map_err(|_| "JWKS is not valid JSON".to_string())?;
        let mut map = HashMap::new();
        for k in jwks.keys {
            if let (true, Some(kid), Some(n), Some(e)) = (k.kty == "RSA", k.kid, k.n, k.e) {
                if let Ok(key) = DecodingKey::from_rsa_components(&n, &e) {
                    map.insert(kid, key);
                }
            }
        }
        if map.is_empty() {
            return Err("JWKS holds no usable RSA keys".to_string());
        }
        let n = map.len();
        *self.keys.write().map_err(|_| "key lock poisoned".to_string())? = map;
        Ok(n)
    }

    fn validation(&self) -> Validation {
        let mut v = Validation::new(Algorithm::RS256); // only RS256: no `none`, no HS256 downgrade
        v.set_issuer(&[self.issuer.as_str()]);
        v.set_audience(&[self.audience.as_str()]);
        v.set_required_spec_claims(&["exp", "iss", "aud"]);
        v.validate_exp = true;
        v.leeway = 30;
        v
    }
}

impl TokenVerifier for CfAccessVerifier {
    fn configured(&self) -> bool {
        true
    }

    fn verify(&self, token: &str) -> Result<(), Denial> {
        let header = decode_header(token).map_err(|_| Denial::Malformed)?;
        if header.alg != Algorithm::RS256 {
            return Err(Denial::BadSignature);
        }
        let kid = header.kid.ok_or(Denial::Malformed)?;
        let keys = self.keys.read().map_err(|_| Denial::Other)?;
        let Some(key) = keys.get(&kid) else {
            self.refresh_wanted.notify_one(); // keys may have rotated
            return Err(Denial::UnknownKey);
        };
        match decode::<Claims>(token, key, &self.validation()) {
            Ok(_) => Ok(()),
            Err(e) => Err(match e.kind() {
                ErrorKind::ExpiredSignature => Denial::Expired,
                ErrorKind::InvalidAudience => Denial::WrongAudience,
                ErrorKind::InvalidIssuer => Denial::WrongIssuer,
                ErrorKind::InvalidSignature | ErrorKind::InvalidAlgorithm => Denial::BadSignature,
                ErrorKind::MissingRequiredClaim(_) | ErrorKind::ImmatureSignature => Denial::Other,
                _ => Denial::Malformed,
            }),
        }
    }
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let res = client.get(url).send().await.map_err(|_| "request failed".to_string())?;
    if !res.status().is_success() {
        return Err(format!("status {}", res.status().as_u16()));
    }
    let body = res.bytes().await.map_err(|_| "body read failed".to_string())?;
    if body.len() > MAX_JWKS_BYTES {
        return Err("JWKS too large".to_string());
    }
    Ok(body.to_vec())
}

/// Keep the key set fresh: now, then hourly, and soon after an unknown `kid`.
/// On failure the previous keys stay in use (they still verify signatures).
pub fn spawn_refresher(v: Arc<CfAccessVerifier>) {
    tokio::spawn(async move {
        let client = match reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .https_only(true)
            .build()
        {
            Ok(c) => c,
            Err(_) => {
                tracing::error!("cannot build HTTP client; Cloudflare Access keys will not load");
                return;
            }
        };
        let url = v.certs_url();
        loop {
            let wait = match fetch(&client, &url).await.and_then(|b| v.set_keys_from_json(&b)) {
                Ok(n) => {
                    tracing::info!(keys = n, "Cloudflare Access keys loaded");
                    REFRESH_EVERY
                }
                Err(why) => {
                    tracing::error!(reason = %why, "cannot load Cloudflare Access keys; public hostname stays denied until they load");
                    RETRY_AFTER_FAILURE
                }
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = v.refresh_wanted.notified() => {
                    tokio::time::sleep(MIN_BETWEEN_FETCHES).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests;
