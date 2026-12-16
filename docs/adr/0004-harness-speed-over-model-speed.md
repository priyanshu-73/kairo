# ADR 0004: Make the harness fast, because we can't choose the model

- **Status:** accepted
- **Date:** 2026-12-15

## Context

Closed products can co-design a model and app for live video. With bring-your-own-key, most providers only support screenshot-by-screenshot computer use.

## Decision

Support two modes behind one `ModelProvider` trait: **Turn** (works everywhere) and **Streaming** (OpenAI Realtime). Make turn mode fast with four techniques:
- change-driven frames;
- downscaled images;
- accessibility element lists;
- batched multi-step plans.

Add speculative start and prompt caching on top.

## Why we chose this (plain words)

We can't make someone else's AI think faster, but we can stop wasting its time. That means not sending the same picture twice, sending small pictures, telling it the button names, and letting it give several steps at once.

## Consequences

- `kairo-core` owns `ChangeDetector`, `Scaler` and `ModelTurn.steps`.
- Every adapter must map to the normalized action schema and report token usage.
