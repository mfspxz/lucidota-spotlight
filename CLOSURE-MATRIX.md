# Spotlight — Closure Matrix

Every capability in the v2 spec, mapped to its implementation and its evidence.
States are ternary-honest: PROVEN / TEST-VERIFIED (code paths exercised by
tests or live checks) / UNKNOWN (not yet evidenced). Built 2026-12-08/09.

| # | Capability | Implementation | Evidence | State |
|---|---|---|---|---|
| 1 | One-button signup (DID) | PWA window 0: real WebCrypto keypair → genuine did:key; backend identity module: challenge sessions, synced-passkey recovery, step-up attestations | Lane A tests (challenge round-trip, recovery revokes old DID, nullifier replay rejected); Lane B report | TEST-VERIFIED — live World ID 4.0 verify call not yet made: UNKNOWN |
| 2 | Dispatch cascade Tier 1→2→3 | Backend state machine + claim semantics + tier windows; PWA ladder runs live | 26 backend tests incl. cascade; PWA RUN-RECEIPT | TEST-VERIFIED on the in-memory store — Postgres SKIP LOCKED path: migrations written, never run (no Postgres in sandbox): UNKNOWN |
| 3 | Realtime + can't-talk channel | WebSocket endpoint, heartbeat, 3,300s cap inside Cloud Run's 3,600s, reissue + last_seq resume | Live-server WebSocket integration test | TEST-VERIFIED |
| 4 | Voice media (WebRTC/SIP) | str0m/FreeSWITCH/VoIP.ms seams + Tier 3 session logic | Fakes tested; no live call placed | Seam IMPLEMENTED — live media UNKNOWN |
| 5 | Speech (STT/TTS) | faster-whisper / Kokoro seams | Interfaces + fakes only | UNKNOWN live |
| 6 | AI teammate (Tier 3) | Workers AI adapter seam, 20 RPM reject-if-busy limiter; discloses itself, pages humans, hands over | Tier 3 logic tests with fakes; LIVE route verified 2026-12-09 (`WORKERS-AI-LIVE-RECEIPT.md`): assumed model id did not exist — live pin corrected to `@cf/qwen/qwen3.8-27b`, frontier `@cf/zai-org/glm-5.3`; 10 live calls median 2,533 ms, one 16.4 s outlier | Logic TEST-VERIFIED; provider route LIVE-VERIFIED end-to-end — TTFT/streaming + latency under concurrent load still UNKNOWN; the Rust adapter itself has not yet made the call (connector did) |
| 7 | Witness log | Append-only store + export endpoint; migration revokes UPDATE/DELETE from app role | Backend tests | TEST-VERIFIED (in-memory) — Postgres grant enforcement UNKNOWN (not run) |
| 8 | Pay-what-you-could | Checkout seam; Closed-session-only rule in code (409) + Postgres trigger | Backend tests; Stripe account LIVE-connected 2026-12-09 (`STRIPE-LIVE-RECEIPT.md`): product + custom-amount CAD price + active payment link created and read back in TEST mode | TEST-VERIFIED with fake; Stripe objects verified — a completed checkout and live-mode charges still UNKNOWN (needs account activation/KYC + a human at the hosted page) |
| 9 | Admin + Cried Wolf review | Backend queues; PWA windows 11–12 | Backend tests; PWA receipt | TEST-VERIFIED |
| 10 | Responder flow | PWA windows 9–10 (on-call, incoming, en route, arrival word) | PWA RUN-RECEIPT | TEST-VERIFIED (simulated) |
| 11 | Client PWA (all 13 windows) | web/ — vanilla, offline-capable, WCAG 2.2 AA contrast computed | RUN-RECEIPT (all files 200), LANE-REPORT audits | TEST-VERIFIED — screen-reader + low-end-device passes not possible in this environment: UNKNOWN |
| 12 | Design system (Magic Patterns) | MagicOS prototype: SOS, Dispatch, Live Session, Landing, After the Call — playable end-to-end | Thread fc2dcd06 done; `check` type-checked cleanly; live preview screenshot taken | PROVEN as a design artifact |
| 13 | Design system (Figma) | "Spotlight — Brand & Screens": brand page, 5 screens, 4 components, tokens | Lane C report, connector read-backs | PROVEN with one residue: 3 containers carry white default fills + 1 swatch lacks an outline — fix is one call, blocked by the Starter plan's MCP call cap |
| 14 | Brand voice | Brand High Signal deck verbatim in PWA, Figma, MagicOS | Lane B copy audit; deck grep checks | PROVEN |
| 15 | Generated imagery | 3 campaign photos + 4 intervenor portraits, in repo assets/ and placed in Figma/PWA | Files on disk; Figma upload read-backs | PROVEN |
| 16 | Compliance positions (Quebec/French, privacy, telecom, titles) | Researched and specced (SPEC v1/v2) | Research reports | SPECIFIED — founder decisions still open (Quebec in/out, minors, employment shape): UNKNOWN |
| 17 | Scaling ladder 100→100k | Spec v2 ladder; rung-1 shape (monolith + Postgres design) built | Spec | SPECIFIED — load evidence UNKNOWN |
| 18 | Ops (errors, uptime, metrics) | Sentry-protocol seam in code aimed at GlitchTip; Uptime Kuma/Prometheus specced | Backend tests for the seam | Seam TEST-VERIFIED — ops services not yet stood up: UNKNOWN |
| 19 | Worker scheduling (rota) | Operator's own Shift Scheduler composed (scheduler-core, conflict-detector, optimizer, workload-balancer, adaptation-tracker — DECISIONS addendum 2026-12-09); planned availability feeds the live dispatch core; unfillable slots arm Tier 2/3 | Scheduler workspace exists, 18 tests incl. `unfillable_slot_is_reported_not_faked` | DECIDED + component verified in isolation — composition into Spotlight not yet built: UNKNOWN |
| 20 | Routing & maps | OSM data; Valhalla engine (matrix ETA, isochrones, foot/bike/car costing); PMTiles on R2 + MapLibre GL; Photon geocoding (DECISIONS addendum 2026-12-09) | Decision record with head-to-head (OSRM, GoAlert, Cal.com, Traccar) | SPECIFIED — no routing service stood up yet; ODIN live-position pattern adopted for intervener tracking, code reuse pending inspection: UNKNOWN |

## What "stood up" honestly means tonight
The repo builds and tests green offline (26/26, re-run independently by the
coordinator), the PWA runs end-to-end in a browser, and both design tools hold
finished, verified artifacts. Since the first writing (2026-12-09): the
Workers AI route ran LIVE (row 6) and business mail stood up on Cloudflare,
off Google (DECISIONS.md + `MAIL-STANDUP-RECEIPT.md`). Still never run: live
Postgres, a completed live Stripe checkout, live telephony, a live World ID verify — each stays
labelled UNKNOWN above rather than dressed as done. The standup order in
SPEC v2 §9 is the path from here to production.
