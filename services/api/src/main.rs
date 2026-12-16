//! # kairo-api
//!
//! The Kairo Cloud front desk: sign-in (device-code flow for the desktop app),
//! accounts and organizations, entitlement tokens, settings sync and org
//! safety policies. Milestone M7. For now it serves health checks so the
//! deployment pipeline can be built and tested end to end.

mod config;
mod routes;

use config::Config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Json);
    let cfg = Config::from_env()?;
    let app = routes::router();
    let listener = tokio::net::TcpListener::bind(&cfg.bind).await?;
    tracing::info!(bind = %cfg.bind, "kairo-api listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
