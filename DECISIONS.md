# Spotlight — Decisions Record

Why each choice, against its best-of-class rival, for this mission. Started 2026-12-08.
Full FOSS research: ~/workspace/research_notes/spotlight-foss-repin-20261209-0629/report.md
Full stack spec: ~/workspace/spotlight-stack/SPEC-V2.md

## The inference order (operator, 2026-12-08)
"Cloudflare 402x calls for inference. Wire that." — read as: Cloudflare Workers AI
is the inference route. The "402x" fragment is READ-NOT-CONFIRMED; no product was
invented for it. Workers AI is proprietary hosting of open weights (not FOSS);
it is pinned because the operator ordered it, and the seam keeps a self-hosted
vLLM route available.

## FOSS re-pin verdicts (research, 2026-12-08/09)

| Slot | Pin | Rival | Why ours wins here |
|---|---|---|---|
| Auth (fallback) | Logto (MPL-2.0) | Keycloak / Firebase | Only FOSS candidate with native first-class phone/OTP sign-in; Keycloak SMS needs a custom SPI; Firebase phone needs Blaze. (Primary identity is DID — see signup decision.) |
| Push | FCM / APNs (proprietary — GENUINELY WINS) | ntfy / Gotify / UnifiedPush | FOSS push cannot wake iOS reliably; ntfy iOS instant needs routing through ntfy.sh's credentials and notifies the ntfy app. ntfy kept as redundant operator alerting only. |
| Maps | MapLibre GL JS (BSD-3) + Protomaps PMTiles + self-hosted Photon | Google Maps Platform | One metro: a Vancouver PMTiles extract costs cents; Google is $7/1k loads after 10k free. OSM attribution (ODbL) required and shown. |
| Error tracking | GlitchTip (MIT) | Sentry (FSL-1.1, not FOSS) | Sentry-SDK compatible (DSN swap), 512MB RAM vs Sentry self-host's 16GB + 53 services. Gaps: no session replay, basic performance. |
| Inference | Cloudflare Workers AI (operator order) | Self-hosted vLLM (Apache-2.0) | Frontier open models (DeepSeek V4 Pro, GLM-5.3, Kimi K2.6) with no GPU to run; self-host is viable only at 8–32B. CONDITIONAL: frontier capped 20 RPM/account, capacity queues exist, TTFT under load UNVERIFIED — live loop uses a fast mid-tier model, load test owed. |
| Transactional email | Postal (MIT) + reputable relay, or SendGrid | SendGrid $19.95/mo | FOSS software + SES-class relay (~$0.10/1k) beats self-delivering from a cold VPS IP. Deliverability, not licence, is the real cost. |
| PWA hosting | Self-host static + Cloudflare CDN | Firebase Hosting / FOSS PaaS | The PWA is static files; a PaaS is machinery without a job. Coolify/Dokku only if dynamic services want git-push ergonomics. |
| Analytics | Umami (MIT) | Plausible CE (AGPL, deliberately hobbled) / Matomo (heavyweight) | Cookieless, Node+Postgres, full-featured FOSS. |
| Git | Forgejo (GPL-3.0-or-later) — honest split | GitHub Free | Functionally lossless for a tiny team; real losses: Actions marketplace, Dependabot/Copilot; mitigate with an off-box mirror. GitHub is the one incumbent that costs $0 if the law is ever relaxed. |
| Business email | **OVERRIDDEN by operator 2026-12-09** (was: Google Workspace) — Cloudflare-hosted mailbox, stood up same night (`MAIL-STANDUP-RECEIPT.md`): cutecity.cc MX moved OFF Google to Cloudflare Email Routing → `spotlight-mail` Worker → D1 store; help@/hello@/abuse@ + catch-all live; free. Outbound on this plan reaches verified destinations only — arbitrary-recipient sending is the Stalwart endgame | Stalwart (Rust, AGPL, JMAP/IMAP/SMTP in one binary — the self-host endgame) / Mailcow | The research's Workspace verdict optimized deliverability-per-dollar-spent; the operator's constraint was free + non-Google, and Cloudflare routing + a Worker mailbox meets it today. admin@/zack@ moved to the Cloudflare mailbox on his order 2026-12-09 — no rule on the zone forwards to Gmail anymore. |

