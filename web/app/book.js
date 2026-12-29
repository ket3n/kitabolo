import { $, button, held, letterSize, lettersFor, make, memory, nap, reading, remember, state, still, t } from "./base.js";
import { cover } from "./covers.js";
import { notesHere, offsetIn, pin, pinned } from "./notes.js";
import { hush, setMood, stay, tell, trouble } from "./mood.js";
import { chapterAt, draw as sketch, first, languageOf, last, LETTER, load, mine, numberOf, onItsWay, open, prepare, same, sentenceAt, setting, shortName, shown, stayed, trace, underline, wordless } from "./text.js";
import { during } from "./wait.js";

const GAP = 40, STRIPS = 9, MOST_LOADED = 40, NARROWEST = 16, WIDEST = 600, EVEN = 22, TRIES = 5, LOW_ROWS = 15, SCENE_ROWS = 9, LEAST_SCENE = 6, DRAWN_ROWS = 12, WORDS_BELOW = 4, GRAND_ROWS = 3, PIN = 26, LOOSE = ["verse", "dated", "greeting"];
const box = $("book");
const book = { at: 0, odd: 0, single: false, wide: 0, high: 0, flow: null, blocks: [], rows: [], columns: [], leaf: null, fresh: new Set(), angle: 0, turning: 0, sum: 0 };
let explain = () => {}, moved = () => {};
// `asked` is called with a word the reader taps, and `went` whenever another page is seen.
export function follow(asked, went) { explain = asked; moved = went; }

/// Puts the leaf down and forgets what is still loading, because a book that cannot be seen cannot be laid out.
export function stop() { if (book.leaf) drop(); book.turning++; }
export function empty() {
  book.turning++;
  Object.assign(book, { leaf: null, flow: null, blocks: [], rows: [], columns: [], at: 0, top: null });
  box.replaceChildren();
}

const step = () => book.single ? 1 : 2;

// Whether this browser knows where to split the long words of a language.
const splitting = {};
function splits(code) {
  if (code in splitting) return splitting[code];
  const word = Object.assign(make("p", "extraordinary understanding", ""), { lang: code });
  word.style.cssText = "position:absolute;visibility:hidden;width:7ch;hyphens:auto;overflow-wrap:normal";
  document.body.append(word);
  const split = word.getClientRects()[0]?.height;
  word.style.hyphens = "manual";
  splitting[code] = split > word.getClientRects()[0]?.height;
  word.remove();
  return splitting[code];
}

function measure(code = shown()) {
  const app = $("app").getBoundingClientRect();
  const space = name => parseFloat(getComputedStyle($("app")).getPropertyValue(name)), top = space("--head"), room = app.height - top - space("--foot"), high = Math.min(900, room);
  const phone = app.width <= 760, size = letterSize(), edge = Math.min(64, high * .07), spread = Math.min(high * .76, (app.width - 150) / 2);
  // Two pages lie side by side only when each has room for comfortable lines.
  book.single = app.width < 900 || spread - edge * 2 < size * NARROWEST;
  const page = book.single ? Math.min(app.width - 20, WIDEST) : spread, line = Math.round(size * (code === "en-IN" ? 1.5 : 1.7)), side = phone ? app.width < 350 ? 18 : 22 : edge;
  const above = phone ? 26 : book.single ? 28 : edge, below = phone ? 46 : above;
  book.wide = Math.floor(page - side * 2);
  book.high = Math.max(1, Math.floor((high - above - below) / line)) * line;
  book.from = top + (room - high) / 2;
  for (const [name, value] of Object.entries({ letters: size, from: book.from, page, high, side, above: above + (high - above - below - book.high) / 2, text: book.wide, lines: book.high, row: line })) box.style.setProperty(`--${name}`, `${value}px`);
  box.classList.toggle("single", book.single);
  box.classList.toggle("low", book.high < LOW_ROWS * line);
  // Even edges tear holes into the lines when they are short or when long words cannot be split.
  box.classList.toggle("even", book.wide >= size * EVEN && splits(code));
}

export function lying() {
  measure(memory.language);
  const app = $("app").getBoundingClientRect(), width = parseFloat(box.style.getPropertyValue("--page")), height = parseFloat(box.style.getPropertyValue("--high"));
  return { left: app.left + (app.width - width) / 2, top: app.top + book.from, width, height };
}

function spot(el, offset) {
  const node = el.firstChild, range = document.createRange(), at = Math.min(Math.max(offset, node.data.search(/\S/)), node.length - 1);
  range.setStart(node, at);
  range.setEnd(node, at + 1);
  return range;
}
const columnAt = left => Math.max(0, Math.floor((left - book.flow.getBoundingClientRect().left + 2) / (book.wide + GAP)));
const columnOf = (row, offset) => columnAt(spot(row.el, offset).getBoundingClientRect().left);

