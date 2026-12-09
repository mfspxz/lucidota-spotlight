//! Runtime configuration, sourced from the environment.
//!
//! Production source of secrets is Google Secret Manager (SPEC v1 §2.1);
//! the environment is the local/dev shape of exactly the same keys. No
//! secret defaults exist: anything sensitive must be supplied.

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    /// Socket address to bind, e.g. "0.0.0.0:8080".
    pub bind_addr: String,
    /// HMAC key for the DEV/TEST token signer only. Production Firebase
    /// verification does not use this (see `auth` module docs).
    pub dev_signing_key: Option<String>,
    /// Tier 1 (community, onsite) offer window before fall-through to Tier 2.
    pub tier1_window: Duration,
    /// Tier 2 (global human) offer window before fall-through to Tier 3 (AI).
    pub tier2_window: Duration,
    /// Tier 1 radius match distance, metres (PostGIS ST_DWithin semantics).
    pub tier1_radius_m: f64,
    /// WebSocket heartbeat interval.
    pub ws_heartbeat: Duration,
    /// Hard cap on one WebSocket connection's life. Cloud Run's request
    /// timeout maximum is 3,600s (SPEC v2 §4 / v1 §1.5); connections are
    /// gracefully re-issued before this elapses.
    pub ws_max_age: Duration,
    /// Log filter level (tracing).
    pub log_level: String,
    /// Sentry-protocol DSN for error reporting. Production value points
    /// at the GlitchTip instance (MIT; FOSS re-pin). None = disabled.
    pub glitchtip_dsn: Option<String>,
    /// Cloudflare account id for the Workers AI Tier 3 adapter
    /// (primary inference route). None = Tier 3 transport unconfigured.
    pub cloudflare_account_id: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let secs = |k: &str, d: u64| {
            env(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(d)
        };
        Config {
            bind_addr: env("SPOTLIGHT_BIND_ADDR")
                .unwrap_or_else(|| "0.0.0.0:8080".to_string()),
            dev_signing_key: env("SPOTLIGHT_DEV_SIGNING_KEY"),
            tier1_window: Duration::from_secs(secs("SPOTLIGHT_TIER1_WINDOW_SECS", 45)),
            tier2_window: Duration::from_secs(secs("SPOTLIGHT_TIER2_WINDOW_SECS", 60)),
            tier1_radius_m: env("SPOTLIGHT_TIER1_RADIUS_M")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(5_000.0),
            ws_heartbeat: Duration::from_secs(secs("SPOTLIGHT_WS_HEARTBEAT_SECS", 20)),
            ws_max_age: Duration::from_secs(secs("SPOTLIGHT_WS_MAX_AGE_SECS", 3_300)),
            log_level: env("SPOTLIGHT_LOG_LEVEL").unwrap_or_else(|| "info".to_string()),
            glitchtip_dsn: env("SPOTLIGHT_GLITCHTIP_DSN"),
            cloudflare_account_id: env("SPOTLIGHT_CLOUDFLARE_ACCOUNT_ID"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            bind_addr: "127.0.0.1:0".to_string(),
            dev_signing_key: Some("dev-only-test-key".to_string()),
            tier1_window: Duration::from_secs(45),
            tier2_window: Duration::from_secs(60),
            tier1_radius_m: 5_000.0,
            ws_heartbeat: Duration::from_secs(20),
            ws_max_age: Duration::from_secs(3_300),
            log_level: "info".to_string(),
            glitchtip_dsn: None,
            cloudflare_account_id: None,
        }
    }
}
