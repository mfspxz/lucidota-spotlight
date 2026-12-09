# LANE B REPORT — Spotlight PWA (complete window set)

Built: `web/` in `~/workspace/spotlight`. Framework-free vanilla HTML/CSS/JS, no build
step, runs from `python3 -m http.server`. Service worker caches the shell and images
on first load; the app is installable (manifest + icon) and works offline afterwards.
Copy source of record: `~/workspace/spotlight-stack/brand/BRAND-HIGH-SIGNAL.md`
(the deck). Anything not in the deck is flagged NEW COPY below.

## The windows, and where their words came from

0. **Signup — one button** (`#/signup`). One press (MAKE MY KEY) runs three steps,
   shown as they happen: (1) a DID is created on-device, (2) the 18+ grown-up check,
   (3) the one-human-one-key personhood sheet. Resulting state
   `{did, adult:true, human:true}` persists in `localStorage`; a returning device
   skips this window and lands on the button. No form fields, no email, no password,
   no name, no birthdate anywhere.
   NEW COPY (for review): the whole window. The deck has no signup copy. Written in
   the deck's voice: "One button. That is the whole form." / "A key is born on this
   phone, and it stays on this phone." / "Losing the phone loses the key, like a
   house key. That is the point."
1. **Ready / SOS** (`#/sos`). Deck verbatim: GET MY PERSON, "One press. No
   explaining first.", "We can see the map. You just stay with us." The plan card
   (cancel PIN 4821, door words lantern/porch, trusted contact) assembles facts the
   deck establishes across screens; the card's framing line "Your plan, already
   written" is NEW COPY. The duty-to-report limits (SPEC §4.8) sit one tap away on
   `#/limits`, reachable before any session: not-health-care, imminent harm, child
   protection duty in BC (under 19, any person), court order.
2. **Dispatch** (`#/dispatch`). Deck verbatim: the three ladder texts and the status
   words "Looking close." / "Widening the map." / "Still calling. Stay here." The
   ladder actually runs: tiers light, complete, or get skipped as the cascade falls
   through. Cancel window: 10-second free countdown, then the caller's own PIN is
   required — a grabbed phone cannot quietly undo the press. Successive presses
   rotate the demonstration through all three cascade outcomes (community, global,
   AI) so every tier can be seen.
3. **Match** (`#/match`). Both deck cards verbatim: Mara J. (portrait from
   `~/workspace/spotlight/assets/img/`, the roster portrait) and Devon R. (campaign
   arrival image from the brand folder).
4. **Live session** (`#/live`). Deck verbatim: status lines, the four control names
   (the deck names three plus "Text instead"; the fourth mode, "Listen silently,"
   comes from the brief's mode list), "This is being written down, with the time on
   it.", the recording line, the lantern/porch arrival check (the word is actually
   checked), the can't-talk channel with all seven quick sends and the placeholder
   verbatim. Safety toolkit: share-live (writes to the log, names the trusted
   contact), recording toggle with the consent state written into the log, tel:911.
   Witness log streams with timestamps and downloads as a text file.
5. **AI teammate** (`#/ai`). Deck rules applied: it says what it is, plainly, in the
   first screenful — not a person, cannot come to the door, not a therapist/lawyer/
   court witness, no AI is approved as treatment. It keeps paging humans on a timer
   and hands over to Devon mid-flow, out loud, and the handover is written into the
   witness log. The AI's spoken lines are NEW COPY in the deck's voice.
6. **End of call** (`#/end`). Deck safety plan verbatim in structure; the
   "stays available until" time is computed (+3h) instead of the deck's fixed 21:40,
   everything else word-for-word, closing line included. Victory campaign image.
7. **Pay what you could** (`#/pay`). Deck verbatim, all of it, including the four
   buttons and the receipt line. No amounts, no meter, no price appears anywhere in
   the app. Reachable only after a session ends.
