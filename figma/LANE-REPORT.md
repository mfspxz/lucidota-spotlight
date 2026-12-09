# Lane C Report — Spotlight in Figma

**Figma file:** "Spotlight — Brand & Screens"
**URL:** https://www.figma.com/design/BgM3jEiG8ZmxpSsBgmWT2h
**File key:** `BgM3jEiG8ZmxpSsBgmWT2h`
**Account:** Hector Gonsalvez (maroonedpilot@gmail.com), plan "Hector Gonsalvez's team" (Starter), via `/opt/hatch/bin/figma` (official Figma MCP server), following `/opt/hatch/connectors/figma/CONNECTOR.md` and Figma's own guides (`figma-create-new-file`, `figma-use`, `figma-generate-design`, `figma-generate-library`) fetched via `get_figma_skill` before the calls that require them.

**Verification:** the finished file was read back through the connector (read-only `use_figma` inventory of all pages, components, screen frames, and image fills) and screenshotted with `get_screenshot`. All node names and IDs below are as the connector returned them. One visual defect pass remains unapplied — see "Known defects" — because the account hit Figma's Starter-plan MCP call limit mid-lane.

---

## Page 1 — Brand (page id `0:1`)

Top-level: **Brand Board** (`1:12`, frame, warm cream ground).

- **Title block** — eyebrow "SPOTLIGHT — CRISIS INTERVENTION DISPATCH" (hot coral), headline "Your corner, on speed dial." (Nunito Black 84, Forest Ink), sub-line covering the cascade and pay-what-you-could.
- **Palette** — six swatch cards, each a colour chip + name + hex + role:
  - Forest Ink `#0B2921` — base / primary surface
  - Forest Deep `#061D16` — deep base / live screen
  - Warm Cream `#FAF4E8` — surface / page ground
  - Hot Coral — POP `#FF5A48` — the one ostentatious accent
  - Soft Sage `#A8BFAF` — calm secondary
  - Paper `#FFFFFF` — cards / contrast
- **Type direction** — "TYPE — NUNITO": specimen headline "Big, confident headlines. Nothing whispered." (Nunito Black 40) plus the ramp note (Black headlines, ExtraBold labels, SemiBold/Medium body).
- **Campaign imagery** — all three generated editorial photos uploaded through `upload_assets` and placed as IMAGE fills (FILL scale mode) on labelled frames; file names are captioned under each frame:
  - **Campaign / Joy After Cry — Solo** (`1:58`) ← `media-generation-spotlight-joy-after-cry-solo-0-c97e0cef-a305-4633-9577-3699a30d7581.webp`, imageHash `7a3603dabef4ae7c5f90bc1aee92d73afa5dfc5d`
  - **Campaign / Joy After Cry — Duo** (`1:61`) ← `media-generation-spotlight-joy-after-cry-duo-0-add43022-00e1-4b6c-890a-8ed77bcc8e84.webp`, imageHash `6e433f5e2f8809bdc0caf07bcd0e1f18e11d7ceb`
  - **Campaign / Intervenor Arrival** (`1:64`) ← `media-generation-spotlight-intervenor-arrival-0-34bd0a80-99aa-442c-a5a9-a12336ab986d.webp`, imageHash `23328cdaabf2866944ec6d7aff19619c4d17863e`
- **Tokens** — variable collection **Spotlight Tokens** (`VariableCollectionId:1:4`), mode "Default", seven colour variables with explicit scopes: `color/forest-ink` (`VariableID:1:5`), `color/forest-deep` (`1:6`), `color/cream` (`1:7`), `color/coral-pop` (`1:8`), `color/sage` (`1:9`), `color/paper` (`1:10`), `color/ink-text` (`1:11`).

## Page 2 — Screens (page id `1:2`)

Five frames, each verified at exactly **390×844** after a sizing fix (below). Screens are built from editable layers and instances of the Components-page components — no flattened screenshots.

1. **Screen / SOS — Ready** (`1:106`, Forest Ink ground) — eyebrow "SPOTLIGHT"; headline **"One press. No explaining first."**; instance of **SOS Button** at 300×300; explainer line; instance of **Safety Strip** at the foot.
2. **Screen / Dispatch Ladder** (`1:121`, cream ground) — eyebrow "DISPATCHING"; headline **"Somebody is already putting their coat on."**; instance of **Tier Ladder**; "Cancel Window" card with the 10-second cancel copy and four PIN boxes.
3. **Screen / Match Card** (`1:149`, cream ground) — eyebrow "MATCHED"; headline **"Your corner, on speed dial."**; instance of **Intervenor Match Card**; "WHEN SHE ARRIVES" arrival-PIN note on Forest Ink; instance of **Safety Strip**.
4. **Screen / Live Session** (`1:174`, Forest Deep ground) — live header (avatar, "Maya R. — on your side", coral LIVE chip); mode chips SPEAK FOR ME / SILENT / COACH ME; **Witness Log** card with four timestamped entries; can't-talk text field ("Type here instead of talking…"); instance of **Safety Strip**.
5. **Screen / End of Call + Pay What You Could** (`1:204`, cream ground) — "SESSION CLOSED"; headline "You did it. It's handled."; session summary card (tier reached, 18 minutes, witness record, safety plan); Forest Ink pay panel "Pay what you could." with $0 / $10 / $25 / CUSTOM chips; **Cried Wolf Clause** card carrying **"Belief is the door policy. Honesty is how you stay in the club."**

