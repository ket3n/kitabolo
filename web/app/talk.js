import { $, button, dayOf, fly, held, isArticle, make, memory, own, reading, remember, state, still, t } from "./base.js";
import { aboutCredits } from "./credits.js";
import { showFeatures } from "./features.js";
import { clock } from "./locale.js";
import { notesHere } from "./notes.js";
import { aloud, label, moment, stay, waitWords, whileWaiting } from "./mood.js";
import { current, onScreen } from "./results.js";
import { open as opened, shown } from "./text.js";
import { backTo, way } from "./trail.js";
import { changed } from "./view.js";

// Each action by its name, with the steps it takes and where it can be used.
const STEPS = {
  find: [], dream: [], first: [{ do: "pick", to: 1 }, "results"], more: [{ do: "more" }, "results"], history: [{ do: "searches" }],
  turn: [{ do: "page", by: 1 }, "book"], prev: [{ do: "page", by: -1 }, "book"], story: [{ do: "story" }, "book"], five: [{ do: "page", by: -5 }, "book"], page: [{ do: "page", to: 60 }, "book"], chapter: [{ do: "chapter", to: 4 }, "book"], middle: [{ do: "page", part: 50 }, "book"],
  down: [{ do: "page", by: 1 }, "article"], up: [{ do: "page", by: -1 }, "article"],
  tome: [{ do: "read" }, "read"], stop: [{ do: "stop" }, "read"], resume: [{ do: "read" }, "read"], slower: [{ do: "speed", by: -.1 }, "read"], louder: [{ do: "volume", by: 25 }, "read"], repeat: [{ do: "again" }, "read"],
  ask: [{ do: "define" }, "read"], hindi: [{ do: "language", to: "hi-IN" }, "read"], original: [{ do: "original" }, "read"],
  mine: [{ do: "myself" }, "read"], bigger: [{ do: "letters", by: 1 }, "read"], dark: [{ do: "night", to: true }, "read"],
  shelf: [{ do: "library" }], mark: [{ do: "bookmark" }, "book"], note: [null, "read"], notes: [{ do: "notes" }, "read"], add: [{ do: "add" }], remove: [{ do: "remove", text: null }, "read"],
  goback: [{ do: "goback" }], undo: [{ do: "undo" }], sleep: [{ do: "sleep" }], wake: [],
};
const ANYWHERE = ["goback", "shelf", "undo", "sleep"];
const GROUPS = {
  find: ["find", "dream", "first", "more", "history"], move: ["turn", "prev", "story", "five", "page", "chapter", "middle"], listen: ["tome", "stop", "resume", "slower", "louder", "repeat"],
  word: ["ask", "hindi", "original"], page: ["mine", "bigger", "dark"], books: ["shelf", "mark", "note", "notes", "add", "remove"],
};
// A few things to say that have no control of their own on that screen, always in the same order.
const HERE = {
  home: ["find", "dream"], results: ["first", "more"], shelf: ["history"],
  own: ["ask", "note", "bigger"], tome: ["slower", "repeat", "ask"], paused: ["slower", "ask"],
  article: ["ask", "bigger"], articleTome: ["slower", "ask"], articlePaused: ["slower", "ask"],
};
const ALSO = {
  home: ["add", "shelf"], results: ["goback"], ask: ["mine", "tome", "goback"], shelf: ["add", "goback"], history: ["goback", "shelf"], add: ["goback", "shelf"],
  own: ["turn", "prev", "story", "tome"], tome: ["stop", "turn", "story", "mine"], paused: ["resume", "turn", "prev", "story", "mine"], article: ["down", "up", "tome"], articleTome: ["stop", "mine"], articlePaused: ["resume", "mine"],
};
const NAMES = { add: "upload", bigger: "bigger", repeat: "say_repeat", note: "say_note" };
const LIVES = 4200, APART = 600_000;
const SLOWEST = .7, WIDE = 1180, NARROW = 760, WORD = /[\p{L}\p{M}]{5,}/gu;

