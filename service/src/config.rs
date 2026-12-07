//! Configuration, read from environment variables only.
//! Every name used here must also be listed in `.env.example`
//! (checked by `scripts/check-env-example.sh`).

use std::fmt;

pub const REQUIRED: &[&str] = &["DATABASE_URL"];
// CF_ACCESS_* are optional on purpose: without both, the public hostname is
// denied (fail closed) and /readyz reports it; LAN/Tailscale callers still work.
pub const OPTIONAL: &[&str] = &["CF_ACCESS_TEAM_DOMAIN", "CF_ACCESS_AUD", "PUBLIC_HOSTNAME", "BIND_ADDR", "TRUSTED_NETWORKS", "PIN_HASH", "PIN_MAX_ATTEMPTS", "PIN_LOCKOUT_SECONDS"];
pub const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
pub const DEFAULT_PUBLIC_HOSTNAME: &str = "news.eiyanproject.com";

#[derive(Debug, PartialEq)]
pub enum ConfigError {
    Missing(Vec<String>),
    Invalid { name: &'static str, reason: &'static str },
}

impl fmt::Display for ConfigError {
    // Messages carry variable names only, never values.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Missing(names) => write!(
                f,
                "missing required configuration: {}. Set them in the environment or .env (see .env.example).",
                names.join(", ")
            ),
            ConfigError::Invalid { name, reason } => write!(f, "invalid configuration: {name} {reason}"),
        }
    }
}

// No Debug derive on Config: it holds secrets.
pub struct Config {
    pub database_url: String,
    /// Normalised host name (no scheme, no slash). `None` = Access not configured.
    pub cf_access_team_domain: Option<String>,
    pub cf_access_aud: Option<String>,
    /// Host header value that marks a request as arriving on the public hostname.
    pub public_hostname: String,
    pub bind_addr: String,
    /// Raw comma-separated CIDRs; parsed by `auth::TrustedNetworks`.
    pub trusted_networks: String,
    pub pin_hash: Option<String>,
    pub pin_max_attempts: u32,
    pub pin_lockout_seconds: u64,
}

impl Config {
    pub fn from_env() -> Result<Config, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup<F: Fn(&str) -> Option<String>>(get: F) -> Result<Config, ConfigError> {
        let get = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let missing: Vec<String> = REQUIRED
            .iter()
            .filter(|k| get(k).is_none())
            .map(|k| k.to_string())
            .collect();
        if !missing.is_empty() {
            return Err(ConfigError::Missing(missing));
        }
        let num = |name: &'static str, default: u64| -> Result<u64, ConfigError> {
            match get(name) {
                None => Ok(default),
                Some(v) => v.parse().map_err(|_| ConfigError::Invalid {
                    name,
                    reason: "must be a whole number",
                }),
            }
        };
        Ok(Config {
            database_url: get("DATABASE_URL").unwrap(),
            cf_access_team_domain: match get("CF_ACCESS_TEAM_DOMAIN") {
                None => None,
                Some(v) => Some(normalize_host(&v).ok_or(ConfigError::Invalid {
                    name: "CF_ACCESS_TEAM_DOMAIN",
                    reason: "must be a host name such as myteam.cloudflareaccess.com",
                })?),
            },
            cf_access_aud: get("CF_ACCESS_AUD"),
            public_hostname: match get("PUBLIC_HOSTNAME") {
                None => DEFAULT_PUBLIC_HOSTNAME.to_string(),
                Some(v) => normalize_host(&v).ok_or(ConfigError::Invalid {
                    name: "PUBLIC_HOSTNAME",
                    reason: "must be a host name such as news.example.com",
                })?,
            },
            bind_addr: get("BIND_ADDR").unwrap_or_else(|| DEFAULT_BIND_ADDR.to_string()),
            trusted_networks: get("TRUSTED_NETWORKS").unwrap_or_default(),
            pin_hash: get("PIN_HASH"),
            pin_max_attempts: num("PIN_MAX_ATTEMPTS", 5)? as u32,
            pin_lockout_seconds: num("PIN_LOCKOUT_SECONDS", 900)?,
        })
    }
}

/// Lower-case host name from `host`, `https://host` or `https://host/`.
/// `None` if it is not a plain dotted host name (no port, path or spaces).
pub fn normalize_host(raw: &str) -> Option<String> {
    let h = raw.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
    let ok = h.contains('.')
        && !h.starts_with(['.', '-'])
        && !h.ends_with(['.', '-'])
        && !h.contains("..")
        && h.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.');
    ok.then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(m: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
        move |k| m.get(k).map(|v| v.to_string())
    }
    fn full() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            ("DATABASE_URL", "x"),
            ("CF_ACCESS_TEAM_DOMAIN", "team.cloudflareaccess.com"),
            ("CF_ACCESS_AUD", "x"),
        ])
    }

    #[test]
    fn defaults_apply() {
        let c = Config::from_lookup(lookup(full())).ok().unwrap();
        assert_eq!(c.bind_addr, DEFAULT_BIND_ADDR);
        assert_eq!(c.pin_max_attempts, 5);
    }

    #[test]
    fn missing_and_blank_are_named_without_values() {
        let mut m = full();
        m.remove("DATABASE_URL");
        m.insert("DATABASE_URL", "   ");
        let e = Config::from_lookup(lookup(m)).err().unwrap();
        let msg = e.to_string();
        assert!(msg.contains("DATABASE_URL"));
        assert!(!msg.contains("CF_ACCESS_AUD"));
    }

    #[test]
    fn access_settings_are_optional_and_blank_means_unset() {
        let mut m = full();
        m.remove("CF_ACCESS_TEAM_DOMAIN");
        m.insert("CF_ACCESS_AUD", "  ");
        let c = Config::from_lookup(lookup(m)).ok().unwrap();
        assert!(c.cf_access_team_domain.is_none() && c.cf_access_aud.is_none());
        assert_eq!(c.public_hostname, DEFAULT_PUBLIC_HOSTNAME);
    }

    #[test]
    fn team_domain_is_normalised_or_refused() {
        let mut m = full();
        m.insert("CF_ACCESS_TEAM_DOMAIN", "https://Team.CloudflareAccess.com/");
        let c = Config::from_lookup(lookup(m)).ok().unwrap();
        assert_eq!(c.cf_access_team_domain.as_deref(), Some("team.cloudflareaccess.com"));
        for bad in ["team", "a.com/evil", "a.com:8080", "a b.com", "http://a.com"] {
            let mut m = full();
            m.insert("CF_ACCESS_TEAM_DOMAIN", bad);
            assert!(matches!(
                Config::from_lookup(lookup(m)),
                Err(ConfigError::Invalid { name: "CF_ACCESS_TEAM_DOMAIN", .. })
            ), "{bad}");
        }
    }

    #[test]
    fn bad_number_is_refused() {
        let mut m = full();
        m.insert("PIN_MAX_ATTEMPTS", "abc");
        assert!(matches!(
            Config::from_lookup(lookup(m)),
            Err(ConfigError::Invalid { name: "PIN_MAX_ATTEMPTS", .. })
        ));
    }
}
