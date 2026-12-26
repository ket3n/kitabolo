import { $, MOST_PAST, MOST_TABS, STILL, button, call, get, make, memory, mood, narrow, remember, send, state, t, tabNow } from "./base.js";
import { halt, voice } from "./voice.js";
import { finishedAlready } from "./library.js";
import { quiet, tell, view } from "./screen.js";

const STAYS = 4000;
const leaf = { loading: false, visit: 0, at: 0, count: 1, anchor: null, ahead: 0, motion: null };
const pane = $("pane"), text = $("text");

export const shown = () => state.original ? state.page.language : tabNow()?.language || memory.language;
export const firstId = (page = state.page) => page.id - page.number + 1;

export function openTab(tab) {
  const have = memory.tabs.findIndex(x => x.id === tab.id);
  if (have >= 0 && tab.scene != null) Object.assign(memory.tabs[have], { place: null, ...tab, at: 0 });
  if (have < 0) {
    if (memory.tabs.length === MOST_TABS) memory.tabs.shift();
    memory.tabs.push({ ...tab, at: 0 });
  }
  return pickTab(have < 0 ? memory.tabs.length - 1 : have);
}

export function pickTab(n) { memory.on = n; remember(); return showPage("open"); }

export function shutTab(n, home) {
  memory.tabs.splice(n, 1);
  if (memory.on >= n && memory.on > 0) memory.on--;
  remember();
  return memory.tabs.length ? showPage("open") : home();
}

