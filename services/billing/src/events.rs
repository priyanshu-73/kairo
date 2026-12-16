//! The Razorpay webhook events Kairo cares about, and what each one means for a customer.

use serde::Deserialize;

/// The outer shape of every Razorpay webhook body.
#[derive(Debug, Clone, Deserialize)]
pub struct WebhookEnvelope {
    /// Event name, e.g. `"subscription.charged"`.
    pub event: String,
    /// Event-specific data (payment, subscription, order entities).
    #[serde(default)]
    pub payload: serde_json::Value,
    /// Unix seconds when Razorpay created the event.
    #[serde(default)]
    pub created_at: i64,
}

/// What we do about an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Turn the plan on and grant this period's credits.
    ActivatePlan,
    /// New billing period paid: grant credits again.
    RenewPlan,
    /// Payment keeps failing: pause cloud features and email the customer.
    SuspendPlan,
    /// Subscription ended: drop to the free plan at period end.
    CancelPlan,
    /// One-time top-up paid: add credits.
    AddTopUpCredits,
    /// Payment failed: notify only.
    NotifyPaymentFailed,
    /// Money returned: take back the matching credits.
    ReverseCredits,
    /// We don't act on this event (still stored for audit).
    Ignore,
}

/// Map an event name to its effect.
pub fn effect_of(event: &str) -> Effect {
    match event {
        "subscription.activated" => Effect::ActivatePlan,
        "subscription.charged" => Effect::RenewPlan,
        "subscription.halted" | "subscription.paused" => Effect::SuspendPlan,
        "subscription.cancelled" | "subscription.completed" => Effect::CancelPlan,
        "order.paid" => Effect::AddTopUpCredits,
        "payment.failed" => Effect::NotifyPaymentFailed,
        "refund.processed" => Effect::ReverseCredits,
        _ => Effect::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_and_unknown_events() {
        assert_eq!(effect_of("subscription.charged"), Effect::RenewPlan);
        assert_eq!(effect_of("order.paid"), Effect::AddTopUpCredits);
        assert_eq!(effect_of("invoice.expired"), Effect::Ignore);
    }

    #[test]
    fn envelope_parses() {
        let e: WebhookEnvelope = serde_json::from_str(
            r#"{"entity":"event","event":"order.paid","payload":{},"created_at":1}"#,
        )
        .unwrap();
        assert_eq!(e.event, "order.paid");
    }
}
