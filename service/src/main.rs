mod app;
mod auth;
mod config;
mod db;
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
    pub db: Arc<dyn db::DbCheck>,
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
    let pool = match db::connect_and_migrate(&config.database_url).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("cannot start: database: {e}");
            std::process::exit(1);
        }
    };
    let state = AppState {
        trusted: Arc::new(trusted),
        // Fails closed until the Cloudflare Access verifier is built.
        verifier: auth::shared(auth::DenyAllVerifier),
        ready: Arc::new(AtomicBool::new(false)),
        db: Arc::new(db::PoolCheck(pool)),
    };
    let router = app::build_router(state.clone());
    let listener = match tokio::net::TcpListener::bind(&config.bind_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("cannot bind {}: {e}", config.bind_addr);
            std::process::exit(78);
        }
    };
    // The pool is connected and migrations are applied, so the service is
    // ready once it is listening. /readyz re-checks the database per call.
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
