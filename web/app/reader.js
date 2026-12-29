import { $, between, button, fly, get, grow, held, isArticle, make, memory, nap, own, reading, remember, SPENT, state, still, t } from "./base.js";
import * as paper from "./book.js";
import { dress } from "./look.js";
import { clothes } from "./covers.js";
import { close as closeNote, notesHere, onNotes, show as showNote } from "./notes.js";
import { aloud, hush, moment, moodNow, setMood, tell, trouble } from "./mood.js";
import { bring, fetchArticle, passOthers, rowFor } from "./results.js";
import * as scroll from "./scroll.js";
import { draw, joinRecent, known, onTake, settleOn, touch, travel } from "./shelf.js";
import { askWay, choseWay, home, settleDown } from "./stage.js";
import { first, numberOf, onBetter, onItsWay, open, shown } from "./text.js";
import { enter, show, showsAs, way } from "./trail.js";
import { clear, onChange, onLeave, view } from "./view.js";
import { halt, onHalt } from "./voice.js";
import { during } from "./wait.js";

const GLIDE = "cubic-bezier(.2,.8,.2,1)", MOST_CHAPTERS = 100, LONG_NAME = 16, OPEN = "kitabolo-open";
export const waiting = { item: null };

function drawModes() {
  $("own").setAttribute("aria-pressed", own());
  $("tome").setAttribute("aria-pressed", !own());
  const does = t(own() ? "listen" : aloud.on ? "short_stop" : "short_resume");
  $("play").lastElementChild.textContent = does;
  $("play").setAttribute("aria-label", does);
  $("play").classList.toggle("long", does.length > LONG_NAME);
  $("play").firstElementChild.firstElementChild.setAttribute("d", aloud.on ? "M8.5 6v12M15.5 6v12" : "M8 5.5v13l10.5-6.5z");
}
onBetter(block => {
  if (!reading()) return;
  if ($("caption").textContent === t("slow_words")) hush();
  Promise.resolve((held() ? paper : scroll).better(block)).catch(trouble);
  if (block.trouble) tell(block.trouble, [[t("retry"), () => { hush(); reload().catch(trouble); }]], 0);
});
export function drawOriginal() {
  if (!open.item) return;
  const here = open.item.language, chosen = open.item.shown || memory.language;
  $("original").hidden = here === chosen;
  $("original").textContent = t(open.original ? "translated" : "original");
}
export function dressReader() { drawModes(); drawOriginal(); }
// Offered on the pages before the story, when it is known where the story begins.
function drawFront({ id, i }) {
  const { story } = open;
  $("tostory").hidden = !story || id > story.id || id === story.id && i >= story.top;
}
onHalt(() => { if (!aloud.on) return; scroll.quiet(); drawModes(); });

function moved(place) {
  const { item } = open;
  if (!item || place.id < item.first || place.id >= item.first + item.of) return;
  const stays = item.done && item.id === place.id;
  Object.assign(item, { id: place.id, i: place.i, offset: place.offset ?? 0, at: numberOf(place.id), when: Date.now() });
  item.done = Boolean(place.end || stays || isArticle() && item.part > .97);
  drawFront(place);
  remember();
  lies({ first: item.first, mode: document.body.dataset.mode, original: open.original });
}
// The book that lies open in this tab, so that loading the page again opens it where it was.
function lies(book) { try { book ? sessionStorage.setItem(OPEN, JSON.stringify(book)) : sessionStorage.removeItem(OPEN); } catch { /* storage is not allowed here */ } }
export async function reopen() {
  let book = null;
  try { book = JSON.parse(sessionStorage.getItem(OPEN)); } catch { /* nothing was open */ }
  const item = book && known(book.first);
  if (item) await opening(item, book.mode, { place: { id: item.id, i: item.i, offset: item.offset }, quiet: true, original: book.original, done: item.done });
}
export function onWord(explain) { paper.follow(explain, moved); scroll.follow(explain, moved, drawModes); }
onNotes(() => (held() ? paper : scroll).pins());
// The bookmarks and notes of the open book, each with the way to it.
export function drawMarks() {
  const { item } = open, here = held() ? memory.marks.filter(mark => mark.id >= item.first && mark.id < item.first + item.of).sort((one, other) => one.id - other.id || one.i - other.i) : [];
  $("marks").hidden = !here.length;
  $("marks").replaceChildren(make("span", t("bookmark")), ...here.map(({ id, i, offset }) => button(t("page_n", { page: numberOf(id) }), () => { $("aa").click(); toPlace({ id, i, offset }).catch(trouble); }, "act lined")));
  const notes = notesHere();
  $("notes").hidden = !notes.length;
  $("notes").replaceChildren(make("span", t("notes")), ...notes.map(note => {
    const el = button("", () => { $("aa").click(); toPlace(note).then(() => showNote(note)).catch(trouble); }, "act lined");
    el.append(make("small", t("page_n", { page: numberOf(note.id) })), make("span", note.text));
    return el;
  }));
}
export const placeNow = () => held() ? paper.place() : scroll.placeNow();
onLeave(() => { paper.stop(); scroll.stop(); moved(placeNow()); lies(null); draw(); });

