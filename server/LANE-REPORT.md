# LANE-REPORT — Lane A: Spotlight Rust backend (`spotlight-api`)

Contract: `~/workspace/spotlight-stack/SPEC-V2.md` + SPEC.md §§1.4–1.10, 2.1–2.4, 3.1, 3.4,
plus Addendum 1 (Workers AI primary + FOSS audit), Addendum 2 (DID signup),
the FOSS re-pin (Logto / GlitchTip / Workers AI limits / ntfy), and the DID
research pins (tiered model, World ID 4.0, ssi-or-hand-roll, age reality,
passkey recovery).

**Result: `cargo test --offline` green — 26 passed / 0 failed** (23 unit +
2 HTTP integration + 1 WebSocket integration), exit code 0. Full output in
`TEST-RECEIPT.txt`. Three commits on top of the repo's existing history:
`abff0fa` scaffold/config/auth/identity · `d08afa9` dispatch/seams/tier3/
payments · `691fcc1` HTTP/WS/admin/migrations/tests (plus this report's
commit).

## Deviations disclosed up front

1. **Toolchain:** SPEC-V2 pins Rust **1.100.1**; the installed toolchain is
   **1.99.0** and no other toolchain can be fetched offline (INT-031).
   `server/rust-toolchain.toml` pins 1.99.0 with the reason in a comment.
   Nothing in the code needs post-1.99 features. Re-pin when 1.100.1 is
   installed.