const body = document.body, app = $("app"), panel = $("talk"), tries = $("tries"), last = $("last"), box = $("talked");
let act = () => {}, resume = () => {}, hold = () => {}, words = () => "", stop = () => {}, tab = "said", opener = null, drawn = "", paused = false, tasteOpen = false;
// `does` carries out an action that was tapped, `rest` stops reading aloud, `goOn` starts it again and `seen` gives the words on the page.
export function follow(does, rest, goOn, seen, cancels) { [act, hold, resume, words, stop] = [does, rest, goOn, seen, cancels]; }

// The ways back live only as long as the page, while the record itself is kept with the history.
const ways = new WeakMap();
export const undoOf = entry => ways.get(entry)?.undo;
export const latest = () => memory.history.findLast(entry => undoOf(entry));
const listed = () => memory.history.filter(entry => entry.did || entry.status === "working");
for (const entry of memory.history) if (entry.status === "working") entry.status = "stopped";

// The requests of this page. Another tab may replace the kept history while one of them is running.
let running = [];
const isWorking = entry => entry.status === "working";
export function begin(heard, source, code) {
  const entry = { when: Date.now(), heard, source, voice: source === "voice", code, status: "working" };
  running.filter(isWorking).forEach(stopped);
  running = [entry];
  memory.history.push(entry);
  if (source !== "tap") goLive(entry);
  draw();
  return entry;
}
// The reader said yes to a question about this request, so it goes on.
export function goOnWith(entry) {
  Object.assign(entry, { act: "do", said: "", did: "", full: "", status: "working" });
  running.push(entry);
  if (entry.source !== "tap") goLive(entry);
  draw();
}
function stopped(entry) {
  Object.assign(entry, { status: "stopped", did: t("talk_stopped"), full: "" });
  if (live === entry) leave();
}
export const working = () => running.some(isWorking);
export function interrupt() {
  if (!working()) return;
  running.filter(isWorking).forEach(stopped);
  remember();
  draw();
}
// Writes down what really happened. A newer change of the same thing ends the way back from an older one.
export function finish(entry, did, { full = "", status = "done", undo = null, name = t("undo"), then = "", about = [], again = null } = {}) {
  Object.assign(entry, { did, status, full: full === did ? "" : full });
  for (const other of memory.history) if (other !== entry && ways.get(other)?.about.some(one => about.includes(one))) ways.get(other).undo = null;
  ways.set(entry, { undo, name, then, about, again });
  remember();
  draw();
  if (live === entry) leave();
}
export async function takeBack(entry) {
  const mine = ways.get(entry), { undo } = mine;
  mine.undo = null;
  if (await undo() === false) { draw(); return false; }
  Object.assign(entry, { status: "undone", did: t("talk_undone", { x: mine.then || entry.did }), full: "" });
  memory.history.push({ when: Date.now(), heard: t("undo"), act: "do", kind: "undo", steps: "undo" });
  remember();
  moment("done", 1200);
  draw();
  return true;
}