const entry = item => ({ kind: item.kind, first: item.first, title: item.title, by: item.by, of: item.of, id: item.id, i: item.i ?? 0, at: numberOfItem(item), ...item.minutes && { minutes: item.minutes }, ...item.url && { url: item.url }, ...item.heads && { heads: item.heads }, ...item.own && { own: item.own }, scan: Boolean(item.scan) });
const at = ({ id, i }) => `${id}/${i ?? 0}`;
const numberOfItem = item => item.id - item.first + 1;

export async function begin(item, from, { spoken = false, read = false, mode = read ? "tome" : memory.opens } = {}) {
  if (mode) return opening(item, mode, { from });
  waiting.item = item;
  await askWay(item, from, spoken, chooseWay);
}
export async function chooseWay(mode) {
  const { item } = waiting;
  if (!item) return;
  waiting.item = null;
  halt();
  const run = ++visit;
  await choseWay(mode);
  if (run !== visit) return;
  memory.opens = $("opens").value = mode;
  remember();
  if (await opening(item, mode, { from: $("said").getBoundingClientRect() })) tell(t("from_now_on"), [[t("undo"), () => { memory.opens = $("opens").value = ""; remember(); hush(); }]], 4000);
}

const flyTo = (id, from) => $(id) && fly($(id), from);
let visit = 0, pending = null;
// `decided` settles once it is known what a new request means for a book that is still opening.
export function waitToOpen(decided) { pending?.requests.push(decided); }
export function readOnceOpen() {
  if (pending) pending.options.read = true;
  return Boolean(pending);
}
async function stillHere(run) {
  while (run === visit && pending?.requests.length) await Promise.all(pending.requests.splice(0));
  return run === visit;
}
// Whatever is still on its way must not open over a screen the reader has gone to since.
function stop() {
  visit++;
  if (pending) for (const row of $("cards").children) row.classList.remove("passed");
  pending = null;
}
onChange(stop);
// Calls off a book that is still on its way, and leaves one that is already open alone.
export function stopOpening() { if (pending) stop(); }
export async function opening(item, mode, { from = null, place = null, quiet = false, original = false, done = false } = {}) {
  const run = ++visit;
  settleDown();
  halt();
  anchor = null;
  waiting.item = null;
  if (reading() && open.item) moved(placeNow());
  if (!quiet || open.item?.first !== item.first) { paper.empty(); scroll.empty(); }
  const old = known(item.first), back = !place && old && !item.chosen && !old.done ? { id: old.id, i: old.i, offset: old.offset } : null;
  const left = !place && old && item.chosen && !old.done && at(old) !== old.glance && at(old) !== at(item) ? { id: old.id, i: old.i, offset: old.offset ?? 0 } : null;
  const to = place ?? back ?? { id: item.id, i: item.i ?? 0, offset: 0 };
  const kept = touch({ ...entry(item), id: to.id, i: to.i, at: to.id - item.first + 1, done: Boolean(done) });
  // A scene that was only looked at is no place to come back to.
  if (item.chosen) kept.glance = at(to);
  Object.assign(open, { item: kept, original, story: null });
  $("tostory").hidden = true;
  document.body.dataset.kind = kept.kind;
  document.body.dataset.mode = mode;
  $("app").style.setProperty("--cloth", clothes(kept.title)[0]);
  dress(kept);
  $("title").textContent = kept.title;
  $("where").textContent = "";
  $("number").textContent = `${kept.at} / ${kept.of}`;
  // A question that came up after the tap still waits for its answer.
  if (!state.asking) hush();
  view("read");
  enter("read", kept);
  clear();
  const story = kept.kind === "book" ? get(`/api/page/${to.id}/go/story`).catch(() => null) : null;
  try {
    const article = kept.kind === "article";
    if (from && !article && mode === "tome") flyTo("title", from);
    if (article && (!kept.heads || !kept.minutes)) await get(`/api/page/${kept.first}`).then(page => { kept.minutes = page.minutes; kept.heads = page.contents; });
    if (!kept.language) kept.language = (await get(`/api/page/${to.id}`)).language;
    if (run !== visit) return false;
    if (mode === "own" && !article) {
      if (from) flyTo("title", from);
      quiet ? await paper.build(to) : await paper.openAt(kept, to);
      if (run !== visit) return false;
      setMood("ready");
      $("book").focus({ preventScroll: true });
    } else {
      await during(onItsWay(), () => scroll.show(to, mode === "tome"));
      if (run !== visit) return false;
      setMood("ready");
      if (article && from && !back) flyTo("headline", from);
      if (article && back && (back.i || back.id !== kept.first)) tell(t("where_you_stopped"), [], 2600);
      $("reader").focus({ preventScroll: true });
    }
    if (run !== visit) return false;
    dressReader();
    story?.then(found => { if (run === visit) { open.story = found; drawFront(placeNow()); } });
    if (mode === "tome" && !quiet) { await nap(400); if (run === visit && moodNow() !== "listening") listen(); }
    if (left && run === visit) keepPlace(left);
    return true;
  } catch (error) {
    if (run !== visit) return false;
    trouble(error, [[t("retry"), () => opening(kept, mode, { place: to, original })]], 0);
    return false;
  }
}