let shut = () => {};
export function onShut(act) { shut = act; }
function drawTabs() {
  $("tabs").replaceChildren(...memory.tabs.map((tab, n) => {
    const box = make("div", "", n === memory.on ? "tab on" : "tab");
    const name = button(tab.wish, () => pickTab(n), "name"), cross = button("×", () => shut(n), "shut");
    name.title = tab.title;
    if (n === memory.on) name.setAttribute("aria-current", "true");
    cross.setAttribute("aria-label", `${t("close")}: ${tab.wish}`);
    box.append(name, cross);
    return box;
  }));
  $("tabs").children[memory.on]?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

function fill(p, line) {
  p.classList.remove("waiting");
  p.replaceChildren(...line.split(/\s+/).filter(Boolean).flatMap(word => [make("span", word), " "]));
}

const across = () => pane.clientWidth;
export const spreadOf = el => leaf.at + Math.floor((el.getBoundingClientRect().left - pane.getBoundingClientRect().left + 2) / across());
export const inSight = el => el.getClientRects().length > 0 && spreadOf(el) === leaf.at;

function layout(to = leaf.at) {
  const columns = narrow() ? 1 : 2, gap = parseFloat(getComputedStyle(text).columnGap);
  leaf.count = Math.max(1, Math.ceil(Math.round((text.scrollWidth + gap) / (across() / columns)) / columns));
  leaf.at = Math.min(Math.max(to, 0), leaf.count - 1);
  text.style.transform = `translateX(${-leaf.at * across()}px)`;
  const { number, of } = state.page;
  $("back").disabled = number === 1 && leaf.at === 0;
  $("next").disabled = number === of && leaf.at === leaf.count - 1;
}

export function settle(anchor = leaf.anchor) {
  leaf.anchor = anchor;
  if (anchor === "end") layout(1e6);
  else if (anchor?.isConnected) { layout(); layout(spreadOf(anchor.querySelector("span") || anchor)); }
  else layout();
}
export function resettle() {
  settleLeaf();
  settle(leaf.anchor || text.children[tabNow().place]);
}

export function notePlace() {
  const tab = tabNow(), paras = [...text.children];
  const seen = p => p && ([...p.children].some(inSight) || (!p.children.length && inSight(p)));
  tab.place ??= tab.scene;
  if (!seen(paras[tab.place])) tab.place = Math.max(0, paras.findIndex(seen));
  memory.places[firstId()] = { id: tab.id, place: tab.place };
  noteBook(tab);
  remember();
}

function noteBook(tab) {
  const first = firstId(), entry = { first, id: tab.id, place: tab.place, title: state.page.title, wish: tab.wish, when: Date.now() };
  memory.past = [entry, ...memory.past.filter(book => book.first !== first)].slice(0, MOST_PAST);
}

function picture() {
  const copy = pane.cloneNode(true);
  copy.querySelectorAll("[id]").forEach(e => e.removeAttribute("id"));
  copy.removeAttribute("id");
  copy.style.width = `${across()}px`;
  return copy;
}

function half(side, copy, className = "half") {
  const box = make("div", "", className);
  if (className === "half") Object.assign(box.style, { left: side === "right" ? "50%" : 0, width: narrow() ? "100%" : "50%" });
  if (copy) { if (!narrow() && side === "right") copy.style.left = `${-across() / 2}px`; box.append(copy); }
  return box;
}

function settleLeaf() {
  leaf.motion?.forEach(m => m.finish());
  leaf.motion = null;
  document.querySelectorAll(".turning").forEach(e => e.remove());
  pane.style.clipPath = "";
}

function turnLeaf(way, change) {
  settleLeaf();
  if (STILL.matches || way === 0) return change();
  const single = narrow(), opening = way === "open", forward = way !== -1;
  const before = opening ? null : [picture(), picture()];
  change();
  const box = make("div", "", "turning"), sheet = make("div", "", "sheetleaf");
  box.setAttribute("aria-hidden", "true");
  box.inert = true;
  let front, rear, from = 0, to = forward ? -180 : 180, origin = forward ? "0 50%" : "100% 50%";
  if (opening) {
    front = make("div", tabNow().title, "cloth");
    rear = single ? make("div", "", "cloth rear") : half("left", picture(), "rear");
    if (!single) pane.style.clipPath = "inset(0 0 0 50%)";
  } else if (single) {
    [front, rear] = [half("", forward ? before[0] : picture(), "front"), make("div", "", "rear")];
    if (!forward) { box.append(half("", before[0])); [from, to, origin] = [-180, 0, "0 50%"]; }
  } else {
    box.append(half(forward ? "left" : "right", before[1]));
    front = half(forward ? "right" : "left", before[0], "front");
    rear = half(forward ? "left" : "right", picture(), "rear");
  }
  sheet.append(front, rear);
  Object.assign(sheet.style, { left: single || !forward ? 0 : "50%", width: single ? "100%" : "50%", transformOrigin: origin });
  box.append(sheet);
  $("spread").append(box);
  const timing = { duration: opening ? 1100 : 800, easing: "cubic-bezier(.45, .05, .35, 1)", fill: "forwards" };
  const swing = sheet.animate([{ transform: `rotateY(${from}deg)` }, { transform: `rotateY(${to}deg)` }], timing);
  const motion = leaf.motion = [swing];
  if (opening && !single) motion.push($("spread").animate([{ translate: "-25% 0" }, { translate: "0 0" }], timing));
  for (const face of [front, rear]) motion.push(face.animate([{ filter: "brightness(1)" }, { filter: "brightness(.82)" }, { filter: "brightness(1)" }], timing));
  swing.finished.then(() => leaf.motion === motion && settleLeaf()).catch(() => {});
}

export function spreadTo(to) {
  leaf.anchor = null;
  turnLeaf(to > leaf.at ? 1 : -1, () => layout(to));
}

/// Turns one leaf by hand or by voice. Returns false at either end of the book.
export function turnBy(way) {
  const to = leaf.at + way;
  if (to >= 0 && to < leaf.count) {
    spreadTo(to);
    notePlace();
    return true;
  }
  return goPage(state.page.number + way, way < 0 ? "end" : 0, way);
}
export function lastSpread() { leaf.at = leaf.count - 1; }

export function goPage(number, place = 0, way = number > state.page.number ? 1 : -1, scene = null) {
  if (!Number.isInteger(number) || number < 1 || number > state.page.of) return false;
  Object.assign(tabNow(), { id: firstId() + number - 1, scene, at: 0, place });
  remember();
  return showPage(way).then(() => true);
}

export function ahead() {
  if (state.page.number === state.page.of || leaf.at < leaf.count - 1) return;
  const id = state.page.id + 1;
  if (leaf.ahead === id) return;
  leaf.ahead = id;
  call(`/api/page/${id}/translate?language=${shown()}`).then(r => r.text()).catch(() => { leaf.ahead = 0; });
}

export async function showPage(way) {
  halt(true);
  quiet();
  const visit = ++leaf.visit, tab = tabNow(), from = state.view;
  leaf.loading = true;
  const left = () => visit !== leaf.visit || state.view !== "work";
  mood("ready");
  try {
    let page = await get(`/api/page/${tab.id}`);
    if (page.scan && page.state !== "failed") page = await send(`/api/page/${tab.id}/read`, {});
    if (visit !== leaf.visit || state.view !== from) return;
    const paras = page.parts.map(part => part.map(line => make("p", line, "waiting"))), flat = paras.flat();
    if (tab.scene != null) flat[tab.scene]?.classList.add("scene");
    view("work");
    turnLeaf(way, () => {
      state.page = page;
      $("title").textContent = page.title;
      $("number").textContent = `${page.number} / ${page.of}`;
      $("original").hidden = !state.original && page.language === shown();
      $("source").hidden = !page.url;
      if (page.url) Object.assign($("source"), { href: page.url, textContent: page.author });
      $("original").textContent = state.original ? t("translated") : t("original");
      text.lang = shown();
      text.replaceChildren(...flat);
      leaf.at = 0;
      settle(tab.place === "end" ? "end" : flat[tab.place ?? tab.scene ?? 0]);
      showDone();
      drawTabs();
    });
    notePlace();
    if (page.scan) setTimeout(() => left() || send(`/api/page/${page.id}/read`, { ahead: 2 }).catch(() => {}), STAYS);
    if (page.state === "blank") tell(t("blank"));
    else if (page.state === "failed") tell(t("unclear"), [[t("retry"), () => send(`/api/page/${page.id}/read`, { again: true }).then(() => showPage(0), error => tell(error.message))]]);
    else await translate(page, paras, left);
    if (!left()) notePlace();
    return !left();
  } catch (error) {
    if (visit === leaf.visit) tell(error.message, state.view === "work" ? retry() : []);
    return false;
  } finally { if (visit === leaf.visit) leaf.loading = false; }
}
const retry = () => [[t("retry"), () => showPage(0)]];
export const loading = () => leaf.loading;
/// Stops a page that is still on its way from opening after the reader has left.
export const leave = () => { leaf.visit++; leaf.loading = false; };

async function translate(page, paras, left) {
  const stream = await call(`/api/page/${page.id}/translate?language=${shown()}`);
  const reader = stream.body.pipeThrough(new TextDecoderStream()).getReader();
  for (let rest = ""; ;) {
    const { value, done } = await reader.read();
    if (done || left()) return;
    const lines = (rest + value).split("\n");
    rest = lines.pop();
    for (const part of lines.map(line => JSON.parse(line))) {
      if (part.error) tell(t(part.code) || part.error, retry());
      else part.lines.forEach((line, i) => fill(paras[part.part][i], line));
    }
    settle();
  }
}

export function showDone() {
  const have = finishedAlready(state.page.id);
  $("done").disabled = have;
  $("done").textContent = have ? `✓ ${t("kept")}` : t("done");
}

export function sentences() {
  const out = [];
  for (const p of text.children) {
    if (p.classList.contains("waiting")) continue;
    let words = [], size = 0;
    const push = () => { if (/\p{L}/u.test(wordsOf(words))) out.push(words); words = []; size = 0; };
    for (const span of p.children) {
      words.push(span);
      size += span.textContent.length + 1;
      if ((/[।.!?॥]["'”’)]*$/.test(span.textContent) && size > 35) || (/[,;:]$/.test(span.textContent) && size > 80) || size > 150) push();
    }
    push();
  }
  return out;
}
export const wordsOf = line => line.map(word => word.textContent).join(" ");