2. **SpruceID `ssi` 0.12.0 is NOT in the local offline registry** (checked:
   no `ssi`, `spruce`, `did-*`, `multibase`, SD-JWT, or WebAuthn crates among
   the registry's crates). Per the research pin's fallback, **did:key
   verification is hand-rolled** (Ed25519 multicodec `0xed 0x01` + base58btc
   via `bs58`, signatures via `ed25519-dalek`). SD-JWT VC (RFC 9901 family)
   remains the selective-disclosure pin for production; attestations here
   are VC-*shaped* signed JSON claims, **not** SD-JWT — labelled as such.
   BBS was not used (pre-standard, per pin).
3. **"402x"**: the operator's phrase contained a fragment read as "402x".
   **Read-not-confirmed** — no product was invented for it and nothing in
   the build depends on it.
4. No network fetch of any kind was performed; no mirror was used. All
   builds ran `cargo --offline` with `CARGO_NET_OFFLINE=true`, TMPDIR and
   CARGO_TARGET_DIR under `~/workspace/spotlight/.cargo-tmp`.

## Per-capability status (brief items 1–10 + identity addendum)

| # | Capability | Status | Notes |
|---|---|---|---|
| 1 | Env config | REAL | `src/config.rs`; every knob env-driven, no secrets in code; Secret Manager is the production source, env is the local shape (documented in the module). |
| 2 | Auth seam | SEAM (honest) | `TokenVerifier` trait. Primary = DID session tokens (`LocalSessionVerifier`, adapter name `did-session`). Alternate = `LogtoShapedVerifier` (Addendum-2 demotion + re-pin: Firebase-shaped → Logto-shaped). HS256 test signer for dev ONLY, named as such. **Production Logto RS256/JWKS verification is a documented swap point, not faked as done.** |
| 3 | Dispatch core | REAL logic over in-memory store; production SQL in migrations | State machine Requested → Offered → Accepted → Live → Closed with tier fall-through (`src/dispatch.rs`); configurable tier windows (45s/60s defaults) and Tier 1 radius (5,000 m default); claim with SKIP LOCKED semantics over the `SessionStore` trait — the production `FOR UPDATE SKIP LOCKED` statement and the `ST_DWithin` radius query are written in `migrations/0001_init.sql` comments and schema; the in-memory claim reproduces the semantics (skips live-leased rows, never double-claims — tested). Radius math: haversine on the IUGG mean radius, matching ST_DWithin's inclusive metre semantics (<0.5% spheroid deviation; production SQL is authoritative). |
| 4 | Realtime WS | REAL | `/v1/sessions/{id}/ws`: connection event carries `max_age_secs` (3,300s default, inside Cloud Run's 3,600s cap), server heartbeat, `reissue_required` event + graceful close at the cap, resume via `?last_seq=` replaying witness entries, can't-talk text appended to the witness log and fanned out. Proven by a live-server integration test. |
| 5 | Witness log | REAL (in-memory) + REAL SQL grants | Append-only trait + in-memory impl; migration creates `witness_log` with `GRANT SELECT, INSERT` and **`REVOKE UPDATE, DELETE`** from `spotlight_app`. Export endpoint returns the full session record (session + entries + payments + review cases). |
| 6 | Payments seam | SEAM + hard rule REAL | `PaymentGateway` trait (Stripe-shaped), `FakeGateway` for tests. **Hard rule in code and in SQL:** payment creation refuses any session not in `Closed` (409 over HTTP; a Postgres trigger enforces the same rule). Pay-what-you-could: caller-chosen amount, zero refused, currency CAD. |
| 7 | Admin API | REAL | Vetting queue + decide, live session board, Cried Wolf review queue (list/open/resolve with `conversation` / `cooling_off{hours}` / `no_action` outcomes). Admin = `admin` role claim. |
| 8 | Speech/voice/AI seams | SEAM + Tier 3 logic REAL | Traits for STT (faster-whisper class), TTS (Kokoro class), WebRTC media (str0m class), AI teammate, chat transport — with fakes. **The real str0m/whisper/kokoro crates are not in the offline registry and were NOT integrated** — the seam + logic is the deliverable, as briefed. Tier 3 logic (AI holds the line with an honest AI disclosure, witnesses every turn, keeps paging humans, hands over on human accept) is implemented and tested. |
| 9 | Migrations | REAL | `migrations/0001_init.sql`: Postgres 18, PostGIS `geography(Point,4326)` + GiST index, accounts/responders/sessions/dispatch_offers/witness_log/payments/review_cases/identity_challenges, partial dispatch index, payment-after-close trigger. **Not executed against a live Postgres in this lane** (no database in the sandbox) — SQL reviewed, not run. Status: IMPLEMENTED, not integration-verified. |
| 10 | Health/readiness + logging | REAL | `/healthz`, `/readyz`; `tracing` structured logs (request + dispatch-tick spans); error-reporting seam emits Sentry-protocol events for GlitchTip (see head-to-heads). |
| A2 | DID identity module | REAL logic, provider seams | See below. |

## Identity module (Addendum 2 + research pins)

- **Tiered model, as pinned:** signup is **device tier only** — the device
  generates the keypair; the server stores the DID + public key and never
  sees a private key. No password, no email, no form. A synced passkey is
  the second authenticator and the recovery path. **Personhood and age are
  step-up attestations bound to the DID later; they never gate the first
  press.** Session issuance (`authenticate`) consults neither attestation.
- **DID method: did:key (primary), did:jwk shape reserved.** Resolution is
  local (the identifier carries the key). Challenge–response: server issues
  a single-use nonce (SHA-256 stored, 300s TTL), device signs, server
  verifies Ed25519 — tested round-trip.
- **Age step-up accepts exactly the three pinned sources:** World Identity
  Check `minimum_age` claims (`AgeTier::WorldIdentityCheck`), wallet-
  presented `age_over_18` (OpenID4VP shape, `WalletPresented`), and a
  declared-age tier stored as **`DeclaredUnverified`** — the unverified
  label is in the data model and the SQL CHECK constraint. No OS age API
  (Apple Declared Age Range / Google Play Age Signals) is modelled as
  available, per the pin. Tests: three accepts; under-age, malformed,
  expired, and forged-signature rejects.
- **Personhood step-up: World ID 4.0 shape** — verify endpoint shape
  `POST https://developer.world.org/api/v4/verify/{rp_id}`; **nullifiers
  are one-time-use: stored, replay = rejected** (tested); `session_id` is
  the persistent link (stored on the account). Credentials ladder honoured
  in the tier enum: Proof of Presence/Selfie < Proof of Attributes–Passport
  < Orb Proof of Human. **Device attestation (Play Integrity / App Attest
  class) is the fallback tier** and is recorded as a weaker tier in the
  data model, never silently equated.
- **Recovery (synced-passkey pattern):** a passkey proof authorises
  registering a NEW device DID under the same account; the old DID is
  revoked in the registry and its challenges stop authenticating (tested).
  Honest note, as required: **every production recovery pattern ultimately
  rests on a platform account, a guardian, a stored secret, or a biometric
  re-check — no fourth option exists.** This implementation's passkey
  verifier is a dev-shaped stand-in (digest comparison); production swaps
  in a real WebAuthn verifier behind the same trait.
- **Orb availability assumption:** no Canadian Orb location could be
  confirmed by the research; **Orb is treated as unavailable-in-Canada** in
  this build's assumptions. Personhood in Canada therefore tops out at
  Passport/NFC or Presence tiers unless that changes.
- **Device-tier vs orb-tier personhood — honest limits:** device tier
  proves *key possession on some device*, nothing about humanness — one
  person can mint many DIDs, and one device can be shared or emulated.
  Proof of Presence adds liveness-of-a-face, still without a strict
  one-person-one-account guarantee. Only the Orb tier's iris-code
  uniqueness gives a strong one-human-one-account claim, at the cost of
  specialised hardware and (per above) no confirmed Canadian presence.
  The data model keeps the tier on the account so policy can price that
  difference instead of hiding it.

## FOSS audit — head-to-heads (Addendum 1 §2 + re-pins)

All runtime dependencies are FOSS (MIT / Apache-2.0 / MPL-2.0 / BSD family),
current, and resolved from the local registry:

| Choice | Rival | Why ours wins for this mission |
|---|---|---|
| **did:key** (hand-rolled verify) | did:web | did:web needs a hosted domain + TLS + web infra to resolve — a bootstrap project with a tentative name shouldn't make identity depend on a domain it may not keep; did:key resolves locally with zero infrastructure and zero network. |
| | passkeys-only | Passkeys authenticate a platform account, they don't give the server a portable, provider-independent identifier to bind attestations and a witness record to; the design uses passkeys *as the second factor/recovery* on top of the DID, which is the part passkeys are best at. |
| | phone-OTP | Phone numbers are rented identifiers (SIM-swap, recycling, carrier dependency) and SMS costs money per signup; kept only as the Logto-shaped fallback adapter for accounts that need it. |
| **Logto** (OTP fallback shape, MPL-2.0) | Keycloak | Keycloak has no native phone/OTP sign-in — it needs a custom SPI provider before it can send one SMS; Logto ships first-class phone sign-in with a generic HTTP SMS connector. |
| | Firebase Auth | Firebase phone auth is gated behind the Blaze (paid) plan and is proprietary; Logto is self-hostable FOSS. Firebase-shaped claims remain supported by the trait for interop, demoted to alternate. |
| **GlitchTip** (error tracking target, MIT) | Sentry | Sentry's licence is FSL-1.1 — source-available, **not FOSS**; GlitchTip is MIT and speaks the same Sentry protocol, so the seam emits Sentry-protocol events and the DSN simply points at GlitchTip. Zero lock-in either way. |
| **Cloudflare Workers AI** (Tier 3 primary) | Vertex-shaped adapter | Operator's standing Cloudflare allow-always + open-weight models on an OpenAI-compatible endpoint; Vertex adapter kept as alternate behind the same trait. Live loop is pinned to a **fast mid-tier model class** (Qwen3-30B class, $0.051/$0.335 per M in/out) with a 20 RPM reject-if-busy limiter matching the account cap (50 RPM with prepaid AI Gateway credits); frontier models are reserved for non-live work. |
| **axum 0.8.9 / tokio 1.54.1** | actix-web | axum is the spec pin; its tower middleware story and type-safe extractors fit a trait-heavy seam architecture, and the whole dependency tree resolved offline from the registry. |
| **ed25519-dalek 2.2** | ring | dalek is pure-Rust, auditable, and its `VerifyingKey` maps directly onto did:key multicodec keys; ring's API hides key material in ways that fight DID resolution. |
| **bs58 0.5** | hand-rolled base58 | Small, single-purpose, widely used; hand-rolling base58 is exactly the kind of primitive that breeds edge-case bugs. |
| Push: **FCM/APNs stay** (proprietary, deliberate) | ntfy / UnifiedPush | Research verdict accepted: FOSS push cannot wake iOS reliably; a crisis app does not gamble its wake-up path on purity. **ntfy is wired as an additional operator-alerting channel only** (`NtfyOperatorAlerter`), never a user channel. |

Crates used (runtime): axum 0.8.9 (ws), tokio 1.54.1, serde/serde_json,
chrono, async-trait, futures-util, tracing + tracing-subscriber, hmac,
sha2, base64, thiserror 2, ed25519-dalek 2.2, bs58 0.5.
Dev: tower 0.5 (util), tokio-tungstenite 0.29, http 1.

## Workers AI latency — UNVERIFIED

Tier 3's design target is a phone conversation, but **time-to-first-token
under load is UNVERIFIED**: no live Workers AI call was made from this lane
(offline build), and the 20 RPM frontier cap plus capacity queues mean
behaviour at load is an open question until a live load test runs. Nothing
in this report claims Tier-3 phone latency as proven. The reject-if-busy
limiter is the design's answer when the provider queue is full: fail
loudly, keep the witness log writing, keep paging humans.

## Blockers / not-done, plainly

- **Postgres integration unverified:** migrations are written, not run —
  no database exists in this sandbox. First deployment step: apply
  `migrations/0001_init.sql` to Cloud SQL Postgres 18 + PostGIS and run a
  smoke dispatch against the SQL store implementation (the store trait is
  the swap boundary; only `MemStore` exists today).
- **Production verifier swaps outstanding (by design, documented in code):**
  Logto RS256/JWKS, World ID live HTTP verify, real WebAuthn passkey
  verification, Workers AI live transport, Stripe live checkout. Each sits
  behind its trait with a fake that the tests exercise; none is faked as
  done.
- **Rust 1.100.1** not installed (see Deviations).
- **`ssi` crate absent** from the offline registry → hand-rolled did:key
  (see Deviations). If the operator ferries `ssi` 0.12.0 in, the DID module
  is the one place that would swap.

— Lane A
