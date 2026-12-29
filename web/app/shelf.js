import { $, button, call, fly, get, make, memory, remember, state, still, t } from "./base.js";
import { cover, line, small, where } from "./covers.js";
import { confirm, moment, setMood, tell, trouble } from "./mood.js";
import { enter, showsAs, forgetPlace } from "./trail.js";
import { clear, view } from "./view.js";

const RECENT = 3, UNDO_TIME = 7000;
const recent = $("recent"), standing = $("standing"), GLIDE = "cubic-bezier(.45,.05,.2,1)";
let own = [], take = () => {}, tryOut = () => {};
export function onTake(open) { take = open; }
export function onTry(open) { tryOut = open; }

export const known = first => memory.shelf.find(item => item.first === first);
export function touch(item) {
  keep(item.first);
  const at = memory.shelf.findIndex(one => one.first === item.first), old = at < 0 ? {} : memory.shelf.splice(at, 1)[0];
  const kept = Object.assign(old, { ...item, when: Date.now() });
  memory.shelf.unshift(kept);
  remember();
  return kept;
}
const bookOf = book => ({ kind: "book", first: book.first, title: book.title, by: book.author || t("added_by_you"), of: book.pages, at: 0, id: book.id, i: book.scene, own: book.book, scan: Boolean(book.scan), language: book.code });
// The reader's own books live on the server, and everything they opened in this browser.
export async function refresh() {
  own = (await get("/api/library")).map(bookOf);
  const mine = new Set(own.map(book => book.first));
  memory.shelf = memory.shelf.filter(item => !item.own || mine.has(item.first));
}
export const all = () => [...memory.shelf, ...own.filter(book => !known(book.first) && !leaving.has(book.first))];
export function added(book) {
  const item = bookOf(book);
  own = own.filter(one => one.first !== item.first).concat(item);
  return known(item.first) ?? touch(item);
}

// The books anyone may start with, without those that are already on the shelf.
function toTry() {
  const fresh = book => book.site ? !memory.shelf.some(item => item.url === book.url) : !known(book.first);
  return state.examples.filter(fresh).map(book => {
    const li = make("li"), open = button("", () => tryOut(book), "try");
    open.setAttribute("aria-label", `${book.title}, ${book.author}`);
    open.lang = book.language ?? "en-IN";
    open.append(cover({ title: book.title, by: book.author }));
    li.append(open);
    return li;
  });
}
export function draw() {
  const some = toTry();
  $("example").hidden = !some.length;
  $("example").lastElementChild.replaceChildren(...some);
  const last = memory.shelf.filter(item => (item.at > 1 || item.part > 0 || item.i > 0 || item.offset > 0) && !item.done).slice(0, RECENT);
  recent.hidden = !last.length;
  recent.querySelector("ol").replaceChildren(...last.map((item, n) => {
    const li = make("li"), open = button("", () => take(item, open));
    open.dataset.first = item.first;
    const name = make("b", item.title);
    if (n) open.append(name, line(item), make("small", where(item)));
    else {
      const about = make("span", "", "about");
      about.append(name, make("small", where(item)), line(item), make("span", t("say_resume"), "goon"));
      open.append(item.kind === "book" ? cover(item) : small(item), about);
    }
    li.append(open);
    return li;
  }));
}
function row(item) {
  const li = make("li"), open = button("", () => take(item, open), "open"), remove = button(t("remove"), () => item.own ? confirm(t("ask_delete", { title: item.title }), () => drop(item)) : drop(item), "remove");
  open.dataset.first = item.first;
  open.setAttribute("aria-label", `${item.title}, ${item.by}. ${where(item)}`);
  if (item.kind === "book") {
    const stand = make("span", "", "stand");
    stand.append(make("span", "", "page"), cover(item));
    open.append(stand, line(item), make("small", where(item)));
  } else open.append(make("b", item.title), make("small", `${item.by}, ${where(item)}`), line(item));
  remove.setAttribute("aria-label", t("remove_this", { title: item.title }));
  li.append(open, remove);
  return li;
}
function drawAll() {
  const items = all(), group = (kind, name, list) => {
    const some = items.filter(item => item.kind === kind);
    if (!some.length) return [];
    const ul = make("ul", "", list);
    ul.append(...some.map(row));
    return [make("h3", name), ul];
  };
  standing.replaceChildren(...items.length ? [...group("book", t("books"), "books"), ...group("article", t("articles"), "articles")] : [make("p", t("empty_shelf"))]);
  const some = toTry(), list = make("ul", "", "books tries");
  if (!some.length) return;
  list.append(...some);
  standing.append(make("h3", t("try_books")), list);
}

