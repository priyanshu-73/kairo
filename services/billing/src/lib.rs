//! # kairo-billing
//!
//! Money in, credits out. Kairo Cloud uses **Razorpay** for:
//! - **Subscriptions**: the monthly Pro / Team plans;
//! - **Orders**: one-time credit top-ups;
//! - **Webhooks**: Razorpay calls us when a payment succeeds or fails.
//!
//! Golden rules:
//! 1. **Never trust a webhook until its signature checks out** ([`razorpay::verify_webhook`]).
//! 2. **Process every event at most once** (stored by event id in `webhook_events`).
//! 3. **Credits live in an append-only ledger** (`credit_ledger`), never in an
//!    editable "balance" column.
//!
//! [`provider::BillingProvider`] keeps Razorpay behind a trait, so another
//! processor can be added later for customers outside India.

pub mod events;
pub mod provider;
pub mod razorpay;
