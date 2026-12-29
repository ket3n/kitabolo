import { $, Trouble, call, get, held, make, memory, nap, onFull, reading, remember, state, t } from "./base.js";
import { close as closeNote } from "./notes.js";
import * as paper from "./book.js";
import { cancel, changeLanguage, changeLetters, changePaper, changeSpeed, explain, heard, look, onDress, sleep, tapped, typed, typedNothing, waitForTyping } from "./ask.js";
import { beginCredits, drawCredits } from "./credits.js";
import { onReady } from "./adding.js";
import { drop, earState, hears, letGo, listenIfAllowed, mute, prepare, press, setFree, toggle, wake } from "./ear.js";
import { HASH, onExample, showFeatures } from "./features.js";
import { greet, watchGreeting } from "./hello.js";
import { languageName } from "./locale.js";
import { aloud, hush, label, stay, tell, trouble } from "./mood.js";
import { drawMarks, dressReader, goBack, goHome, listen, onRowBack, onWord, openExample, openFound, original, pause, reopen, setMode, take, wordsHere } from "./reader.js";
import { backToRow, drawSearches, forget, onOpen, showHistory } from "./results.js";
import * as scroll from "./scroll.js";
import { draw, onTry, refresh, showShelf } from "./shelf.js";
import { close as closeTalk, draw as drawTalk, onEar, show as showTalk } from "./talk.js";
import { home } from "./stage.js";
import { drawBack, onBack, way } from "./trail.js";
import { changing, during, switching } from "./wait.js";

const TRY_AGAIN = 3000;
let lastEar = "";
const byHand = act => (...given) => { cancel(); return Promise.resolve(act(...given)).catch(trouble); };

// Turning again while a page is still on its way would only pile up requests.
const inTurn = act => (...given) => changing() ? undefined : byHand(act)(...given);

const SLOWEST = 15_000;
let dressing = 0, fetching = null;
async function dress(code) {
  const mine = ++dressing;
  fetching?.abort();
  // Choosing the language that is still shown calls off a change that is on its way.
  if (state.labels && document.documentElement.lang === code) { memory.language = $("language").value = code; return remember(); }
  if (Object.keys(state.labels).length) return switching(languageName(code, code), () => put(code, mine), stopDressing);
  return put(code, mine);
}
function stopDressing() {
  if (!fetching || !document.body.classList.contains("switching")) return false;
  dressing++;
  fetching.abort();
  $("language").value = memory.language;
  cancel();
  return true;
}
async function words(code, mine) {
  const now = fetching = new AbortController(), late = setTimeout(() => now.abort(), SLOWEST);
  try { return await (await call(`/api/labels?language=${code}`, { signal: now.signal })).json(); }
  catch (error) {
    if (mine !== dressing) return null;
    throw error.name === "AbortError" ? new Trouble("busy", "The server took too long.") : error;
  } finally {
    clearTimeout(late);
    if (fetching === now) fetching = null;
  }
}
async function put(code, mine) {
  const labels = await words(code, mine);
  if (!labels || mine !== dressing) return false;
  state.labels = labels;
  memory.language = $("language").value = document.documentElement.lang = code;
  remember();
  document.querySelectorAll("[data-t]").forEach(el => { el.textContent = t(el.dataset.t); });
  document.querySelectorAll("[data-name]").forEach(el => { el.setAttribute("aria-label", t(el.dataset.name)); });
  $("back").setAttribute("aria-label", t("back"));
  $("next").setAttribute("aria-label", t("next"));
  hint();
  state.greeting = null;
  label();
  drawBack();
  dressReader();
  draw();
  drawSearches();
  drawTalk();
  drawCredits();
  if (lastEar) showEar(lastEar);
  greet();
}
onDress(dress);
onFull(() => tell(t("not_kept"), [], 9000));
addEventListener("storage", () => { draw(); drawSearches(); });

const NO_EAR = { blocked: "blocked", missing: "no_mic", taken: "mic_busy" };
function showEar(ear) {
  if (ear !== lastEar && [ear, lastEar].includes("dozing") && way.here.place === "home" && !$("said").textContent) home();
  lastEar = ear;
  document.body.dataset.free = memory.free;
  $("micoff").hidden = !memory.free || !["on", "dozing"].includes(ear);
  $("free").hidden = memory.free || ear === "on";
  $("always").checked = memory.free;
  $("hearing").textContent = t(memory.free ? "push_talk" : "free_talk");
  $("rest").textContent = ear === "on" ? t(memory.free ? "short_sleep" : "send") : ear === "dozing" ? t("short_wake") : "";
  $("ear").setAttribute("aria-label", ear === "on" ? `${t("ear_on")}. ${t(memory.free ? "sleep" : "send")}` : ear === "dozing" ? `${t("ear_dozing")}. ${t("wake")}` : t(memory.free ? "short_speak" : "push_talk"));
  if (NO_EAR[ear]) tell(t(NO_EAR[ear]), [[t("type_instead"), () => { hush(); typing(true); }]], 0);
  else if (ear === "off" && $("caption").textContent === t("goodnight")) hush();
  else if (ear === "on" && noEarShown()) hush();
}
const noEarShown = () => Object.values(NO_EAR).some(key => $("caption").textContent.startsWith(t(key)));

