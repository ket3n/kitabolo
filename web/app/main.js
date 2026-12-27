import { $, get, held, make, memory, nap, onFull, reading, remember, state, t } from "./base.js";
import * as paper from "./book.js";
import { cancel, changeLanguage, changeLetters, changePaper, changeSpeed, explain, heard, look, onDress, sleep, tapped, typed, typedNothing, waitForTyping } from "./ask.js";
import { beginCredits, drawCredits } from "./credits.js";
import { onReady } from "./adding.js";
import { earState, hears, listenIfAllowed, mute, toggle, wake } from "./ear.js";
import { languageName } from "./locale.js";
import { aloud, hush, label, stay, tell, trouble } from "./mood.js";
import { drawMarks, dressReader, goBack, goHome, listen, onRowBack, onWord, openExample, openFound, original, pause, reopen, setMode, take, wordsHere } from "./reader.js";
import { backToRow, drawSearches, forget, onOpen, showHistory } from "./results.js";
import * as scroll from "./scroll.js";
import { draw, refresh, showShelf } from "./shelf.js";
import { close as closeTalk, draw as drawTalk, show as showTalk } from "./talk.js";
import { home } from "./stage.js";
import { drawBack, onBack, way } from "./trail.js";
import { changing, switching } from "./wait.js";

const TRY_AGAIN = 3000;
let lastEar = "";
const byHand = act => (...given) => { cancel(); return Promise.resolve(act(...given)).catch(trouble); };

// Turning again while a page is still on its way would only pile up requests.
const inTurn = act => (...given) => changing() ? undefined : byHand(act)(...given);

let dressing = 0;
async function dress(code) {
  const mine = ++dressing;
  // Choosing the language that is still shown calls off a change that is on its way.
  if (state.labels && document.documentElement.lang === code) { memory.language = $("language").value = code; return remember(); }
  if (Object.keys(state.labels).length) return switching(languageName(code, code), () => put(code, mine));
  return put(code, mine);
}
async function put(code, mine) {
  const labels = await get(`/api/labels?language=${code}`);
  if (mine !== dressing) return false;
  state.labels = labels;
  memory.language = $("language").value = document.documentElement.lang = code;
  remember();
  document.querySelectorAll("[data-t]").forEach(el => { el.textContent = t(el.dataset.t); });
  document.querySelectorAll("[data-name]").forEach(el => { el.setAttribute("aria-label", t(el.dataset.name)); });
  $("back").setAttribute("aria-label", t("back"));
  $("next").setAttribute("aria-label", t("next"));
  hint();
  label();
  if ($("main").classList.contains("lit")) Object.assign($("main"), { lang: code, textContent: t("home_title") });
  drawBack();
  dressReader();
  draw();
  drawSearches();
  drawTalk();
  drawCredits();
  if (lastEar) showEar(lastEar);
}
onDress(dress);
onFull(() => tell(t("not_kept"), [], 9000));
addEventListener("storage", () => { draw(); drawSearches(); });

const NO_EAR = { blocked: "blocked", missing: "no_mic", taken: "mic_busy" };
function showEar(ear) {
  if (ear !== lastEar && [ear, lastEar].includes("dozing") && way.here.place === "home" && !$("said").textContent) home();
  lastEar = ear;
  $("micoff").hidden = !["on", "dozing"].includes(ear);
  $("rest").textContent = ear === "on" ? t("short_sleep") : ear === "dozing" ? t("short_wake") : "";
  $("ear").setAttribute("aria-label", ear === "on" ? `${t("ear_on")}. ${t("sleep")}` : ear === "dozing" ? `${t("ear_dozing")}. ${t("wake")}` : t("short_speak"));
  if (NO_EAR[ear]) tell(t(NO_EAR[ear]), [[t("type_instead"), () => { hush(); typing(true); }]], 0);
  else if (ear === "off" && $("caption").textContent === t("goodnight")) hush();
  else if (ear === "on" && Object.values(NO_EAR).map(key => t(key)).some(text => $("caption").textContent.startsWith(text))) hush();
}

hears((...given) => heard(...given).catch(trouble), showEar, wordsHere);
onWord(explain);
onOpen(byHand(openFound));
onReady(byHand(take));
onRowBack(backToRow);

// The first time, the reader learns what the microphone hears before it is turned on.
$("ear").onclick = () => earState() === "on" ? sleep() : memory.met ? toggle() : $("notice").showModal();
$("agree").onclick = () => { memory.met = memory.ear = true; remember(); $("notice").close(); wake(); };
$("rather").onclick = () => { $("notice").close(); typing(true); };
$("micoff").onclick = mute;
$("addown").onclick = byHand(() => tapped("add", t("upload"), { do: "add" }));
$("home").onclick = byHand(goHome);
$("goback").onclick = byHand(goBack);
$("library").onclick = byHand(() => showShelf());
$("all").onclick = byHand(showHistory);
$("forgetall").onclick = () => forget([...memory.searches], t("searches_cleared"));
$("own").onclick = inTurn(() => { settings(false); return setMode("own"); });
$("tome").onclick = inTurn(() => { settings(false); return aloud.on || listen(); });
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
  if (open) { settings(false); if (waitForTyping()) hush(); }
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
  else if (document.querySelector(".note, .meaning")) { scroll.closeNote(); paper.closeMeaning(); }
  else if (reading() && $("caption").hasChildNodes()) { const no = state.asking?.no; hush(); no?.(); }
  else return false;
  return true;
}
onBack(() => { if ($("notice").open) $("notice").close(); else if (!closes()) byHand(goBack)(); });

addEventListener("keydown", e => {
  if ($("notice").open) return;
  if (e.key === "Escape") {
    return closes() || byHand(goBack)();
  }
  if (e.target.matches("input, select") || e.ctrlKey || e.metaKey || e.altKey) return;
  const way = { ArrowRight: 1, PageDown: 1, " ": 1, ArrowLeft: -1, PageUp: -1 }[e.key];
  if (!way || !reading() || !held() || e.key === " " && e.target.matches("button, a")) return;
  e.preventDefault();
  leaf(e.shiftKey && e.key === " " ? -1 : way)();
});

async function begin() {
  const [info] = await Promise.all([get("/api/info"), refresh().catch(() => {})]);
  state.languages = info.languages;
  $("language").replaceChildren(...info.languages.map(([code, name]) => Object.assign(make("option", languageName(code, code) || name), { value: code })));
  const { example } = info;
  if (example) Object.assign($("example").lastElementChild, { textContent: example.title, lang: "en-IN", onclick: () => { cancel(); openExample(example); } });
  const known = () => { $("example").hidden = !example || memory.shelf.length > 0; };
  known();
  new MutationObserver(known).observe(document.body, { attributeFilter: ["data-view"] });
  const local = info.languages.find(([code]) => code.slice(0, 2) === navigator.language.slice(0, 2));
  look();
  await dress(memory.language || local?.[0] || "en-IN");
}
for (let begun = false; !begun;) {
  try { await begin(); begun = true; hush(); } catch (error) {
    $("main").textContent = "Kitabolo";
    trouble(error, [], 0);
    await nap(TRY_AGAIN);
  }
}
home();
beginCredits();
listenIfAllowed().catch(trouble);
reopen().catch(trouble);
