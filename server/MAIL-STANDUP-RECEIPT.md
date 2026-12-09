# Spotlight Mail Standup — Receipt (Cloudflare, cutecity.cc)

Completed 2026-12-09 via the Cloudflare API (connector `execute`). Zone
`cutecity.cc` (id e20c4e7b38be982059e9f06ec807d93e), account
243aabef9144fd3b8dd334cb19319e75.

## What was already in place (verified, not redone)
- D1 database `spotlight-mail` (uuid 26641e69-0c85-4209-a89a-1e8f919882fd),
  table `messages(id, from_addr, to_addr, subject, date, raw)`.
- Worker script `spotlight-mail` deployed: its `email()` handler stores the
  raw message into D1 (binding `MAIL`); `fetch()` returns a liveness string.
- Email Routing enabled on the zone, but status `misconfigured` (MX at Google).

## Rules — why the earlier create failed, and final state
The earlier rule-create for help@cutecity.cc failed with HTTP 409, code 2020
"Invalid rule operation" because the three Spotlight literal rules **already
existed** (created by a prior partial attempt); a duplicate create is
rejected. No force was needed. Final verified rule set (all enabled, all
action `{type:"worker", value:["spotlight-mail"]}`):

| Rule | Matcher | Action |
|---|---|---|
| spotlight-help | literal to = help@cutecity.cc | worker spotlight-mail |
| spotlight-hello | literal to = hello@cutecity.cc | worker spotlight-mail |
| spotlight-abuse | literal to = abuse@cutecity.cc | worker spotlight-mail |
| spotlight-catch-all | all | worker spotlight-mail |

The catch-all already existed as a disabled `drop` rule; it was updated in
place (PUT …/email/routing/rules/catch_all) to the worker action and enabled.

Pre-existing rules left untouched (literal rules beat the catch-all, so
these addresses do NOT land in the Spotlight mailbox): `info@cutecity.cc`
→ worker `cutecity-email-forwarder`; `admin@cutecity.cc` and
`zack@cutecity.cc` → forward to maroonedpilot@gmail.com. If mail is to be
fully off Google, those two forwards are the remaining Google touchpoint —
they predate this standup and were out of its scope.

## DNS — before / after
The prescribed `POST /zones/{zid}/email/routing/dns` (and `/enable`) both
returned HTTP 422, code 2007 "Invalid Input: must be a subdomains of
cutecity.cc" — those endpoints only add routing DNS for subdomains; the apex
was already enabled. The apex fix was therefore applied directly through the
DNS records API:

Before (MX, all Google):
- aspmx.l.google.com (pri 1), alt1.aspmx.l.google.com (5),
  alt2.aspmx.l.google.com (5), alt3.aspmx.l.google.com (10),
  alt4.aspmx.l.google.com (10)
- SPF TXT: `v=spf1 include:_spf.mx.cloudflare.net include:_spf.google.com ~all`

After (verified by read-back):
- MX route1.mx.cloudflare.net (pri 71), route2.mx.cloudflare.net (pri 46),
  route3.mx.cloudflare.net (pri 36) — no Google MX remains.
  (First attempt used `route.mx.cloudflare.net` pri 86; Cloudflare's own
  config check flagged it `mx.foreign` and named route1 pri 71 as missing —
  corrected to the exact expected set.)
- SPF TXT: `v=spf1 include:_spf.mx.cloudflare.net ~all`
- A Cloudflare DKIM TXT (`cf2024-1._domainkey.cutecity.cc`) was already
  present and is unchanged.

## Routing status
`GET /zones/{zid}/email/routing` → enabled: true, **status: "unlocked",
errors: []**. "Unlocked" is Cloudflare's healthy state when the DNS records
are correct but managed via API rather than locked by the setup wizard
("misconfigured" was the prior broken state). New inbound mail for
cutecity.cc now delivers to Cloudflare, not Google. Existing mail already
sitting in the Google mailbox is untouched — only new delivery moved.

## What this mailbox can and cannot do today
CAN:
- Receive mail at help@, hello@, abuse@, and any other unmatched
  @cutecity.cc address (catch-all) and store the full raw message in D1.
- Be read by querying the `messages` table in D1 through the Cloudflare
  API (no mail client / webmail exists yet).

CANNOT (yet):
- Send to arbitrary recipients. On this plan the Workers `send_email`
  binding only delivers to verified destination addresses; there is no
  general outbound SMTP from Cloudflare Email Routing.
- Be read in a mail app — no IMAP/JMAP/webmail front end is stood up.

