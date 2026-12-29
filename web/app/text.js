import { languageName } from "./locale.js";
import { button, call, get, isArticle, make, memory, nap, paidNow, reading, send, t } from "./base.js";

// After this time the original is shown until the translation arrives.
const MOST_KEPT = 80, NEAR = 3, PATIENT = 9000, DRAWING = 900, ASK_AGAIN = 20_000, MOST_DRAWN = 3, MOST_LOADING = 3, INKING = 2400;
const pages = new Map(), chapters = new Map(), coming = new Map();
let better = () => {};
export const onBetter = act => { better = act; };
export const open = { item: null, original: false };

export const first = () => open.item.first;
export const last = () => open.item.first + open.item.of - 1;
export const numberOf = id => id - first() + 1;
export const shown = () => open.original ? open.item.language : open.item.shown || memory.language;

async function* linesOf(reply) {
  const reader = reply.body.pipeThrough(new TextDecoderStream()).getReader();
  for (let rest = ""; ;) {
    const { value, done } = await reader.read();
    if (done) return;
    const lines = (rest + value).split("\n");
    rest = lines.pop();
    yield* lines.filter(Boolean).map(line => JSON.parse(line));
  }
}

async function translate(block, code, ahead, signal) {
  const { parts } = block.page, starts = parts.map((_, n) => parts.slice(0, n).flat().length);
  const reply = await call(`/api/page/${block.id}/translate?language=${code}&ahead=${ahead}`, { signal });
  try {
    for await (const part of linesOf(reply)) {
      if (part.error) block.trouble = t(part.code) || part.error;
      else part.lines.forEach((line, i) => { block.paras[starts[part.part] + i] = line; block.raw.delete(starts[part.part] + i); });
    }
  } finally { paidNow(); }
}
const isPicture = name => /[./]/.test(name), addressOf = name => name.startsWith("/") ? name : `/sketch/${isPicture(name) ? name : `${name}.svg`}`, pictures = new Map(), shapes = new Map();
// A browser keeps few connections open, so pictures leave some of them for the next pages. The newest goes first.
const waiting = [];
let loading = 0;
function ask(name, again = 5) {
  if (loading >= MOST_LOADING) return waiting.push([name, again]);
  loading++;
  const image = new Image(), done = here => {
    loading--;
    if (waiting.length) ask(...waiting.pop());
    if (pictures.get(name) === here) return;
    pictures.set(name, here);
    if (here) shapes.set(name, image.naturalWidth / image.naturalHeight);
    document.querySelectorAll("[data-sketch]").forEach(p => { if (p.dataset.picture === name) { draw(p, ...p.dataset.sketch.split("-"), name); trace(p); } });
  };
  image.src = addressOf(name);
  image.decode().then(() => done(true), () => { done(false); if (again) setTimeout(() => ask(name, again - 1), ASK_AGAIN); });
}
// True when a picture is here, false when it could not come, and undefined while it is on its way.
function arrived(name) {
  if (!pictures.has(name)) { pictures.set(name, undefined); ask(name); }
  return pictures.get(name);
}
// A numbered chapter always has room for a drawing and shows that it is on its way, so no words wait or move. Other headings have one only if it is quick.
async function drawings({ page, heads, begins, drawings }, signal) {
  const words = page.parts.flat(), isNumbered = i => i === page.title_at || page.listed && heads.has(i) && begins.length < 2 || NUMBERED.test(words[i]) || CHAPTER.test(`${words[i]} .`) || heads.has(i - 1) && isNumbered(i - 1);
  let late = false;
  for (const [i, name] of Object.entries(page.pictures ?? {})) { drawings.set(Number(i), name); arrived(name); }
  const asked = begins.filter(i => !drawings.has(i));
  const quick = asked.map(async i => {
    const numbered = isNumbered(i);
    if (numbered) drawings.set(i, "");
    const { sketch } = await get(`/api/page/${page.id}/sketch?scene=${i}`, signal).catch(() => ({}));
    if (numbered || sketch && !late) drawings.set(i, sketch ?? "book");
    if (numbered) document.querySelectorAll(`[data-sketch="${page.id}-${i}"]`).forEach(p => { draw(p, page.id, i, drawings.get(i)); trace(p); });
  }).filter((_, n) => !isNumbered(asked[n]));
  if (quick.length) await Promise.race([Promise.allSettled(quick), nap(DRAWING)]);
  late = true;
}
async function fetchPage(id, code, again, ahead, signal) {
  let page = await get(`/api/page/${id}`);
  // Only this request may read a scanned page, which costs money, so it is never sent for a page that was not reached.
  if (page.scan && (again || !["ready", "failed", "blank"].includes(page.state))) page = await send(`/api/page/${id}/read`, { again }).catch(error => {
    const state = { blank: "blank", unclear: "failed" }[error.code];
    if (!state) throw error;
    return { ...page, state };
  });
  // `raw` holds the paragraphs that are still in the language of the book.
  const block = { id, page, state: page.state, paras: page.parts.flat(), heads: new Set(page.heads ?? []), trouble: null, late: false, raw: new Set(), drawings: new Map() };
  block.begins = page.url || page.state !== "ready" ? [] : page.title_at != null ? [page.title_at] : [...block.heads].filter(i => !block.heads.has(i + 1)).slice(0, MOST_DRAWN).concat(page.drawn_at ?? []);
  const drawn = drawings(block, signal);
  if (page.state !== "ready" || page.language === code) { await drawn; return block; }
  block.paras.forEach((_, i) => block.raw.add(i));
  const work = translate(block, code, ahead, signal);
  if (ahead || await Promise.race([work.then(() => true), nap(PATIENT)])) { await work; await drawn; return block; }
  block.late = true;
  work.catch(error => { if (error.name !== "AbortError") block.trouble = error.message; }).then(() => { block.late = false; if (!signal.aborted) better(block); });
  return block;
}

