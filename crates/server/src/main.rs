use anyhow::Result;
use memup_core::{
    config::AppConfig, db, llm::router::LlmRouter, models::AppSettings,
    seed::patterns::ensure_patterns_seeded,
};
use server::{
    auth::BasicAuthConfig,
    build_router,
    service::{AppService, MongoAppService},
};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;
use tracing_subscriber::{fmt, EnvFilter};

#[tokio::main]
async fn main() -> Result<()> {
    let cfg = AppConfig::from_env()?;

    let filter = EnvFilter::try_new(&cfg.rust_log).unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();

    let database = db::connect(&cfg).await?;
    db::ensure_indexes(&database).await?;
    ensure_patterns_seeded(&database).await?;

    let llm = Arc::new(LlmRouter::from_config(&cfg)?);
    let default_settings = AppSettings::from_config_defaults(&cfg);
    let svc: Arc<dyn AppService> = Arc::new(MongoAppService::new(
        database,
        llm.clone(),
        cfg.app_timezone,
        default_settings,
    ));

    let auth = BasicAuthConfig {
        user: cfg.app_user.clone(),
        password: cfg.app_password.clone(),
    };
    let web_dir = PathBuf::from("web");
    let app = build_router(auth, llm, svc, web_dir);

    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));
    info!(%addr, "memup server listening");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
