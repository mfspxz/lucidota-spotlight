# Workers AI — First LIVE Calls Receipt (Verification Lane D)

Date: 2026-12-09 (UTC). Account: 243aabef9144fd3b8dd334cb19319e75.
Route: Cloudflare connector `execute` → `cloudflare.request()` against the
account REST API. Latencies were measured inside the connector's JS runtime
(`Date.now()` around each request) — they are API round-trip times from the
connector's execution environment, not from a phone and not from the Rust
backend. Every call below was a real API call; nothing here is simulated.

## 1. Catalogue — what this account actually serves

`GET /accounts/{id}/ai/models/search` — catalogue total: **344 models**.

- **The backend's pinned model id does NOT exist in this catalogue.** There
  is no `@cf/qwen/qwen3-30b-a3b-instruct`. The complete Qwen list is:
  `@cf/qwen/qwen3.8-27b` (chat), `@cf/qwen/qwen2.5-coder-32b-instruct`
  (coder), `@cf/qwen/qwen3-embedding-0.6b` (embedding).
  → The Qwen3-class mid-tier actually served is **`@cf/qwen/qwen3.8-27b`**
  (27B). All mid-tier calls below ran on it.
- **No Kimi model exists in this account's catalogue** (search "kimi": zero
  results).
- Frontier models present: **`@cf/zai-org/glm-5.3`**,
  `@cf/deepseek-ai/deepseek-v4.1-flash-1017`, `@cf/openai/gpt-oss-120b`,
  `@cf/meta/llama-3.3-70b-instruct-fp8-fast`. The frontier comparison call
  ran on GLM-5.3.

## 2. First live call — mid-tier (Task 2)

`POST /accounts/{id}/ai/run/@cf/qwen/qwen3.8-27b`, `max_tokens: 128`,
prompt (verbatim): "You are the AI teammate holding the line for a person
in crisis until a human intervenor joins. Say one calm sentence."

- Response `created`: 2026-12-09T07:23:49Z · **success: true** · errors: []
- **Latency: 3,875 ms** (total, non-streamed)
- Visible content (first ~100 chars): `"\n\nYou're not alone, and I'll stay
  here with you until a human intervenor can join."`
- Usage: prompt 77 · completion 125 · **total 202 tokens · 39.51 neurons**
- Note: the response also carried a separate `reasoning` field (the model's
  chain-of-thought) alongside the visible content — reasoning tokens are
  part of the completion cost on this model.

## 3. TTFT mini-test — 10 sequential calls, same prompt/model (Task 3)

Batch 1 started 2026-12-09T07:25:08Z; batches 2a/2b/2c started 07:31:06Z /
07:31:28Z / 07:31:43Z. All 10 succeeded; no errors, no rate limiting.

| Call | Latency (ms) | Total tokens | Neurons |
|---|---|---|---|
| 1 | 2,180 | 172 | 30.79 |
| 2 | 2,542 | 187 | 35.15 |
| 3 | **16,416** | 183 | 33.99 |
| 4 | 2,814 | 205 | 40.39 |
| 5 | 2,577 | 184 | 34.28 |
| 6 | 2,447 | 179 | 32.82 |
| 7 | 2,475 | 186 | 34.86 |
| 8 | 2,947 | 205 | 40.39 |
| 9 | 1,722 | 149 | 24.10 |
| 10 | 2,524 | 178 | 32.53 |

- **Min 1,722 ms · Median 2,533 ms · Max 16,416 ms** (mean ≈ 3,864 ms).
  Excluding the single outlier (call 3), every call landed between
  1,722 and 2,947 ms. The outlier's cause is UNKNOWN — one sample;
  cold start and capacity queueing are both consistent with it.
- **TTFT was NOT measured and is not claimed.** The non-streamed response
  returns whole; its shape exposes no time-to-first-token. Streaming
  (`stream: true`) was not exercised through this connector. TTFT remains
  UNKNOWN.
- Content was captured only for the first call (§2); the mini-test
  recorded timing/usage per call, not response text.
- Disclosure: one earlier 5-call batch attempt was terminated at the tool
  layer after ~237 s and returned no results. Those calls are NOT counted
  above; whether any of them executed server-side is UNKNOWN.

## 4. Frontier comparison — GLM-5.3 (Task 4)

`POST /accounts/{id}/ai/run/@cf/zai-org/glm-5.3`, same prompt,
`max_tokens: 128`, started 2026-12-09T07:32:28Z.

- **success: true** · errors: [] · **Latency: 1,875 ms**
- Usage: prompt 37 · completion 128 · **total 165 tokens · 55.91 neurons**
- **Visible content was EMPTY (`""`).** Completion tokens hit the 128 cap
  exactly and no sentence was emitted within that budget. (The extraction
  captured the content field only; whether the tokens went to a reasoning
  channel was not captured for this call and is not asserted.)
- Rate limiting: **none observed.** This was a single frontier call; the
  researched 20 RPM/account frontier cap was never approached (12 AI calls
  total across ~9 minutes, 11 of them mid-tier). The cap itself remains
  UNVERIFIED by this lane.

## 5. Verdict — Tier 3 live loop

**Now PROVEN (by these calls):**
- The Workers AI route works end-to-end: catalogue, run endpoint, usage
  accounting (tokens + neurons) all live on this account.
- The mid-tier live-loop model exists and answers the Tier-3 holding
  prompt correctly and calmly — under a corrected id:
  `@cf/qwen/qwen3.8-27b`, not the spec's assumed Qwen3-30B id.
- Typical total latency for a ~150–205-token reply is ~2.5 s median
  (n=10, one 16.4 s outlier). Per-call cost ≈ 24–40 neurons.
- Frontier GLM-5.3 is reachable and fast on the clock (1,875 ms) — but at
  a 128-token cap it returned no visible content, so small token budgets
  are unsafe for it.

**Still UNKNOWN:**
- Time-to-first-token and streaming behaviour — the deciding numbers for
  a voice loop — unmeasured; the connector calls here were non-streamed.
- Whether ~2.5 s full-response latency fits a phone-call turn-taking
  budget. For a text/teammate channel it is comfortably fine; for live
  voice it is NOT proven, and the 16.4 s outlier would be a dead-air
  failure on a call if it recurred mid-conversation.
- Latency under concurrent load, and the 20 RPM frontier cap (never
  approached).
- The backend has not yet made these calls itself — this lane proves the
  provider route from the connector, not the Rust adapter end-to-end.
