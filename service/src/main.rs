mod access;
mod app;
mod auth;
mod config;
mod error;
mod logging;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub trusted: Arc<auth::TrustedNetworks>,
    pub verifier: Arc<dyn auth::TokenVerifier>,
    pub ready: Arc<AtomicBool>,
    /// Host header value of the public hostname (lower-case, no port).
    pub public_host: Arc<str>,
}

#[tokio::main]
async fn main() {
    logging::init();
    let config = match config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("cannot start: {e}");
            std::process::exit(78); // EX_CONFIG
        }
    };
    let trusted = match auth::TrustedNetworks::parse(&config.trusted_networks) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("cannot start: {e}");
            std::process::exit(78);
        }
    };
    // Without both settings the public hostname is denied outright (fail
    // closed) and /readyz says so. LAN/Tailscale callers are unaffected.
    let verifier: Arc<dyn auth::TokenVerifier> = match (&config.cf_access_team_domain, &config.cf_access_aud) {
        (Some(team), Some(aud)) => {
            let v = Arc::new(access::CfAccessVerifier::new(team, aud));
            access::spawn_refresher(v.clone());
            v
        }
        (team, aud) => {
            tracing::error!(
                missing = ?[(team.is_none(), "CF_ACCESS_TEAM_DOMAIN"), (aud.is_none(), "CF_ACCESS_AUD")]
                    .iter().filter(|(m, _)| *m).map(|(_, n)| *n).collect::<Vec<_>>(),
                "Cloudflare Access is not configured: every request to the public hostname will be denied"
            );
            auth::shared(auth::DenyAllVerifier)
        }
    };
    let state = AppState {
        trusted: Arc::new(trusted),
        verifier,
        public_host: Arc::from(config.public_hostname.as_str()),
        ready: Arc::new(AtomicBool::new(false)),
    };
    let router = app::build_router(state.clone());
    let listener = match tokio::net::TcpListener::bind(&config.bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("cannot bind {}: {e}", config.bind_addr);
            std::process::exit(78);
        }
    };
    // No database yet, so the service is ready once it is listening.
    state.ready.store(true, Ordering::Relaxed);
    tracing::info!(addr = %config.bind_addr, "listening");
    if let Err(e) = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    {
        tracing::error!("server stopped: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests;
