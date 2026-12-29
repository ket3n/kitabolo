import { $, button, get, isArticle, lettersFor, make, memory, minutes, own, reading, remember, send, still, t } from "./base.js";
import { notesHere, offsetIn, pin, pinned } from "./notes.js";
import { aloud, confirm, hush, moodNow, setMood, tell, trouble } from "./mood.js";
import { draw, first, languageOf, last, load, mine, numberOf, open, prepare, same, sentenceAt, setting, shown, stayed, trace, underline, wordless } from "./text.js";
import { halt, sing, speak, voice } from "./voice.js";

const SCENE_LETTERS = 700, SHORT_SCENE = 450, MOST_WORDLESS = 3, ABOVE = 60, PIN = 26;
const box = $("reader"), text = $("text"), marker = $("marker");
const page = { blocks: [], run: 0, busy: false, at: null, next: null, empty: 0, pull: 0, grip: false, top: 0 };
let explain = () => {}, moved = () => {}, begun = () => {};
export function follow(asked, went, started) { explain = asked; moved = went; begun = started; }

const paras = () => [...text.querySelectorAll("p[data-id]")];
const wordsOf = p => [...p.querySelectorAll(":scope > span")];
const placeOf = p => ({ id: Number(p.dataset.id), i: Number(p.dataset.i), offset: 0 });
const paraAt = to => {
  const all = paras();
  return all.find(p => Number(p.dataset.id) === to.id && Number(p.dataset.i) >= (to.i ?? 0)) ?? all.find(p => Number(p.dataset.id) === to.id) ?? all[0];
};
// A space at the start is not drawn, but it counts as a letter.
const before = p => Number(p.dataset.before ?? 0);
function wordAt(p, offset) {
  let at = before(p);
  for (const word of wordsOf(p)) { at += word.textContent.length + 1; if (at > offset) return word; }
  return wordsOf(p).at(-1);
}
function offsetOf(word) {
  let at = before(word.parentNode);
  for (let el = word.previousElementSibling; el; el = el.previousElementSibling) if (el.matches("span")) at += el.textContent.length + 1;
  return at;
}

function sectionOf(block, near) {
  const section = make("section");
  section.dataset.block = block.id;
  section.lang = shown();
  if (block.state !== "ready") {
    const p = wordless(block, retry);
    Object.assign(p.dataset, { id: block.id, i: 0 });
    section.append(p);
    return section;
  }
  block.paras.forEach((_, i) => {
    const { words: set, look, drawing } = setting(block, i), words = [...set.matchAll(/(\S+)(\s*)/g)], own = block.paras[i].match(/\S+/g) ?? [];
    if (!words.length) return;
    const p = make("p", "", look), gap = near === undefined ? -1 : i - near + 1;
    Object.assign(p.dataset, { id: block.id, i, before: set.search(/\S/) });
    draw(p, block.id, i, drawing);
    trace(p);
    p.lang = languageOf(block, i);
    if (block.heads.has(i)) Object.assign(p, { role: "heading", ariaLevel: 3 });
    if (gap >= 0 && gap < 3) { p.classList.add("lit"); p.style.setProperty("--i", gap); p.onanimationend = e => { if (e.target === p) p.classList.remove("lit"); }; }
    p.append(...words.flatMap(([, word, space], n) => [wordSpan(word, own[n]), /[\n\u00a0]/.exec(space)?.[0] ?? " "]));
    section.append(p);
  });
  if (block.trouble) tell(block.trouble, [[t("retry"), () => { hush(); retry(block); }]], 0);
  else if (block.late) tell(t("slow_words"), [], 0);
  return section;
}
async function retry(block) {
  setMood("thinking");
  try { const again = await load(block.id, block.state === "failed" || Boolean(block.trouble)); replace(again); } catch (error) { return trouble(error); }
  setMood("ready");
}
// Shows a translation that arrived late, unless its page is being read aloud and the words must stay.
export async function better(block) {
  await lettersFor(block);
  if (page.blocks.includes(block) && !aloud.on) replace(block);
}
function replace(block) {
  const here = placeNow(), was = paraAt(here)?.getBoundingClientRect().top, marked = Boolean(page.at);
  page.blocks = page.blocks.map(one => one.id === block.id ? block : one);
  text.querySelector(`[data-block="${block.id}"]`)?.replaceWith(sectionOf(block));
  const p = paraAt(here);
  if (marked && !page.at.isConnected) page.at = p ? wordAt(p, 0) : null;
  dress();
  // The new words take another height, and the paragraph being read stays where it was.
  if (p && was !== undefined) box.scrollBy({ top: p.getBoundingClientRect().top - was, behavior: "instant" });
}

