import { $, button, call, get, make, memory, mine, mood, remember, state, t } from "./base.js";
import { halt } from "./voice.js";
import { openTab } from "./page.js";
import { quiet, view } from "./screen.js";

const DAY = 864e5, BIGGEST = 30 * 2 ** 20;
export const finishedAlready = id => mine.some(scene => scene.id === id);

export function openPast(book) {
  const last = memory.places[book.first];
  return openTab({ id: last?.id ?? book.id, scene: null, place: last ? last.place : book.place ?? book.scene, wish: book.wish || book.title, title: book.title });
}

function streak() {
  const days = new Set(mine.map(scene => new Date(scene.when).toDateString()));
  const has = back => days.has(new Date(Date.now() - back * DAY).toDateString());
  let run = 0;
  for (let back = has(0) ? 0 : 1, missed = 0; missed < 2; back++) has(back) ? (run++, missed = 0) : missed++;
  return `${has(0) ? t("goal") : t("togo")}${run > 1 ? `. ${run} ${t("days")}` : ""}`;
}

const note = text => { $("note").textContent = text; };

function shelf(title, about, books) {
  const box = make("section"), row = make("div", "", "shelfrow");
  row.append(...books);
  box.append(make("h2", title), make("p", about), row);
  return box;
}

function cover(title, small, act, className = "") {
  const box = make("div", "", `own ${className}`), face = button("", act, "face");
  face.append(make("span", title), make("small", small));
  box.append(face);
  return box;
}

function uploadTile() {
  const box = make("div", "", "own"), face = make("label", "", "face bring"), input = make("input");
  Object.assign(input, { type: "file", accept: ".epub,.pdf,.txt,.jpg,.jpeg,.png", multiple: true });
  input.onchange = () => bring([...input.files]);
  face.append(make("b", "+"), make("span", t("upload")), make("small", t("kinds")), input);
  box.append(face);
  return box;
}

function ownCover(book) {
  const place = memory.places[book.first];
  const box = cover(book.title, [book.author, `${place ? place.id - book.first + 1 : 1} / ${book.pages}`].filter(Boolean).join(", "), () => openPast(book), "green");
  const take = button(t("remove"), async () => {
    if (!take.dataset.sure) { take.dataset.sure = 1; take.textContent = t("sure"); return; }
    try { await call(`/api/library/${book.book}`, { method: "DELETE" }); } catch (error) { return note(error.message); }
    const other = id => id < book.first || id >= book.first + book.pages;
    memory.tabs = memory.tabs.filter(tab => other(tab.id));
    memory.past = memory.past.filter(old => other(old.id));
    mine.splice(0, mine.length, ...mine.filter(scene => other(scene.id)));
    memory.on = Math.max(0, Math.min(memory.on, memory.tabs.length - 1));
    delete memory.places[book.first];
    remember();
    showLibrary();
  }, "take");
  take.setAttribute("aria-label", `${t("remove")}: ${book.title}`);
  box.append(take);
  return box;
}

export async function showLibrary(message = "", at = "") {
  halt();
  quiet();
  mood("ready");
  view("library");
  $("own").querySelector("h1").textContent = t("library");
  note(message);
  const books = await get("/api/library").catch(error => { note(error.message); return []; });
  if (state.view !== "library") return;
  const past = memory.past.filter(old => !books.some(book => book.first === old.first));
  const finished = shelf(t("finished"), mine.length ? streak() : t("empty_finished"), mine.toReversed().map(scene =>
    cover(scene.wish, scene.title, () => openTab({ id: scene.id, scene: scene.scene, wish: scene.wish, title: scene.title }), "scene")));
  $("shelves").replaceChildren(
    shelf(t("reading"), past.length ? "" : t("empty_reading"), past.map(book => cover(book.title, book.wish, () => openPast(book)))),
    shelf(t("own"), t("only_you"), [uploadTile(), ...books.toReversed().map(ownCover)]),
    finished);
  if (at === "finished") finished.scrollIntoView();
}

export async function bring(files) {
  const notes = [];
  for (const file of files) {
    note(`${t("adding")}: ${file.name}`);
    mood("thinking");
    try {
      if (file.size > BIGGEST) throw new Error(t("bigfile"));
      const book = await (await call(`/api/library?name=${encodeURIComponent(file.name)}`, { method: "POST", body: file })).json();
      notes.push(`✓ ${book.title}`);
    } catch (error) { notes.push(`${file.name}: ${error.code === "trouble" ? t("badfile") : error.message}`); }
  }
  return showLibrary(notes.join(" "));
}
