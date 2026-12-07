mod app;
mod auth;
mod config;
mod error;
mod logging;
mod metrics;
mod store;

use std::net::SocketAddr;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub trusted: Arc<auth::TrustedNetworks>,
    pub verifier: Arc<dyn auth::TokenVerifier>,
    pub store: Arc<dyn store::Store>,
    pub metrics: Arc<metrics::Metrics>,
    /// Cloudflare Access settings are present (they are required at startup).
    pub access_configured: bool,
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
    let store: Arc<dyn store::Store> = match store::PgStore::connect_lazy(&config.database_url) {
        Ok(s) => Arc::new(s),
        Err(_) => {
            // The error text is not logged: it may echo the URL, which holds a password.
            tracing::error!("cannot start: DATABASE_URL is not a valid database URL");
            std::process::exit(78);
        }
    };
    let state = AppState {
        trusted: Arc::new(trusted),
        // Fails closed until the Cloudflare Access verifier is built.
        verifier: auth::shared(auth::DenyAllVerifier),
        store,
        metrics: Arc::new(metrics::Metrics::default()),
        access_configured: !config.cf_access_team_domain.is_empty() && !config.cf_access_aud.is_empty(),
    };
    let router = app::build_router(state);
    let listener = match tokio::net::TcpListener::bind(&config.bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("cannot bind {}: {e}", config.bind_addr);
            std::process::exit(78);
        }
    };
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
