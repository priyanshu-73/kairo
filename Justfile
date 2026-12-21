# Kairo task runner. Install `just` (https://just.systems), then run `just` to list tasks.

default:
    @just --list

# Install JS deps and check your machine has what Kairo needs.
bootstrap:
    ./scripts/bootstrap.sh

# Format, lint and test everything (what CI runs).
check: fmt-check lint test docs-check

fmt:
    cargo fmt --all
    pnpm -r format

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --workspace --all-targets -- -D warnings
    pnpm -r lint

test:
    cargo test --workspace

# Run everything GitHub CI runs (also clippy for Windows and cargo-deny), in
# Docker. Run it before every push: if it passes, CI passes.
ci *ONLY:
    ./scripts/ci-local.sh {{ONLY}}

# Make sure every module has a kid-friendly README.
docs-check:
    ./scripts/check-docs.sh

# Run the desktop app in dev mode (hot reload).
desktop:
    pnpm --filter @kairo/desktop tauri dev

# Start Postgres + Redis + cloud services locally.
cloud-up:
    docker compose -f infra/docker/docker-compose.dev.yml up -d

cloud-down:
    docker compose -f infra/docker/docker-compose.dev.yml down

# Manual platform tests: screenshot / click / type.
probe *ARGS:
    cargo run -p kairo-probe -- {{ARGS}}