// Begins a chapter with letters of the usual size, and with the quotation mark that a large one leaves out.
function small({ el, quote }) {
  if (!el.classList.contains("grand")) return;
  el.classList.remove("grand");
  if (quote) el.firstChild.data = quote + el.firstChild.data.slice(1);
}
// Lays the loaded pages out in columns that nobody sees, and notes which lines each paper page shows.
function lay() {
  const line = parseFloat(box.style.getPropertyValue("--row"));
  const flow = book.flow = make("div", "", "flow");
  flow.lang = shown();
  book.rows = book.blocks.flatMap(block => block.state === "ready"
    ? block.paras.map((_, i) => setting(block, i)).map(({ words, look, drawing, quote }, i) => ({ id: block.id, i, drawing, quote, el: Object.assign(make("p", words, look), { lang: languageOf(block, i) }, block.heads.has(i) && { role: "heading", ariaLevel: 3 }) })).filter(row => row.el.firstChild)
    : [{ id: block.id, i: 0, el: wordless(block, retry), plain: true }]);
  // Kept on the paragraph itself, because a page is drawn without the heading before it.
  book.rows.forEach(({ el, id, i, drawing }, n) => {
    // The large first letter needs three lines beside it on the same page.
    if (book.high < DRAWN_ROWS * line) { el.classList.remove("drawn", "pictured", "scene", "plate"); small(book.rows[n]); }
    else sketch(el, id, i, drawing);
    const is = (at, look) => Boolean(book.rows[at]?.el.classList.contains(look)), after = is(n - 1, "head");
    if (is(n, "head")) el.classList.add(...after ? [] : ["begins"], ...is(n + 1, "head") ? [] : ["ends"]);
    else if (after) el.classList.add("opens");
    // The space around a poem is always above a paragraph: a last line would take space below it along to the next page.
    else if (n && !is(n, "rest") && !is(n - 1, "rest") && (LOOSE.some(look => is(n, look)) || is(n - 1, "verse") || is(n - 1, "farewell") && !is(n, "farewell"))) el.classList.add("starts");
  });
  for (const id of book.fresh) book.rows.find(row => row.id === id)?.el.classList.add("fresh");
  const shifted = book.shift && book.rows.find(row => row.id === book.shift.id)?.el;
  const begins = book.top && book.rows.findIndex(row => row.id === book.top.id && row.i === book.top.i);
  if (begins > 0) {
    const above = [1, 2, 3].findIndex(n => book.rows[begins - n]?.el.role !== "heading");
    book.rows[begins - (above < 0 ? 3 : above)].el.classList.add("top");
  }
  flow.append(...book.rows.map(row => row.el));
  // Empty lines before a loaded page bring the sentence the reader was at to the top of a screen. They are never drawn.
  if (shifted) {
    const gap = make("div", "", shifted.classList.contains("fresh") ? "gap fresh" : "gap");
    gap.style.height = `${book.shift.lines * parseFloat(box.style.getPropertyValue("--row"))}px`;
    shifted.classList.remove("fresh");
    shifted.before(gap);
  }
  box.replaceChildren(flow);
  // Headings take whole rows, so the lines of facing pages stay level.
  const tall = el => [...el.getClientRects()].reduce((sum, part) => sum + part.height, 0);
  for (const { el } of book.rows.filter(row => row.el.matches(".pictured"))) {
    const less = Math.ceil((tall(el) + WORDS_BELOW * line - book.high) / line);
    if (less > 0) el.style.setProperty("--less", less);
  }
  // A picture that would leave most of a page empty is made smaller, so that it stays with the words before it.
  for (const { el } of book.rows.filter(row => row.el.matches(".scene"))) {
    const before = [...el.previousElementSibling?.getClientRects() ?? []].at(-1), here = el.getClientRects()[0];
    if (!before || here.left < before.left + 2) continue;
    const left = Math.floor((flow.getBoundingClientRect().top + book.high - before.bottom) / line + .02) - 2;
    if (left < LEAST_SCENE || left >= SCENE_ROWS) continue;
    el.style.setProperty("--less", SCENE_ROWS - left);
    box.replaceChildren(flow);
  }
  const heads = book.rows.filter(row => row.el.matches(".head, .rest")).map(({ el }) => [el, tall(el), parseFloat(getComputedStyle(el).paddingBottom)]);
  for (const [el, high, below] of heads) el.style.paddingBottom = `${below + Math.ceil(high / line - .02) * line - high}px`;
  // Columns that were already laid out can keep the old height, so they are made again.
  box.replaceChildren(flow);
  // A large first letter is never cut in two by the end of a page.
  const cut = book.rows.filter(({ el }) => el.matches(".grand") && el.getClientRects().length > 1 && el.getClientRects()[0].height < GRAND_ROWS * line - 1);
  if (cut.length) { cut.forEach(small); box.replaceChildren(flow); }
  const top = flow.getBoundingClientRect().top;
  book.columns = [];
  book.rows.forEach((row, n) => {
    let skip = 0;
    const parts = [...row.el.getClientRects()], above = parts.length > 1 ? parseFloat(getComputedStyle(row.el).paddingTop) : 0;
    for (const [k, part] of parts.entries()) {
      // Where a paragraph goes on in the next column, the space left below its last line is no part of it.
      const inset = k ? 0 : above, high = k < parts.length - 1 ? inset + Math.floor((part.height - inset) / line + .02) * line : part.height;
      const column = book.columns[columnAt(part.left)] ??= { from: n, skip, high: 0, top: part.top - top };
      column.to = n;
      column.high = Math.max(column.high, part.top + high - top);
      skip += high;
    }
  });
}
const isHere = column => column >= 0 && column < book.columns.length && book.columns[column];
const rowOf = place => book.rows.find(row => row.id === place.id && row.i >= (place.i ?? 0)) ?? book.rows.find(row => row.id === place.id) ?? book.rows[0];

