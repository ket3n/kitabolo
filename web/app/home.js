import { $, button, clearHistory, get, history, make, memory, mood, narrow, remember, state, t, tabNow } from "./base.js";
import { halt } from "./voice.js";
import { earState } from "./ear.js";
import { leave, openTab, settle, showPage } from "./page.js";
import { listen } from "./reading.js";
import { notice, quiet, status, view } from "./screen.js";
import { cancel, typed } from "./ask.js";

const HELP = ["topic", "find", "mood", "page", "goto", "read", "pace", "mean", "language", "back", "undo"];
const MOST_SHOWN = 12;
let examples = [];

export function offers(list) {
  $("offers").replaceChildren(...list.map(([text, act]) => {
    const item = make("li");
    item.append(button(text, act));
    return item;
  }));
}

async function openExample(card) {
  cancel();
  state.request = t(card.label);
  if (await openTab({ id: card.id, scene: card.scene, wish: t(card.label), title: card.title })) listen();
}

export function home() {
  leave();
  halt();
  quiet();
  state.chat = [];
  mood("ready");
  $("greet").textContent = t("greet");
  $("wish").value = "";
  $("examples").hidden = !examples.length;
  offers(examples.map(card => [t(card.label), () => openExample(card)]));
  view("home");
  showEar(earState());
}

export function showEar(ear) {
  const word = { on: "ear_on", dozing: "ear_dozing" }[ear] || "ear_off", act = ear === "on" ? "sleep" : "wake";
  $("earword").textContent = t(word);
  for (const id of ["book", "talk", "ear"]) { $(id).setAttribute("aria-label", `${t(word)}. ${t(act)}`); $(id).title = t(act); }
  $("micoff").hidden = ear !== "dozing";
  $("wake").hidden = ear === "on";
  $("wake").textContent = t("wake");
  $("privacy").hidden = memory.met && ear !== "asleep" || ear === "on";
  if (ear === "blocked" && state.view !== "home") notice(t("blocked"));
  if (state.view === "home") status({ on: t("hearing"), off: t("muted"), blocked: t("blocked"), dozing: t("dozing"), asleep: "" }[ear]);
}

export async function dress(code) {
  const labels = await get(`/api/labels?language=${code}`);
  Object.assign(state, { labels });
  memory.language = code;
  remember();
  document.documentElement.lang = code;
  $("language").value = code;
  for (const node of document.querySelectorAll("[data-t]")) node.textContent = t(node.dataset.t);
  for (const node of document.querySelectorAll("[data-name]")) { node.setAttribute("aria-label", t(node.dataset.name)); node.title = t(node.dataset.name); }
  for (const id of ["wish", "wish2"]) { $(id).placeholder = t(id === "wish" ? "hint" : "ask"); $(id).setAttribute("aria-label", $(id).placeholder); }
  $("phrases").replaceChildren(...HELP.map(name => {
    const item = make("li");
    item.append(button(t(`help_${name}`), () => { $("help").close(); typed(t(`help_${name}`)); }));
    return item;
  }));
  showEar(earState());
}

const ANYWHERE = ["topic", "find", "mood", "language", "back"];
function showHistory() {
  const said = history.slice(-MOST_SHOWN).reverse().map(({ when, heard, said, book, page }) => {
    const row = make("li"), after = said || (book ? `${book}, ${page}` : "");
    const time = new Date(when).toLocaleTimeString(memory.language, { hour: "numeric", minute: "2-digit" });
    row.append(make("span", `“${heard}”`), make("small", [after, time].filter(Boolean).join(", ")));
    return row;
  });
  $("before").hidden = !said.length;
  $("history").replaceChildren(...said);
}
export function forget() { clearHistory(); showHistory(); }

export function showHelp() {
  showHistory();
  [...$("phrases").querySelectorAll("button")].forEach((phrase, n) => { phrase.disabled = state.view !== "work" && !ANYWHERE.includes(HELP[n]); });
  $("help").showModal();
}

export function look() {
  document.body.dataset.lights = memory.lights ? "on" : "off";
  document.body.dataset.look = memory.night ? "night" : "day";
  document.body.style.setProperty("--size", `${(narrow() ? 1.1875 : 1.3125) + memory.size * .125}rem`);
  Object.assign($("lights"), { checked: memory.lights });
  Object.assign($("night"), { checked: memory.night });
  $("speed").value = memory.speed;
  $("volume").value = memory.volume;
  remember();
}

export function letters(by) {
  memory.size = Math.min(6, Math.max(-3, memory.size + by));
  look();
  if (state.view === "work") settle($("text").children[tabNow().place] || null);
}

export function original() {
  state.original = !state.original;
  tabNow().at = 0;
  return showPage(0);
}

export async function start() {
  examples = await get("/api/examples").catch(() => []);
  home();
}
