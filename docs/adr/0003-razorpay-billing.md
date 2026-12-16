# ADR 0003: Razorpay for billing

- **Status:** accepted
- **Date:** 2026-12-15

## Context

Kairo Cloud needs subscriptions (Pro/Team) and one-time credit top-ups. Our first market is India.

## Decision

Use **Razorpay** (Subscriptions + Orders + Webhooks). Hide it behind a `BillingProvider` trait in `services/billing`. Keep credits in an **append-only ledger** in Postgres.

## Why we chose this (plain words)

Razorpay supports what Indian customers use: UPI, cards, net-banking and GST invoices. Hiding it behind a trait means we can add another processor for other countries without rewriting billing. A ledger that is never edited makes money bugs easy to find and fix.

## Consequences

- Every webhook must be signature-checked on raw bytes, and processed at most once (event id).
- A daily reconciliation job catches missed webhooks.