All four verbatim copy lines from the brief appear, each on its assigned screen.

## Page 3 — Components (page id `1:3`)

Four real Figma components (type `COMPONENT`, each with a `description` set):

- **SOS Button** (`1:67`) — 320×320, coral disc, "SOS" (Nunito Black 76) + "ONE PRESS".
- **Intervenor Match Card** (`1:72`) — avatar, "Maya R.", "Intervenor · Verified", "0.8 km away · about 4 minutes out", chips ON THEIR WAY / SPEAKS FOR YOU.
- **Tier Ladder** (`1:84`) — three rows: Tier 1 — Community ("Someone nearby rolls up in person", coral status dot), Tier 2 — Global ("Any human, anywhere, on the line"), Tier 3 — AI teammate ("Answers now, keeps paging humans").
- **Safety Strip** (`1:100`) — Forest Ink bar: "In danger right now?", coral CALL 911 pill, cream 988 pill.

Instances of all four are placed across the Screens page (SOS Button and Safety Strip on screen 1, Tier Ladder on screen 2, Match Card and Safety Strip on screen 3, Safety Strip on screen 4).

---

## Operations used (exact)

- `figma status` — confirmed connected, listed reviewed tools.
- `figma list-tools` — live schemas for all 30 tools.
- `call-tool whoami` — resolved the single plan key `team::1690978772516854037`.
- `call-tool get_figma_skill` — `skill://figma/figma-create-new-file/SKILL.md`, `skill://figma/figma-use/SKILL.md`, `skill://figma/figma-generate-design/SKILL.md`, `skill://figma/figma-generate-library/SKILL.md` (the guides the tool descriptions mandate).
- `call-tool create_new_file` — fileName "Spotlight — Brand & Screens", editorType "design" → file key above.
- `call-tool use_figma` (skillNames `resource:figma-use,resource:figma-generate-design,resource:figma-generate-library` on mutating calls) — read-only font/page inspection (Nunito confirmed available in all needed styles); page creation/rename + token variables; Brand page build; Components build; Screens builds (two calls); screen-height fix; Brand fill/sizing fix; final read-only verification inventory.
- `call-tool upload_assets` — count 3, `nodeIds` targeting the three campaign frames, then raw-byte POSTs to the returned submit URLs.
- `call-tool get_screenshot` — Brand Board, SOS — Ready, Live Session, End of Call + Pay What You Could (downloaded and visually inspected).

## What the connector could NOT do / honest limitations

- **Starter-plan MCP call limit reached.** The final `use_figma` call of the lane returned: "You've reached the Figma MCP tool call limit on the Starter plan." The account's seat is "View" on a Starter plan, yet file creation and all edits above succeeded; the cap is on MCP call volume, and it stopped the lane at the last cosmetic fix (below). Nothing else is pending behind it.
- **Known defects left by the cap (cosmetic, precisely located, fix scripted but unapplied):** on **Screen / Live Session** (`1:174`), the auto-layout containers named `Live Header` and `Mode Chips` still carry the Plugin API's default white fill, so they render as white bars and the header's cream text is low-contrast against them; on **Screen / End of Call + Pay What You Could** (`1:204`), the container named `Amount Chips` has the same white bar behind the amount chips. On the Brand page, the **Chip / Warm Cream** rectangle has no outline, so the swatch is near-invisible against the cream board. The one-call fix (clear `fills` on those three containers; add a 1.5px Forest Ink stroke to the cream chip) was written and submitted but rejected by the rate limit before executing. Everything else in the screenshots inspected (Brand Board, SOS, End of Call content) renders as designed.
- **Dispatch Ladder and Match Card screens were verified structurally, not visually** — the read-back confirms names, 390×844 size, and instance placement, but their `get_screenshot` downloads failed in this lane (one CLI output parse failure), and the rate limit prevented a retry.
- **Upload quirk:** `upload_assets`' preferred multipart/form-data POST failed for all three files ("Unsupported content type: application/octet-stream" — the local curl does not know a WebP MIME type). Raw-byte POSTs with `Content-Type: image/webp` to the same single-use URLs succeeded. Figma transcoded the uploads: the responses report `contentType: image/png` with larger byte sizes than the source WebPs. The frames therefore hold PNG data derived from the WebP originals, not the original bytes.
- **Screen heights initially shrank** (755/760/696/511/729) because enabling auto-layout set the frames to hug content after the initial `resize(390, 844)`. Fixed by setting `primaryAxisSizingMode`/`counterAxisSizingMode` to `FIXED` and re-resizing; read-back confirms all five at exactly 390×844.
- **Not used, by design:** `generate_figma_design` (the web-capture path) — there is no running web app to capture in this lane, and the brief asked for natively built frames; the screens are editable layers and component instances throughout. No Code Connect, shaders, or generative plugins were in scope.