function spot() {
  const { place } = way.here;
  if (body.dataset.ear === "dozing") return "asleep";
  if (!reading()) return place === "read" ? "home" : place;
  const mode = own() ? "" : aloud.on ? "Tome" : "Paused";
  return isArticle() ? `article${mode}` : mode.toLowerCase() || "own";
}
const fits = need => !need || need === "results" && onScreen().length > 0 || reading() && (need === "read" || need === (isArticle() ? "article" : "book"));
// Whether an action would do something now.
function works(key) {
  const { item } = opened;
  if (key === "goback") return way.trail.length > 0;
  if (key === "undo") return Boolean(latest());
  if (["mine", "tome"].includes(key) && way.here.place === "ask") return Boolean(way.here.data);
  if (!fits(STEPS[key][1])) return false;
  switch (key) {
    case "dream": return !memory.shelf.length;
    case "first": return onScreen()[0].away !== "link";
    case "more": return !current.ended;
    case "mine": return !own();
    case "tome": return own();
    case "stop": return aloud.on;
    case "resume": case "repeat": return !own() && !aloud.on || key === "repeat" && !own();
    case "slower": return memory.speed > SLOWEST;
    case "louder": return memory.volume < 1;
    case "page": return item.of >= 60;
    case "hindi": return shown() !== "hi-IN";
    case "original": return item.language !== shown();
    case "dark": return memory.paper !== "night";
    case "ask": return Boolean(wordHere());
    case "notes": return notesHere().length > 0;
    case "story": return !$("tostory").hidden;
    default: return true;
  }
}
const wordHere = () => [...words().matchAll(WORD)].reduce((best, [word]) => word.length > best.length ? word : best, "");
const short = key => key === "ask" ? phrase(key) : t(NAMES[key] ?? `short_${key}`);
// In a book "go back" means the page before, so the screen is named there.
const phrase = key => key === "goback" && reading() ? t("back_to", { place: backTo() }) : key === "ask" && wordHere() ? t("talk_asks", { x: wordHere() }) : t(`say_${key}`);
function tap(key, said) {
  close(true);
  const step = key === "ask" ? { do: "define", text: wordHere() } : STEPS[key][0];
  act(key, said, step);
}

const powered = () => Object.assign(make("a", "Powered by Sarvam AI", "powered"), { href: "https://www.sarvam.ai", target: "_blank", rel: "noopener", lang: "en" });
export function hint() {
  const place = spot(), heard = body.dataset.ear === "on", keys = (HERE[place] ?? []).filter(works);
  tries.hidden = ["ask", "features"].includes(place);
  label();
  const now = [place, memory.language, heard, ...keys].join();
  if (now !== drawn) {
    drawn = now;
    const list = make("span", "", "list"), asleep = place === "asleep", name = key => ["find", "dream"].includes(key) ? phrase(key) : short(key);
    list.append(...keys.map(key => {
      const word = button(name(key), () => tap(key, name(key)), "word");
      word.dataset.key = key;
      return word;
    }));
    const help = place === "home" ? button(t("features"), showFeatures, "help") : button(t("short_help"), () => show("can", help), "help");
    tries.replaceChildren(...asleep ? [make("span", t("dozing").replace(/^[^.।]*[.।]\s*/, ""), "lead")] : [...keys.length ? [make("span", t(heard ? "short_lead" : "short_tap"), "lead"), list] : [], help, ...place === "home" ? [powered()] : []]);
  }
  fit();
}
// The last request sits beside the controls when there is room, and in a row of its own when there is not.
function fit() {
  const wide = app.clientWidth, was = body.classList.contains("stack"), aside = was ? Math.max(78, $("state").offsetWidth) + $("rest").offsetWidth + 48 : 0;
  const centre = Math.max(tries.scrollWidth, $("dock").offsetWidth + aside), side = (wide - centre) / 2 - 96, now = wide <= WIDE || side < (was ? 190 : 176);
  body.classList.toggle("stack", now);
  app.style.setProperty("--aside", `${Math.min(256, Math.max(168, side))}px`);
  app.style.setProperty("--ear", `${$("ear").offsetWidth}px`);
  body.classList.remove("crowded", "brimful");
  if (tries.offsetHeight) tries.className = "";
  if (wide <= NARROW) for (const name of ["tight", "tighter"]) if (tries.offsetHeight > 50) tries.classList.add(name);
  if (spot() === "home" && tries.getBoundingClientRect().bottom > app.clientHeight - 24) tries.classList.add("bare");
  body.classList.toggle("brimful", spot() === "home" && tries.getBoundingClientRect().bottom > app.clientHeight - 24);
  if (spot() === "home" && last.offsetHeight && tries.offsetHeight) body.classList.toggle("crowded", tries.getBoundingClientRect().bottom > last.getBoundingClientRect().top);
  if (now !== was) { drawLast(); if (reading() && held()) dispatchEvent(new Event("resize")); }
}