8. **Cried Wolf explainer** (`#/criedwolf`). Deck verbatim, complete.
9. **Responder: go on call** (`#/responder`). Availability (in person / on the line /
   radius), a real toggle with state text. Persona framing from the deck's five
   lines. The operational microcopy ("Declining costs nothing. Silence costs the
   caller time, so we count it.") is NEW COPY in voice.
10. **Responder: incoming + en route** (`#/incoming`, `#/enroute`). Going on call
    arms a simulated incoming request after ~6 seconds. Accept leads to the en-route
    window with the drawn route and the arrival-word exchange from the responder's
    side: they type what the caller said back; only "porch" opens the door.
    Request-summary copy is NEW COPY in voice.
11. **Admin board** (`#/admin`). Live sessions table; the user's own session, when
    one exists, appears at the top with its real tier, person, and elapsed time.
    Seed rows for the other three concurrent sessions are demonstration data and
    labelled as the board's ordinary contents, not as the user's.
12. **Cried Wolf review queue** (`#/review`). Three cases; the actions are the
    deck's ladder — talk first, cooling-off, leave as believed — and the outcome
    lines state the deck's rule back: a cooling-off never closes the button to real
    danger. Case narratives are NEW COPY in voice.

The 911/988 strip is fixed at the bottom of every screen, deck wording verbatim,
tel: links live. It is never decorated, per the deck's rule.

## FOSS audit — head-to-heads

The PWA ships zero third-party code. Every file in `web/` was written for this
repo. No framework, no CDN call, no webfont, no analytics, no tracker. Audit notes
per major front-end choice:

- **Framework-free vanilla vs React (the strongest rival).** React wins on
  component tooling and hiring familiarity. Ours wins here: the whole app is one
  HTML file, one stylesheet, one script — auditable in an evening by the lawyer,
  the funder, or the next maintainer; it loads from cache with no signal; there is
  no dependency tree to rot or to be supply-chained. For thirteen screens whose
  hardest job is a timer and a log, a framework is machinery in search of a
  measurement.
- **Icons: one hand-drawn inline SVG vs an icon font / icon library (Font Awesome
  is the rival).** A library brings hundreds of glyphs and a licence file; we
  needed exactly one mark. One SVG, ours, no licence surface.
- **Fonts: system stack vs a hosted display font (Google Fonts is the rival).**
  Hosted fonts cost a network call, a third party in the request path of a crisis
  app, and an offline hole. The system stack (Avenir/Segoe/system-ui) is already on
  every device the mission cares about, including cheap ones.
- **Maps: hand-drawn SVG vs a tile library** — see the maps note below.
- **State: localStorage + in-page state vs a state library.** The identity is three
  values; the session is one object. Anything more is ceremony.

## Maps / location surfaces

Two windows show a location visual (dispatch, en route). **Neither embeds Google
Maps, and neither uses MapLibre GL JS.** The visuals are hand-drawn SVG — a street
grid, a "you" dot, a widening dashed circle on dispatch (it grows as the cascade
widens: that is the location story this product tells), and a route polyline en
route. Why not vendored MapLibre: it is FOSS and vendoring was permitted, but it is
~800 KB of library to render what is, in this window, a diagram — and tile-based
maps break the offline guarantee unless tiles are also vendored. The diagram keeps
the promise (works in a stairwell with no signal) and stays honest: it shows
relationship and distance, not a surveyed street map. When the Rust API wires real
geocoding, a tile surface can be revisited with a measurement in hand.

## Signup crypto — what is real, what is simulated

- **Real:** the keypair is genuinely generated on-device by WebCrypto
  (`Ed25519` where the browser offers it, ECDSA P-256 fallback), the public key is
  genuinely encoded as a `did:key` (multicodec prefix + base58btc, implemented in
  `app.js`), and the identity state genuinely persists in `localStorage` and gates
  the app. The 18+ step genuinely produces only a boolean — there is no birthdate
  field anywhere in the code to leak.
- **Simulated, labelled:** the personhood scan is acted out (a timed sheet in the
  World ID shape: prove, keep the receipt, discard the evidence) — no World ID
  protocol runs. The private key is held as a session CryptoKey and is not
  persisted; a production build needs an encrypted on-device key store, which is a
  Rust/API-side decision, not a front-end one. The cancel PIN (4821) and door words
  (lantern/porch) are demonstration values shown openly in the user's plan card.

## Accessibility checks performed (target: WCAG 2.2 AA, SPEC §4.5)

- Contrast computed for every text/background pair used: ink #1d1023 on paper
  #fffafc ≈ 15.9:1; white on pop #b3005f ≈ 5.9:1; chartreuse #d9f24f on night
  #160a1e ≈ 12.4:1; night text #fdf6ff on night ≈ 14.8:1; white on danger #a1121f
  ≈ 7.6:1. All pass AA for normal text.
- Every control is a native button/input/select/link — full keyboard operation with
  no scripting; visible focus rings (3px, #005fcc on light, #ffd23f on dark) via
  `:focus-visible`.
- Touch targets: primary actions 56–64px tall; the SOS and signup buttons are
  ~184px. Quick-send chips 48px.
- Screen changes move focus to the new screen's heading; dispatch status, live
  mode notes, share confirmations, and review outcomes are `aria-live` regions;
  the witness log is an `aria-live` ordered list.
- State is never carried by colour alone: ladder tiers pair the dot with text and
  a ✓ / — glyph; recording state is a labelled toggle with `aria-pressed`.
- `prefers-reduced-motion` disables the screen-arrival animation and the pulse.
- All images carry written alt text; both SVG maps carry `role="img"` with a
  plain-language label.
- One action per screen holds throughout the requester flow; the emergency strip
  is a real `<footer>` with live tel: links, reachable by keyboard on every screen.
- Not performed: a screen-reader pass (no AT available in this environment) and a
  device pass on low-end hardware. Both are named here as gaps, not implied done.

## Simulated vs wired

Simulated (in-browser, by design — this is the demonstrable front end): the
cascade and its timers, matching, the session clock, intervenor replies, the
arrival timers, the incoming request, the admin board's other sessions, payments
(the choice is recorded in the UI; no processor is touched), and the personhood
scan. Wired for real: routing, identity creation and persistence, the witness log
and its download, recording/share state, the PIN and door-word checks, the review
queue actions, the service worker cache, and the manifest. The Rust API replaces
the simulated half without changing a screen.

## Run receipt

`RUN-RECEIPT.txt` beside this report: every file in `web/` served by
`python3 -m http.server` with HTTP 200, including root. `node --check` passes on
`app.js` and `sw.js`.