hears((...given) => heard(...given).catch(trouble), showEar, wordsHere);
onWord(explain);
onOpen(byHand(openFound));
onReady(byHand(take));
onRowBack(backToRow);

// The first time, the reader learns what the microphone hears before it is turned on.
const labelled = () => Boolean(t("privacy"));
let wantsFree = false, finger = null, key = null;
function notice(free) {
  if (!labelled()) return;
  wantsFree = free;
  $("hears").textContent = t(free ? "privacy" : "privacy_push");
  $("instead").hidden = free;
  if (!$("notice").open) $("notice").showModal();
}
const byHolding = () => !memory.free && memory.met && labelled();
$("ear").onpointerdown = e => {
  if (!byHolding() || e.button || key || finger !== null && finger !== e.pointerId) return;
  finger = e.pointerId;
  $("ear").setPointerCapture(e.pointerId);
  press(true);
};
const lifts = then => e => { if (e.pointerId === finger) { finger = null; then(); } };
$("ear").onpointerup = lifts(letGo);
$("ear").onpointercancel = $("ear").onlostpointercapture = lifts(drop);
$("ear").onkeydown = e => {
  if (!byHolding() || ![" ", "Enter"].includes(e.key)) return;
  e.preventDefault();
  if (!e.repeat && !key && finger === null) { key = e.key; press(true); }
};
$("ear").onkeyup = e => { if (byHolding() && e.key === " ") e.preventDefault(); };
addEventListener("keyup", e => { if (e.key === key) { key = null; letGo(); } });
// The browser's own question can swallow the moment of letting go.
addEventListener("blur", () => { finger = key = null; drop(); });
// Otherwise a phone takes the long press for its own: it marks words nearby and lays a colour over the button.
$("ear").addEventListener("touchstart", e => { if (byHolding() && e.cancelable) e.preventDefault(); }, { passive: false });
$("ear").oncontextmenu = e => e.preventDefault();
$("ear").onclick = e => {
  // Holding has already done it. Only a click without a finger or a mouse counts here.
  if (byHolding() && e.detail || !labelled()) return;
  if (!memory.met) return notice(memory.free);
  return memory.free && earState() === "on" ? sleep() : toggle();
};
$("free").onclick = $("instead").onclick = () => notice(true);
const otherEar = () => memory.free ? setFree(false) : notice(true);
onEar(otherEar);
$("hearing").onclick = otherEar;
$("always").onchange = () => { const on = $("always").checked; $("always").checked = memory.free; if (on) notice(true); else setFree(false); };
$("agree").onclick = () => {
  if (!labelled()) return;
  Object.assign(memory, { met: true, ear: true });
  remember();
  $("notice").close();
  return wantsFree ? setFree(true) : memory.free ? wake() : prepare().then(ready => { if (ready) tell(t("hold_on"), [], 8000); });
};
$("rather").onclick = () => { $("notice").close(); typing(true); };
$("micoff").onclick = mute;
onExample((...given) => tapped(...given).catch(trouble));
$("addown").onclick = byHand(() => tapped("add", t("upload"), { do: "add" }));
$("home").onclick = byHand(goHome);
$("goback").onclick = byHand(goBack);
$("library").onclick = byHand(() => showShelf());
$("all").onclick = byHand(showHistory);
$("forgetall").onclick = () => forget([...memory.searches], t("searches_cleared"));
const toPage = () => { if (reading()) $(held() ? "book" : "reader").focus({ preventScroll: true }); };
$("own").onclick = inTurn(async () => { settings(false); await setMode("own"); toPage(); });
$("tome").onclick = inTurn(async () => { settings(false); if (aloud.on) return; await setMode("tome"); toPage(); return listen(); });
$("helps").onclick = () => { settings(false); showTalk("can", $("aa")); };
$("talks").onclick = () => { settings(false); showTalk("said", $("aa")); };
$("tostory").onclick = () => { $("book").focus({ preventScroll: true }); tapped("story", t("start_story"), { do: "story" }).catch(trouble); };
$("play").onclick = byHand(() => aloud.on ? pause() : listen());
const leaf = by => inTurn(() => held() ? paper.turn(by) : scroll.skip(by));
for (const [id, by] of [["next", 1], ["back", -1]]) {
  $(id).onclick = leaf(by);
  // After a click the space bar belongs to the page again.
  $(id).onpointerup = () => setTimeout(() => $(held() ? "book" : "reader").focus({ preventScroll: true }));
}
$("smaller").onclick = byHand(() => changeLetters(memory.letters - 1));
$("bigger").onclick = byHand(() => changeLetters(memory.letters + 1));
$("speed").oninput = () => changeSpeed(Number($("speed").value));
$("opens").onchange = () => { memory.opens = $("opens").value; remember(); };
$("follow").onchange = () => { memory.follow = $("follow").value; look(); scroll.spoken(); };
$("rustle").onchange = () => { memory.rustle = $("rustle").checked; remember(); };
$("original").onclick = inTurn(() => original());
document.querySelectorAll("#papers button").forEach(el => { el.onclick = () => changePaper(el.value); });
$("language").onchange = byHand(() => changeLanguage($("language").value));