function dress() {
  text.querySelectorAll(".masthead, .end").forEach(el => el.remove());
  const { item } = open;
  if (isArticle() && page.blocks[0]?.id === first()) {
    const head = make("div", "", "masthead"), title = make("h2", item.title);
    title.id = "headline";
    head.append(title, make("span", `${item.by}, ${t("time_read", { time: minutes(item.minutes) })}`));
    marker.after(head);
  }
  if (page.blocks.at(-1)?.id === last() && item.url) {
    const end = make("div", "", "end");
    const link = (words, href) => Object.assign(make("a", words), { href, target: "_blank", rel: "noreferrer" });
    end.append(make("span", t("from_site", { site: item.by })), link("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0/"), link(t("open_original"), item.url), make("p", t("left_out")));
    text.append(end);
  }
  drawContents();
  ink();
  pins();
  place();
}

export function stop() { page.run++; }
export function empty() {
  stop();
  Object.assign(page, { blocks: [], busy: false, at: null, next: null, from: null, line: null, pull: 0 });
  text.querySelectorAll("section, .masthead, .end").forEach(el => el.remove());
  $("contents").replaceChildren();
}
export async function show(to, sweep = false) {
  const run = ++page.run, block = await load(to.id);
  await lettersFor(block);
  if (run !== page.run) return false;
  empty();
  page.blocks = [block];
  marker.after(sectionOf(block, sweep ? to.i ?? 0 : undefined));
  dress();
  const p = paraAt(to);
  page.at = p ? wordAt(p, to.offset ?? 0) : null;
  if (isArticle() && to.id === first() && !to.i) box.scrollTo({ top: 0, behavior: "instant" });
  else if (p && isArticle() && own()) box.scrollTo({ top: p.offsetTop - ABOVE, behavior: "instant" });
  else if (p) centre(page.at ?? p, false);
  here(p);
  stayed(to.id);
  prepare(to.id + 1);
  check();
  return true;
}

async function add(way) {
  const run = page.run, id = way > 0 ? page.blocks.at(-1).id + 1 : page.blocks[0].id - 1;
  if (id < first() || id > last()) return false;
  const block = await load(id);
  if (run !== page.run || page.blocks.some(one => one.id === id)) return false;
  const section = sectionOf(block), high = box.scrollHeight;
  if (way > 0) { page.blocks.push(block); [...text.querySelectorAll("section")].at(-1).after(section); }
  else { page.blocks.unshift(block); marker.after(section); }
  dress();
  if (way < 0) box.scrollTop += box.scrollHeight - high;
  return true;
}
// Brings in more of the text when the reader comes near its edge. Reading a scanned page costs money, so only a reader who moves towards it brings it in.
async function check() {
  if (page.busy || !page.blocks.length || !reading() || box.offsetParent === null) return;
  const { scan } = open.item, { pull, run } = page, below = box.scrollHeight - box.scrollTop - box.clientHeight, near = box.clientHeight * (scan ? .3 : 1.1);
  const down = page.blocks.at(-1).id < last() && below < near && (!scan || pull > 0), up = page.blocks[0].id > first() && box.scrollTop < 260 && (!scan || pull < 0);
  if (!down && !up) return;
  Object.assign(page, { busy: true, pull: 0 });
  let waited = false;
  const slow = setTimeout(() => { if (scan && !aloud.on) { waited = true; setMood("thinking"); } }, 350);
  const more = await add(down ? 1 : -1).catch(error => { if (run === page.run) trouble(error); return false; });
  clearTimeout(slow);
  if (run !== page.run) return;
  if (waited && moodNow() === "thinking") setMood("ready");
  page.busy = false;
  if (more && !scan) check();
}
function pull(way) { page.pull = way; check(); }
let touched = 0;
box.addEventListener("wheel", e => pull(Math.sign(e.deltaY)), { passive: true });
box.addEventListener("touchstart", e => { touched = e.touches[0].clientY; }, { passive: true });
box.addEventListener("touchmove", e => pull(Math.sign(touched - e.touches[0].clientY)), { passive: true });
box.addEventListener("keydown", e => { if (e.target !== box) return; const way = { ArrowDown: 1, PageDown: 1, End: 1, " ": e.shiftKey ? -1 : 1, ArrowUp: -1, PageUp: -1, Home: -1 }[e.key]; if (way) pull(way); });
box.addEventListener("pointerdown", () => { page.grip = true; });
for (const kind of ["pointerup", "pointercancel"]) addEventListener(kind, () => { page.grip = false; });

