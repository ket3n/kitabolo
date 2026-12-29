import { $, dayOf, Trouble, button, fly, forgetOld, get, make, memory, minutes, nap, progress, remember, send, still, t } from "./base.js";
import { offer } from "./adding.js";
import { cover, small } from "./covers.js";
import { clock } from "./locale.js";
import { busy, hush, setMood, tell, trouble } from "./mood.js";
import { all } from "./shelf.js";
import { answer, settleDown } from "./stage.js";
import { draw as drawTalk } from "./talk.js";
import { enter, showsAs } from "./trail.js";
import { changed, clear, view } from "./view.js";
import { halt } from "./voice.js";

const MOST_FOUND = 100, INTRODUCED = 5, OPENING_WAIT = 3000, TASTE = 120, UNDO_TIME = 7000, PAGE_MINUTES = 2.4;
let opened = () => {};
export function onOpen(open) { opened = open; }
export let current = null;
export const onScreen = () => document.body.dataset.view === "home" && $("cards").querySelector(".found") ? current.found : [];

export function itemsOf(found) {
  const items = [], { missing } = found;
  for (const card of found.cards ?? []) items.push({ kind: "book", title: card.title, by: card.author, first: card.id - card.number + 1, id: card.id, i: card.scene, scene: ["scene", "material"].includes(found.intent?.kind), at: card.number, of: card.of, part: card.part, why: card.why || "", scan: card.scan });
  for (const lost of [missing].flat().filter(Boolean)) {
    const away = lost.add ? "bring" : "link", shops = lost.buy ?? [];
    items.push({ kind: "book", title: lost.title, by: lost.author, away, add: lost.add, why: "", shops, url: shops[0]?.url ?? null });
  }
  for (const piece of found.pieces ?? []) items.push({ kind: "article", title: piece.name, name: piece.title, by: piece.from, site: piece.site, language: piece.language, minutes: piece.minutes, why: piece.about, away: piece.site ? null : "link", url: piece.url });
  return items.map(item => ({ ...item, whyIn: memory.language }));
}
function wayOf(item) {
  if (item.away === "link") return item.kind === "book" ? "shop" : "site";
  return item.away === "bring" ? "bring" : "here";
}
const sameItem = (one, other) => one.first !== undefined ? one.id === other.id : one.url && one.url === other.url || one.title === other.title && one.by === other.by && one.kind === other.kind;

