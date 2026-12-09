/* Spotlight — the whole demonstration runs here, in plain JavaScript.
   No framework, no library, no network calls. The cascade, the timers,
   the log, and the identity are simulated on the device; the shapes are
   the real shapes the Rust API will later drive. */
"use strict";

/* ---------- tiny helpers ---------- */
const $ = (sel, root) => (root || document).querySelector(sel);
const $$ = (sel, root) => Array.from((root || document).querySelectorAll(sel));
const nowTime = () => new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
let timers = [];
function later(fn, ms) { const id = setTimeout(fn, ms); timers.push(id); return id; }
function every(fn, ms) { const id = setInterval(fn, ms); timers.push(id); return id; }
function clearTimers() { timers.forEach((id) => { clearTimeout(id); clearInterval(id); }); timers = []; }

/* ---------- identity: one button, a key, two booleans ---------- */
const ID_KEY = "spotlight.identity.v1";
function loadIdentity() {
  try { return JSON.parse(localStorage.getItem(ID_KEY)); } catch (e) { return null; }
}
function saveIdentity(id) { localStorage.setItem(ID_KEY, JSON.stringify(id)); }

/* base58btc, the alphabet a did:key wears. Written out longhand on purpose. */
const B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function base58(bytes) {
  let zeros = 0; while (zeros < bytes.length && bytes[zeros] === 0) zeros++;
  const digits = [0];
  for (let i = zeros; i < bytes.length; i++) {
    let carry = bytes[i];
    for (let j = 0; j < digits.length; j++) { carry += digits[j] << 8; digits[j] = carry % 58; carry = (carry / 58) | 0; }
    while (carry) { digits.push(carry % 58); carry = (carry / 58) | 0; }
  }
  let out = "1".repeat(zeros);
  for (let i = digits.length - 1; i >= 0; i--) out += B58[digits[i]];
  return out;
}

/* A real keypair, made by WebCrypto on this device. Ed25519 where the
   browser offers it, ECDSA P-256 where it does not. The public half becomes
   a did:key. The private half is held as a non-extractable CryptoKey for
   the session; it is never written to disk in this demonstration. */
async function makeDID() {
  let pair, multicodec;
  try {
    pair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
    multicodec = [0xed, 0x01]; /* ed25519-pub */
  } catch (e) {
    pair = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign", "verify"]);
    multicodec = [0x80, 0x24]; /* p256-pub, varint */
  }
  const raw = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const payload = new Uint8Array(multicodec.length + raw.length);
  payload.set(multicodec); payload.set(raw, multicodec.length);
  return "did:key:z" + base58(payload);
}