// A request that was spoken or typed is shown in the middle while it is carried out, and then moves to the last request.
let live = null, leaving = 0, heardNow = null, later = [];
function goLive(entry) { clearTimeout(leaving); heardNow = null; live = entry; keepTime(entry); }
function keepTime(entry) { later.forEach(clearTimeout); later = entry ? whileWaiting(entry.when, () => { if ((live ?? heardNow)?.status === "working") drawLast(); }) : []; }
// What was just heard is shown at once, before it is known whether it was meant for the app.
export function hearing(job) {
  if (!job && !heardNow) return;
  heardNow = job && { heard: job.text, code: job.language || memory.language, when: Date.now(), status: "working" };
  if (job) keepTime(heardNow);
  drawLast();
}
function leave() { clearTimeout(leaving); leaving = setTimeout(settle, LIVES); }
function settle() {
  const from = $("live").querySelector("b")?.getBoundingClientRect();
  clearTimeout(leaving);
  live = null;
  draw();
  const to = $("lately").querySelector(".asked-for b");
  if (from?.width && to && !still.matches) fly(to, from);
}
let drawnFor = null, drawnIn = "";
const plain = text => text.replace(/\s+/g, " ").trim();
function drawLive() {
  const box = $("live"), now = heardNow ?? live, large = now && ["main", "said"].some(id => plain($(id).textContent) === plain(now.heard)), works = now?.status === "working";
  box.hidden = !now || large && !works;
  body.classList.toggle("living", !box.hidden);
  if (box.hidden) { drawnFor = null; return box.replaceChildren(); }
  // Only the words change while someone waits, so Cancel keeps its focus.
  if (works && drawnFor === now && drawnIn === memory.language) {
    box.querySelector("b").hidden = large;
    box.querySelector("p span").textContent = waitWords(now.when);
    return;
  }
  [drawnFor, drawnIn] = [works ? now : null, memory.language];
  const quote = make("b", now.heard), line = make("p"), undo = undoOf(now) && undoWord(now);
  quote.lang = now.code ?? memory.language;
  quote.hidden = large;
  line.append(...outcome(now));
  if (undo) line.append(undo);
  box.dataset.status = now.status;
  box.replaceChildren(quote, line);
  if (!works) return;
  const run = make("i", "", "runs"), end = button(t("cancel"), () => stop(), "word");
  run.setAttribute("aria-hidden", true);
  box.replaceChildren(quote, line, run, end);
}
const TICK = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>';
const spoke = entry => entry.act === "reply" || entry.kind === "question" || Boolean(entry.full) || /[?？]$/.test(entry.did);
// Something that was done has a tick, and something that was said has none.
function outcome(entry) {
  const words = make("span", entry.status === "working" ? waitWords(entry.when) : entry.did);
  if (entry.status !== "done" || spoke(entry)) return [words];
  const tick = make("i");
  tick.innerHTML = TICK;
  return [tick, words];
}

const undoWord = entry => button(ways.get(entry).name, () => takeBack(entry), "word");
const who = entry => t(entry.source === "voice" ? "short_you" : entry.source === "tap" ? "talk_tap" : "talk_typed");
function drawLast() {
  const entry = listed().at(-1), lines = $("lately");
  $("open").firstElementChild.textContent = t("short_talk");
  $("last").setAttribute("aria-label", t("short_talk"));
  last.hidden = !entry;
  drawLive();
  if (!entry) return lines.replaceChildren();
  const line = make("p", "", "asked-for"), quote = make("b", entry.heard), did = entry.status === "working" ? waitWords(entry.when) : entry.did, result = make("p", "", "outcome");
  quote.lang = entry.code ?? memory.language;
  if (entry.source === "tap") line.append(make("span", who(entry)), " ");
  line.append(quote);
  result.append(...outcome(entry));
  lines.replaceChildren(line, result);
  const undo = undoOf(entry);
  if (undo) {
    const word = undoWord(entry);
    word.setAttribute("aria-label", word.textContent);
    if (body.classList.contains("stack")) word.textContent = t("short_undo");
    lines.append(word);
  }
  last.classList.toggle("changed", Boolean(undo || ["undone", "unsure", "failed"].includes(entry.status)));
  if (entry.status !== "working" && $("told").textContent !== did) $("told").textContent = did;
}
export function draw() { drawLast(); hint(); if (!panel.hidden && tab === "said") fill(); }