function rowOf(item, i, from) {
  const li = make("li", "", i < from ? "found settled" : "found"), away = item.away === "link", shops = item.shops ?? [];
  const open = away ? Object.assign(make("a"), { href: item.url, target: "_blank", rel: "noreferrer" }) : button("", () => opened(item, li)), words = make("span", "", "about");
  li.style.setProperty("--i", i - from);
  const owned = item.first !== undefined && all().some(one => one.first === item.first);
  const place = item.away ? "" : item.kind === "article" ? item.minutes ? t("time_read", { time: minutes(item.minutes) }) : "" : item.at > 1 ? t("page_n", { page: item.at }) : t("pages", { n: item.of });
  // A reason in another language is replaced by the first words of the page, and an article keeps its own words.
  const kept = item.kind === "book" && !item.away && (item.whyIn ?? memory.language) !== memory.language ? "" : item.why;
  const why = make("small", item.away && item.kind === "book" ? t(item.away === "bring" ? "can_bring" : "not_free") : kept, "why");
  why.lang = kept ? item.whyIn ?? memory.language : memory.language;
  words.append(make("b", item.title), make("small", [item.by, place, owned && t("on_shelf")].filter(Boolean).join(", ")), why);
  const front = item.kind === "book" ? cover(item) : small(item);
  front.setAttribute("aria-hidden", "true");
  open.append(front, make("span", String(i + 1), "n"), words);
  if (item.away) { li.classList.add("away"); if (!shops.length) open.append(make("span", t(away ? "visit" : "bring_it"), "bring act lined")); }
  else open.append(make("span", t("open_it"), "bring act lined"));
  li.append(open);
  if (shops.length) {
    const buy = make("span", "", "buy");
    buy.append(...shops.map(({ shop, url }, n) => Object.assign(make("a", n ? shop : t("buy_at", { shop }), "act lined"), { href: url, target: "_blank", rel: "noreferrer" })), button(t("add_copy"), () => offer(item.title), "act lined"));
    li.append(buy);
  }
  if (!kept && !item.away && item.id !== undefined) taste(item, why);
  return li;
}
// Without a reason to show, the first words of the page itself say why it was found.
async function taste(item, line) {
  try {
    const page = await get(`/api/page/${item.id}`), before = page.parts.slice(0, item.part ?? 0).flat().length;
    const lines = page.language === memory.language ? page.parts[item.part ?? 0] : await get(`/api/page/${item.id}/part/${item.part ?? 0}?language=${memory.language}`);
    const words = (lines[item.i - before] ?? lines[0] ?? "").replace(/^([IVXLC]+|\d+)\v/, "$1. ").replaceAll("\v", " ");
    item.why = words.length > TASTE ? `${words.slice(0, words.lastIndexOf(" ", TASTE))}…` : words;
    item.whyIn = memory.language;
    line.textContent = item.why;
    remember();
  } catch { /* the title is enough */ }
}
function rows(search, from = 0) {
  $("cards").replaceChildren(...search.found.map((item, i) => rowOf(item, i, from)), moreRow(search, from));
}
function moreRow(search, from) {
  const li = make("li", "", "more");
  li.style.setProperty("--i", search.found.length - from);
  li.append(search.ended ? make("p", t("that_is_all")) : button(t("explore_more"), () => explore().catch(trouble), "act lined"));
  return li;
}
// Adds further results below the ones already there, so that their numbers stay the same.
export async function explore(spoken = document.body.dataset.ear === "on") {
  changed();
  const search = current, last = $("cards").lastElementChild, had = search.found.length;
  if (search.ended) { last.scrollIntoView({ block: "nearest", behavior: "smooth" }); return answer(t("that_is_all"), spoken); }
  const line = progress(0);
  last.replaceChildren(make("p", t("looking_for_more")), line);
  setMood("thinking");
  requestAnimationFrame(() => line.style.setProperty("--read", .92));
  let more;
  try {
    more = await send("/api/more", {
      text: search.request, language: memory.language, kind: search.kind, plan: search.plan ?? null, taste: memory.taste,
      seen: { pages: search.found.map(item => item.id).filter(Number.isInteger), titles: search.found.map(item => item.name ?? item.title), urls: search.found.map(item => item.url).filter(Boolean) },
    });
  } catch (error) { if (last.isConnected) last.replaceWith(moreRow(search, had)); throw error; }
  if (search.found.length !== had) return;
  const items = itemsOf(more), fresh = more.said ? items : items.filter(item => !search.found.some(one => sameItem(one, item)));
  search.found.push(...fresh);
  search.ended = !fresh.length || search.found.length >= MOST_FOUND;
  remember();
  if (search !== current || !onScreen().length) return;
  const list = $("cards"), was = list.scrollTop;
  rows(search, had);
  list.scrollTop = was;
  const first = list.children[had];
  list.scrollTo({ top: first.offsetTop - list.offsetTop - list.clientHeight * .3, behavior: still.matches ? "instant" : "smooth" });
  setMood("ready");
  if (!fresh.length) return answer(t("that_is_all"), spoken);
  if (more.said) return answer(more.said, spoken);
  return answer(t("more_found", { n: fresh.length, title: fresh[0].title }), false);
}

// Which of the reader's scanned books were searched only in part.
export const partly = found => (found.unread ?? []).filter(book => book.scan).map(book => t("searched_part", { title: book.title, read: book.scan.read, pages: book.scan.pages })).join(" ");
// Writes the results that are on the screen in the language chosen now.
export function redress() {
  const list = $("cards"), was = list.scrollTop, focused = [...list.children].findIndex(li => li.contains(document.activeElement));
  const mine = current, plain = Object.assign(make("span", plainWords(mine)), { lang: memory.language });
  Object.assign($("main"), { className: "small", lang: memory.language });
  $("main").replaceChildren(plain);
  introduction(mine).then(about => { if (about && plain.isConnected && current === mine) plain.textContent = about; });
  rows(current, current.found.length);
  list.scrollTop = was;
  if (focused >= 0) list.children[focused]?.querySelector("button, a")?.focus({ preventScroll: true });
}