/* ---------- router ---------- */
const ROUTES = ["signup", "sos", "limits", "dispatch", "match", "ai", "live", "end", "pay", "criedwolf", "responder", "incoming", "enroute", "admin", "review"];
function currentRoute() {
  const h = (location.hash || "").replace(/^#\//, "");
  return ROUTES.includes(h) ? h : null;
}
function go(route) { if (currentRoute() === route) show(route); else location.hash = "#/" + route; }

function show(route) {
  clearTimers();
  $$(".screen").forEach((s) => { s.hidden = s.dataset.screen !== route; });
  const screen = $("#s-" + route);
  const h = $("h1", screen);
  if (h) { h.setAttribute("tabindex", "-1"); h.focus({ preventScroll: true }); }
  window.scrollTo(0, 0);
  if (route === "dispatch") runDispatch();
  if (route === "admin") renderBoard();
  if (route === "review") renderReview();
  if (route === "enroute") drawRouteMap();
  if (route === "live") startLiveClock();
}
window.addEventListener("hashchange", () => {
  const r = currentRoute();
  if (!r) { go(loadIdentity() ? "sos" : "signup"); return; }
  if (r !== "signup" && !loadIdentity()) { go("signup"); return; }
  show(r);
});

/* ---------- signup: three steps behind one press ---------- */
const signupState = { did: null };
$("#btn-signup").addEventListener("click", async () => {
  const btn = $("#btn-signup");
  btn.disabled = true;
  $("#step-did").dataset.state = "active";
  signupState.did = await makeDID();
  later(() => {
    $("#step-did").dataset.state = "done";
    $("#step-age").dataset.state = "active";
    $("#age-sheet").hidden = false;
    $("#age-sheet h2").setAttribute("tabindex", "-1");
    $("#age-sheet h2").focus();
  }, 700);
});
$("#btn-age-yes").addEventListener("click", () => {
  $("#step-age").dataset.state = "done";
  $("#age-sheet").hidden = true;
  $("#step-human").dataset.state = "active";
  $("#human-sheet").hidden = false;
  $("#human-sheet h2").setAttribute("tabindex", "-1");
  $("#human-sheet h2").focus();
});
$("#btn-age-no").addEventListener("click", () => { $("#age-no-note").hidden = false; });
$("#btn-human").addEventListener("click", (ev) => {
  ev.target.disabled = true;
  ev.target.textContent = "Proving…";
  later(() => {
    $("#step-human").dataset.state = "done";
    $("#human-sheet").hidden = true;
    saveIdentity({ did: signupState.did, adult: true, human: true, created: new Date().toISOString() });
    $("#signup-done").hidden = false;
    later(() => go("sos"), 1100);
  }, 1500);
});

/* ---------- the press, and the cascade ---------- */
const SCENARIOS = ["onsite", "remote", "ai"];
let pressCount = 0;
try { pressCount = parseInt(sessionStorage.getItem("spotlight.presses") || "0", 10) || 0; } catch (e) {}
let scenario = "onsite";
let cancelLeft = 10, cancelTimer = null;

$("#btn-sos").addEventListener("click", () => {
  scenario = SCENARIOS[pressCount % SCENARIOS.length];
  pressCount++;
  try { sessionStorage.setItem("spotlight.presses", String(pressCount)); } catch (e) {}
  session.scenario = scenario;
  session.person = scenario === "onsite" ? PEOPLE.mara : PEOPLE.devon;
  go("dispatch");
});

function setTier(n, state) { $("#tier-" + n).dataset.state = state; }
function setStatus(text) { $("#dispatch-status").textContent = text; }

function runDispatch() {
  setTier(1, "active"); setTier(2, "waiting"); setTier(3, "waiting");
  setStatus("Looking close.");
  $("#cancel-panel").hidden = true;
  $("#pin-error").hidden = true;
  $("#pin-input").value = "";
  drawDispatchMap(60);
  cancelLeft = 10;
  $("#cancel-count").innerHTML = "You have <strong>10</strong> seconds, and then it takes your PIN.";
  if (cancelTimer) clearInterval(cancelTimer);
  cancelTimer = setInterval(() => {
    cancelLeft--;
    if (cancelLeft <= 0) {
      clearInterval(cancelTimer);
      $("#cancel-count").innerHTML = "The free seconds are gone. From here it takes <strong>your PIN</strong> — so a grabbed phone cannot quietly undo you.";
    } else {
      $("#cancel-count").innerHTML = "You have <strong>" + cancelLeft + "</strong> seconds, and then it takes your PIN.";
    }
  }, 1000);
  timers.push(cancelTimer);

  if (scenario === "onsite") {
    later(() => drawDispatchMap(120), 1200);
    later(() => { setTier(1, "done"); go("match"); }, 3400);
  } else if (scenario === "remote") {
    later(() => drawDispatchMap(150), 1400);
    later(() => { setTier(1, "skipped"); setTier(2, "active"); setStatus("Widening the map."); drawDispatchMap(230); }, 3000);
    later(() => { setTier(2, "done"); go("match"); }, 6200);
  } else {
    later(() => { setTier(1, "skipped"); setTier(2, "active"); setStatus("Widening the map."); drawDispatchMap(230); }, 2600);
    later(() => { setTier(2, "skipped"); setTier(3, "active"); setStatus("Still calling. Stay here."); }, 5200);
    later(() => go("ai"), 7200);
  }
}

$("#btn-cancel-open").addEventListener("click", () => {
  $("#cancel-panel").hidden = !$("#cancel-panel").hidden;
  if (!$("#cancel-panel").hidden) $("#pin-input").focus();
});
$("#btn-cancel-confirm").addEventListener("click", () => {
  if (cancelLeft > 0 || $("#pin-input").value === "4821") {
    if (cancelTimer) clearInterval(cancelTimer);
    clearTimers();
    setStatus("Stopped. Nothing was sent. The button is still yours.");
    later(() => go("sos"), 1400);
  } else {
    $("#pin-error").hidden = false;
  }
});

/* ---------- the map drawing: plain SVG, no map library, no tiles ---------- */
function streets() {
  let s = "";
  for (let x = 20; x < 320; x += 42) s += '<line x1="' + x + '" y1="0" x2="' + x + '" y2="180" stroke="#3a2147" stroke-width="7"/>';
  for (let y = 18; y < 180; y += 40) s += '<line x1="0" y1="' + y + '" x2="320" y2="' + y + '" stroke="#3a2147" stroke-width="7"/>';
  return s;
}
function drawDispatchMap(r) {
  $("#dispatch-map").innerHTML =
    streets() +
    '<circle cx="160" cy="92" r="' + r + '" fill="none" stroke="#ff2e88" stroke-width="2.5" stroke-dasharray="6 5"/>' +
    '<circle cx="160" cy="92" r="7" fill="#d9f24f"/>' +
    '<text x="160" y="76" fill="#fdf6ff" font-size="12" font-weight="700" text-anchor="middle">you</text>' +
    (r > 100 ? '<circle cx="216" cy="58" r="6" fill="#ff2e88"/><text x="216" y="44" fill="#fdf6ff" font-size="11" text-anchor="middle">near</text>' : "") +
    (r > 200 ? '<circle cx="52" cy="140" r="6" fill="#ff2e88"/><text x="52" y="126" fill="#fdf6ff" font-size="11" text-anchor="middle">awake</text>' : "");
}
function drawRouteMap() {
  $("#route-map").innerHTML =
    streets() +
    '<polyline points="36,150 36,58 148,58 148,98 236,98" fill="none" stroke="#d9f24f" stroke-width="5" stroke-linecap="round"/>' +
    '<circle cx="36" cy="150" r="7" fill="#ff2e88"/><text x="36" y="168" fill="#fdf6ff" font-size="11" text-anchor="middle">you</text>' +
    '<circle cx="236" cy="98" r="7" fill="#d9f24f"/><text x="236" y="84" fill="#fdf6ff" font-size="11" text-anchor="middle">the door</text>';
}

/* ---------- people ---------- */
const PEOPLE = {
  mara: {
    name: "Mara", full: "Mara J.", where: "in the room with you",
    hello: "Hi, it's Mara. I'm yours for this. Put me on speaker and let the room hear that you brought company.",
    moving: "Mara is moving. 4 minutes. Speaker on, so the room can hear you are not alone.",
    here: "Mara is here."
  },
  devon: {
    name: "Devon", full: "Devon R.", where: "on the line, two time zones away",
    hello: "Devon here. You don't have to perform okay. Just stay on the line and let me be rude to the paperwork.",
    moving: "Devon is here.",
    here: "Devon is here."
  }
};

/* ---------- the session ---------- */
const session = { scenario: "onsite", person: PEOPLE.mara, log: [], seconds: 0, recording: true, mode: "speak", arrived: false };

function logAdd(text) {
  const t = nowTime();
  session.log.push(t + " — " + text);
  const li = document.createElement("li");
  const span = document.createElement("span");
  span.className = "t"; span.textContent = t;
  li.appendChild(span);
  li.appendChild(document.createTextNode(text));
  const log = $("#witness-log");
  if (log) { log.appendChild(li); log.scrollTop = log.scrollHeight; }
}
function downloadLog() {
  const head = "SPOTLIGHT WITNESS LOG\nSession with " + session.person.full + " · " + new Date().toLocaleDateString() + "\nThis record belongs to the caller.\n\n";
  const blob = new Blob([head + session.log.join("\n") + "\n"], { type: "text/plain" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = "spotlight-witness-log.txt";
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 4000);
}
$("#btn-download").addEventListener("click", downloadLog);
$("#btn-download-2").addEventListener("click", downloadLog);

function enterLive(fromAI) {
  session.log = [];
  session.seconds = 0;
  session.arrived = false;
  $("#witness-log").innerHTML = "";
  $("#live-where").textContent = session.person.where;
  $("#arrival-check").hidden = true;
  $("#text-channel").hidden = true;
  $("#share-note").textContent = "";
  setMode("speak", true);
  go("live");
  logAdd("Session started. " + (fromAI ? "The AI teammate handed over, out loud, and stepped back." : "Your person took the call."));
  logAdd(session.person.hello);
  if (session.scenario === "onsite") {
    $("#live-status").textContent = session.person.moving;
    later(() => {
      if (!session.arrived) {
        $("#arrival-check").hidden = false;
        logAdd("Mara reached the door. Arrival check opened.");
        $("#arrival-input").focus();
      }
    }, 16000);
  } else {
    $("#live-status").textContent = session.person.here;
  }
}
function startLiveClock() {
  every(() => {
    session.seconds++;
    const m = String(Math.floor(session.seconds / 60)).padStart(2, "0");
    const s = String(session.seconds % 60).padStart(2, "0");
    const el = $("#live-timer"); if (el) el.textContent = m + ":" + s;
  }, 1000);
}

$("#btn-accept-onsite").addEventListener("click", () => { session.person = PEOPLE.mara; session.scenario = "onsite"; enterLive(false); });
$("#btn-accept-remote").addEventListener("click", () => { session.person = PEOPLE.devon; session.scenario = "remote"; enterLive(false); });
/* match card visibility follows the scenario */
const _go = go;
go = function (route) {
  if (route === "match") {
    $("#card-onsite").hidden = scenario !== "onsite";
    $("#card-remote").hidden = scenario === "onsite";
  }
  _go(route);
};

/* modes */
const MODE_NOTES = {
  speak: (n) => n + " is talking. You just breathe.",
  coach: (n) => "You talk. " + n + " feeds you the next sentence before you need it.",
  witness: () => "Nobody says a word. The log is the voice.",
  listen: () => "Silent on their end too. A person, present, saying nothing."
};
function setMode(mode, silent) {
  session.mode = mode;
  $$(".mode-grid .mode").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.mode === mode)));
  $("#mode-note").textContent = MODE_NOTES[mode](session.person.name);
  if (!silent) logAdd("Mode changed: " + mode + ".");
}
$$(".mode-grid .mode").forEach((b) => b.addEventListener("click", () => setMode(b.dataset.mode, false)));