const settings = open => { const byKeys = open ? $("aa").matches(":focus-visible") : $("options").contains(document.activeElement); $("options").hidden = !open; if (byKeys) $(open ? "own" : "aa").focus(); $("aa").setAttribute("aria-expanded", open); stay(); };
$("aa").onclick = () => { hush(); drawMarks(); settings($("options").hidden); };
// A tap beside the settings only closes them.
addEventListener("pointerdown", e => { if ($("options").hidden || e.target.closest("footer")) return; if (e.target.closest("#book, #reader")) e.stopPropagation(); settings(false); }, true);
const hint = () => { const text = t(reading() ? "hint_page" : "hint"); $("words").placeholder = text; $("words").setAttribute("aria-label", text); };
new MutationObserver(hint).observe(document.body, { attributeFilter: ["data-view"] });
// The voice waits at its place while the reader types, and goes on if nothing was asked.
function typing(open, asked = false) {
  if (open !== $("typing").hidden) return;
  const inside = $("typing").contains(document.activeElement);
  hint();
  if (open) { settings(false); if (waitForTyping() || noEarShown()) hush(); }
  $("typing").hidden = !open;
  $("keys").setAttribute("aria-expanded", open);
  if (open) return $("words").focus();
  if (inside) $(!reading() ? "keys" : held() ? "book" : "reader").focus({ preventScroll: true });
  if (!asked) typedNothing();
  dispatchEvent(new Event("resize"));
}
$("keys").onclick = () => typing($("typing").hidden);
$("typing").onsubmit = e => {
  e.preventDefault();
  const words = $("words").value.trim();
  if (!words) return;
  $("words").value = "";
  typing(false, true);
  Promise.resolve(typed(words)).catch(trouble);
};

// Closes whatever lies over the screen, the topmost first.
function closes() {
  if (closeTalk()) return true;
  if (!$("typing").hidden) typing(false);
  else if (!$("options").hidden) settings(false);
  else if (closeNote()) return true;
  else if (document.querySelector(".note, .meaning")) { scroll.closeNote(); paper.closeMeaning(); }
  else if (reading() && $("caption").hasChildNodes()) { const no = state.asking?.no; hush(); no?.(); }
  else return false;
  return true;
}
onBack(() => { if ($("notice").open) $("notice").close(); else if (!stopDressing() && !closes()) byHand(goBack)(); });

addEventListener("keydown", e => {
  if ($("notice").open) return;
  if (e.key === "Escape") {
    return stopDressing() || closes() || byHand(goBack)();
  }
  if (e.target.matches("input, select, textarea") || e.ctrlKey || e.metaKey || e.altKey) return;
  const way = { ArrowRight: 1, PageDown: 1, " ": 1, ArrowLeft: -1, PageUp: -1 }[e.key];
  if (!way || !reading() || !held() || !$("options").hidden || !$("talk").hidden || e.key === " " && e.target.matches("button, a")) return;
  e.preventDefault();
  leaf(e.shiftKey && e.key === " " ? -1 : way)();
});

async function begin() {
  const [info] = await Promise.all([get("/api/info"), refresh().catch(() => {})]);
  state.languages = info.languages;
  state.hello = info.hello;
  $("language").replaceChildren(...info.languages.map(([code, name]) => Object.assign(make("option", languageName(code, code) || name), { value: code })));
  state.examples = info.examples;
  onTry(book => { cancel(); openExample(book); });
  const local = info.languages.find(([code]) => code.slice(0, 2) === navigator.language.slice(0, 2));
  look();
  await dress(memory.language || local?.[0] || "en-IN");
}
for (let begun = false; !begun;) {
  try { await during("Kitabolo", begin); begun = true; $("app").inert = false; hush(); } catch (error) {
    $("main").textContent = "Kitabolo";
    trouble(error, [], 0);
    await nap(TRY_AGAIN);
  }
}
home();
watchGreeting();
beginCredits();
listenIfAllowed().catch(trouble);
const byLink = () => {
  if (location.hash !== HASH) return false;
  // Without the mark in the address, a reload later opens what the reader had open.
  history.replaceState(history.state, "", location.pathname);
  showFeatures();
  return true;
};
if (!byLink()) reopen().catch(trouble);
addEventListener("hashchange", byLink);