function plainWords({ found, near, kind }, opens = false) {
  if (found.every(item => item.away === "link")) return t("none_here");
  if (opens) return t("opening_book");
  return t(near ? kind === "book" ? "similar" : "near" : found.length === 1 && found[0].id !== undefined ? "one" : "found");
}
async function introduction({ request: wish, found: items, near, timed }, opens = false, sold) {
  const results = items.slice(0, opens ? 1 : INTRODUCED).map(item => ({ title: item.title, by: item.by ?? "", why: item.why?.slice(0, 500) ?? "", way: wayOf(item), minutes: item.minutes || (item.of ? Math.round(item.of * PAGE_MINUTES) : null) }));
  try { return (await send("/api/introduce", { wish, language: memory.language, results, near: Boolean(near), timed: Boolean(timed), opens, sold })).text; } catch { return ""; }
}
// Shows new results and says so. A search is kept with its answers, so choosing it later shows them at once.
// `opens` means that the first result is opened next, so it does not wait long for its words, and `told` gets what is said about the results, if the reader is still there.
export async function results(words, request, found, { items, spoken, opens, named, reads, sold, told }) {
  const old = memory.searches.findIndex(one => one.words.toLowerCase() === words.toLowerCase());
  if (old >= 0) memory.searches.splice(old, 1);
  current = { words, request, code: memory.language, when: Date.now(), kind: found.intent.kind, plan: found.plan ?? null, found: items, near: found.exact === false, timed: found.intent.timed, ended: false };
  memory.searches.unshift(current);
  remember();
  drawSearches();
  settleDown();
  if (document.body.dataset.view !== "home") view("home");
  $("cards").replaceChildren();
  Object.assign($("said"), { className: "", textContent: words });
  enter("results", current);
  rows(current);
  const missed = partly(found);
  if (missed) tell(missed, [], 12000);
  else if (found.silent) tell(t("sites_silent"), [], 8000);
  const mine = current, plain = opens && !reads ? t("one_moment") : plainWords(mine, opens);
  Object.assign($("main"), { className: "small", lang: memory.language, textContent: plain });
  // A book that was asked for by name needs no words about it.
  if (opens && named && !reads) return;
  const line = $("main").firstChild, telling = opens && named ? "" : introduction(mine, Boolean(opens), sold), about = await (opens ? Promise.race([telling, nap(OPENING_WAIT)]) : telling) || plain;
  if (current !== mine || !line.isConnected || !onScreen().length || !await told(about)) return;
  return answer(about, spoken);
}
export function showResults(search, from) {
  const byKeys = $("past").contains(document.activeElement) || $("asked").contains(document.activeElement);
  halt();
  hush();
  settleDown();
  view("home");
  clear();
  current = search;
  enter("results", search);
  Object.assign($("said"), { lang: search.code, textContent: search.words });
  Object.assign($("main"), { className: "small", lang: memory.language, textContent: plainWords(search) });
  rows(search);
  if (from) fly($("said"), from);
  if (byKeys) $("cards").querySelector("button, a")?.focus({ preventScroll: true });
  setMood("ready");
}
showsAs("results", showResults);
export function backToRow(item, from) {
  const at = current.found.findIndex(one => one.first !== undefined ? one.first === item.first : one.url && one.url === item.url), name = $("cards").children[at]?.querySelector(".about b");
  name?.closest("li").scrollIntoView({ block: "nearest" });
  if (name) fly(name, from);
  const focused = document.activeElement;
  if ([$("goback"), document.body].includes(focused) || !focused.checkVisibility()) name?.closest("button, a").focus({ preventScroll: true });
}
export const rowFor = item => onScreen().includes(item) ? $("cards").children[current.found.indexOf(item)] : null;
export const passOthers = row => { for (const li of $("cards").children) if (li !== row) li.classList.add("passed"); };