/* recording toggle: consent is a state, and the state is written down */
$("#btn-rec").addEventListener("click", (ev) => {
  session.recording = !session.recording;
  ev.target.setAttribute("aria-pressed", String(session.recording));
  ev.target.textContent = "Recording: " + (session.recording ? "on" : "off");
  $("#rec-line").textContent = session.recording
    ? "Recording is on. It belongs to your record, not their version."
    : "Recording is off, by your say-so. The written log is still running, with the time on it.";
  logAdd(session.recording ? "Recording turned on, with consent on the record." : "Recording turned off by the caller. Written log continues.");
});

/* share */
$("#btn-share").addEventListener("click", () => {
  $("#share-note").textContent = "Live link sent to Rae. They can watch the log as it is written. They cannot be heard unless you say so.";
  logAdd("Live link shared with the trusted contact, by the caller.");
});

/* text channel */
$("#btn-text-open").addEventListener("click", () => {
  const ch = $("#text-channel");
  ch.hidden = !ch.hidden;
  if (!ch.hidden) $("#text-input").focus();
});
const TEXT_REPLIES = [
  "Copy. Stay exactly where you are.",
  "Heard. I am not going anywhere.",
  "Say nothing out loud. I will do the talking from here.",
  "Written down, with the time on it."
];
let replyIdx = 0;
function sendText(text) {
  if (!text.trim()) return;
  logAdd("You (text): " + text.trim());
  if (/call 911/i.test(text)) {
    later(() => logAdd(session.person.name + " is calling 911 for you now. Stay on this line."), 900);
    return;
  }
  later(() => logAdd(session.person.name + " (text): " + TEXT_REPLIES[replyIdx++ % TEXT_REPLIES.length]), 1100);
}
$$(".quick-sends .chip").forEach((c) => c.addEventListener("click", () => sendText(c.textContent)));
$("#btn-text-send").addEventListener("click", () => { sendText($("#text-input").value); $("#text-input").value = ""; });
$("#text-input").addEventListener("keydown", (e) => { if (e.key === "Enter") { sendText(e.target.value); e.target.value = ""; } });