const names = new Map();
function namesOf({ first, heads, language }) {
  const code = shown(), key = `${first} ${code}`, written = heads.map(head => head.text);
  if (code === language) return written;
  if (!names.has(key)) {
    names.set(key, null);
    get(`/api/page/${first}/contents?language=${code}`).catch(() => written).then(list => { names.set(key, list); if (reading() && isArticle() && page.blocks.length) { drawContents(); place(); } });
  }
  return names.get(key);
}
function drawContents() {
  const heads = isArticle() ? open.item.heads ?? [] : [], named = heads.length ? namesOf(open.item) : [];
  $("contents").replaceChildren(...!named ? [] : heads.map(({ id, i }, n) => {
    const li = make("li"), loaded = text.querySelector(`p[data-id="${id}"][data-i="${i}"]`);
    li.append(button(loaded ? loaded.textContent.trim() : named[n], () => goTo({ id, i })));
    li.dataset.id = id;
    li.dataset.i = i;
    return li;
  }));
}
export async function goTo(to) {
  const was = aloud.on;
  halt();
  Object.assign(page, { next: null, pull: 0 });
  if (!page.blocks.some(block => block.id === to.id)) { if (!await show(to)) return; }
  const p = paraAt(to);
  if (!p) return;
  page.at = wordAt(p, to.offset ?? 0);
  here(p);
  if (isArticle()) box.scrollTo({ top: p.offsetTop - ABOVE, behavior: still.matches ? "instant" : "smooth" });
  else centre(page.at ?? p);
  moved(placeOf(p));
  if (was) readAloud();
}

function centre(el, smooth = true) {
  const topOf = it => it.getBoundingClientRect().top, y = topOf(el) - topOf(box), high = box.clientHeight, p = el.closest("p.scene, p.head");
  // The first line under a picture goes lower, so that the whole picture is seen.
  const above = p && topOf(el) === topOf(p.firstElementChild ?? p) ? Math.min(high * .6, topOf(el) - topOf(p) + 50) : 0;
  box.scrollTo({ top: box.scrollTop + y - Math.max(high * .3, above), behavior: smooth && !still.matches ? "smooth" : "instant" });
}
function here(now) { text.querySelector("p.here")?.classList.remove("here"); now?.classList.add("here"); place(); }
const isSeen = el => { const it = el.getBoundingClientRect(), all = box.getBoundingClientRect(); return it.bottom > all.top && it.top < all.bottom; };
const seenFirst = () => { const top = box.getBoundingClientRect().top + 50; return paras().find(p => p.getBoundingClientRect().bottom > top) ?? paras().at(-1); };

