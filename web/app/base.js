export const $ = id => document.getElementById(id);
export const make = (tag, text = "", className = "") => Object.assign(document.createElement(tag), { textContent: text, className });
export const button = (text, act, className = "") => Object.assign(make("button", text, className), { type: "button", onclick: act });
const load = (name, other) => { try { return JSON.parse(localStorage.getItem(name)) ?? other; } catch { return other; } };
const keep = (name, value) => { try { localStorage.setItem(name, JSON.stringify(value)); } catch { /* private window: nothing is kept */ } };

export const MOST_TABS = 5;
export const MOST_PAST = 24;
const MOST_HISTORY = 200;
export const STILL = matchMedia("(prefers-reduced-motion: reduce)");
export const narrow = () => innerWidth < 704;

const fresh = {
  key: [...crypto.getRandomValues(new Uint8Array(16))].map(n => n.toString(16).padStart(2, "0")).join(""),
  tabs: [], on: 0, past: [], places: {}, language: "", spoken: "", size: 0, speed: 1, volume: 1, lights: true, night: false, ear: true, met: false,
};
export const memory = { ...fresh, ...load("kitabolo", {}) };
export const mine = load("kitabolo-mine", []);
export const history = load("kitabolo-history", []);
export const saveHistory = () => keep("kitabolo-history", history);
export const log = entry => { history.push(entry); history.splice(0, history.length - MOST_HISTORY); saveHistory(); };
export const clearHistory = () => { history.length = 0; saveHistory(); };
export const state = { view: "home", labels: {}, languages: [], cards: [], chat: [], request: "", page: null, original: false, asking: null, done: null };
export const remember = () => { keep("kitabolo", memory); keep("kitabolo-mine", mine); };
remember();

export const t = name => state.labels[name] || "";
export const mood = name => { document.body.dataset.mood = name; if (name !== "listening") level(0); };
export const level = value => document.body.style.setProperty("--level", value.toFixed(2));
export const tabNow = () => memory.tabs[memory.on];
export const nap = time => new Promise(done => setTimeout(done, time));

export class Trouble extends Error {
  constructor(code, text) { super(t(code) || text); this.code = code; }
}

export async function call(url, options = {}) {
  let reply;
  try {
    reply = await fetch(url, { ...options, headers: { ...options.headers, "x-reader": memory.key } });
  } catch (error) {
    if (error.name === "AbortError") throw error;
    throw new Trouble("offline", "The server cannot be reached.");
  }
  if (reply.ok) return reply;
  const body = await reply.json().catch(() => ({}));
  throw new Trouble(body.code || "trouble", body.error);
}
export const get = async url => (await call(url)).json();
export const send = async (url, body) => (await call(url, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })).json();
