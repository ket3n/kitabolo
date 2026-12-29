import { $, MOST, between, button, call, make, memory, remember, t } from "./base.js";
import { numberOf, open, shown } from "./text.js";

const WRITING = 12_000, EDGE = 12;
let redraw = () => {}, card = null;
export const onNotes = act => { redraw = act; };

const here = note => open.item && note.id >= open.item.first && note.id < open.item.first + open.item.of;
export const notesHere = () => memory.notes.filter(here).sort((one, other) => one.id - other.id || one.i - other.i || one.when - other.when);
// A place inside a paragraph holds only for the language it was noted in.
export const offsetIn = note => note.language === shown() ? note.offset : 0;

const draw = () => { remember(); redraw(); };
export function add(text, place) {
  if (memory.notes.length >= MOST.notes) return null;
  const note = { ...place, language: shown(), text, when: Date.now() };
  memory.notes.push(note);
  draw();
  return note;
}
export function remove(note) {
  if (card?.note.when === note.when) { card.el.remove(); card = null; }
  memory.notes = memory.notes.filter(one => one.when !== note.when);
  draw();
}

const kept = note => memory.notes.find(one => one.when === note.when);
// Sarvam Dictate writes the note down from the sound. Words that the reader has changed or removed meanwhile stay as they are.
export async function improve(note, sound) {
  const about = new URLSearchParams({ title: open.item.title.slice(0, 200) }), before = note.text;
  try {
    const reply = await call(`/api/note?${about}`, { method: "POST", signal: AbortSignal.timeout(WRITING), headers: { "content-type": "audio/wav" }, body: sound() });
    const { text } = await reply.json(), now = kept(note), area = card?.note.when === note.when ? card.area : null;
    if (!text || now?.text !== before || area && area.value.trim() !== before) return now?.text ?? before;
    now.text = text;
    if (area) area.value = text;
    draw();
    return text;
  } catch { return before; }
}

export function pin(note) {
  const el = button("", () => show(note, el), "pin");
  el.dataset.when = note.when;
  el.setAttribute("aria-label", `${t("note")}: ${note.text}`);
  el.onpointerdown = e => e.stopPropagation();
  return el;
}
// Every change is kept as it is typed. An emptied note is removed when its card closes.
function write(note, text) {
  if (!text) return;
  const now = kept(note);
  if (now) now.text = text;
  else memory.notes.push({ ...note, text });
  remember();
}
export const pinned = () => { if (card && !document.querySelector(`.pin[data-when="${card.note.when}"]`)) close(); };

export function close() {
  if (!card) return false;
  const { el, note, area } = card, inside = el.contains(document.activeElement);
  card = null;
  el.remove();
  if (!area.value.trim()) remove(note);
  else redraw();
  if (inside) document.querySelector(`.pin[data-when="${note.when}"]`)?.focus({ preventScroll: true });
  return true;
}
export function show(note, from = document.querySelector(`.pin[data-when="${note.when}"]`)) {
  if (card?.note.when === note.when) return close();
  close();
  if (!from?.isConnected) from = document.querySelector(`.pin[data-when="${note.when}"]`);
  if (!from) return;
  const app = $("app").getBoundingClientRect(), at = from.getBoundingClientRect(), el = make("aside", "", "jot"), area = make("textarea");
  Object.assign(area, { value: (kept(note) ?? note).text, rows: 1, maxLength: 1000 });
  area.oninput = () => write(note, area.value.trim());
  area.setAttribute("aria-label", t("note"));
  el.append(make("b", t("page_n", { page: numberOf(note.id) })), area, button(t("remove"), () => remove(note)), button(t("close"), close));
  $("app").append(el);
  card = { note, el, area };
  const below = at.bottom - app.top + 6, left = between(EDGE, at.left + at.width / 2 - app.left - el.offsetWidth / 2, app.width - el.offsetWidth - EDGE);
  Object.assign(el.style, { left: `${left}px`, ...below + el.offsetHeight + 90 < app.height ? { top: `${below}px` } : { bottom: `${app.height - (at.top - app.top) + 6}px` } });
  if (from.matches(":focus-visible")) area.focus();
}
addEventListener("pointerdown", e => { if (card && !e.target.closest(".jot, .pin")) close(); }, true);
addEventListener("notes", () => redraw());