## Signup (operator, 2026-12-08; research 2026-12-09)
One button. Research (~/workspace/research_notes/one-button-did-signup-20261209-0630/report.md)
settles the shape: the press itself is DEVICE TIER — on-device keypair, did:key
(primary) / did:jwk, synced passkey as second authenticator — in, in seconds,
no form/email/password. Personhood and 18+ are STEP-UP attestations bound to
the DID, never gates on the first press, because every strong version needs
prior enrolment (Orb, NFC passport, gov wallet), a native app, or a vendor
selfie flow — and a crisis button that waits on an Orb trip is a crisis button
that fails. Step-up ladder: Selfie Check (seconds, medium) → Passport NFC
(one-per-document) → World Identity Check minimum_age (the only World 18+
path) → Orb Proof of Human (strongest; no Canadian Orb location confirmable —
treated as unavailable in Canada). World ID is 4.0 (Apr 2026): IDKit 4.x,
one-time-use nullifiers (stored; replay rejected), session_id is the link.
Neither Apple Declared Age Range nor Google Play Age Signals is callable from
a PWA, and Google's returns null where not legally required (the modal
Canadian case) — age arrives via attestation, not OS APIs. Selective
disclosure: SD-JWT VC; BBS is pre-standard. Recovery: synced passkey
authorises a new device key (old key revoked) — every production pattern
bottoms out in a platform account, guardian, stored secret, or biometric
re-check; there is no fourth option, and did:key loss without the passkey
is permanent by construction.

## Standing pins from SPEC v2 (unchanged by the re-pin)
Rust/axum monolith · Postgres 18 + PostGIS · str0m WebRTC · FreeSWITCH + VoIP.ms
trunk · faster-whisper STT · Kokoro TTS (Piper rejected on licence) · Uptime Kuma ·
Prometheus/Grafana/Loki · primary region northamerica-northeast2 (Toronto),
DR northamerica-northeast1 (Montréal).

## Addendum — 2026-12-09 (operator questions: worker scheduling, routing)

### Worker scheduling: compose the operator's own Shift Scheduler
The rota layer is the estate's existing Shift Scheduler
(`~/workspace/full-send/projects/shift-scheduler/app/` — std-only Rust
workspace: scheduler-core, conflict-detector, optimizer, workload-balancer,
adaptation-tracker; 18 tests). Division of labour: Shift Scheduler owns
PLANNED availability — intervener windows, conflict rules, fairness across
the pool, and coverage-gap detection. The dispatch state machine owns LIVE
matching. The join is the point: an unfillable slot (the optimizer reports
it, never fakes it — `unfillable_slot_is_reported_not_faked`) is precisely
the signal that Tier 2/3 must be armed for that window.

Head-to-head: **GoAlert** (Apache-2.0, the best-of-class FOSS on-call
rotation/escalation service) loses — a whole separate service duplicating
escalation logic the dispatch core already owns, and its model is pager
rotations, not availability windows feeding geo dispatch. **Cal.com** is
appointment booking — wrong shape. **Grafana OnCall OSS** is archived —
dated, barred. One canonical implementation: his scheduler, composed.

### Routing: OpenStreetMap + Valhalla + PMTiles/MapLibre + Photon
- **Engine: Valhalla** — matrix ETA to rank interveners, isochrones for
  coverage zones, dynamic costing for foot/bike/car (interveners rolling
  up by bike is a real Vancouver mode). **OSRM** is the simpler pure-driving
  rival and loses on matrix/isochrone/multimodal.
- **Tiles: Protomaps PMTiles on Cloudflare R2 + MapLibre GL** — no tile
  server to run; fits the Cloudflare lean.
- **Geocoding: Photon**, self-hosted.
- Google Maps stays barred: proprietary, per-call pricing, and crisis
  location data flowing to Google.
- ODIN (the operator's own map/GPS estate work): the ODIN C2 console is a
  live GPS position map for Fourthwheel (web page + Cloudflare Worker),
  with an ODIN tactical map, a Shambhala fleet-ops feature list, the
  odin-coombs map atlas (Rust over his GIS crates), and `~/workspace/odin-map`
  (verified present). The reusable piece for Spotlight is the C2 console's
  live-position-on-Cloudflare shape — intervener tracking on the same
  Worker-based pattern, no new service. Head-to-head: **Traccar** is the
  best-of-class FOSS GPS tracker and loses here — a Java server with a
  hardware-tracker protocol zoo, aimed at vehicle fleets; Spotlight needs
  phone positions on the existing Cloudflare lean. Pattern adopted;
  code-level reuse pending inspection of the C2 console source. The routing
  verdict above stands regardless.