// A scene opens elsewhere in a book that is being read, so the page the reader had reached gets a bookmark.
function keepPlace(place) {
  const fresh = memory.marks.some(mark => at(mark) === at(place)) ? null : { language: shown(), ...place };
  if (fresh) memory.marks.push(fresh);
  remember();
  tell(t("talk_marked", { x: numberOf(place.id) }), [[t("say_resume"), () => { hush(); memory.marks = memory.marks.filter(mark => mark !== fresh); toPlace(place).catch(trouble); }]], 9000);
}

export async function openFound(item, row, options = {}) {
  halt();
  if (item.away === "link") return false;
  hush();
  const run = ++visit;
  pending = { requests: [], options };
  if (item.away === "bring") {
    try { await bring(item, row); }
    catch (error) {
      if (!await stillHere(run) || !rowFor(item)) return false;
      pending = null;
      const again = () => { hush(); if (rowFor(item)) openFound(item, rowFor(item), options).catch(trouble); };
      options.failed?.(error);
      if (SPENT.includes(error.code)) trouble(error);
      else trouble(error, [[t("retry"), again]], 0);
      return false;
    }
    // The rows may have been written again in another language.
    if (!await stillHere(run)) return false;
    row = rowFor(item);
    if (!row) return false;
  }
  const from = row?.querySelector(".about b").getBoundingClientRect();
  if (row) passOthers(row);
  setMood("done");
  if (item.site && item.first === undefined || item.kind === "article" && !item.heads) await fetchArticle(item);
  await nap(still.matches ? 0 : 300);
  if (!await stillHere(run) || row && !rowFor(item)) return false;
  pending = null;
  remember();
  if (await begin(item.kind === "book" ? { ...item, chosen: item.scene } : item, from, options) === false) return false;
  options.opened?.();
  return true;
}
export async function take(item, el, options = {}) {
  halt();
  hush();
  const front = el?.querySelector(".cover") ?? null, from = (front ?? el?.querySelector("b"))?.getBoundingClientRect(), place = item.id ? { id: item.id, i: item.i ?? 0, offset: item.offset ?? 0 } : null, mode = options.mode ?? (options.read ? "tome" : memory.opens);
  const to = item.done ? { id: item.first, i: 0, offset: 0 } : place;
  if (!mode) return begin({ ...item, ...to }, from, options);
  if (item.kind === "article" || mode === "tome" || !front) return opening(item, mode, { from, place: to });
  front.style.visibility = "hidden";
  const run = ++visit, flight = travel(item, from, paper.lying());
  flight.then(ghost => setTimeout(() => ghost?.remove(), 330));
  await flight;
  if (run !== visit) return false;
  return opening(item, "own", { place: to });
}
onTake((item, el) => take(item, el).catch(trouble));
showsAs("read", item => opening(item, memory.opens || document.body.dataset.mode, { place: { id: item.id, i: item.i, offset: item.offset }, quiet: false }));

