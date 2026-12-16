# ADR 0001: Tauri 2 + Rust for the desktop app

- **Status:** accepted
- **Date:** 2026-12-15

## Context

Kairo needs fast screen capture, input injection, a transparent click-through overlay and global hotkeys on Linux (X11 + Wayland) and Windows. It also needs a small, easy-to-ship installer.

## Decision

Use **Tauri 2** with a **Rust** core, and a Svelte + TypeScript UI.

## Why we chose this (plain words)

Rust is fast enough for real-time work, and it prevents whole classes of memory bugs. That matters for an app that sees your screen and holds API keys. Tauri reuses the web engine already on your computer, so downloads stay around 10 MB, and the UI can still be built with familiar web tools.

## Consequences

- Linux builds need WebKitGTK dev packages.
- Platform code (capture, input) is written in Rust per OS, behind traits in `kairo-core`.
- Contributors need Rust *and* Node.
