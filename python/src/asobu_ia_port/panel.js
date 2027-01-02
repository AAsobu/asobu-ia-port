// Put into the page of a panel by `panel.rs`. It talks with the chat's program, which passes the calls on to the
// app. What it promises to the page: it shows only what the app says, a click that got no answer is told and
// never repeated by itself, and nothing here can give a yes.
(() => {
"use strict";
const setup = /*SETUP*/null;
const SHOWN = setup.shown, CAN = setup.can;
// For an answer, in milliseconds. Long, because the chat's program may be asking the person.
const PATIENCE = 60000;
// How often to look whether the person has answered, and for how long.
const ASKED_EVERY = 3000, ASKED_FOR = 600000;

// ---- Messages with the chat's program

const open = new Map();
let last = 0;
// To `*`, because the page does not know the address of the program that shows it.
const post = (m) => window.parent.postMessage({ jsonrpc: "2.0", ...m }, "*");
// `late` gets the answer if it comes after this gave up.
function request(method, params, late) {
  return new Promise((ok, fail) => {
    const id = ++last;
    const w = { ok, fail };
    w.timer = setTimeout(() => {
      if (late) w.ok = late; else open.delete(id);
      w.fail = () => {};
      fail(new Error("There was no answer."));
    }, PATIENCE);
    open.set(id, w);
    post({ id, method, params });
  });
}
// It can say anything, so it is only text, and not too long.
function says(what) {
  const letters = [...String(what).replace(/\s+/g, " ").trim()];
  const text = `${letters.slice(0, 300).join("")}${letters.length > 300 ? "…" : ""}`;
  return Object.assign(new Error(text ? `The chat says: ${text}` : "The chat gives no reason."), { from: "chat", says: text });
}
// The answers of the app always have `ok`. Without it, it is the chat's program that answers, for example
// because it did not let the call through. There is no code for that, only its words: whether it was done is not known.
function from_app(r) {
  const s = r && r.structuredContent;
  if (s && typeof s.ok === "boolean") return s;
  const texts = r && Array.isArray(r.content) ? r.content.filter((c) => c && typeof c.text === "string") : [];
  throw says(texts.map((c) => c.text).join(" "));
}
// What the person can do about it. `so`: what that means for what they see.
function unanswered(e, so) {
  const chat = e.from === "chat";
  const message = chat
    ? `The chat answered in place of the app, so ${so}. If it asks for permission, answer it there. If it does not let this through, ask the assistant for it in writing. ${e.message}`
    : `The app did not answer, so ${so}. ${e.message}`;
  return { code: "no_answer", message, ...(chat && { from: "chat", says: e.says }) };
}
async function tool(action, args, late) {
  const again = late && ((r) => { try { late(from_app(r)); } catch { /* Still not the app. */ } });
  return from_app(await request("tools/call", { name: `panel_${action}`, arguments: args }, again));
}

// ---- What the page is told

let told = { data() {}, state() {}, done() {}, undone() {} }, started = false, ended = false;
// `prior`: what it was read with before `show`, until the app answers.
let input = {}, prior = null, rev = null, fresh = null, known = null, outdated = false, dirty = false, reading = false, running = false, pressed = false, held = false;
// Goes up with each change that the app answered: what was being read before it is old.
let epoch = 0;
let problem = null, waiting = [];
const queue = [], timers = new Map();
// Calls that were not done, or nobody knows, and that the page still shows as done.
const undone = [];
const busy = () => running || queue.length > 0;
function tell() {
  if (!ended) told.state({ busy: busy() || timers.size > 0, reading, waiting: waiting.map((w) => ({ ...w })), problem });
}
// New data waits while the person is doing something: it would change under their finger.
function deliver() {
  if (pressed || held || busy() || timers.size || ended) return;
  if (undone.length) told.undone(undone.splice(0));
  if (!fresh) return;
  const a = fresh;
  fresh = null;
  known = a;
  outdated = false;
  rev = a.revision ?? null;
  told.data(a.data);
}
async function read() {
  if (ended) return;
  if (reading || busy()) { dirty = true; return; }
  reading = true;
  dirty = false;
  tell();
  const before = epoch;
  let worked = false;
  try {
    const a = await tool(SHOWN, input);
    if (before !== epoch) dirty = true;
    else if (a.ok) { fresh = a; prior = null; worked = true; told.done({ action: SHOWN, args: input }); }
    else {
      problem = { code: a.error.code, action: SHOWN, message: a.error.message, repeat: null };
      // What is seen goes on being what was read before.
      if (prior) { input = prior; prior = null; fresh ??= known; }
    }
  } catch (e) {
    every(0);
    // Something else was asked for meanwhile, and that one is still to be tried.
    if (before !== epoch) dirty = true;
    else {
      if (prior) { input = prior; prior = null; }
      fresh ??= known;
      problem ??= { ...unanswered(e, "what you see may be old"), action: SHOWN, repeat: null };
    }
  }
  if (worked && problem && problem.action === SHOWN) problem = null;
  reading = false;
  deliver();
  tell();
  if (dirty) read();
}

// ---- Calls, one at a time

const same = (a, b) => a.action === b.action && JSON.stringify(a.args) === JSON.stringify(b.args);
const no = (code, message) => ({ ok: false, code, message });
// The page may be showing what the person wanted, such as where a slider was left. If it was not done, it gets
// what the app said last once more. Not if something was done since: it would be shown as not done until the next
// reading.
function back() { if (!outdated) fresh ??= known; }
// What was still to be sent was for what the person was seeing, and that is no longer so.
function drop() {
  for (const t of timers.values()) {
    clearTimeout(t.timer);
    undone.push(t);
  }
  timers.clear();
  undone.push(...queue);
  for (const i of queue.splice(0)) i.done(no("not_sent", "It was not sent, because the one before it did not work."));
}
async function run() {
  if (running) return;
  running = true;
  tell();
  while (queue.length && !ended) {
    const item = queue.shift();
    const r = await one(item);
    if (!r.ok) undone.push(item);
    item.done(r);
  }
  running = false;
  deliver();
  tell();
  if (dirty) read();
}
async function one(item) {
  const { action } = item;
  if (!item.sent) {
    item.sent = { ...item.args };
    if (CAN[action]) {
      // The same number if it is repeated, so that the app does not do it twice.
      item.sent.click_id = item.click;
      if (setup.revision && rev !== null) item.sent[setup.revision] = rev;
    }
  }
  try {
    return settle(item, await tool(action, item.sent, (a) => {
      // It came after all.
      if (problem && problem.item === item.click) problem = null;
      settle(item, a);
      if (!busy()) read();
      tell();
    }));
  } catch (e) {
    drop();
    back();
    dirty = true;
    const what = unanswered(e, "this may not be done");
    problem = { ...what, action, item: item.click, repeat: () => {
      if (!problem || problem.item !== item.click) return;
      problem = null;
      item.done = () => {};
      queue.push(item);
      run();
    } };
    return no("no_answer", what.message);
  }
}
function settle(item, a) {
  const { action } = item;
  if (a.ok) {
    if (CAN[action]) {
      problem = null;
      forget(item);
      // What was read before this, and is not shown yet, is old.
      epoch++;
      fresh = null;
      outdated = true;
      dirty = true;
      rev = a.revision ?? null;
      told.done({ action, args: item.args });
    }
    return { ok: true, data: a.data };
  }
  const { code, message } = a.error;
  back();
  if (code === "needs_person") {
    forget(item);
    asked.push({ action, args: item.args });
    failures = 0;
    look_until = performance.now() + ASKED_FOR;
    look();
    return no(code, message);
  }
  if (CAN[action]) { epoch++; dirty = true; }
  if (code === "revision_changed") drop();
  problem = { code, action, message, repeat: null };
  // Without a window or console, the place is the chat, if the app lets the person say yes there.
  if (code === "window_closed") problem.where = setup.chat ? "chat" : "closed";
  return no(code, message);
}
function check(action) {
  if (!started) throw new Error("Call iaPort.start first.");
  if (!Object.hasOwn(CAN, action)) throw new Error(`This panel cannot use "${action}". Name it with Panel::can.`);
}
function put(action, args, key, done) {
  const click = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
  queue.push({ action, args: { ...args }, key, click, done });
  run();
}
function call(action, args = {}) {
  check(action);
  // What was moved before goes before.
  for (const t of [...timers.values()]) {
    clearTimeout(t.timer);
    t.send();
  }
  return new Promise((done) => put(action, args, null, done));
}
// For what moves: only the last value of each `key` is sent, once it has been still for a moment.
function later(key, action, args = {}, ms = 300) {
  check(action);
  const old = timers.get(key);
  if (old) clearTimeout(old.timer);
  const send = () => {
    timers.delete(key);
    const old = queue.find((i) => i.key === key && !i.sent);
    if (old) Object.assign(old, { action, args: { ...args } });
    else put(action, args, key, () => {});
  };
  timers.set(key, { action, args, send, timer: setTimeout(send, ms) });
  tell();
}

// ---- What waits for the person. They answer in the app, or in the chat; never here.

// Each call that was told to wait for a yes. The app does not say which request is whose, only which action.
const asked = [];
// Requests whose yes was already followed by the calls.
const tried = new Set();
let looking = false, look_timer = 0, look_until = 0, failures = 0;
function forget(item) {
  const at = asked.findIndex((w) => same(w, item));
  if (at >= 0) asked.splice(at, 1);
}
function forget_all(action) {
  for (let i = asked.length; i--;) if (asked[i].action === action) asked.splice(i, 1);
}
async function look() {
  clearTimeout(look_timer);
  if (looking || ended || !setup.asks) return;
  looking = true;
  // One that is added while this looks is not in the answer.
  const before = [...asked];
  try {
    const a = await tool("asked", {});
    if (!a.ok) throw new Error(a.error.code);
    failures = 0;
    follow(a.data.requests, before);
  } catch {
    failures++;
  }
  looking = false;
  if (!asked.length && !waiting.length) return tell();
  if (failures < 3 && performance.now() < look_until) look_timer = setTimeout(look, ASKED_EVERY);
  else {
    // It does not look any more, so it must not say that it waits.
    if (asked.length) problem = { code: "not_known", action: asked[0].action, message: "This page does not know whether you have answered. Once you have, press again.", repeat: null };
    asked.length = 0;
    waiting = [];
  }
  tell();
}
function follow(requests, before) {
  waiting = requests.filter((r) => r.answer === "pending" && Object.hasOwn(CAN, r.action)).map((r) => ({ action: r.action, where: "app" }));
  for (const action of new Set(before.map((w) => w.action))) {
    const calls = before.filter((w) => w.action === action && asked.includes(w));
    const about = requests.filter((r) => r.action === action);
    const yes = about.filter((r) => r.answer === "accepted" && !tried.has(r.id));
    if (!calls.length) continue;
    if (yes.length) {
      // The yes is for one exact call, which has to arrive again. The app does that one, and the others only go
      // back to waiting.
      for (const r of yes) tried.add(r.id);
      forget_all(action);
      for (const c of calls) put(action, c.args, null, () => {});
    } else if (!about.some((r) => r.answer === "pending")) {
      forget_all(action);
      const said_no = about.some((r) => r.answer === "rejected");
      // If it is not there, it ran out, or somebody else used that yes: only the app knows what was done.
      problem = said_no ? { code: "rejected_by_person", action, message: "The person said no, and it was not done.", repeat: null }
        : { code: "stale_request", action, message: "That request is over. Look at how things are now, and press again if it is still needed.", repeat: null };
      read();
    }
  }
}

// ---- Reading every so often. Off unless the page turns it on: the chat's program may ask for each reading.

let every_timer = 0, in_view = true;
function every(seconds) {
  clearInterval(every_timer);
  every_timer = 0;
  if (seconds > 0) every_timer = setInterval(() => {
    // Not where nobody looks: a chat can keep many old panels.
    if (!document.hidden && in_view && !busy() && !timers.size && !pressed && !held) read();
  }, Math.max(1, seconds) * 1000);
}
function refresh() {
  problem = null;
  look_until = performance.now() + ASKED_FOR;
  failures = 0;
  read();
  look();
}

// Reads with other arguments, such as another period. Those not named stay as they were.
function show(args = {}) {
  check(SHOWN);
  prior ??= input;
  input = { ...input, ...args };
  epoch++;
  fresh = null;
  refresh();
}

// ---- The life of the page

function dress(context) {
  const c = context || {}, root = document.documentElement;
  if (c.theme === "light" || c.theme === "dark") {
    root.style.colorScheme = c.theme;
    root.dataset.theme = c.theme;
  }
  for (const [k, v] of Object.entries((c.styles && c.styles.variables) || {})) {
    if (k.startsWith("--") && typeof v === "string") root.style.setProperty(k, v);
  }
}
window.addEventListener("message", (e) => {
  const m = e.data;
  if (e.source !== window.parent || !m || m.jsonrpc !== "2.0") return;
  if (m.method === undefined) {
    const w = open.get(m.id);
    if (!w) return;
    open.delete(m.id);
    clearTimeout(w.timer);
    if (m.error) w.fail(says(m.error.message || m.error.code || "")); else w.ok(m.result);
  } else if (m.id !== undefined) {
    if (m.method === "ui/resource-teardown") {
      ended = true;
      every(0);
      clearTimeout(look_timer);
    }
    if (m.method === "ping" || m.method === "ui/resource-teardown") post({ id: m.id, result: {} });
    else post({ id: m.id, error: { code: -32601, message: "Unknown method." } });
  } else if (m.method === "ui/notifications/tool-input") {
    // The same arguments that the assistant used to show it.
    const now = (m.params && m.params.arguments) || {};
    const other = JSON.stringify(now) !== JSON.stringify(input);
    input = now;
    // They came after it had read without them.
    if (other && began) { epoch++; fresh = null; refresh(); }
  } else if (m.method === "ui/notifications/tool-result") {
    // What the chat hands over can be old: it may load this page again and give it the first answer. So it is
    // only a sign that it is time to read.
    first();
  } else if (m.method === "ui/notifications/host-context-changed") dress(m.params);
});
const press = (yes) => () => {
  pressed = yes;
  // After the click that comes with it.
  if (!yes) setTimeout(deliver, 0);
};
addEventListener("pointerdown", press(true), true);
for (const e of ["pointerup", "pointercancel"]) addEventListener(e, press(false), true);
// The list of a select can take the end of the press with it.
addEventListener("change", (e) => { if (e.target instanceof HTMLSelectElement) press(false)(); }, true);
// Only of the window: something inside loses the focus just when something else is being pressed.
addEventListener("blur", (e) => { if (e.target === window) press(false)(); });

let began = false, first = () => {};
function start(on = {}) {
  if (started) throw new Error("iaPort.start was already called.");
  started = true;
  told = { ...told, ...on };
  reading = true;
  tell();
  request("ui/initialize", {
    protocolVersion: "2026-01-26",
    appInfo: { name: setup.name, version: setup.version },
    appCapabilities: {},
  }).then((r) => {
    dress(r && r.hostContext);
    first = () => {
      first = () => {};
      began = true;
      reading = false;
      refresh();
    };
    post({ method: "ui/notifications/initialized", params: {} });
    // If nothing comes from the chat, it reads anyway.
    setTimeout(() => first(), 1000);
    new ResizeObserver(() => {
      const d = document.documentElement;
      post({ method: "ui/notifications/size-changed", params: { width: d.scrollWidth, height: Math.ceil(document.body.getBoundingClientRect().height) } });
    }).observe(document.body);
    new IntersectionObserver((l) => { in_view = l[l.length - 1].isIntersecting; }).observe(document.body);
  }).catch((e) => {
    reading = false;
    problem = { code: "no_answer", action: SHOWN, message: `The panel could not start. ${e.message}`, repeat: null };
    tell();
  });
}
window.iaPort = Object.freeze({ start, call, later, show, refresh, every, readOnly: setup.readOnly,
  // For the library's own page of parts, which also gives `done` and `undone` to `start`. `hold` keeps new data waiting while
  // something is open or being dragged.
  parts: { shown: SHOWN, parts: setup.parts, words: setup.words, hold(yes) { held = yes; if (!yes) setTimeout(deliver, 0); } } });
})();