let changeEar = () => {};
// `change` is called to go from tapping to always listening, or back.
export function onEar(change) { changeEar = change; }

function example(key) {
  const li = make("li"), ok = works(key);
  if (!ok && fits(STEPS[key][1])) return null;
  li.append(ok ? button(phrase(key), () => tap(key, phrase(key)), "word") : make("span", phrase(key), "idle"));
  if (!ok) li.append(make("small", t(`talk_${STEPS[key][1]}`)));
  return li;
}
function listOf(keys) { const ul = make("ul"); ul.append(...keys.map(example).filter(Boolean)); return ul; }
function fillExamples() {
  const place = spot();
  if (place === "asleep") return box.replaceChildren(make("p", t("dozing"), "lead"), button(t("short_wake"), () => tap("wake", short("wake")), "word"));
  const now = [...HERE[place] ?? [], ...ALSO[place] ?? []].filter(works), any = ANYWHERE.filter(key => (key !== "sleep" || memory.free) && works(key) && !now.includes(key));
  box.replaceChildren(make("p", t("talk_lead"), "lead"), button(t(memory.free ? "push_talk" : "free_talk"), () => { close(); changeEar(); }, "word"), make("h3", t("talk_here")), listOf(now), make("h3", t("talk_any")), listOf(any), ...Object.entries(GROUPS).map(([name, keys]) => {
    const more = make("details"), list = listOf(keys.filter(key => !now.includes(key) && !any.includes(key)));
    more.append(make("summary", t(`talk_${name}`)), list);
    return more;
  }).filter(more => more.lastChild.children.length));
}
// What the app knows about the reader's taste, each thing with a way to take it off.
function tasted() {
  const { taste } = memory, lists = ["likes", "avoids"].filter(name => taste[name].length);
  if (!lists.length) return [];
  const box = make("details", "", "taste");
  box.open = tasteOpen;
  box.ontoggle = () => { tasteOpen = box.open; };
  box.append(make("summary", t("taste")), ...lists.flatMap(name => {
    const ul = make("ul");
    ul.append(...taste[name].map(item => {
      const li = make("li"), gone = button(t("remove"), () => { taste[name] = taste[name].filter(one => one !== item); remember(); draw(); }, "word");
      gone.setAttribute("aria-label", t("remove_this", { title: item }));
      li.append(make("span", item), gone);
      return li;
    }));
    return [make("h3", t(`taste_${name}`)), ul];
  }), make("small", t("taste_note")));
  return [box];
}
function fillSaid() {
  const all = listed();
  if (!all.length) return box.replaceChildren(...tasted(), make("p", t("talk_empty"), "lead"), button(t("talk_can"), () => show("can"), "word"));
  const low = box.scrollHeight - box.scrollTop - box.clientHeight < 60, top = box.scrollTop, ol = make("ol");
  let before = 0;
  ol.append(...all.flatMap(entry => {
    const li = make("li"), mine = make("p", "", entry.source === "tap" ? "mine tapped" : "mine"), quote = make("b", entry.heard), answer = make("p", "", spoke(entry) ? "told" : "did"), doing = make("div", "", "doing"), again = ways.get(entry)?.again;
    quote.lang = entry.code ?? memory.language;
    mine.append(make("span", who(entry), entry.source === "voice" ? "sr" : ""), quote);
    answer.append(make("span", "Kitabolo", "sr"), ...entry.full ? [make("span", entry.full)] : outcome(entry));
    if (undoOf(entry)) doing.append(undoWord(entry));
    if (again) doing.append(button(again.name, () => { close(true); again.act(); }, "word"));
    li.append(mine, answer);
    if (doing.children.length) li.append(doing);
    const day = dayOf(entry.when), heads = entry.when - before > APART || day !== dayOf(before);
    before = entry.when;
    return heads ? [make("li", `${day}, ${clock(entry.when)}`, "when"), li] : [li];
  }));
  box.replaceChildren(...tasted(), ol);
  box.scrollTop = low || !top ? box.scrollHeight : top;
}
function fill() {
  for (const el of panel.querySelectorAll("[role=tab]")) {
    const on = el.dataset.tab === tab;
    el.setAttribute("aria-selected", on);
    el.tabIndex = on ? 0 : -1;
    if (on) box.setAttribute("aria-labelledby", el.id);
  }
  $("goon").hidden = !paused;
  $("spent").replaceChildren(aboutCredits());
  tab === "can" ? fillExamples() : fillSaid();
}

