//! The billing service: receives Razorpay webhooks.
//!
//! M0: verifies signatures and acknowledges. M7 adds storing events
//! idempotently in Postgres and updating subscriptions and the credit ledger.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use kairo_billing::events::{effect_of, WebhookEnvelope};
use kairo_billing::provider::{BillingProvider, Razorpay};
use kairo_billing::razorpay::{EVENT_ID_HEADER, SIGNATURE_HEADER};

type Provider = Arc<dyn BillingProvider>;

fn router(provider: Provider) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/webhooks/razorpay", post(razorpay_webhook))
        .with_state(provider)
}

async fn razorpay_webhook(
    State(p): State<Provider>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let sig = headers
        .get(SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !p.verify_webhook(&body, sig) {
        tracing::warn!("rejected webhook with bad signature");
        return StatusCode::UNAUTHORIZED;
    }
    let event_id = headers
        .get(EVENT_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    match serde_json::from_slice::<WebhookEnvelope>(&body) {
        Ok(env) => {
            // M7: INSERT INTO webhook_events ... ON CONFLICT (id) DO NOTHING; then apply the effect.
            tracing::info!(event_id, event = %env.event, effect = ?effect_of(&env.event), "webhook accepted");
            StatusCode::OK
        }
        Err(e) => {
            tracing::warn!(event_id, error = %e, "webhook body was not valid JSON");
            StatusCode::BAD_REQUEST
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    kairo_telemetry::init(kairo_telemetry::LogFormat::Json);
    let rzp = Razorpay::from_env()?;
    tracing::info!(test_mode = rzp.is_test_mode(), "razorpay configured");
    let bind = std::env::var("BILLING_BIND").unwrap_or_else(|_| "0.0.0.0:8082".into());
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    tracing::info!(%bind, "kairo-billing listening");
    axum::serve(listener, router(Arc::new(rzp)))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    use tower::ServiceExt;

    fn app() -> Router {
        router(Arc::new(Razorpay {
            key_id: "rzp_test_x".into(),
            key_secret: "k".into(),
            webhook_secret: "whsec".into(),
        }))
    }

    fn sign(body: &str) -> String {
        let mut m = Hmac::<Sha256>::new_from_slice(b"whsec").unwrap();
        m.update(body.as_bytes());
        hex::encode(m.finalize().into_bytes())
    }

    async fn post(body: &str, sig: &str) -> StatusCode {
        let req = Request::post("/webhooks/razorpay")
            .header(SIGNATURE_HEADER, sig)
            .header(EVENT_ID_HEADER, "evt_1")
            .body(Body::from(body.to_string()))
            .unwrap();
        app().oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn accepts_signed_rejects_unsigned() {
        let body = r#"{"event":"order.paid","payload":{}}"#;
        assert_eq!(post(body, &sign(body)).await, StatusCode::OK);
        assert_eq!(post(body, "deadbeef").await, StatusCode::UNAUTHORIZED);
        assert_eq!(
            post("not json", &sign("not json")).await,
            StatusCode::BAD_REQUEST
        );
    }
}
