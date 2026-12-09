-- Spotlight — Postgres 18 + PostGIS 3.6 schema (SPEC v2 §1, §4).
-- Production store behind the traits in src/store.rs.
-- Apply as the database owner; the application connects as
-- `spotlight_app`, a least-privilege role created below.

CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pgcrypto;

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'spotlight_app') THEN
        CREATE ROLE spotlight_app LOGIN;
    END IF;
END $$;

-- ------------------------------------------------------------ accounts --
-- DID registry (Addendum 2 + DID research pins). Signup is device-tier:
-- a DID and nothing else. Age/personhood are step-ups, stored with the
-- tier that established them; the declared-age tier is labelled
-- 'declared_unverified' IN THE DATA.
CREATE TABLE accounts (
    did               TEXT PRIMARY KEY,
    revoked_dids      TEXT[] NOT NULL DEFAULT '{}',
    adult             BOOLEAN,               -- NULL until age step-up
    age_tier          TEXT CHECK (age_tier IN
                        ('world_identity_check', 'wallet_presented', 'declared_unverified')),
    personhood_tier   TEXT CHECK (personhood_tier IN
                        ('orb', 'passport', 'presence', 'device')),
    human_nullifier   TEXT UNIQUE,           -- World ID 4.0: one-time-use
    world_session_id  TEXT,                  -- World ID 4.0 persistent link
    passkey_credential_id TEXT,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One-time signature challenges for DID authentication.
CREATE TABLE identity_challenges (
    nonce       TEXT PRIMARY KEY,
    did         TEXT NOT NULL,
    expires_at  TIMESTAMPTZ NOT NULL,
    consumed_at TIMESTAMPTZ
);

-- ----------------------------------------------------------- responders --
CREATE TABLE responders (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    account_did      TEXT NOT NULL REFERENCES accounts(did),
    display_name     TEXT NOT NULL,
    vetting_status   TEXT NOT NULL DEFAULT 'pending'
                     CHECK (vetting_status IN ('pending', 'approved', 'rejected')),
    on_duty          BOOLEAN NOT NULL DEFAULT FALSE,
    location         GEOGRAPHY(Point, 4326),
    serves_community BOOLEAN NOT NULL DEFAULT TRUE,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX responders_location_gist ON responders USING GIST (location);
CREATE INDEX responders_duty_idx ON responders (vetting_status, on_duty);

-- Tier 1 radius match (production form of ResponderStore::responders_within):
--   SELECT id, ST_Distance(location, $point) AS distance_m
--   FROM responders
--   WHERE vetting_status = 'approved' AND on_duty AND serves_community
--     AND ST_DWithin(location, $point, $radius_m)
--   ORDER BY distance_m
--   LIMIT 20;
-- Tier 2 drops the ST_DWithin predicate (global pool).

-- ------------------------------------------------------------- sessions --
CREATE TABLE sessions (
    id                        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    requester_did             TEXT NOT NULL REFERENCES accounts(did),
    state                     TEXT NOT NULL DEFAULT 'requested'
                              CHECK (state IN ('requested', 'offered', 'accepted', 'live', 'closed')),
    tier                      TEXT NOT NULL DEFAULT 'community'
                              CHECK (tier IN ('community', 'global', 'ai_teammate')),
    location                  GEOGRAPHY(Point, 4326) NOT NULL,
    offered_to                UUID REFERENCES responders(id),
    offer_expires_at          TIMESTAMPTZ,
    holder_kind               TEXT NOT NULL DEFAULT 'none'
                              CHECK (holder_kind IN ('none', 'human', 'ai')),
    holder_responder          UUID REFERENCES responders(id),
    paging_humans             BOOLEAN NOT NULL DEFAULT FALSE,
    dispatch_claimed_by       TEXT,
    dispatch_claim_expires_at TIMESTAMPTZ,
    close_reason              TEXT,
    created_at                TIMESTAMPTZ NOT NULL DEFAULT now(),
    state_changed_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX sessions_location_gist ON sessions USING GIST (location);
CREATE INDEX sessions_dispatch_idx ON sessions (state, created_at)
    WHERE state = 'requested';

-- Dispatch claim — the production form of SessionStore::claim_next_dispatch.
-- SKIP LOCKED is the point: a claimed row is skipped, never blocked on,
-- never double-claimed.
--   UPDATE sessions
--   SET dispatch_claimed_by = $worker,
--       dispatch_claim_expires_at = now() + $lease
--   WHERE id = (
--       SELECT id FROM sessions
--       WHERE state = 'requested'
--         AND (dispatch_claim_expires_at IS NULL
--              OR dispatch_claim_expires_at < now())
--       ORDER BY created_at
--       FOR UPDATE SKIP LOCKED
--       LIMIT 1
--   )
--   RETURNING *;

-- Offer history (the dispatch queue made durable): one row per offer.
CREATE TABLE dispatch_offers (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id   UUID NOT NULL REFERENCES sessions(id),
    responder_id UUID NOT NULL REFERENCES responders(id),
    tier         TEXT NOT NULL,
    distance_m   DOUBLE PRECISION,
    offered_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at   TIMESTAMPTZ NOT NULL,
    outcome      TEXT NOT NULL DEFAULT 'pending'
                 CHECK (outcome IN ('pending', 'accepted', 'expired', 'superseded'))
);
CREATE INDEX dispatch_offers_session_idx ON dispatch_offers (session_id, offered_at);

-- ---------------------------------------------------------- witness log --
-- Append-only BY GRANT, not by policy (SPEC v1 §2.3): the application
-- role can INSERT and SELECT, and physically cannot UPDATE or DELETE.
CREATE TABLE witness_log (
    seq        BIGINT GENERATED ALWAYS AS IDENTITY,
    session_id UUID NOT NULL REFERENCES sessions(id),
    kind       TEXT NOT NULL,
    actor      TEXT NOT NULL,
    body       JSONB NOT NULL DEFAULT '{}',
    at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (session_id, seq)
);
GRANT SELECT, INSERT ON witness_log TO spotlight_app;
REVOKE UPDATE, DELETE ON witness_log FROM spotlight_app;

-- ------------------------------------------------------------- payments --
-- Pay-what-you-could (SPEC v1 §3.1). Rows are only ever created for
-- CLOSED sessions — enforced in application code (payments.rs) and by
-- the trigger below as a second, database-level lock on the same rule.
CREATE TABLE payments (
    id           TEXT PRIMARY KEY,  -- gateway checkout id
    session_id   UUID NOT NULL REFERENCES sessions(id),
    amount_cents INTEGER NOT NULL CHECK (amount_cents > 0),
    currency     TEXT NOT NULL DEFAULT 'cad',
    checkout_url TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE OR REPLACE FUNCTION enforce_payment_after_close() RETURNS trigger AS $$
BEGIN
    IF (SELECT state FROM sessions WHERE id = NEW.session_id) <> 'closed' THEN
        RAISE EXCEPTION 'payment can only be created for a closed session';
    END IF;
    RETURN NEW;
END $$ LANGUAGE plpgsql;
CREATE TRIGGER payments_after_close
    BEFORE INSERT ON payments
    FOR EACH ROW EXECUTE FUNCTION enforce_payment_after_close();

-- --------------------------------------------------------- review cases --
-- Cried Wolf review queue (SPEC v1 §2.4): conversation / cooling-off /
-- no action. Never a fine; never denial during a live session.
CREATE TABLE review_cases (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id  UUID NOT NULL REFERENCES sessions(id),
    requester_did TEXT NOT NULL,
    flags       TEXT[] NOT NULL DEFAULT '{}',
    status      TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'resolved')),
    outcome     JSONB,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    resolved_at TIMESTAMPTZ
);
CREATE INDEX review_cases_open_idx ON review_cases (status, created_at)
    WHERE status = 'open';

-- --------------------------------------------------------------- grants --
GRANT SELECT, INSERT, UPDATE ON accounts, responders, sessions,
      dispatch_offers, payments, review_cases TO spotlight_app;
GRANT SELECT, INSERT, UPDATE ON identity_challenges TO spotlight_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO spotlight_app;
