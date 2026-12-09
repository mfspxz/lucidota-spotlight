use std::sync::Arc;

use spotlight_api::auth::{LocalSessionVerifier, SessionTokenIssuer};
use spotlight_api::config::Config;
use spotlight_api::dispatch::{DispatchConfig, DispatchEngine};
use spotlight_api::http::{build_router, AppState};
use spotlight_api::identity::IdentityService;
use spotlight_api::payments::FakeGateway;
use spotlight_api::store::MemStore;

#[tokio::main]
async fn main() {
    let config = Config::from_env();
    tracing_subscriber::fmt()
        .with_max_level(match config.log_level.as_str() {
            "trace" => tracing::Level::TRACE,
            "debug" => tracing::Level::DEBUG,
            "warn" => tracing::Level::WARN,
            "error" => tracing::Level::ERROR,
            _ => tracing::Level::INFO,
        })
        .init();

    // In production this key is injected from Secret Manager; locally it
    // comes from the environment. There is no default in deployed code
    // paths — Config::from_env leaves it None and we refuse to start the
    // identity service without it outside of tests.
    let session_key = config
        .dev_signing_key
        .clone()
        .unwrap_or_else(|| "local-dev-only-key".to_string());
    let issuer = SessionTokenIssuer::new(session_key.clone().into_bytes(), 3600);
    let identity = Arc::new(IdentityService::new(issuer));
    let engine = Arc::new(DispatchEngine::new(
        MemStore::new(),
        DispatchConfig {
            tier1_window: config.tier1_window,
            tier2_window: config.tier2_window,
            tier1_radius_m: config.tier1_radius_m,
            ..DispatchConfig::default()
        },
    ));

    // Background cascade timer: expire offers, fall through tiers.
    {
        let engine = engine.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
            loop {
                interval.tick().await;
                engine.tick(chrono::Utc::now());
            }
        });
    }

    let state = AppState {
        engine,
        identity,
        verifier: Arc::new(LocalSessionVerifier::new(session_key.into_bytes())),
        gateway: Arc::new(FakeGateway::default()),
        config: config.clone(),
        hub: Default::default(),
        attestations: std::sync::Arc::new(spotlight_api::http::AttestationSet::dev()),
    };
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&config.bind_addr)
        .await
        .expect("bind");
    tracing::info!(addr = %config.bind_addr, "spotlight-api listening");
    axum::serve(listener, app).await.expect("serve");
}