// The title over the left page and the chapter over the right one, as in a printed book. A page on which a chapter begins has neither.
function margins(here, column, side) {
  const { id, i } = book.rows[here.from], over = make("small", "", "over"), under = make("small", "", "under"), left = side === "left";
  over.ariaHidden = under.ariaHidden = true;
  if (left) over.textContent = open.item.title;
  const opens = book.rows.slice(here.from, here.to + 1).some((row, n) => row.el.role === "heading" && (n || !here.skip)), translated = shown() !== open.item.language;
  if (!left) chapterAt(id, i).then(chapter => { const name = chapter?.title && !translated ? shortName(chapter.title) : ""; over.textContent = name.length > 3 && !/^[IVXLC\d]+$/.test(name) ? name : book.single ? open.item.title : ""; }, () => {});
  // One page of the printed book can fill both sides, and then it is numbered once.
  const beside = !left && isHere(column - 1);
  if (!book.single && !(beside && book.rows[beside.from].id === id)) under.textContent = numberOf(id);
  return [...opens ? [] : [over], under];
}
function face(column, side) {
  const page = make("div", "", `face ${side}`), here = isHere(column);
  if (!here) return page;
  const view = make("div", "", "view"), clip = make("div"), flow = make("div", "", "flow");
  clip.style.height = `${here.high - here.top}px`;
  flow.lang = shown();
  flow.style.transform = `translateY(${-here.skip}px)`;
  for (let n = here.from; n <= here.to; n++) {
    const p = book.rows[n].el.cloneNode(true);
    p.classList.remove("fresh");
    p.dataset.row = n;
    trace(p);
    flow.append(p);
  }
  clip.append(flow);
  view.append(clip);
  page.append(view, ...margins(here, column, side));
  return page;
}

function draw(left = book.at, right = book.at + 1) {
  const pages = make("div", "", "pages"), read = (numberOf(place().id) - 1) / Math.max(1, open.item.of - 1);
  if (book.single) pages.append(face(left, "right"), make("i", "", "edge right"));
  else pages.append(make("i", "", "edge left"), face(left, "left"), face(right, "right"), make("i", "", "edge right"));
  pages.style.setProperty("--read", `${2 + 11 * read}px`);
  pages.style.setProperty("--ahead", `${2 + 11 * (1 - read)}px`);
  const tab = button("", mark, marked() < 0 ? "mark" : "mark on");
  tab.setAttribute("aria-label", t("bookmark"));
  tab.setAttribute("aria-pressed", marked() >= 0);
  tab.onpointerdown = e => e.stopPropagation();
  pages.append(tab);
  if (!pages.querySelector(".plain")) pages.querySelectorAll(".face").forEach(el => el.setAttribute("aria-hidden", true));
  box.replaceChildren(book.flow, readable(), pages);
  ink();
  pins();
  return pages;
}

// The words on the open pages once and in order, because the drawn pages repeat and cut them.
function readable() {
  const words = make("div", "", "sr"), from = place(), next = isHere(book.at + step()) ? place(book.at + step()) : null;
  const start = book.rows.findIndex(row => row.id === from.id && row.i === from.i), end = next ? book.rows.findIndex(row => row.id === next.id && row.i === next.i) : book.rows.length - 1;
  words.lang = shown();
  for (let n = Math.max(0, start); n <= end; n++) {
    const row = book.rows[n], text = row.plain ? "" : row.el.textContent.slice(n === start ? from.offset : 0, next && n === end ? next.offset : undefined);
    if (text) words.append(make(row.el.role === "heading" ? "h3" : "p", text));
  }
  return words;
}