const behind = () => [...app.children].filter(el => el !== panel && !["light", "told"].includes(el.id));
export function show(which = "said", from = null) {
  const was = !panel.hidden;
  tab = which;
  if (!was) {
    opener = from;
    paused = aloud.on;
    if (onScreen().length) changed();
    if (paused) hold();
    panel.hidden = false;
    behind().forEach(el => { el.inert = true; });
  }
  fill();
  box.scrollTop = tab === "said" ? box.scrollHeight : 0;
  $("open").setAttribute("aria-expanded", true);
  stay();
  panel.querySelector("[aria-selected=true]").focus({ preventScroll: true });
  if (!was && !still.matches) panel.animate([{ translate: "-16px 0", opacity: 0 }, { translate: "0 0", opacity: 1 }], { duration: 180, easing: "ease-out" });
}
export function close(quiet) {
  if (panel.hidden) return false;
  panel.hidden = true;
  behind().forEach(el => { el.inert = false; });
  $("open").setAttribute("aria-expanded", false);
  if (!quiet) (opener?.isConnected ? opener : tries.querySelector(".help") ?? $("open")).focus({ preventScroll: true });
  opener = null;
  stay();
  return true;
}
for (const el of panel.querySelectorAll("[role=tab]")) {
  el.onclick = () => show(el.dataset.tab);
  el.onkeydown = e => { if (["ArrowLeft", "ArrowRight"].includes(e.key)) { e.preventDefault(); show(tab === "said" ? "can" : "said"); } };
}
$("hush").onclick = () => close();
$("goon").lastElementChild.onclick = () => { close(); resume(); };
$("open").onclick = () => show("said", $("open"));
app.addEventListener("pointerdown", e => { if (!panel.hidden && !panel.contains(e.target)) { e.preventDefault(); close(); } }, true);
panel.addEventListener("keydown", e => { if (e.key === "Escape") { e.stopPropagation(); close(); } });
addEventListener("resize", fit);
// The hints are measured again when they come back from behind a message, and when the words beside the microphone change.
let seen = true;
new ResizeObserver(() => { const now = tries.offsetHeight > 0; if (now && !seen) fit(); seen = now; }).observe(tries);
const above = new ResizeObserver(fit);
for (const id of ["recent", "example"]) above.observe($(id));
new ResizeObserver(() => app.style.setProperty("--ear", `${$("ear").offsetWidth}px`)).observe($("ear"));
document.fonts.ready.then(fit);

// Every change of the screen shows in these places, so the hints follow them.
let waiting = 0;
const watch = new MutationObserver(() => { if (!waiting) waiting = requestAnimationFrame(() => { waiting = 0; if (state.labels.short_help) hint(); }); });
watch.observe(body, { attributes: true, attributeFilter: ["data-view", "data-mode", "data-mood", "data-ear", "data-kind"] });
watch.observe($("within"), { attributes: true, attributeFilter: ["aria-label"] });
const large = new MutationObserver(() => { if (live) drawLive(); });
for (const id of ["main", "said"]) large.observe($(id), { childList: true, characterData: true, subtree: true });
for (const id of ["number", "cards", "goback"]) watch.observe($(id), { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ["hidden"] });