function forget(key, page) { if (pages.get(key) === page) pages.delete(key); }
// Pages that are still on their way and no longer needed give their place to the one that is.
function makeWay(id, code, wanted) {
  for (const [key, { stop, ...one }] of coming) if (one.code !== code || Math.abs(one.id - id) > NEAR || key === wanted && one.ahead) { stop.abort(); coming.delete(key); pages.delete(key); }
}
export function load(id, again = false, ahead = false) {
  const code = shown(), key = `${id} ${code}`;
  if (!ahead) makeWay(id, code, key);
  if (again) pages.delete(key);
  if (!pages.has(key)) {
    const stop = new AbortController(), page = fetchPage(id, code, again, ahead, stop.signal), mine = { id, code, ahead, stop };
    pages.set(key, page);
    coming.set(key, mine);
    const arrived = () => { if (coming.get(key) === mine) coming.delete(key); };
    page.then(block => { if (!block.late) arrived(); if (block.trouble || !["ready", "blank"].includes(block.state)) forget(key, page); }, () => { arrived(); forget(key, page); });
    if (pages.size > MOST_KEPT) pages.delete(pages.keys().next().value);
  }
  return pages.get(key);
}
// Gets a page ready before the reader reaches it, unless that would cost a scan more than they read.
export const prepare = id => { if (id <= last() && !open.item.scan) load(id, false, true).catch(() => {}); };
// The language a paragraph is in now, which is the book's own until its translation is here.
export const languageOf = (block, i) => block.raw?.has(i) ? block.page.language : shown();
const STAYS = 4000;
let staying = 0;
// The pages after a scanned page are read once the reader has stayed on it for a while.
export function stayed(id) {
  clearTimeout(staying);
  if (!open.item.scan || !reading()) return;
  staying = setTimeout(() => send(`/api/page/${id}/read`, { ahead: 2 }).catch(() => {}), STAYS);
}
export const left = () => clearTimeout(staying);

