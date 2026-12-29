import { longDay, unit } from "./locale.js";

export const $ = id => document.getElementById(id);
export const make = (tag, text = "", className = "") => Object.assign(document.createElement(tag), { textContent: text, className });
export const button = (text, act, className = "") => Object.assign(make("button", text, className), { type: "button", onclick: act });
export const nap = time => new Promise(done => setTimeout(done, time));
export const still = matchMedia("(prefers-reduced-motion: reduce)");
export const between = (low, value, high) => Math.min(high, Math.max(low, value));
export const plainly = text => ` ${(text.toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu) ?? []).join(" ")} `;

const load = (name, other) => { try { return JSON.parse(localStorage.getItem(name)) ?? other; } catch { return other; } };
let full = () => {};
export const onFull = act => { full = act; };
const STORE = "kitabolo";
export const MOST = { shelf: 120, searches: 60, lines: 2000, marks: 500, notes: 500, history: 100 };

// What this browser remembers. `key` is the reader's key to their own books.
export const memory = {
  key: [...crypto.getRandomValues(new Uint8Array(16))].map(n => n.toString(16).padStart(2, "0")).join(""),
  language: "", spoken: "", speed: 1, volume: 1, letters: 0, lights: true, paper: "book", day: "book", suited: true, follow: "both", rustle: true, opens: "", ear: true, met: false, free: false,
  taste: { likes: [], avoids: [] },
  shelf: [], searches: [], lines: [], marks: [], notes: [], history: [],
};
const kept = load(STORE, {});
for (const name of Object.keys(memory)) if (name in kept) memory[name] = kept[name];
// White was the first paper before books had looks of their own, so it was hardly ever a choice.
if (!kept.suited) for (const name of ["paper", "day"]) if (memory[name] === "white") memory[name] = "book";
export function remember() {
  for (const name of ["shelf", "searches"]) memory[name].splice(MOST[name]);
  for (const name of ["lines", "marks", "notes", "history"]) memory[name].splice(0, memory[name].length - MOST[name]);
  try { localStorage.setItem(STORE, JSON.stringify(memory)); } catch { const act = full; full = () => {}; act(); }
}
// An earlier version of the page kept these.
export function forgetOld() { try { for (const old of ["kitabolo-history", "kitabolo-mine"]) localStorage.removeItem(old); } catch { /* storage is not allowed here */ } }

// Another tab writes the same store. What is open here keeps its own object, because its place is written into it.
addEventListener("storage", e => {
  if (e.key !== STORE || !e.newValue) return;
  const told = JSON.parse(e.newValue), join = (list, same, newer) => list.map(item => {
    const mine = memory[list === told.shelf ? "shelf" : "searches"].find(one => same(one, item));
    return !mine ? item : newer(item, mine) ? Object.assign(mine, item) : mine;
  });
  memory.shelf = join(told.shelf, (one, other) => one.first === other.first, (item, mine) => item.when > mine.when);
  memory.searches = join(told.searches, (one, other) => one.when === other.when, (item, mine) => item.found.length > mine.found.length);
  for (const name of ["lines", "marks", "notes", "history", "taste"]) if (told[name]) memory[name] = told[name];
  dispatchEvent(new Event("notes"));
});

const body = document.body;
export const state = { labels: {}, languages: [], hello: null, greeting: null, asking: null, dressed: null, examples: [] };
export const reading = () => body.dataset.view === "read";
export const isArticle = () => body.dataset.kind === "article";
export const own = () => body.dataset.mode === "own";
export const held = () => own() && !isArticle();

// Small on a phone held close, larger on a big monitor further away, so that a line keeps a comfortable number of words.
export const letterSize = () => (innerWidth <= 760 ? 17 : innerWidth >= 1500 && innerHeight >= 950 ? 21 : 19) + memory.letters * (memory.letters < 0 ? 1.5 : 2);
export const t = (name, values = {}) => (state.labels[name] ?? "").replace(/\{(\w+)\}/g, (_, key) => values[key] ?? "");
// Text is measured only with its own letters, or the place in it would move once they arrive.
export const lettersFor = block => Promise.race([Promise.all([document.fonts.load("19px Page, Anek", block.paras.join(" ").slice(0, 2000)).catch(() => {}), state.dressed]), nap(LETTERS_TIME)]);
export const minutes = n => unit(Math.max(1, Math.round(n)), "minute");

export class Trouble extends Error {
  constructor(code, text) { super(t(code) || text || t("trouble")); this.code = code; }
}
let paid = () => {};
export const onPaid = act => { paid = act; };
export const paidNow = () => paid();
export const SPENT = ["used", "network", "session"];
const PATIENCE = 90_000, LETTERS_TIME = 3000;
export const patience = (time = PATIENCE) => AbortSignal.timeout?.(time);
const COSTS = /^\/api\/(ask|hear|note|introduce|speak|more|bring|article|answer|taste|library|page\/\d+\/(translate|part|read|contents|sketch|look))/;
export async function call(url, options = {}) {
  let reply;
  try { reply = await fetch(url, { ...options, headers: { ...options.headers, "x-reader": memory.key } }); }
  catch (error) {
    if (error.name === "AbortError") throw error;
    if (error.name === "TimeoutError") throw new Trouble("busy", "The server took too long.");
    throw new Trouble("offline", "The server cannot be reached.");
  }
  if (COSTS.test(url)) paid();
  if (reply.ok) return reply;
  const told = await reply.json().catch(() => ({}));
  throw new Trouble(told.code || "trouble", told.error);
}
export const get = async (url, signal) => (await call(url, { signal })).json();
// An upload may take as long as it needs, but an answer that never comes is given up.
export const send = async (url, data) => (await call(url, { signal: patience(), method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(data) })).json();

const GLIDE = "cubic-bezier(.3,.75,.2,1)";
export function fly(el, from, time = 620) {
  const to = el.getBoundingClientRect();
  if (still.matches || !from?.width || !to.width) return;
  el.animate([{ transformOrigin: "0 0", transform: `translate(${from.left - to.left}px,${from.top - to.top}px) scale(${from.height / to.height})` }, { transformOrigin: "0 0", transform: "none" }], { duration: time, easing: GLIDE });
}
const DAY = 86_400_000;
export function dayOf(when) {
  const days = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(when).setHours(0, 0, 0, 0)) / DAY);
  return [t("today"), t("yesterday")][days] ?? longDay(when);
}
export function grow(change) {
  const dock = $("dock"), before = dock.offsetWidth;
  change();
  const after = dock.offsetWidth;
  if (!still.matches && before && before !== after) dock.animate([{ width: `${before}px` }, { width: `${after}px` }], { duration: 480, easing: GLIDE });
}
export function progress(part) {
  const line = make("span", "", "progress");
  line.append(make("i"));
  line.style.setProperty("--read", part);
  line.setAttribute("aria-hidden", "true");
  return line;
}
