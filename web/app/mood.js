import { $, Trouble, button, grow, isArticle, make, memory, nap, own, reading, state, t } from "./base.js";
import { Light } from "./light.js";

const body = document.body, WORKING = ["thinking", "listening", "speaking"], READABLE = 3000;
const LONG = 2500, LONGER = 9000;
let waits = 0, since = 0, mood = "ready", leaving = 0, clearing = 0, moments = 0, working = "";
let news = null, shown = 0, again = 0;
export const aloud = { on: false };
export const moodNow = () => mood;

export function setMood(next) {
  if (next === "ready" && body.dataset.ear === "dozing") next = "asleep";
  if (next === "ready" && reading()) next = aloud.on ? "reading" : "still";
  if (next !== "thinking") clearTimeout(waits);
  else if (mood !== next) { since = Date.now(); waited(); }
  if (mood !== next || !leaving) { mood = body.dataset.mood = next; stay(); }
  Light.mood(next);
  if (!["listening", "speaking", "reading"].includes(next)) Light.level(0);
  label();
  newsLater();
}
// A mood that passes by itself, unless something else has begun meanwhile.
export async function moment(next, during) {
  const mine = ++moments;
  setMood(next);
  await (typeof during === "function" ? during() : nap(during));
  if (mine === moments && mood === next) setMood("ready");
}
export function busy(name = "") { working = name; label(); }

// What is said while something takes time, so that a long wait does not look like a fault.
export const waitWords = from => t(Date.now() - from < LONG ? "one_moment" : Date.now() - from < LONGER ? "working_on" : "still_working");
// Calls `show` each time the words for a wait change.
export function whileWaiting(from, show) { return [LONG, LONGER].map(time => setTimeout(show, from + time - Date.now() + 20)); }
function waited() { clearTimeout(waits); const left = [LONG, LONGER].find(time => Date.now() - since < time); if (left) waits = setTimeout(() => { if (mood === "thinking") { label(); waited(); } }, left - (Date.now() - since) + 20); }

const WORDS = { on: "ear_on", dozing: "ear_dozing" };
export function label() {
  // Beside a page there is room only for the state itself. How to wake it is said elsewhere.
  const key = WORDS[body.dataset.ear] ?? (body.dataset.view === "home" && !memory.free && !$("cards").hasChildNodes() ? "push_talk" : "short_speak"), ear = key === "push_talk" && state.greeting?.tap || (key === "ear_on" && body.hasAttribute("data-held") ? `${t(key)}. ${t("let_go_send")}` : t(key)), resting = reading() ? ear.split(/[.।,]/)[0] : ear;
  const words = mood === "thinking" ? working ? t(working) : waitWords(since) : mood === "speaking" ? t("answering") : resting;
  $("plainly").textContent = state.hello?.["en-IN"].tap ?? "";
  $("plainly").classList.toggle("on", key === "push_talk" && words === ear && $("state").lang !== "en-IN");
  if ($("state").textContent !== words) grow(() => { $("state").textContent = words; });
}

// The controls leave while someone reads, and come back with any movement, key or voice.
export function stay() {
  body.classList.remove("calm");
  clearTimeout(leaving);
  leaving = setTimeout(() => {
    const quiet = reading() && ["still", "reading"].includes(mood) && $("options").hidden && $("typing").hidden && !state.asking && !$("caption").hasChildNodes();
    body.classList.toggle("calm", quiet && !document.querySelector("footer :focus-visible, header :focus-visible"));
  }, own() && !isArticle() ? 2200 : 3000);
}
for (const kind of ["pointermove", "pointerdown", "focusin", "keydown"]) addEventListener(kind, stay, { passive: true });

export function tell(parts, actions = [], time = 5000) {
  clearTimeout(clearing);
  newsLeaves();
  state.asking = null;
  const list = [parts].flat().map(part => typeof part === "string" ? make("span", part, "change") : part);
  $("caption").replaceChildren(...list, ...actions.map(([name, act]) => button(name, act, "undo")));
  stay();
  if (time) clearing = setTimeout(hush, time);
}
export function hush() {
  clearTimeout(clearing);
  state.asking = null;
  $("caption").replaceChildren();
  newsLeaves();
  stay();
}
// For news that must not take the place of an answer or a question. `words` gives null when it is no longer true.
export function tellWhenFree(words) { news = words; tellNews(); }
function tellNews() {
  if (!news || shown || WORKING.includes(mood) || state.asking || $("caption").hasChildNodes()) return;
  const text = news();
  if (!text) { news = null; return; }
  tell(text, [], 7000);
  shown = performance.now();
}
// News that was replaced before anyone could read it is told again.
function newsLeaves() {
  if (shown && performance.now() - shown > READABLE) news = null;
  shown = 0;
  newsLater();
}
function newsLater() {
  clearTimeout(again);
  if (news) again = setTimeout(tellNews, 400);
}
export function confirm(text, yes, no = () => {}, time = 15000) {
  const answer = act => () => { hush(); act(); };
  tell(make("span", text), [[t("yes"), answer(yes)], [t("no"), answer(no)]], time);
  state.asking = { text, yes, no };
}
// Only words written for the reader are shown. Anything else is a fault in the page and goes to the console.
export function reason(error) {
  if (error instanceof Trouble) return error.message;
  console.error(error);
  return t("trouble");
}
export function trouble(error, actions = [], time = 7000) {
  if (error.name === "AbortError") return;
  moment("unsure", 1600);
  tell(reason(error), actions, time);
}
