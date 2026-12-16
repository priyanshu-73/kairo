//! # kairo-gateway
//!
//! The **ticket counter** between Kairo Cloud users and the AI providers.
//! For each request it will (M7):
//! 1. check the user's token and credit balance;
//! 2. forward the request to OpenAI or Anthropic using *our* keys
//!    (bridging Realtime WebSockets for streaming mode);
//! 3. read the token usage from the reply and record it for billing;
//! 4. enforce per-user and per-org rate limits and spending caps.
//!
//! It **never logs request bodies**: those contain screenshots and audio.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Json);
    let bind = std::env::var("GATEWAY_BIND").unwrap_or_else(|_| "0.0.0.0:8081".into());
    let app = axum::Router::new().route("/healthz", axum::routing::get(|| async { "ok" }));
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!(%bind, "kairo-gateway listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