// One page of a printed book can take several screens, so a line shows how far into it the reader is.
function drawWithin(here) {
  const parts = book.columns.flatMap((column, n) => column && book.rows[column.from].id === here.id ? [n] : []), at = parts.filter(n => n < book.at + step()).length, line = $("within");
  line.hidden = parts.length <= step();
  line.style.setProperty("--read", at / parts.length);
  line.setAttribute("aria-label", `${at} / ${parts.length}`);
}
async function label() {
  const here = place(), end = isHere(Math.min(book.at + step() - 1, book.columns.length - 1)), from = numberOf(here.id), to = end ? numberOf(book.rows[end.from].id) : from;
  $("number").textContent = `${to > from ? `${from}–${to}` : from} / ${open.item.of}`;
  drawWithin(here);
  const tail = end ? book.rows[end.to] : here, sum = ++book.sum, chapter = await chapterAt(tail.id, tail.i);
  if (sum !== book.sum) return;
  const name = chapter?.title ? shortName(chapter.title) : "", pages = (chapter?.next ?? last() + 1) - (first() + to - 1) - 1;
  const rest = name && pages > 0 ? t(pages === 1 ? "page_left" : "pages_left", { n: pages }) : "";
  $("where").textContent = [name, rest].filter(Boolean).join(", ");
}

function seen() {
  label();
  const here = place();
  if (!book.keeps) book.reads = here;
  book.keeps = false;
  const end = book.blocks.at(-1);
  open.item && moved(here);
  stayed(here.id);
  prepare(end.id + 1);
}

async function fill() {
  const flow = book.flow;
  for (;;) {
    const end = book.blocks.at(-1).id;
    if (book.columns.length >= book.at + step() + (open.item.scan ? 0 : 1) || end >= last()) return;
    const block = await load(end + 1, false, book.columns.length >= book.at + step());
    if (flow !== book.flow || book.leaf || !held() || !reading()) return;
    book.blocks.push(block);
    const at = book.at;
    lay();
    book.at = at;
    draw();
    label();
    return fill();
  }
}

export async function build(to, blocks) {
  const run = ++book.turning;
  blocks ??= [await load(to.id)];
  await lettersFor(blocks[0]);
  if (run !== book.turning || !reading()) return false;
  // A place at the start of a paragraph begins its own page, so that nothing before it is read by mistake.
  const top = to.i > 0 && !to.offset ? { id: to.id, i: to.i } : blocks.some(block => block.id === book.top?.id) ? book.top : null;
  Object.assign(book, { leaf: null, blocks, fresh: new Set(), odd: 0, top: to.offset ? null : top, shift: null });
  measure();
  lay();
  if (to.offset) alignTo(to);
  show(to);
  if (blocks.some(block => block.trouble)) tell(blocks.find(block => block.trouble).trouble, [[t("retry"), () => { hush(); build(place()).catch(trouble); }]], 0);
  else if (blocks.some(block => block.late)) tell(t("slow_words"), [], 0);
  return true;
}
function alignTo(to) {
  const row = rowOf(to);
  if (row.id !== to.id || row.i !== to.i || row.plain) return;
  const line = parseFloat(box.style.getPropertyValue("--row")), lines = Math.round(book.high / line);
  // Headings and drawings are never split, so moving the text can open new gaps before the sentence.
  for (let tries = 0, moved = 0; tries < TRIES; tries++) {
    const above = Math.round((spot(rowOf(to).el, to.offset).getBoundingClientRect().top - book.flow.getBoundingClientRect().top) / line) % lines;
    if (!above) return;
    moved = (moved + lines - above) % lines;
    book.shift = { id: book.blocks[0].id, lines: moved };
    lay();
  }
}
function show(to) {
  const row = rowOf(to), column = columnOf(row, row.i === to.i ? to.offset ?? 0 : 0);
  if (to.offset || book.top?.id === row.id && book.top.i === row.i) book.odd = book.single ? 0 : column % 2;
  book.at = column - (book.single ? 0 : (column - book.odd) % 2);
  draw();
  seen();
  fill().catch(trouble);
}
const sizes = () => ["letters", "from", "page", "text", "lines", "row"].map(name => box.style.getPropertyValue(`--${name}`)).join();
// Lays the same words out again when their room has changed. The sentence the reader was at stays, however often that happens.
export async function resized() {
  if (!book.rows.length || !book.reads) return;
  const before = sizes();
  measure();
  if (sizes() === before) return;
  closeMeaning();
  book.keeps = true;
  return again(book.reads);
}
export async function again(to = place()) {
  if (!book.rows.length) return;
  const [scene, loaded] = [to, book.blocks.map(block => block.id)];
  const near = loaded.filter(id => id >= scene.id).slice(0, 3);
  return build(scene, await Promise.all((near.length ? near : [scene.id]).map(id => load(id))));
}
// Shows a translation that arrived after its page was already open.
export function better(block) { if (book.blocks.includes(block)) return again(); }
async function retry(block) {
  setMood("thinking");
  try { await load(block.id, true); await build({ id: block.id, i: 0 }); } catch (error) { return trouble(error); }
  setMood("ready");
}