const bringing = new WeakMap();
export function bring(item, row) {
  if (!bringing.has(item)) bringing.set(item, fetchBook(item, row).finally(() => bringing.delete(item)));
  return bringing.get(item);
}
async function fetchBook(item, row) {
  const line = progress(0), about = row.querySelector(".why"), was = about.textContent, search = current;
  row.firstElementChild.append(line);
  about.textContent = t("bringing");
  busy("bringing");
  setMood("thinking");
  requestAnimationFrame(() => line.style.setProperty("--read", .92));
  try {
    const got = await send("/api/bring", { id: item.add, text: search.request, language: memory.language, plan: search.plan ?? { scene: search.request, books: [[item.title, item.by]], words: "" }, wanted: search.kind });
    const card = got.cards[0];
    if (!card) throw new Trouble("unread");
    Object.assign(item, itemsOf({ cards: [card] })[0], { away: null, add: null, why: card.why || t("brought") });
    remember();
    const shown = rowFor(item);
    if (shown) shown.replaceWith(rowOf(item, search.found.indexOf(item), search.found.length));
  } finally {
    busy();
    line.remove();
    about.textContent = item.why || was;
  }
}
export async function fetchArticle(item) {
  busy("think");
  setMood("thinking");
  try {
    const page = await send("/api/article", { site: item.site, language: item.language, title: item.name });
    return Object.assign(item, { first: page.id, id: page.id, i: 0, of: page.of, minutes: page.minutes, heads: page.contents, url: page.url });
  } finally { busy(); setMood("ready"); }
}

export function drawSearches() {
  const { searches } = memory;
  const show = (search, words) => showResults(search, words.getBoundingClientRect()), count = search => make("small", t("n_found", { n: search.found.length }));
  $("asked").hidden = !searches.length;
  $("asked").querySelector("ol").replaceChildren(...searches.slice(0, 3).map(search => {
    const li = make("li"), words = make("b", search.words), open = button("", () => show(search, words));
    words.lang = search.code;
    open.append(words, count(search));
    li.append(open);
    return li;
  }));
}
function drawHistory() {
  const { searches } = memory, days = [];
  for (const search of searches) {
    const name = dayOf(search.when);
    if (days.at(-1)?.name !== name) days.push({ name, list: [] });
    days.at(-1).list.push(search);
  }
  $("forgetall").hidden = !searches.length;
  $("past").replaceChildren(...days.length ? days.flatMap(({ name, list }) => {
    const ol = make("ol");
    ol.append(...list.map(search => {
      const li = make("li"), words = make("b", search.words), open = button("", () => showResults(search, words.getBoundingClientRect()), "open"), remove = button(t("remove"), () => forget([search], t("search_removed")), "remove");
      words.lang = search.code;
      open.append(words, make("small", t("n_found", { n: search.found.length })), make("time", clock(search.when)));
      remove.setAttribute("aria-label", t("remove_this", { title: search.words }));
      li.append(open, remove);
      return li;
    }));
    return [make("h3", name), ol];
  }) : [make("p", t("no_searches"))]);
}
export function forget(gone, words) {
  const about = entry => gone.some(({ words, request }) => [words, request].includes(entry.heard)), redraw = () => { remember(); drawSearches(); drawHistory(); drawTalk(); };
  const whole = gone.length === memory.searches.length, heard = memory.history.filter(entry => whole || about(entry));
  memory.searches = memory.searches.filter(one => !gone.includes(one));
  memory.history = memory.history.filter(entry => !heard.includes(entry));
  if (whole) forgetOld();
  redraw();
  tell(words, [[t("undo"), () => {
    const back = gone.filter(one => !memory.searches.some(({ words }) => words.toLowerCase() === one.words.toLowerCase()));
    memory.searches = [...memory.searches, ...back].sort((one, other) => other.when - one.when);
    memory.history = [...memory.history, ...heard].sort((one, other) => one.when - other.when);
    redraw();
    tell(t("undone"), [], 1600);
  }]], UNDO_TIME);
}
export function showHistory() {
  halt();
  settleDown();
  view("history");
  clear();
  enter("history");
  drawHistory();
  setMood("ready");
  $("history").scrollTop = 0;
  if (!still.matches) $("past").querySelectorAll("li").forEach((el, i) => el.animate([{ opacity: 0, translate: "0 10px" }, { opacity: 1, translate: "0 0" }], { duration: 380, delay: Math.min(i, 10) * 30, easing: "cubic-bezier(.2,.8,.2,1)", fill: "backwards" }));
}
showsAs("history", showHistory);