export function goBack() {
  if (!way.trail.length) return false;
  const was = reading(), { item } = open, title = was && ($("headline")?.isConnected && isArticle() && !document.body.classList.contains("deep") ? $("headline") : $("title")).getBoundingClientRect(), closed = was && held() ? paper.lying() : null;
  way.here = way.trail.pop();
  hush();
  if (closed && way.here.place === "shelf") { settleOn(item, closed); return true; }
  show(way.here);
  if (was && way.here.place === "home") joinRecent(item, title);
  if (was && way.here.place === "results") rowBack?.(item, title);
  return true;
}
let rowBack = null;
export const onRowBack = act => { rowBack = act; };
export function goHome() {
  const was = reading(), { item } = open, title = was && (isArticle() && $("headline") ? $("headline") : $("title")).getBoundingClientRect(), fresh = was && item.fresh !== false;
  home();
  if (!was) return;
  joinRecent(item, title);
  if (fresh) { item.fresh = false; remember(); tell(t("on_shelf_now"), [], 3600); }
}

// Each mode shows a place by its own lines, so going to and fro would drift back. Someone who has not moved returns to where they were.
let anchor = null;
function placeToKeep() {
  const now = placeNow(), was = anchor;
  if (!was || now.id !== was.from.id || now.i !== was.from.i) return now;
  const stayed = own() ? now.offset === was.landed.offset : (now.offset ?? 0) <= (was.from.offset ?? 0);
  return stayed ? was.from : now;
}
export async function setMode(mode) {
  if (document.body.dataset.mode === mode) return;
  const place = placeToKeep(), article = isArticle();
  halt();
  scroll.closeNote();
  paper.closeMeaning();
  closeNote();
  const change = () => grow(() => { document.body.dataset.mode = mode; drawModes(); });
  if (article) { change(); setMood("ready"); return; }
  const before = $(own() ? "book" : "reader");
  if (!still.matches) await before.animate([{ opacity: 1, scale: 1 }, { opacity: 0, scale: mode === "own" ? 1 : .975 }], { duration: 200, easing: "ease-in" }).finished;
  if (!reading()) return;
  moved(place);
  change();
  (mode === "own" ? scroll : paper).empty();
  await (mode === "own" ? paper.build(place) : scroll.show(place));
  anchor = { from: place, landed: placeNow() };
  if (!still.matches) $(mode === "own" ? "book" : "reader").animate([{ opacity: 0, scale: mode === "own" ? .975 : 1 }, { opacity: 1, scale: 1 }], { duration: 380, easing: GLIDE });
  setMood("ready");
}
export async function listen(again = false) {
  if (!reading()) return;
  try { if (own()) await setMode("tome"); } catch (error) { return trouble(error); }
  if (!reading()) return;
  hush();
  return scroll.readAloud(again);
}
export function pause() { halt(); drawModes(); setMood("ready"); }