// A leaf is a chain of narrow strips, each bent a little from the one before, so that the paper curls.
function paper(front, back, strips = STRIPS) {
  const leaf = make("div", "", "leaf"), parts = [];
  leaf.style.setProperty("--strips", strips);
  let into = leaf;
  for (let i = 0; i < strips; i++) {
    const strip = make("div", "", "strip");
    for (const [side, name, from] of [[front, "front", i], [back, "back", strips - 1 - i]]) {
      const slice = make("div", "", `slice ${name}`), whole = i === strips - 1 ? side : side.cloneNode(true);
      whole.style.left = `calc(var(--page) / ${strips} * ${-from})`;
      slice.append(whole, make("i", "", "shade"));
      strip.append(slice);
    }
    into.append(strip);
    parts.push(strip);
    into = strip;
  }
  return Object.assign(leaf, { parts });
}

// Whether there is another page that way.
export const can = way => !beyond(book.at + way * step()) || Boolean(book.blocks.length) && (way > 0 ? book.blocks.at(-1).id < last() : book.blocks[0].id > first());
const beyond = next => next + step() <= 0 || next >= book.columns.length;
function lift(way) {
  if (book.leaf) return false;
  const next = book.at + way * step();
  if (beyond(next)) return false;
  const under = way > 0 ? book.at : next, pages = book.single ? draw(under + 1) : draw(under, under + 3);
  const leaf = paper(face(book.single ? under : under + 1, "right"), book.single ? make("div", "", "face left") : face(under + 2, "left"));
  pages.querySelectorAll(".pin").forEach(el => el.remove());
  pages.append(make("i", "", "cast"), leaf);
  Object.assign(book, { leaf, way, next, pages, soft: 1 });
  ink();
  bend(way > 0 ? 0 : 1);
  return true;
}
function bend(part) {
  book.angle = part;
  const up = Math.sin(part * Math.PI), strips = book.leaf.parts, curl = book.soft * (46 * Math.sin(part * Math.PI * 2) + 14 * up * book.way), each = strips.length > 1 ? -curl / (strips.length - 1) : 0, base = -180 * part + curl / 2;
  const dark = n => Math.abs(Math.sin((base + each * n) * Math.PI / 180));
  strips.forEach((strip, i) => {
    strip.style.transform = `rotateY(${i ? each : base}deg)`;
    const from = strips.length > 1 ? dark(i - .5) : dark(0), to = strips.length > 1 ? dark(i + .5) : from;
    for (const [slice, turn, depth] of [[strip.children[0], 90, book.soft ? .19 : .05], [strip.children[1], 270, .13]]) {
      slice.lastChild.style.background = `linear-gradient(${turn}deg,rgba(22,26,38,${(from * depth).toFixed(3)}),rgba(22,26,38,${(to * depth).toFixed(3)}))`;
    }
  });
  book.pages.style.setProperty("--lift", up.toFixed(3));
  book.pages.style.setProperty("--over", part < .5 ? 1 : -1);
}
function drop(done = true) {
  if (!book.leaf) return;
  book.turning++;
  if (done) book.at = book.next;
  book.leaf = null;
  draw();
  if (done && book.next !== undefined) { seen(); fill().catch(trouble); }
}
function settle(done, time = 720) {
  const from = book.angle, to = done === book.way > 0 ? 1 : 0, began = performance.now(), run = ++book.turning, length = Math.max(180, time * Math.abs(to - from));
  return new Promise(go => {
    const move = now => {
      if (run !== book.turning) return go();
      const part = Math.min(1, Math.max(0, (now - began) / length)), eased = part < .5 ? 2 * part * part : 1 - (2 - 2 * part) ** 2 / 2;
      bend(from + (to - from) * eased);
      if (part < 1) return requestAnimationFrame(move);
      drop(done);
      go();
    };
    requestAnimationFrame(move);
  });
}

// Brings in the pages on the other side of what is loaded. False at either end of the book.
async function reach(way) {
  const flow = book.flow, end = way > 0 ? book.blocks.at(-1).id : book.blocks[0].id;
  if (way > 0 ? end >= last() : end <= first()) return false;
  const block = await during(onItsWay(), () => load(end + way));
  if (flow !== book.flow || !held() || !reading()) return book.blocks.includes(block);
  if (way > 0) {
    if (book.blocks.length >= MOST_LOADED) return await build({ id: end + 1, i: 0 }, [block]) && "turned";
    book.blocks.push(block);
    lay();
    draw();
    return true;
  }
  const here = place();
  book.blocks.unshift(block);
  if (book.blocks.length > MOST_LOADED) book.blocks.pop();
  book.fresh.add(end);
  lay();
  const column = columnOf(rowOf(here), here.offset);
  Object.assign(book, { at: column, odd: column % 2 });
  draw();
  return true;
}

