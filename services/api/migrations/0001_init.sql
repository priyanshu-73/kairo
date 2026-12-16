-- Kairo Cloud: first schema. Applied by sqlx in M7.
-- Money is stored as BIGINT in the smallest unit (paise for INR, micro-USD for model cost).

CREATE TABLE users (
    id            UUID PRIMARY KEY,
    email         TEXT NOT NULL UNIQUE,
    name          TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE orgs (
    id            UUID PRIMARY KEY,
    name          TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE org_members (
    org_id        UUID NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    user_id       UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role          TEXT NOT NULL CHECK (role IN ('owner', 'admin', 'member')),
    PRIMARY KEY (org_id, user_id)
);

-- One row per Razorpay subscription. Status mirrors Razorpay's.
CREATE TABLE subscriptions (
    id                        UUID PRIMARY KEY,
    user_id                   UUID REFERENCES users(id),
    org_id                    UUID REFERENCES orgs(id),
    plan                      TEXT NOT NULL CHECK (plan IN ('pro', 'team', 'enterprise')),
    seats                     INT  NOT NULL DEFAULT 1,
    razorpay_subscription_id  TEXT UNIQUE,
    status                    TEXT NOT NULL,
    current_period_end        TIMESTAMPTZ,
    created_at                TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (user_id IS NOT NULL OR org_id IS NOT NULL)
);

-- Append-only credit ledger. Balance = SUM(amount). Rows are never updated or deleted.
CREATE TABLE credit_ledger (
    id            BIGSERIAL PRIMARY KEY,
    account_id    UUID NOT NULL,              -- user or org id
    amount        BIGINT NOT NULL,            -- micro-USD; + grant/top-up, − usage
    reason        TEXT NOT NULL,              -- 'plan_grant' | 'top_up' | 'usage' | 'refund' | 'adjustment'
    ref           TEXT,                       -- razorpay payment id, usage batch id, ...
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (reason, ref)                      -- the same payment can't be credited twice
);
CREATE INDEX credit_ledger_account ON credit_ledger (account_id, created_at);

-- Raw metered usage from the gateway (text-only metadata; never prompts or images).
CREATE TABLE usage_events (
    id                   BIGSERIAL PRIMARY KEY,
    account_id           UUID NOT NULL,
    user_id              UUID NOT NULL,
    model                TEXT NOT NULL,
    input_tokens         BIGINT NOT NULL,
    cached_input_tokens  BIGINT NOT NULL DEFAULT 0,
    output_tokens        BIGINT NOT NULL,
    cost_micro_usd       BIGINT NOT NULL,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX usage_events_account ON usage_events (account_id, created_at);

-- Every Razorpay webhook, stored before processing, for idempotency and replay.
CREATE TABLE webhook_events (
    id            TEXT PRIMARY KEY,           -- x-razorpay-event-id header
    event         TEXT NOT NULL,
    payload       JSONB NOT NULL,
    received_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    processed_at  TIMESTAMPTZ
);
