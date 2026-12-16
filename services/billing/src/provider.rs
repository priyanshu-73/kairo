//! A payment processor behind a trait, so Razorpay can be joined by another
//! processor later without changing the rest of the billing code.

/// A plan a customer can buy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanCode {
    /// One person.
    Pro,
    /// Per-seat team plan.
    Team,
}

/// What every payment processor must do for Kairo. Implemented for Razorpay in M7.
pub trait BillingProvider: Send + Sync {
    /// Short name ("razorpay").
    fn name(&self) -> &'static str;
    /// Check an incoming webhook is genuine.
    fn verify_webhook(&self, body: &[u8], signature: &str) -> bool;
}

/// Razorpay, configured from environment variables.
#[derive(Debug, Clone)]
pub struct Razorpay {
    /// Public key id (`rzp_live_…` / `rzp_test_…`).
    pub key_id: String,
    /// Secret key: server only.
    pub key_secret: String,
    /// Webhook secret set in the Razorpay dashboard.
    pub webhook_secret: String,
}

impl Razorpay {
    /// Read `RAZORPAY_KEY_ID`, `RAZORPAY_KEY_SECRET` and `RAZORPAY_WEBHOOK_SECRET`.
    pub fn from_env() -> anyhow::Result<Self> {
        let get = |k: &str| std::env::var(k).map_err(|_| anyhow::anyhow!("{k} is not set"));
        Ok(Self {
            key_id: get("RAZORPAY_KEY_ID")?,
            key_secret: get("RAZORPAY_KEY_SECRET")?,
            webhook_secret: get("RAZORPAY_WEBHOOK_SECRET")?,
        })
    }

    /// Test mode keys start with `rzp_test_`.
    pub fn is_test_mode(&self) -> bool {
        self.key_id.starts_with("rzp_test_")
    }
}

impl BillingProvider for Razorpay {
    fn name(&self) -> &'static str {
        "razorpay"
    }

    fn verify_webhook(&self, body: &[u8], signature: &str) -> bool {
        crate::razorpay::verify_webhook(body, signature, &self.webhook_secret)
    }
}
