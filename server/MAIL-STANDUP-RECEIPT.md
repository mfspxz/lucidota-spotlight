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
