//! # kairo-worker
//!
//! Background jobs that don't need to happen *right now* (M7):
//! - roll up usage events into the credit ledger every minute;
//! - retry webhook events that failed to process;
//! - reconcile subscriptions with Razorpay once a day (catches missed webhooks);
//! - send emails (receipts, "payment failed", "credits running low").

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Json);
    tracing::info!("kairo-worker started (no jobs yet; jobs arrive in M7)");
    tokio::signal::ctrl_c().await?;
    Ok(())
}