const CHAPTER = /^((?:[\p{L}\p{M}]+\s+)?(?:[IVXLC]+|\p{Nd}+)\s?[.:—–-]+|(?:[IVXLC]+|\d{1,3})(?=[\v\n])|(?:[Cc]hapter|CHAPTER|[Ss]tave|STAVE)\s+(?:[IVXLC]+|\d+))\s(?=\S)/u, STARS = /^(?:[*•·⁂]\s*)+$/, NUMBERED = /^(?:chapter|stave)\s/i, BIG = /^[“"‘']?\p{Script=Latin}/u, BIG_ROOM = 150, LONGEST_NAME = 160;
// Capitals of the old black letters cannot be read as whole words, so there only the first of each word is one.
function lowered(words, block, i) {
  if (document.querySelector("#app").dataset.face !== "dark" || !(block.heads.has(i) || i === block.page.title_at) || words !== words.toUpperCase()) return words;
  const small = words.replace(/\p{Lu}[\p{Lu}’']+/gu, word => /^[IVXLC]+$/.test(word) ? word : word[0] + word.slice(1).toLowerCase());
  return small.length === words.length ? small : words;
}
// Every letter keeps its place, because underlines and bookmarks count them. The sign beside a dash is not drawn, and keeps it off the start of a line.
const DASHES = { 2: "\u2060—", 3: "\u2060\u2060—", 4: "\u2060\u2060——" }, ELIDED = /^(?:tis|twas|twere|twill|twould|em|cause|bout|til|till|round|neath|gainst|\d)(?![\p{L}\p{M}])/iu;
function printed(words) {
  if (!/["']|--/.test(words)) return words;
  return words.replace(/(?<!-)-{2,4}(?!-)/g, dash => DASHES[dash.length]).replace(/["']/g, (mark, at) => {
    const before = words[at - 1] ?? " ", rest = words.slice(at + 1), opens = /[\s([{“‘"'\-—]/.test(before) && /^["'“‘]?[\p{L}\p{N}([¿¡]/u.test(rest);
    if (mark === '"') return opens ? "“" : "”";
    return opens && !ELIDED.test(rest) && (/["“]/.test(before) || /[\p{L}.,!?;:-]'(?!\p{L})/u.test(rest)) ? "‘" : "’";
  });
}
const MONTH = "(?:January|February|March|April|May|June|July|August|September|October|November|December)", DAY = "(?:(?:Sun|Mon|Tues|Wednes|Thurs|Fri|Satur)day)", NTH = "\\d{1,2}(?:st|nd|rd|th)?";
const DATED = new RegExp(`^(?:${DAY},? )?(?:${NTH} ${MONTH}|${MONTH} ${NTH})(?:,? \\d{4})?(?:[.,:]? ?(?:--|—)|[.:]? ?$|\\. [A-Z])`);
const GREETING = /^[“"]?(?:My (?:own |very )?dear|My dearest|My precious|Dear|Dearest)[^\n\v.!?]{0,40}[,:](?:--|—)?$/, FAREWELL = /^[“"]?(?:Yours|Ever yours|Your (?:\p{L}+ ){0,3}(?:friend|servant|son|daughter|sister|brother|lover|wife|husband|mother|father))(?:[ ,][^\n.!?”"]{0,50})?[,.]?(?:\v[^\v]{1,40})?$/u, SIGNED = /^[“"]?\p{Lu}[\p{L}\p{M}.,’' -]{0,40}[.”"]*$/u;
function written(words, below, before = "") {
  if (DATED.test(words)) return "dated";
  if (GREETING.test(words)) return "greeting";
  if (FAREWELL.test(words) || SIGNED.test(words) && FAREWELL.test(before) && words.split(" ").length < 6) return "farewell";
  return below && words.length < 70 && /\p{Lu}{3}/u.test(words) && !/\p{Ll}/u.test(words.replace(/(?:--|—) ?continued$|_/, "")) ? "label" : "";
}
const together = words => words.length > 60 ? words.replace(/ (?=\S{1,8}$)/, "\u00a0") : words;
// How a paragraph is set: a chapter's name, the lines of a poem, a pause in the story or the first words of a chapter. The letters keep their places.
export function setting(block, i) {
  const own = lowered(block.paras[i], block, i), words = isArticle() ? own : printed(own), before = block.paras[i - 1] ?? "", named = (block.heads.has(i) || i === block.page.title_at) && words.length < LONGEST_NAME;
  if (isArticle()) return { words, look: named ? "head" : "" };
  if (named) {
    const lines = words.replaceAll("\v", "\n"), name = words.split(" ").length > 3 ? lines.replace(/ (?=\S+$)/, "\u00a0") : lines;
    const drawing = block.drawings?.get(i), look = drawing === undefined ? "head" : drawing.startsWith("/") ? "head drawn pictured plate" : /\./.test(drawing) ? "head drawn pictured" : "head drawn";
    return CHAPTER.test(words) ? { words: name.replace(CHAPTER, "$1\n"), look: `${look} parted`, drawing } : { words: name, look, drawing };
  }
  if (STARS.test(words)) return { words: STARS.test(before) ? "" : words, look: "rest" };
  const drawing = block.drawings?.get(i), scene = !drawing ? "" : drawing.startsWith("/") ? " scene plate" : isPicture(drawing) ? " scene" : " scene slight";
  const letter = written(block.paras[i], block.heads.has(i - 1), before);
  if (letter) return { words: together(words.replaceAll("\v", "\n")), look: `${letter}${scene}`, drawing };
  if (words.includes("\v")) return { words: words.replaceAll("\v", "\n"), look: `verse${scene}`, drawing };
  // Printers leave out the quotation mark before a large first letter. A space at the start is not drawn.
  const grand = words.length > BIG_ROOM && BIG.test(words) && (block.heads.has(i - 1) || block.heads.has(i - 2) && written(block.paras[i - 1], true) === "label");
  return grand ? { words: together(words.replace(/^[“‘]/, " ")), look: "grand", drawing, quote: /^[“‘]/.exec(words)?.[0] } : { words: together(words), look: scene.trim(), drawing };
}

// An empty name is a drawing that is still on its way.
export function draw(p, id, i, name) {
  if (name === undefined) return;
  const picture = isPicture(name), here = picture ? arrived(name) : Boolean(name);
  Object.assign(p.dataset, { sketch: `${id}-${i}`, picture: picture ? name : "", wait: t(picture ? "picture_wait" : "drawing_wait") });
  p.classList.toggle("drawing", picture ? here === undefined : !here);
  // Its room is already on the page, so a picture that cannot come leaves a small drawing.
  p.classList.toggle("lost", picture && here === false);
  p.classList.toggle("plate", name.startsWith("/") && here !== false);
  p.style.setProperty("--shape", shapes.get(name) || "");
  if (here !== undefined && name) p.style.setProperty("--sketch", `url("${addressOf(here ? name : "book")}")`);
}
const inked = new Map();
// The first time a drawing is seen, it is drawn from left to right. Copies of the same page go on where the last one was.
export function trace(p) {
  const { sketch } = p.dataset, now = performance.now();
  p.classList.remove("inked");
  if (!sketch || p.classList.contains("drawing")) return;
  if (!inked.has(sketch)) inked.set(sketch, now);
  const gone = now - inked.get(sketch);
  p.style.setProperty("--gone", `${-gone}ms`);
  p.classList.toggle("inked", gone < INKING);
}

export const onItsWay = () => shown() === open.item.language ? "" : t("translating", { language: languageName(shown()) });

// What stands in place of a page without words. `retry` is called when the reader asks to try again.
export function wordless(block, retry) {
  const p = make("p", t({ blank: "blank", failed: "unclear" }[block.state] ?? "unscanned"), "plain");
  if (block.state !== "blank") {
    const again = button(t("retry"), () => retry(block));
    again.dataset.retry = block.id;
    p.append(document.createElement("br"), again);
  }
  return p;
}

export async function chapterAt(id, i) {
  const key = `${id} ${i}`;
  if (!chapters.has(key)) {
    chapters.set(key, get(`/api/page/${id}/chapter?scene=${i}`).catch(() => { chapters.delete(key); return null; }));
    if (chapters.size > MOST_KEPT) chapters.delete(chapters.keys().next().value);
  }
  return chapters.get(key);
}
const NUMBER_ABOVE = /^((?:\p{L}+\s+)?(?:[IVXLC]+|\d+))\.?\v/u, PARTS = /(?<!\b(?:Mrs?|Dr|St|Messrs))\.|[:—]/i, NUMERAL = /^(?:[IVXLC]+|\d+)$/, SHORT = 28;
export function shortName(title) {
  const parts = title.replace(NUMBER_ABOVE, "$1. ").replaceAll("\v", " ").split(PARTS).map(part => part.trim()).filter(Boolean), whole = parts.find(part => !NUMERAL.test(part)) ?? parts[0] ?? "";
  const name = whole.length > SHORT ? `${whole.slice(0, SHORT).replace(/[\s,]+\S*$/, "")}…` : whole;
  return name !== name.toUpperCase() ? name : name.split(/\s+/).map(word => /^[IVXLC]+$/.test(word) ? word : word.slice(0, 1) + word.slice(1).toLowerCase()).join(" ");
}

// The reader's own underlines and bookmarks, each with its page, its paragraph and the language it was made in.
export const mine = line => line.language === shown();
export const same = line => memory.lines.findIndex(one => mine(one) && one.id === line.id && one.i === line.i && one.from === line.from);
export function underline(line) {
  const at = same(line);
  at < 0 ? memory.lines.push({ ...line, language: shown() }) : memory.lines.splice(at, 1);
}
const STOPS = [". ", "? ", "! ", "। ", "; ", ".” ", "?” ", "!” "];
export function sentenceAt(text, from, to) {
  const words = text.replaceAll("\u00a0", " ");
  const start = Math.max(0, ...STOPS.map(stop => { const at = words.lastIndexOf(stop, from - 1); return at < 0 || at + stop.length > from ? 0 : at + stop.length; }));
  const ends = STOPS.map(stop => words.indexOf(stop, to - 1)).filter(at => at >= 0).map(at => at + 1);
  return { from: start, to: ends.length ? Math.min(...ends) + (/[”"’]/.test(words[Math.min(...ends)]) ? 1 : 0) : words.length };
}
export const LETTER = /[\p{L}\p{M}\p{N}’'-]/u;