export function placeNow() {
  const p = !isArticle() || aloud.on || !own() ? page.at?.isConnected ? page.at.parentNode : seenFirst() : seenFirst();
  if (!p) return { id: open.item.id, i: open.item.i ?? 0, offset: open.item.offset ?? 0 };
  return { ...placeOf(p), offset: page.at?.parentNode === p ? offsetOf(page.at) : 0 };
}
function place() {
  if (!open.item || !page.blocks.length || !reading()) return;
  const now = isArticle() ? seenFirst() : page.at?.parentNode ?? seenFirst(), number = numberOf(Number(now?.dataset.id ?? first()));
  $("number").textContent = `${number} / ${open.item.of}`;
  if (!isArticle()) return;
  const section = now?.closest("section"), through = section ? Math.min(1, Math.max(0, (box.scrollTop + 50 - section.offsetTop) / section.offsetHeight)) : 0;
  const ended = page.blocks.at(-1).id === last() && box.scrollHeight - box.scrollTop - box.clientHeight < box.clientHeight * .35, part = ended ? 1 : (number - 1 + through) / open.item.of;
  $("named").style.setProperty("--read", part);
  $("where").textContent = ended ? t("finished_one") : t("time_left", { time: minutes(open.item.minutes * (1 - part)) });
  const head = $("headline");
  document.body.classList.toggle("deep", !head || box.scrollTop > head.offsetTop + head.offsetHeight - 20);
  open.item.part = part;
  const at = [...$("contents").children].findLastIndex(li => { const p = text.querySelector(`p[data-id="${li.dataset.id}"][data-i="${li.dataset.i}"]`); return p ? p.offsetTop - box.scrollTop < box.clientHeight * .45 : Number(li.dataset.id) < Number(now?.dataset.id); });
  [...$("contents").children].forEach((li, n) => li.classList.toggle("here", n === at));
}
let noted = 0;
box.addEventListener("scroll", () => {
  place();
  if (page.grip) page.pull = Math.sign(box.scrollTop - page.top);
  page.top = box.scrollTop;
  check();
  clearTimeout(noted);
  noted = setTimeout(() => {
    if (!aloud.on && page.at && !isSeen(page.at)) page.at = null;
    if (reading() && box.offsetParent !== null && !aloud.on) moved(placeNow());
  }, 400);
}, { passive: true });

export async function skip(by) {
  if (!page.blocks.length) return;
  const all = paras(), at = all.indexOf(page.at?.parentNode), to = all[at + by];
  if (!to) { if (!await add(by).catch(() => false)) return tell(t(by > 0 ? "last_page" : "first_page"), [], 2600); return skip(by); }
  return goTo(placeOf(to));
}