export async function turn(way) {
  if (!book.rows.length) return;
  drop();
  closeMeaning();
  if (!state.asking) hush();
  const next = book.at + way * step();
  if (way > 0 ? next >= book.columns.length : next < 0) {
    // Words that arrive only now begin a page of their own. On the page being left they would never be read.
    const blank = way > 0 && !isHere(next - 1);
    if (way > 0) book.fresh.add(book.blocks.at(-1).id + 1);
    const reached = await reach(way);
    if (!reached && beyond(next)) return end(way);
    if (reached === "turned" || blank || beyond(book.at + way * step())) return true;
  }
  if (still.matches) { book.at += way * step(); draw(); seen(); fill().catch(trouble); return true; }
  if (lift(way)) { rustle(); await settle(true); }
  return true;
}
function end(way) {
  tell(t(way > 0 ? "last_page" : "first_page"), [], 2600);
  return false;
}

// The book lies closed while its words are fetched, and then its cover swings open onto the page that was found.
export async function openAt(item, to) {
  const run = ++book.turning, blank = side => make("div", "", `face ${side}`);
  measure();
  const lid = back => {
    const front = make("div", "", "face cover");
    front.append(cover(item));
    return paper(front, back, 1);
  };
  if (!still.matches) {
    const pages = make("div", "", "pages closed"), leaf = lid(blank("left"));
    pages.append(...book.single ? [blank("right")] : [blank("left"), blank("right")], leaf);
    if (!book.single) pages.style.transform = "translateX(-25%)";
    box.replaceChildren(pages);
    Object.assign(book, { leaf: null, pages });
    pages.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 300 });
  }
  const [block] = await Promise.all([during(onItsWay(), () => load(to.id), true), document.fonts.load("19px Page", item.title), nap(still.matches ? 0 : 520)]);
  if (run !== book.turning) return;
  await build(to, [block]);
  if (still.matches || run + 1 !== book.turning) return;
  const pages = box.querySelector(".pages"), leaf = lid(book.single ? blank("left") : pages.querySelector(".face.left").cloneNode(true));
  Object.assign(book, { leaf, way: 1, next: book.at, pages, soft: 0 });
  pages.append(leaf);
  pages.classList.add("closed");
  bend(0);
  const time = { duration: 1050, easing: "cubic-bezier(.5,.05,.25,1)" };
  if (!book.single) { pages.animate([{ transform: "translateX(-25%)" }, { transform: "none" }], time); setTimeout(() => pages.classList.remove("closed"), 480); }
  rustle(.6);
  await settle(true, 1050);
}

let sound = null;
function rustle(loud = 1) {
  if (!memory.rustle) return;
  try {
    sound ||= new AudioContext();
    const long = .34, data = sound.createBuffer(1, sound.sampleRate * long, sound.sampleRate), wave = data.getChannelData(0);
    for (let i = 0; i < wave.length; i++) { const at = i / wave.length; wave[i] = (Math.random() * 2 - 1) * Math.sin(at * Math.PI) ** 1.5 * (.55 + .45 * Math.sin(at * 41 + Math.sin(at * 17) * 3)); }
    const noise = new AudioBufferSourceNode(sound, { buffer: data }), tone = new BiquadFilterNode(sound, { type: "bandpass", frequency: 2100, Q: .55 }), gain = new GainNode(sound, { gain: .05 * loud * memory.volume });
    tone.frequency.linearRampToValueAtTime(3600, sound.currentTime + long);
    noise.connect(tone).connect(gain).connect(sound.destination);
    noise.start();
  } catch { /* a page can turn without a sound */ }
}

export function ink() {
  if (!CSS.highlights) return;
  const lines = memory.lines.filter(mine), ranges = [];
  if (lines.length) for (const p of box.querySelectorAll(".pages .flow p")) {
    const row = book.rows[p.dataset.row], node = p.firstChild;
    for (const line of lines) if (line.id === row.id && line.i === row.i && line.to <= node.length) {
      const range = document.createRange();
      range.setStart(node, line.from);
      range.setEnd(node, line.to);
      ranges.push(range);
    }
  }
  CSS.highlights.set("kept", new Highlight(...ranges));
}
// Puts each note of the open pages in the margin beside its line.
export function pins() {
  const pages = box.querySelector(":scope > .pages");
  if (!pages || !book.rows.length) return;
  pages.querySelectorAll(".pin").forEach(el => el.remove());
  const from = pages.getBoundingClientRect(), taken = [];
  for (const note of notesHere()) {
    const n = book.rows.findIndex(row => row.id === note.id && row.i === note.i && !row.plain), row = book.rows[n];
    if (!row) continue;
    const column = columnOf(row, offsetIn(note)), face = pages.querySelector(`:scope > .face.${book.single || column > book.at ? "right" : "left"}`), p = face?.querySelector(`p[data-row="${n}"]`);
    if (column < book.at || column >= book.at + step() || !p) continue;
    const line = spot(p, offsetIn(note)).getBoundingClientRect(), side = face.getBoundingClientRect(), el = pin(note), outer = side.left === from.left && !book.single;
    let top = line.top - from.top + line.height / 2;
    while (taken.some(one => one.column === column && Math.abs(one.top - top) < PIN)) top += PIN;
    taken.push({ column, top });
    Object.assign(el.style, { top: `${top}px`, left: `${(outer ? side.left : side.right) - from.left}px` });
    el.classList.toggle("outer", outer);
    pages.append(el);
  }
  pinned();
}

