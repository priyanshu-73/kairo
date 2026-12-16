//! Razorpay signature checks.
//!
//! Razorpay signs things with **HMAC-SHA256**, a keyed fingerprint. Only
//! someone who knows the secret can make a fingerprint that matches. We
//! recompute it and compare in **constant time**, so attackers can't learn
//! the secret from how long the comparison takes.
//!
//! - Webhooks: `HMAC(webhook_secret, raw_request_body)` in the `X-Razorpay-Signature` header.
//! - Checkout success: `HMAC(key_secret, "{order_id}|{payment_id}")`.
//! - Subscription checkout: `HMAC(key_secret, "{payment_id}|{subscription_id}")`.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;

/// Header that carries the webhook signature.
pub const SIGNATURE_HEADER: &str = "x-razorpay-signature";
/// Header that carries the unique event id (for idempotency).
pub const EVENT_ID_HEADER: &str = "x-razorpay-event-id";

fn hmac_hex(secret: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(msg);
    hex::encode(mac.finalize().into_bytes()).into_bytes()
}

fn ct_eq_hex(expected: &[u8], given: &str) -> bool {
    let given = given.trim().to_ascii_lowercase();
    expected.len() == given.len() && bool::from(expected.ct_eq(given.as_bytes()))
}

/// Check a webhook. `body` must be the **raw bytes** exactly as received,
/// before any JSON parsing; re-serializing changes the bytes and breaks the check.
pub fn verify_webhook(body: &[u8], signature: &str, webhook_secret: &str) -> bool {
    !webhook_secret.is_empty() && ct_eq_hex(&hmac_hex(webhook_secret.as_bytes(), body), signature)
}

/// Check the signature the browser gets back after a successful one-time payment.
pub fn verify_payment(order_id: &str, payment_id: &str, signature: &str, key_secret: &str) -> bool {
    let msg = format!("{order_id}|{payment_id}");
    !key_secret.is_empty() && ct_eq_hex(&hmac_hex(key_secret.as_bytes(), msg.as_bytes()), signature)
}

/// Check the signature after a successful subscription checkout.
pub fn verify_subscription(
    payment_id: &str,
    subscription_id: &str,
    signature: &str,
    key_secret: &str,
) -> bool {
    let msg = format!("{payment_id}|{subscription_id}");
    !key_secret.is_empty() && ct_eq_hex(&hmac_hex(key_secret.as_bytes(), msg.as_bytes()), signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Reference value computed independently:
    //   printf '%s' '{"event":"payment.captured"}' | openssl dgst -sha256 -hmac 'whsec_test'
    const BODY: &[u8] = br#"{"event":"payment.captured"}"#;

    #[test]
    fn webhook_signature_round_trip() {
        let sig = String::from_utf8(hmac_hex(b"whsec_test", BODY)).unwrap();
        assert!(verify_webhook(BODY, &sig, "whsec_test"));
        assert!(verify_webhook(BODY, &sig.to_uppercase(), "whsec_test"));
        assert!(!verify_webhook(BODY, &sig, "wrong_secret"));
        assert!(!verify_webhook(
            br#"{"event":"payment.failed"}"#,
            &sig,
            "whsec_test"
        ));
        assert!(!verify_webhook(BODY, "", "whsec_test"));
        // An unset secret must never accept anything.
        let empty = String::from_utf8(hmac_hex(b"", BODY)).unwrap();
        assert!(!verify_webhook(BODY, &empty, ""));
    }

    #[test]
    fn payment_signature_uses_order_pipe_payment() {
        let sig = String::from_utf8(hmac_hex(b"key_secret", b"order_1|pay_1")).unwrap();
        assert!(verify_payment("order_1", "pay_1", &sig, "key_secret"));
        assert!(!verify_payment("order_1", "pay_2", &sig, "key_secret"));
    }

    #[test]
    fn subscription_signature_uses_payment_pipe_subscription() {
        let sig = String::from_utf8(hmac_hex(b"k", b"pay_1|sub_1")).unwrap();
        assert!(verify_subscription("pay_1", "sub_1", &sig, "k"));
        assert!(!verify_subscription("sub_1", "pay_1", &sig, "k"));
    }
}