function sentences(p) {
  const out = [];
  let words = [], size = 0;
  const push = () => { if (/\p{L}/u.test(words.map(w => w.textContent).join(""))) out.push(words); words = []; size = 0; };
  for (const span of wordsOf(p)) {
    words.push(span);
    size += span.textContent.length + 1;
    if ((/[।.!?॥]["'”’)]*$/.test(span.textContent) && size > 35) || (/[,;:]$/.test(span.textContent) && size > 80) || size > 150) push();
  }
  push();
  return out;
}
// A heading may be shown in other letters than the book has, and only the book's own words are read aloud.
function wordSpan(word, own) {
  const span = make("span", word);
  if (own && own !== word) span.dataset.said = own;
  return span;
}
const said = line => line.map(word => word.dataset.said ?? word.textContent).join(" ");

function point(word, line) {
  page.at = word;
  Object.assign(marker.style, { opacity: 1, width: `${word.offsetWidth + 6}px`, height: `${word.offsetHeight}px`, transform: `translate(${word.offsetLeft + word.parentNode.offsetLeft - 3}px,${word.offsetTop + word.parentNode.offsetTop}px)` });
  if (!word.parentNode.classList.contains("here")) here(word.parentNode);
  const y = word.getBoundingClientRect().top - box.getBoundingClientRect().top;
  if (y < box.clientHeight * .15 || y > box.clientHeight * .62) centre(word);
  page.line = line;
  spoken();
}
export function spoken() {
  if (!CSS.highlights) return;
  if (memory.follow === "shade" || !aloud.on || !page.line?.[0].isConnected) return CSS.highlights.delete("spoken");
  const range = document.createRange();
  range.setStart(page.line[0].firstChild, 0);
  range.setEnd(page.at.firstChild, page.at.textContent.length);
  CSS.highlights.set("spoken", new Highlight(range));
}

export function quiet() {
  aloud.on = false;
  CSS.highlights?.delete("spoken");
  marker.style.opacity = 0;
}

export async function readAloud(again = false) {
  if (!page.blocks.length) return;
  halt();
  const run = voice.run;
  let p = page.next ?? (page.at?.isConnected ? page.at.parentNode : seenFirst()), letters = 0, start = page.next ? null : page.at;
  page.next = null;
  if (again && page.from?.isConnected) { p = page.from; start = null; }
  if (!p) return;
  page.from = p;
  aloud.on = true;
  begun();
  setMood("ready");
  const fetched = new Map(), sound = (line, id) => {
    if (!line) return null;
    if (!fetched.has(line[0])) { const got = send("/api/speak", { text: said(line), language: line[0].parentNode.lang || shown(), page: id }); got.catch(() => {}); fetched.set(line[0], got); }
    return fetched.get(line[0]);
  };
  const after = async at => { const all = paras(), n = all.indexOf(at); if (all[n + 1]) return all[n + 1]; return await add(1) ? paras()[n + 1] : null; };
  try {
    while (p) {
      const lines = sentences(p), id = Number(p.dataset.id), next = after(p);
      next.catch(() => {});
      if (p.classList.contains("plain")) return void pass(p, next, run);
      page.empty = 0;
      for (let n = Math.max(0, start ? lines.findIndex(line => line.includes(start)) : 0); n < lines.length; n++) {
        const line = lines[n], ready = sound(line, id);
        if (letters + said(line).length < SCENE_LETTERS) { if (lines[n + 1]) sound(lines[n + 1], id); else next.then(to => to && run === voice.run && sound(sentences(to)[0], Number(to.dataset.id)), () => {}); }
        const got = await ready;
        if (run !== voice.run) return;
        voice.saying = said(line);
        letters += voice.saying.length;
        await sing(got, run, at => line[at] && point(line[at], line));
        if (run !== voice.run) return;
        if (letters >= SCENE_LETTERS && n + 1 < lines.length) { page.at = lines[n + 1][0]; return ask(run); }
      }
      moved(placeOf(p));
      stayed(id);
      start = null;
      const to = await next;
      if (run !== voice.run) return;
      if (!to) return finish();
      p = to;
      page.at = wordsOf(p)[0] ?? null;
      if (letters >= SHORT_SCENE && letters >= SCENE_LETTERS) return ask(run);
    }
  } catch (error) {
    if (run !== voice.run) return;
    halt();
    trouble(error);
  }
}
async function pass(p, next, run) {
  const to = await next.catch(() => null);
  if (run !== voice.run) return;
  if (!to) return finish();
  if (++page.empty >= MOST_WORDLESS) { page.empty = 0; page.next = to; return ask(run); }
  await speak(p.firstChild.textContent);
  if (voice.run !== run + 1) return;
  page.next = to;
  readAloud();
}
function ask(run) {
  if (run !== voice.run) return;
  halt();
  moved(placeNow());
  confirm(t("go_on"), () => readAloud());
  speak(t("go_on"));
}
function finish() {
  halt();
  page.at = null;
  open.item.done = true;
  moved({ ...placeOf(paras().at(-1)), end: true });
  setMood("ready");
  tell(t("finished_one"), [], 4000);
}

export function ink() {
  if (!CSS.highlights) return;
  const ranges = memory.lines.filter(mine).flatMap(({ id, i, from, to }) => {
    const p = text.querySelector(`p[data-id="${id}"][data-i="${i}"]`);
    if (!p) return [];
    const range = document.createRange();
    range.setStartBefore(wordAt(p, from));
    range.setEndAfter(wordAt(p, to - 1));
    return [range];
  });
  CSS.highlights.set("kept", new Highlight(...ranges));
}
export function pins() {
  text.querySelectorAll(".pin").forEach(el => el.remove());
  const taken = new Map();
  for (const note of notesHere()) {
    const p = text.querySelector(`p[data-id="${note.id}"][data-i="${note.i}"]`);
    if (!p) continue;
    const el = pin(note), before = taken.get(p) ?? 0;
    taken.set(p, before + 1);
    el.style.top = `${wordAt(p, offsetIn(note))?.offsetTop + before * PIN}px`;
    p.append(el);
  }
  pinned();
}
export const pageHere = () => [...text.querySelectorAll("p[data-id]")].filter(isSeen).map(p => said([...wordsOf(p)])).join(" ");
export function reached() {
  const p = aloud.on && page.at?.isConnected ? page.at.parentNode : [...text.querySelectorAll("p[data-id]")].filter(isSeen).at(-1);
  return p && { ...placeOf(p), share: 1 };
}
export const wordsHere = () => aloud.on && page.line ? said(page.line) : text.querySelector("p.here")?.textContent ?? "";

export function closeNote() {
  const note = document.querySelector(".note"), word = document.querySelector(".asked"), inside = note?.contains(document.activeElement);
  note?.remove();
  word?.classList.remove("asked");
  if (inside) word?.focus({ preventScroll: true });
  document.body.classList.remove("noted");
}
function note(word, asked) {
  closeNote();
  const el = make("aside", "", "note"), body = make("div"), p = word.parentNode, offset = offsetOf(word), words = " ".repeat(before(p)) + wordsOf(p).map(w => w.textContent).join(" ");
  const line = { id: Number(p.dataset.id), i: Number(p.dataset.i), ...sentenceAt(words, offset, offset + word.textContent.length) };
  word.classList.add("asked");
  word.tabIndex = -1;
  body.setAttribute("role", "status");
  el.append(make("q", asked), body, button(t(same(line) < 0 ? "underline_this" : "underline_off"), () => { underline(line); remember(); ink(); closeNote(); }), button(t("close"), closeNote));
  document.body.classList.add("noted");
  p.append(el);
  if (getComputedStyle(el).position === "absolute") el.style.top = `${word.offsetTop}px`;
  explain({ word: asked, sentence: words.slice(line.from, line.to), page: line.id }, body).then(() => el.scrollIntoView({ block: "nearest", behavior: still.matches ? "auto" : "smooth" }));
}
text.onclick = e => {
  if (!e.target.matches("p[data-id] > span") || !getSelection().isCollapsed) { if (!e.target.closest(".note")) closeNote(); return; }
  askAbout(e.target);
};
function askAbout(span) {
  const word = span.textContent.replace(/^[^\p{L}\p{M}]+|[^\p{L}\p{M}]+$/gu, "");
  if (word) { halt(); note(span, word); }
}
function goToWord(word) {
  if (!word) return;
  word.tabIndex = -1;
  word.focus({ preventScroll: true });
  if (!isSeen(word)) centre(word);
}
// Without a pointer, Enter steps into the text, the arrows go from word to word, and Enter asks about one.
box.addEventListener("keydown", e => {
  const word = e.target.matches("p[data-id] > span") ? e.target : null;
  if (!word) {
    if (e.target === box && e.key === "Enter") { halt(); goToWord(page.at?.isConnected ? page.at : seenFirst() && wordsOf(seenFirst())[0]); }
    return;
  }
  const words = [...text.querySelectorAll("p[data-id] > span")], at = words.indexOf(word), beside = way => { const all = paras(), p = all[all.indexOf(word.parentNode) + way]; return p && wordsOf(p)[0]; };
  const act = { ArrowRight: () => goToWord(words[at + 1]), ArrowLeft: () => goToWord(words[at - 1]), ArrowDown: () => goToWord(beside(1)), ArrowUp: () => goToWord(beside(-1)), Enter: () => { askAbout(word); word.parentNode.querySelector(".note button")?.focus({ preventScroll: true }); }, Escape: () => { closeNote(); box.focus({ preventScroll: true }); } }[e.key];
  if (!act) return;
  e.preventDefault();
  e.stopPropagation();
  act();
});