The recorded endgame for full send/receive mail is a self-hosted Stalwart
server (see DECISIONS.md); this Cloudflare standup is the free, working
inbound store until then.

## Addendum — 2026-12-09, operator order
admin@cutecity.cc and zack@cutecity.cc rules moved from forwarding to
maroonedpilot@gmail.com to the `spotlight-mail` Worker (actions verified by
read-back; rules renamed accordingly). No rule on the zone forwards to Gmail
anymore. (A pre-existing `info@` rule points at a separate estate worker,
`cutecity-email-forwarder` — untouched, not part of this standup.)

## Brevo sending — prep (2026-12-09)

Outbound sending for admin@cutecity.cc will go through Brevo (free tier);
the account itself is being created by the operator. Everything preparable
before the API key exists is done:

- **SPF** updated: `v=spf1 include:_spf.mx.cloudflare.net include:spf.brevo.com ~all`
  (Cloudflare routing + Brevo both authorized senders).
- **DMARC** added: `_dmarc.cutecity.cc` → `v=DMARC1; p=none; rua=mailto:abuse@cutecity.cc`
  (monitor-only to start; tighten after sending is proven).
- **Send seam deployed** on the `spotlight-mail` Worker (2026-12-09T08:23Z):
  `POST /send` with header `x-send-key`, JSON body `{to, subject, text, html?}`;
  sender fixed as admin@cutecity.cc ("Spotlight"). The Worker calls Brevo's
  HTTP API (`POST https://api.brevo.com/v3/smtp/email`, `api-key` header) —
  chosen over SMTP relay on port 2525 because Workers have no clean SMTP
  client; the HTTP API is a single POST and returns a messageId. Until both
  secrets exist the endpoint answers 503
  `{"error":"sending not configured: secrets pending"}`; wrong key → 403;
  Brevo errors are returned verbatim (502 with the upstream body).
  The inbound `email()` handler is unchanged — raw mail still lands in D1.
- **HTTP reachability UNVERIFIED:** the Worker's workers.dev subdomain is
  disabled, so the 503 seam proof could not be exercised over HTTP. An
  attempt to enable the subdomain route timed out awaiting approval and was
  not performed. Enabling `spotlight-mail.cutecity.workers.dev` (or adding a
  custom route) is required before the seam can be called; the endpoint is
  key-gated once secrets are set and inert (503) until then.

### Pending, in order
1. Operator finishes Brevo account creation (admin@cutecity.cc).
2. Brevo API key arrives via secure entry → set Worker secrets
   `BREVO_API_KEY` and a freshly generated `MAIL_SEND_KEY`
   (PUT /accounts/{acct}/workers/scripts/spotlight-mail/secrets).
3. DKIM records added from the exact values Brevo issues for cutecity.cc —
   never invented, copied from Brevo's domain-authentication screen.
4. Enable the workers.dev route (or custom route) and exercise the seam:
   POST /send → Brevo messageId → delivery evidence recorded in the
   closure matrix. Only then is "sending live" a proven claim.

### Honesty note — reading mail in a client
Once wired, a mail client (e.g. FairEmail) can SEND as admin@cutecity.cc
through Brevo's SMTP relay. READING this mailbox in a client still needs an
IMAP layer — a bridge or the Stalwart endgame — which does not exist yet.
Today the mailbox is read via D1 queries through the Cloudflare API.

### Route enabled + seam proof — 2026-12-09
workers.dev route for `spotlight-mail` enabled (operator-approved;
spotlight-mail.cutecity.workers.dev). Seam proof: POST /send with no key
returned HTTP 503 {"error":"sending not configured: secrets pending"} —
exactly as designed. The endpoint is live and correctly refusing until
BREVO_API_KEY + MAIL_SEND_KEY secrets are set.

### Brevo key wired + first test send — 2026-12-09
Operator supplied the Brevo API key in chat (single-use; stored only as the
Worker secret BREVO_API_KEY, never in files or git). MAIL_SEND_KEY generated
and set as a Worker secret; the key itself lives at
~/workspace/keys/spotlight-mail/send-key (0600).
Test send POST /send -> Brevo 201 + messageId. Brevo's event log then shows
the send REJECTED, verbatim: "Sending has been rejected because the sender
you used admin@cutecity.cc is not valid. Validate your sender or
authenticate your domain." The API key is send-scoped only (sender/account
endpoints return permission_denied), so validation is a dashboard step for
the operator: validate admin@cutecity.cc as a sender (confirmation mail
lands in this mailbox) or authenticate the domain (preferred — also yields
the DKIM records to add to Cloudflare DNS). Wiring is complete; delivery is
gated on that one Brevo-side validation.