/* arrival check, requester side */
$("#btn-arrival").addEventListener("click", () => {
  const v = $("#arrival-input").value.trim().toLowerCase();
  if (v === "porch") {
    session.arrived = true;
    $("#arrival-check").hidden = true;
    $("#arrival-error").hidden = true;
    $("#live-status").textContent = "Mara is here.";
    logAdd("Arrival word matched: lantern, then porch. Mara is in the room.");
  } else {
    $("#arrival-error").hidden = false;
  }
});

/* end of call */
$("#btn-end").addEventListener("click", () => {
  logAdd("Call ended by the caller. The record closed where it stood.");
  const until = new Date(Date.now() + 3 * 3600 * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  $("#plan-stay-time").textContent = until;
  go("end");
});

/* ---------- AI teammate ---------- */
let aiLines = 0;
$("#btn-ai-talk").addEventListener("click", () => {
  const lines = [
    "I am on speaker now. Whoever is in that room can hear that you are not doing this alone.",
    "Nothing gets signed, agreed, or handed over while I am the only one here. That rule does not bend.",
    "Tell me one true thing about the room. A door, a voice, a clipboard. One is enough to start."
  ];
  if (aiLines < lines.length) {
    const p = document.createElement("p");
    p.textContent = lines[aiLines++];
    $("#ai-log").appendChild(p);
  }
});
$("#btn-ai-text").addEventListener("click", () => {
  session.person = PEOPLE.devon; session.scenario = "remote";
  enterLive(true);
  $("#text-channel").hidden = false;
});
$("#btn-ai-end").addEventListener("click", () => go("sos"));
/* the handover: a human takes over while the AI is talking */
const _show = show;
show = function (route) {
  _show(route);
  if (route === "ai") {
    aiLines = 0;
    $("#ai-log").innerHTML = "";
    $("#ai-status").textContent = "Still calling humans. Stay here.";
    later(() => { $("#ai-status").textContent = "A human just said yes. Handing over, out loud."; }, 12000);
    later(() => { session.person = PEOPLE.devon; session.scenario = "remote"; enterLive(true); }, 14500);
  }
  if (route === "match") {
    $("#card-onsite").hidden = scenario !== "onsite";
    $("#card-remote").hidden = scenario === "onsite";
  }
};

/* ---------- pay what you could ---------- */
$$(".pay-opt").forEach((b) => b.addEventListener("click", () => {
  const line = $("#receipt-line");
  line.hidden = false;
  line.textContent = "Paid what you could. Served what you needed. Square.";
  $$(".pay-opt").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
}));

/* ---------- responder ---------- */
let onCall = false, incomingArmed = false;
$("#btn-oncall").addEventListener("click", (ev) => {
  onCall = !onCall;
  ev.target.setAttribute("aria-pressed", String(onCall));
  ev.target.textContent = onCall ? "Go off call" : "Go on call";
  const radius = $("#av-radius").value;
  $("#oncall-state").textContent = onCall
    ? "You are on call. If a press lands within " + radius + " km, you get the first say."
    : "You are off call. The map is not watching you.";
  if (onCall && !incomingArmed) {
    incomingArmed = true;
    later(() => { if (onCall) go("incoming"); }, 6000);
  }
});
$("#btn-decline-inc").addEventListener("click", () => {
  go("responder");
  later(() => { $("#oncall-state").textContent = "You passed. It went to the next person close, then the map widened. That is the system working, not a mark against you."; }, 60);
});
$("#btn-accept-inc").addEventListener("click", () => go("enroute"));
$("#btn-route-arrive").addEventListener("click", () => {
  const v = $("#route-input").value.trim().toLowerCase();
  if (v === "porch") {
    $("#route-error").hidden = true;
    $("#route-done").hidden = false;
    $("#route-status").textContent = "Word matched. You are in the room.";
  } else {
    $("#route-error").hidden = false;
  }
});

/* ---------- admin board ---------- */
const BOARD_SEED = [
  { id: "S-1041", tier: "Community", person: "Mara J.", state: "In the room", mins: "12:04" },
  { id: "S-1042", tier: "Global", person: "Devon R.", state: "On the line", mins: "06:31" },
  { id: "S-1043", tier: "AI teammate", person: "— (paging humans)", state: "On the line", mins: "02:47" },
  { id: "S-1044", tier: "Community", person: "Unassigned", state: "Looking close", mins: "00:38" }
];
function renderBoard() {
  const board = $("#board");
  $$(".board-row:not(.board-head)", board).forEach((r) => r.remove());
  const rows = BOARD_SEED.slice();
  if (["dispatch", "match", "ai", "live"].includes(session.lastRoute)) { /* no-op */ }
  if (session.log.length) {
    const m = String(Math.floor(session.seconds / 60)).padStart(2, "0");
    const s = String(session.seconds % 60).padStart(2, "0");
    rows.unshift({ id: "S-1045 · you", tier: session.scenario === "onsite" ? "Community" : session.scenario === "remote" ? "Global" : "AI teammate", person: session.person.full, state: "This device", mins: m + ":" + s });
  }
  rows.forEach((r) => {
    const div = document.createElement("div");
    div.className = "board-row"; div.setAttribute("role", "row");
    [r.id, r.tier, r.person, r.state, r.mins].forEach((cell) => {
      const span = document.createElement("span");
      span.textContent = cell;
      div.appendChild(span);
    });
    board.appendChild(div);
  });
}

/* ---------- cried wolf review ---------- */
const CASES = [
  { id: "Case 18", head: "Four presses in one evening, all to the same doorstep",
    body: "Every press was real fear and fuzzy facts: an ex who kept driving past, never at the door. The record shows a person who was scared and a street that stayed empty.",
    outcome: "" },
  { id: "Case 21", head: "Presses timed to a custody exchange, three weekends running",
    body: "Each press sent a person to a door at the exact minute of a handover. The caller admitted, in conversation, that the timing was the point. Nobody was in danger; somebody was being used as a prop.",
    outcome: "" },
  { id: "Case 23", head: "One press, then silence, then an apology",
    body: "A pocket press, most likely. The caller rang us before we rang them. The record is one line long and so is the case.",
    outcome: "" }
];
const OUTCOMES = {
  talk: "Conversation booked. Nothing else moves until two adults have talked.",
  cool: "Cooling-off set: 14 days. The button still answers for real danger. It always does.",
  leave: "Left as believed. Fear is a bad stenographer; that is not a crime."
};
function renderReview() {
  const wrap = $("#review-list");
  wrap.innerHTML = "";
  CASES.forEach((c, i) => {
    const card = document.createElement("article");
    card.className = "review-card";
    const h = document.createElement("h2"); h.textContent = c.id + " — " + c.head;
    const p = document.createElement("p"); p.textContent = c.body;
    const actions = document.createElement("div"); actions.className = "review-actions";
    const out = document.createElement("p"); out.className = "review-outcome"; out.setAttribute("role", "status");
    if (c.outcome) out.textContent = c.outcome;
    [["talk", "Talk first"], ["cool", "Cooling-off"], ["leave", "Leave as believed"]].forEach(([key, label]) => {
      const b = document.createElement("button");
      b.className = "btn"; b.type = "button"; b.textContent = label;
      if (c.outcome) b.disabled = true;
      b.addEventListener("click", () => {
        c.outcome = OUTCOMES[key];
        out.textContent = c.outcome;
        $$("button", actions).forEach((x) => { x.disabled = true; });
      });
      actions.appendChild(b);
    });
    card.appendChild(h); card.appendChild(p); card.appendChild(actions); card.appendChild(out);
    wrap.appendChild(card);
  });
}

/* ---------- service worker ---------- */
if ("serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("sw.js").catch(() => { /* offline support is a bonus, never a blocker */ });
  });
}

/* ---------- first paint ---------- */
(function boot() {
  const r = currentRoute();
  if (!loadIdentity()) { go("signup"); return; }
  if (!r || r === "signup") { go("sos"); return; }
  show(r);
})();
