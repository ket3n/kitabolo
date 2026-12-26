import { $, button, call, nap, t } from "./base.js";
import { cover } from "./covers.js";
import { busy, reason, setMood, tell, trouble } from "./mood.js";
import { drawPlaces } from "./places.js";
import { added, all, draw, settleOn, showShelf, whileAdding } from "./shelf.js";
import { settleDown } from "./stage.js";
import { enter } from "./trail.js";
import { clear, view } from "./view.js";
import { halt } from "./voice.js";

const LARGEST = 30 * 2 ** 20, KINDS = /\.(pdf|epub|txt|jpe?g|png)$/i;
const adding = $("adding"), blank = $("blank"), bar = $("addsline");
let open = () => {};
export function onReady(take) { open = take; }

// `words` gives the title, the text and the buttons, so that the same stage can be written again in another language.
let written = null, wanted = "";
function stage(name, words) {
  adding.dataset.state = name;
  written = words;
  redraw();
}
export function redraw() {
  const [title, more, buttons = []] = written();
  $("adds").textContent = title;
  $("addsmore").textContent = more;
  drawPlaces(wanted);
  $("addsdo").replaceChildren(...buttons.map(([text, act], i) => button(text, act, i ? "act lined" : "act lined main")));
}
const choose = () => $("file").click();
const fill = part => bar.style.setProperty("--read", part);

// `title` is a book the reader looked for and that is not here.
export function offer(title = "") {
  wanted = title;
  halt();
  settleDown();
  view("add");
  clear();
  enter("add");
  setMood("ready");
  blank.replaceChildren();
  fill(0);
  stage("empty", () => [t("add_own"), `${t(matchMedia("(hover: none)").matches ? "choose_kinds" : "drop_kinds")} ${t("up_to", { size: LARGEST / 2 ** 20 })}`, [[t("choose_file"), choose]]]);
}
const problem = (title, words) => { stage("problem", () => [title(), words(), [[t("choose_another"), choose]]]); setMood("unsure"); setTimeout(() => setMood("ready"), 1600); };

async function take(file) {
  halt();
  settleDown();
  view("add");
  clear();
  enter("add");
  blank.replaceChildren();
  fill(0);
  const title = file.name.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").slice(0, 60);
  if (!KINDS.test(file.name)) return problem(() => t("bad_kind"), () => t("choose_kinds"));
  if (file.size > LARGEST) return problem(() => t("too_big"), () => t("too_big_size", { size: Math.round(file.size / 2 ** 20), most: LARGEST / 2 ** 20 }));
  stage("working", () => [t("adding_this", { title }), t("sending_file")]);
  busy("adding");
  setMood("thinking");
  requestAnimationFrame(() => fill(.6));
  const slow = setTimeout(() => { if (adding.dataset.state === "working") { stage("working", () => [t("adding_this", { title }), t("reading_file")]); fill(.9); } }, 900);
  const before = new Set(all().map(item => item.first));
  let book;
  try { book = await whileAdding(async () => (await call(`/api/library?name=${encodeURIComponent(file.name)}`, { method: "POST", body: file })).json()); }
  catch (error) { return document.body.dataset.view === "add" ? problem(() => t("could_not_add"), () => error.code === "trouble" ? t("badfile") : t(error.code) || reason(error)) : trouble(error); }
  finally { clearTimeout(slow); busy(); }
  const item = added(book), here = document.body.dataset.view === "add";
  draw();
  if (before.has(item.first)) { setMood("ready"); if (here) showShelf(); return tell(t("already_here", { title: item.title })); }
  if (!here) return tell(t("now_on_shelf", { title: item.title }));
  fill(1);
  blank.replaceChildren(cover(item));
  setMood("done");
  stage("ready", () => [t("now_on_shelf", { title: item.title }), t(item.scan ? "scanned_pages" : "ready_pages", { n: item.of }), [[t("open_it"), () => open(item, blank)], [t("see_shelf"), () => settleOn(item, blank.getBoundingClientRect())]]]);
  await nap(1600);
  setMood("ready");
}

$("file").onchange = e => { const [file] = e.target.files; e.target.value = ""; if (file) take(file); };
$("addbook").onclick = () => offer();
blank.onclick = () => { if (adding.dataset.state === "empty") choose(); };
let over = 0;
const files = e => [...e.dataTransfer?.types ?? []].includes("Files");
const drop = () => { over = 0; document.body.classList.remove("dropping"); };
addEventListener("dragenter", e => {
  if (!files(e)) return;
  if (!over++ && !(document.body.dataset.view === "add" && adding.dataset.state === "empty")) offer();
  document.body.classList.add("dropping");
  $("adds").textContent = t("let_go");
});
addEventListener("dragleave", e => { if (files(e) && --over <= 0) { drop(); $("adds").textContent = t("add_own"); } });
addEventListener("dragover", e => { if (files(e)) e.preventDefault(); });
addEventListener("drop", e => { if (!files(e)) return; e.preventDefault(); drop(); if (e.dataTransfer.files[0]) take(e.dataTransfer.files[0]); });