---

## Head-to-head: Figma vs Penpot (the design-tool layer itself)

**Figma (the operator's named choice).** Proprietary, cloud-hosted. Strengths on evidence from this lane: a mature official MCP server with a deep, reviewed tool surface (30 tools here — file creation, Plugin-API canvas writes, asset upload, screenshots, design-system search), an OAuth connection that was already live on this account before the lane started, and the Plugin API's auto-layout/component model, which let four components be instanced across five screens in a handful of calls. Weakness on evidence from this lane, not from a brochure: the Starter plan's MCP call allowance is small enough to stop a single focused build mid-flight — it did exactly that, one cosmetic fix short of done — and the account's seat tier gates volume regardless of the work's merit. Work lives on Figma's servers under Figma's terms.

**Penpot (best-of-class FOSS rival).** Open source (MPL-2.0), self-hostable, no per-seat pricing and no vendor call cap — the file, the server, and the API budget would all be the operator's. Its component and layout model covers the same deliverable shape as this file, and it has an API/plugin ecosystem, though its MCP/agent tooling is younger and thinner than Figma's official server, and there is no Penpot connector in this workspace today: standing it up means self-hosting plus building or vetting an integration before the first screen exists. For a one-file brand-and-screens deliverable, that setup cost lands entirely before any design does.

**Why the operator's choice stands for this build — recorded, not relitigated.** Two reasons, both his. First, the explicit order: he named Figma (and Figma Weave) for this design work, and the tool layer follows the order, not the lane's preference. Second, the login path: his Google sign-in is the key to his whole design stack — it is what connected Magic Patterns (his Spotlight project, "On-Demand Intervention Network," already lives there) and it is what made the Figma connection a `whoami` call instead of a procurement. The honest cost of the choice is also on the record above: a Starter-plan allowance that ran out one fix early. If the design programme grows past occasional files, the two live options are upgrading the Figma plan or revisiting a self-hosted Penpot with a real connector — that decision is the operator's, and this lane does not pre-make it.

---

## ADDENDUM — Lane E retry, 2026-12-09

A retry lane re-attempted the one pending cosmetic fix specified above, unchanged and with no other edits in scope:

- Clear `fills` on the `Live Header` and `Mode Chips` containers inside **Screen / Live Session** (`1:174`) and on the `Amount Chips` container inside **Screen / End of Call + Pay What You Could** (`1:204`).
- Add a 1.5px Forest Ink (`#0B2921`) stroke to the **Chip / Warm Cream** rectangle on the Brand page.

**Result: NOT applied — the Starter-plan MCP call limit still blocks the file-content tools.** The single `use_figma` write call carrying the fix was rejected before executing, with this error returned verbatim:

> "You've reached the Figma MCP tool call limit on the Starter plan. Upgrade your plan for more tool calls: https://www.figma.com/files/team/1690978772516854037/all-projects?upgrade=mcp_rate_limit_paywall Use the whoami tool for more plan details. Learn more: https://developers.figma.com/docs/figma-mcp-server/rate-limits-access/"

The two nice-to-have `get_screenshot` retries for **Screen / Dispatch Ladder** (`1:121`) and **Screen / Match Card** (`1:149`) were attempted afterwards and returned the identical error verbatim, so those two screens remain verified structurally only. Connector-level calls that do not touch file content (`figma status`, `figma list-tools`, `get_figma_skill` for the mandated `figma-use` and `figma-generate-design` guides) still answered normally during this retry; only the file-content tools (`use_figma`, `get_screenshot`) are capped.

**What remains:** exactly the same three-container fill clear and the one swatch-chip stroke listed above — nothing else. Because the write was rejected before execution (the same failure mode as the original lane's final call), no partial change landed and no read-back verification was possible. The fix can be applied as-is in one `use_figma` call whenever the account's MCP allowance resets or the plan is upgraded; no re-scoping or new design decisions are needed.
