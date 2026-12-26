import { button, call, get, make, memory, reading, send, t } from "./base.js";

const MOST_KEPT = 80;
const pages = new Map(), chapters = new Map();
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

async function fetchPage(id, code, again) {
  let page = await get(`/api/page/${id}`);
  // Only this request may read a scanned page, which costs money, so it is never sent for a page that was not reached.
  if (page.scan && (again || !["ready", "failed", "blank"].includes(page.state))) page = await send(`/api/page/${id}/read`, { again }).catch(error => {
    const state = { blank: "blank", unclear: "failed" }[error.code];
    if (!state) throw error;
    return { ...page, state };
  });
  const block = { id, page, state: page.state, paras: page.parts.flat(), heads: new Set(page.heads ?? []), trouble: null };
  if (page.state !== "ready" || page.language === code) return block;
  const starts = page.parts.map((_, n) => page.parts.slice(0, n).flat().length);
  for await (const part of linesOf(await call(`/api/page/${id}/translate?language=${code}`))) {
    if (part.error) block.trouble = t(part.code) || part.error;
    else part.lines.forEach((line, i) => { block.paras[starts[part.part] + i] = line; });
  }
  return block;
}

export function load(id, again = false) {
  const code = shown(), key = `${id} ${code}`;
  if (again) pages.delete(key);
  if (!pages.has(key)) {
    const page = fetchPage(id, code, again);
    pages.set(key, page);
    page.then(block => { if (block.trouble || !["ready", "blank"].includes(block.state)) pages.delete(key); }, () => pages.delete(key));
    if (pages.size > MOST_KEPT) pages.delete(pages.keys().next().value);
  }
  return pages.get(key);
}
// Gets a page ready before the reader reaches it, unless that would cost a scan more than they read.
export const prepare = id => { if (id <= last() && !open.item.scan) load(id).catch(() => {}); };
const STAYS = 4000;
let staying = 0;
// The pages after a scanned page are read once the reader has stayed on it for a while.
export function stayed(id) {
  clearTimeout(staying);
  if (!open.item.scan || !reading()) return;
  staying = setTimeout(() => send(`/api/page/${id}/read`, { ahead: 2 }).catch(() => {}), STAYS);
}
export const left = () => clearTimeout(staying);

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
// Turns "CHAPTER III. THE STORM" into "Chapter III".
export function shortName(title) {
  const name = title.split(/[.:—]/)[0].trim().slice(0, 28);
  return name !== name.toUpperCase() ? name : name.split(" ").map(word => /^[IVXLC]+$/.test(word) ? word : word[0] + word.slice(1).toLowerCase()).join(" ");
}

// The reader's own underlines and bookmarks, each with its page, its paragraph and the language it was made in.
export const mine = line => line.language === shown();
export const same = line => memory.lines.findIndex(one => mine(one) && one.id === line.id && one.i === line.i && one.from === line.from);
export function underline(line) {
  const at = same(line);
  at < 0 ? memory.lines.push({ ...line, language: shown() }) : memory.lines.splice(at, 1);
}
const STOPS = [". ", "? ", "! ", "। ", "; ", ".” ", "?” ", "!” "];
export function sentenceAt(words, from, to) {
  const start = Math.max(0, ...STOPS.map(stop => { const at = words.lastIndexOf(stop, from - 1); return at < 0 || at + stop.length > from ? 0 : at + stop.length; }));
  const ends = STOPS.map(stop => words.indexOf(stop, to - 1)).filter(at => at >= 0).map(at => at + 1);
  return { from: start, to: ends.length ? Math.min(...ends) + (/[”"’]/.test(words[Math.min(...ends)]) ? 1 : 0) : words.length };
}
export const LETTER = /[\p{L}\p{M}\p{N}’'-]/u;