const marked = () => memory.marks.findIndex(mark => mine(mark) && shows(mark));
function shows(to) {
  if (!book.rows.length) return to.id === place().id;
  const row = book.rows.find(row => row.id === to.id && row.i === to.i);
  if (!row || row.plain) return false;
  const column = columnOf(row, to.offset);
  return column >= book.at && column < book.at + step();
}
function drawMark() {
  const tab = box.querySelector(".mark"), on = marked() >= 0;
  remember();
  tab?.classList.toggle("on", on);
  tab?.setAttribute("aria-pressed", on);
}
export function mark() {
  const at = marked(), on = at < 0, change = on ? { language: shown(), ...place() } : memory.marks[at];
  const put = there => {
    memory.marks = memory.marks.filter(one => JSON.stringify(one) !== JSON.stringify(change));
    if (there) memory.marks.push(change);
    drawMark();
  };
  put(on);
  return { on, undo: () => put(!on) };
}

export function place(at = book.at) {
  if (!book.rows.length) return { id: open.item.id, i: open.item.i ?? 0, offset: open.item.offset ?? 0 };
  const here = isHere(Math.max(0, at)) || book.columns.find(Boolean), row = book.rows[here.from];
  if (!here.skip || row.plain) return { id: row.id, i: row.i, offset: 0 };
  let low = 0, high = row.el.firstChild.length - 1;
  while (low < high) { const middle = low + high >> 1; columnOf(row, middle) >= at ? high = middle : low = middle + 1; }
  return { id: row.id, i: row.i, offset: low };
}
// How far the visible pages reach: the last paragraph on them, and how much of it.
export function reached() {
  const last = book.rows.at(-1), from = book.at + step();
  let next = from;
  while (next < book.columns.length && !isHere(next)) next++;
  if (next >= book.columns.length) return last && { id: last.id, i: last.i, share: 1 };
  const { id, i, offset } = place(next), at = book.rows.findIndex(row => row.id === id && row.i === i);
  if (offset) return { id, i, share: offset / book.rows[at].el.textContent.length };
  const before = book.rows[at - 1];
  return before && { id: before.id, i: before.i, share: 1 };
}
export const wordsHere = () => [book.at, book.at + 1].flatMap(column => isHere(column) ? book.rows.slice(book.columns[column].from, book.columns[column].to + 1).map(row => row.el.textContent) : []).join(" ");

let picking = null, asked = null;
export function closeMeaning() {
  const card = document.querySelector(".meaning"), inside = card?.contains(document.activeElement);
  card?.remove();
  picking = inside && asked?.words[0].startContainer.isConnected ? asked : null;
  asked = null;
  if (inside) box.focus({ preventScroll: true });
  CSS.highlights?.delete("asked");
  if (picking) pickWord(picking.at);
}
function card(range) {
  closeMeaning();
  CSS.highlights?.set("asked", new Highlight(range));
  const word = range.getBoundingClientRect(), app = $("app").getBoundingClientRect(), el = make("aside", "", "meaning"), body = make("div");
  const p = range.startContainer.parentNode, row = book.rows[p.dataset.row], line = { id: row.id, i: row.i, ...sentenceAt(range.startContainer.data, range.startOffset, range.endOffset) };
  body.setAttribute("role", "status");
  el.append(make("q", range.toString()), body, button(t(same(line) < 0 ? "underline_this" : "underline_off"), () => { underline(line); remember(); ink(); closeMeaning(); }), button(t("close"), closeMeaning));
  $("app").append(el);
  const left = Math.min(app.width - el.offsetWidth - 20, Math.max(20, word.left - app.left + word.width / 2 - el.offsetWidth / 2)), top = word.top - app.top, below = word.bottom - app.top + 12;
  // Below the word, else above it, and never over an edge, however long the answer is.
  const fit = () => {
    const high = el.offsetHeight, lowest = app.height - high - 14;
    el.style.top = `${below <= lowest ? below : top - high - 12 >= 14 ? top - high - 12 : Math.max(14, lowest)}px`;
  };
  el.style.left = `${left}px`;
  fit();
  explain({ word: range.toString(), sentence: range.startContainer.data.slice(line.from, line.to), page: row.id }, body).then(fit);
}