const leaving = new Map(), deleting = new Set();
// Stops a removal that has not reached the server yet. False when there is none.
function keep(first) {
  clearTimeout(leaving.get(first)?.timer);
  return leaving.delete(first);
}
function erase({ first, own: id }) {
  keep(first);
  const sent = call(`/api/library/${id}`, { method: "DELETE", keepalive: true }).then(() => { own = own.filter(book => book.first !== first); }, error => { trouble(error); if (document.body.dataset.view === "shelf") drawAll(); }).finally(() => deleting.delete(sent));
  deleting.add(sent);
}
function eraseLater(item) {
  keep(item.first);
  leaving.set(item.first, { item, timer: setTimeout(erase, UNDO_TIME, item) });
}
// While a book is being added nothing is deleted, because the book may be the one that was just removed.
export async function whileAdding(act) {
  leaving.forEach(({ timer }) => clearTimeout(timer));
  await Promise.all(deleting);
  try { return await act(); } finally { [...leaving.values()].forEach(({ item }) => eraseLater(item)); }
}
// Takes something off the shelf and returns the way back, which is false when it is too late.
export function drop(item) {
  const at = memory.shelf.indexOf(item), redraw = () => { remember(); draw(); drawAll(); };
  if (at >= 0) memory.shelf.splice(at, 1);
  if (item.own) eraseLater(item);
  forgetPlace(item.first);
  redraw();
  const undo = () => {
    if (known(item.first) || item.own && !keep(item.first)) return false;
    if (at >= 0) memory.shelf.splice(at, 0, item);
    redraw();
    tell(t("undone"), [], 1600);
    return true;
  };
  tell(t(item.own ? "deleted" : "off_shelf", { title: item.title }), [[t("undo"), undo]], UNDO_TIME);
  moment("done", 1200);
  return undo;
}
addEventListener("pagehide", () => [...leaving.values()].forEach(({ item }) => erase(item)));

const rise = (els, by) => { if (!still.matches) els.forEach((el, i) => el.animate([{ opacity: 0, translate: `0 ${by}px` }, { opacity: 1, translate: "0 0" }], { duration: 420, delay: Math.min(i, 10) * 35, easing: "cubic-bezier(.2,.8,.2,1)", fill: "backwards" })); };
export async function showShelf(quietly = false) {
  view("shelf");
  clear();
  enter("shelf");
  drawAll();
  setMood("ready");
  $("shelf").scrollTop = 0;
  if (quietly !== true) rise(standing.querySelectorAll("li"), 14);
  const before = all().length;
  await refresh().catch(trouble);
  if (document.body.dataset.view === "shelf" && all().length !== before) drawAll();
}
showsAs("shelf", showShelf);

const placeOf = item => standing.querySelector(`[data-first="${item.first}"]`);
export function travel(item, from, to, time = 640) {
  if (still.matches || !from?.width) return Promise.resolve();
  const app = $("app").getBoundingClientRect(), big = from.height > to.height ? from : to, el = make("div", "", "ghost");
  const fit = place => `translate(${place.left - big.left}px,${place.top - big.top}px) scale(${place.width / big.width},${place.height / big.height})`;
  Object.assign(el.style, { left: `${big.left - app.left}px`, top: `${big.top - app.top}px`, width: `${big.width}px`, height: `${big.height}px` });
  el.style.setProperty("--w", `${big.width}px`);
  el.append(cover(item));
  $("app").append(el);
  return el.animate([{ transform: fit(from) }, { transform: fit(to) }], { duration: time, easing: GLIDE, fill: "forwards" }).finished.then(() => el);
}
export async function settleOn(item, from) {
  showShelf(true);
  const front = placeOf(item)?.querySelector(".cover");
  if (!front) return;
  front.closest(".open").focus({ preventScroll: true });
  front.scrollIntoView({ block: "nearest", behavior: "instant" });
  front.style.visibility = "hidden";
  const ghost = await travel(item, from, front.getBoundingClientRect());
  front.style.visibility = "";
  ghost?.remove();
}
export function joinRecent(item, from) {
  draw();
  const name = recent.querySelector(`[data-first="${item.first}"] :is(.about > b, :scope > b)`);
  if (name?.getClientRects().length && from?.bottom > 0) fly(name, { left: Math.max(from.left, 0), top: from.top, width: from.width, height: Math.min(from.height, 60) });
}