export async function reload() {
  anchor = null;
  const { id, i } = placeNow(), was = $(held() ? "book" : "reader");
  scroll.closeNote();
  paper.closeMeaning();
  closeNote();
  dressReader();
  await during(onItsWay(), () => held() ? paper.build({ id, i, offset: 0 }) : scroll.show({ id, i }, true));
  if (!still.matches) was.animate([{ opacity: .15 }, { opacity: 1 }], { duration: 500 });
}
export async function original(on = !open.original) {
  if (open.original === on) return;
  open.original = on;
  await reload();
}
export async function relay() { if (reading() && held()) await paper.resized(); }

// Opens the book offered to new readers, at the first words of its story.
export async function openExample(example) {
  const { first, title, author, pages, site, language, name } = example, { view: from } = document.body.dataset;
  try {
    if (site) return await openFound({ kind: "article", site, language, name, title, by: author });
    const story = await get(`/api/page/${first}/go/story`);
    if (document.body.dataset.view !== from) return;
    await begin({ kind: "book", first, title, by: author, of: pages, id: story?.id ?? first, i: story?.heading ?? story?.scene ?? 0 });
  } catch (error) { trouble(error, [[t("retry"), () => { hush(); openExample(example); }]], 0); }
}

export async function toPlace(to) {
  if (!held()) return scroll.goTo(to);
  await during(onItsWay(), () => paper.build(to));
  if (!still.matches) $("book").animate([{ opacity: .15 }, { opacity: 1 }], { duration: 400 });
}
export async function movePages({ by, to, part, last: end }) {
  if (isArticle() && by) { $("reader").scrollBy({ top: $("reader").clientHeight * .8 * Math.sign(by), behavior: still.matches ? "instant" : "smooth" }); return true; }
  const { id } = placeNow(), of = open.item.of, number = numberOf(id);
  if (held() && Math.abs(by) === 1) return await paper.turn(by) !== false;
  const wanted = by !== undefined ? number + by : part !== undefined ? of * part / 100 : to ?? of - end, goal = Math.round(between(1, wanted, of));
  if (goal === number && by) { tell(t(by > 0 ? "last_page" : "first_page"), [], 2600); return false; }
  await toPlace({ id: first() + goal - 1, i: 0 });
  return true;
}
// Whether the reader is still at the place from which a move began, and has asked for nothing else since.
function fromHere(wanted) {
  const run = visit, { id, i } = placeNow();
  const same = now => now.id === id && now.i === i;
  return () => run === visit && reading() && wanted() && same(placeNow());
}
export async function moveChapters({ by, to }, wanted = () => true) {
  let place = placeNow();
  const here = fromHere(wanted);
  const steps = to !== undefined ? ["start", ...Array(between(0, Math.round(to) - 1, MOST_CHAPTERS)).fill("next")] : Array(between(1, Math.abs(Math.round(by)), MOST_CHAPTERS)).fill(by < 0 ? "back" : "next");
  for (const step of steps) {
    const next = await get(`/api/page/${place.id}/go/${step}?scene=${place.i ?? place.scene ?? 0}`);
    if (!here()) return false;
    if (!next) { tell(t("no_chapter"), [], 4000); return false; }
    place = { id: next.id, i: next.scene };
  }
  await toPlace({ ...place, offset: 0 });
  return true;
}
// Goes to where the story itself begins. The answer is null when that is not known.
export async function toStory(wanted = () => true) {
  const here = fromHere(wanted), story = await get(`/api/page/${placeNow().id}/go/story`);
  if (!here()) return false;
  if (!story) return null;
  await toPlace({ id: story.id, i: story.heading ?? story.scene, offset: 0 });
  return true;
}
export function finished() {
  open.item.done = true;
  remember();
  draw();
  moment("done", 1200);
  tell(t("finished_one"), [], 3000);
}
export const wordsHere = () => !reading() ? "" : held() ? paper.wordsHere() : scroll.wordsHere();
export const reached = () => isArticle() ? null : held() ? paper.reached() : scroll.reached();
export const pageHere = () => held() ? paper.wordsHere() : scroll.pageHere();
addEventListener("pagehide", () => { if (reading() && open.item) moved(placeNow()); });
let sized = 0;
addEventListener("resize", () => { clearTimeout(sized); sized = setTimeout(() => { if ($("typing").hidden) relay().catch(trouble); }, 150); });