function wordAt(x, y) {
  const near = document.caretPositionFromPoint?.(x, y) ?? document.caretRangeFromPoint?.(x, y), node = near?.offsetNode ?? near?.startContainer;
  if (node?.nodeType !== 3 || !node.parentNode.matches(".view p:not(.plain)")) return null;
  const words = node.data;
  let from = near.offset ?? near.startOffset, to = from;
  while (from > 0 && LETTER.test(words[from - 1])) from--;
  while (to < words.length && LETTER.test(words[to])) to++;
  if (from === to) return null;
  const range = document.createRange();
  range.setStart(node, from);
  range.setEnd(node, to);
  const area = range.getBoundingClientRect();
  return x >= area.left - 3 && x <= area.right + 3 && y >= area.top - 3 && y <= area.bottom + 3 ? range : null;
}

function wordsSeen() {
  const words = [];
  for (const p of box.querySelectorAll(".pages > .face .view p:not(.plain)")) {
    const seen = p.closest(".view > div").getBoundingClientRect(), node = p.firstChild;
    for (const found of node.data.matchAll(/[\p{L}\p{M}\p{N}’'-]+/gu)) {
      const range = document.createRange();
      range.setStart(node, found.index);
      range.setEnd(node, found.index + found[0].length);
      const { top, bottom } = range.getBoundingClientRect();
      if (top >= seen.top - 1 && bottom <= seen.bottom + 1) words.push(range);
    }
  }
  return words;
}
function pickWord(at) {
  picking.at = Math.min(picking.words.length - 1, Math.max(0, at));
  const range = picking.words[picking.at];
  CSS.highlights?.set("asked", new Highlight(range));
  $("word").textContent = range.toString();
}
// Without a pointer, Enter steps into the page, the arrows go from word to word and from line to line, and Enter asks about one.
box.addEventListener("keydown", e => {
  if (e.target !== box) return;
  if (!picking) {
    if (e.key !== "Enter" || book.leaf) return;
    const words = wordsSeen();
    if (words.length) { closeMeaning(); picking = { words, at: 0 }; pickWord(0); }
    return;
  }
  const { words, at } = picking, place = n => words[n].getBoundingClientRect(), here = place(at);
  const line = way => { let n = at + way; while (words[n] && Math.abs(place(n).top - here.top) < here.height / 2) n += way; const top = words[n] && place(n).top; while (words[n + way] && Math.abs(place(n + way).top - top) < here.height / 2 && Math.abs(place(n + way).left - here.left) < Math.abs(place(n).left - here.left)) n += way; return n; };
  const act = { ArrowRight: () => pickWord(at + 1), ArrowLeft: () => pickWord(at - 1), ArrowDown: () => pickWord(line(1)), ArrowUp: () => pickWord(line(-1)), Enter: () => { const from = picking; card(words[at]); asked = from; document.querySelector(".meaning button").focus(); }, Escape: () => { closeMeaning(); $("word").textContent = ""; } }[e.key];
  if (!act) return;
  e.preventDefault();
  e.stopPropagation();
  act();
});

let hold = null;
box.onpointerdown = e => { if (e.button === 0 && !book.leaf && !e.target.closest("button")) hold = { x: e.clientX, y: e.clientY, last: e.clientX, speed: 0 }; };
addEventListener("pointermove", e => {
  if (!hold) return;
  const gone = e.clientX - hold.x;
  hold.speed = e.clientX - hold.last;
  hold.last = e.clientX;
  if (!book.leaf) {
    if (Math.abs(gone) < 9 || Math.abs(gone) < Math.abs(e.clientY - hold.y)) return;
    closeMeaning();
    const way = gone < 0 ? 1 : -1;
    if (still.matches || !lift(way)) { hold = null; turn(way).catch(trouble); return; }
  }
  const across = box.querySelector(".pages").offsetWidth * .9, part = Math.min(1, Math.max(0, -gone * book.way / across));
  bend(book.way > 0 ? part : 1 - part);
}, { passive: true });
const release = e => {
  if (!hold) return;
  const { speed } = hold;
  hold = null;
  if (book.leaf) { rustle(.7); return settle((book.way > 0 ? book.angle : 1 - book.angle) > .3 || -speed * book.way > 5); }
  if (e.type === "pointercancel") return;
  const range = wordAt(e.clientX, e.clientY);
  if (range) return card(range);
  const area = box.getBoundingClientRect(), part = (e.clientX - area.left) / area.width;
  if (part > .72) turn(1).catch(trouble);
  else if (part < .28) turn(-1).catch(trouble);
  else closeMeaning();
};
addEventListener("pointerup", release);
addEventListener("pointercancel", release);
box.addEventListener("dragstart", e => e.preventDefault());
box.addEventListener("click", e => { const id = Number(e.target.dataset.retry); if (id) retry({ id }); });
stay();
