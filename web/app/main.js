import { $, get, held, make, memory, nap, onFull, reading, remember, state, t } from "./base.js";
import * as paper from "./book.js";
import { cancel, changeLanguage, changeLetters, changePaper, changeSpeed, explain, heard, look, onDress, sleep, typed } from "./ask.js";
import { beginCredits, drawCredits } from "./credits.js";
import { onReady } from "./adding.js";
import { earState, hears, listenIfAllowed, mute, toggle } from "./ear.js";
import { languageName } from "./locale.js";
import { aloud, hush, label, stay, tell, trouble } from "./mood.js";
import { dressReader, goBack, goHome, listen, onRowBack, onWord, openFound, original, pause, setMode, take, wordsHere } from "./reader.js";
import { backToRow, drawSearches, forget, onOpen, showHistory } from "./results.js";
import * as scroll from "./scroll.js";
import { draw, refresh, showShelf } from "./shelf.js";
import { close as closeTalk, draw as drawTalk } from "./talk.js";
import { home } from "./stage.js";
import { drawBack, way } from "./trail.js";
import { changing } from "./wait.js";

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
  if (ear !== lastEar && way.here.place === "home" && !$("said").textContent) home();
  lastEar = ear;
  $("micoff").hidden = ear !== "dozing";
  $("rest").textContent = ear === "on" ? t("short_sleep") : ear === "dozing" ? t("short_wake") : "";
  $("ear").setAttribute("aria-label", `${t({ on: "ear_on", dozing: "ear_dozing" }[ear] ?? "ear_off")}. ${t(ear === "on" ? "sleep" : "wake")}`);
  if (NO_EAR[ear]) tell(t(NO_EAR[ear]), [[t("type_instead"), () => { hush(); typing(true); }]], 0);
  else if (ear === "off" && $("caption").textContent === t("goodnight")) hush();
  else if (ear === "asleep" && !memory.met) tell(t("privacy"), [], 0);
  else if (ear === "on" && [t("privacy"), ...Object.values(NO_EAR).map(key => t(key))].some(text => $("caption").textContent.startsWith(text))) hush();
}

hears((...given) => heard(...given).catch(trouble), showEar, wordsHere);
onWord(explain);
onOpen(byHand(openFound));
onReady(byHand(take));
onRowBack(backToRow);

$("ear").onclick = () => earState() === "on" ? sleep() : toggle();
$("micoff").onclick = mute;
$("home").onclick = byHand(goHome);
$("goback").onclick = byHand(goBack);
$("library").onclick = byHand(() => showShelf());
$("all").onclick = byHand(showHistory);
$("forgetall").onclick = () => forget([...memory.searches], t("searches_cleared"));
$("own").onclick = inTurn(() => setMode("own"));
$("tome").onclick = inTurn(() => aloud.on || listen());
$("play").onclick = byHand(() => aloud.on ? pause() : listen());
$("next").onclick = inTurn(() => held() ? paper.turn(1) : scroll.skip(1));
$("back").onclick = inTurn(() => held() ? paper.turn(-1) : scroll.skip(-1));
$("smaller").onclick = byHand(() => changeLetters(memory.letters - 1));
$("bigger").onclick = byHand(() => changeLetters(memory.letters + 1));
$("speed").oninput = () => changeSpeed(Number($("speed").value));
$("opens").onchange = () => { memory.opens = $("opens").value; remember(); };
$("follow").onchange = () => { memory.follow = $("follow").value; look(); scroll.spoken(); };
$("rustle").onchange = () => { memory.rustle = $("rustle").checked; remember(); };
$("original").onclick = inTurn(() => original());
document.querySelectorAll("#papers button").forEach(el => { el.onclick = () => changePaper(el.value); });
$("language").onchange = byHand(() => changeLanguage($("language").value));

const settings = open => { const byKeys = open ? $("aa").matches(":focus-visible") : $("options").contains(document.activeElement); $("options").hidden = !open; if (byKeys) $(open ? "smaller" : "aa").focus(); $("aa").setAttribute("aria-expanded", open); stay(); };
$("aa").onclick = () => { hush(); settings($("options").hidden); };
addEventListener("pointerdown", e => { if (!$("options").hidden && !e.target.closest("footer")) settings(false); });
const hint = () => { const text = t(reading() ? "hint_page" : "hint"); $("words").placeholder = text; $("words").setAttribute("aria-label", text); };
new MutationObserver(hint).observe(document.body, { attributeFilter: ["data-view"] });
const typing = open => { hint(); $("typing").hidden = !open; $("keys").setAttribute("aria-expanded", open); if (open) $("words").focus(); };
$("keys").onclick = () => typing($("typing").hidden);
$("typing").onsubmit = e => {
  e.preventDefault();
  const words = $("words").value.trim();
  if (!words) return;
  $("words").value = "";
  typing(false);
  Promise.resolve(typed(words)).catch(trouble);
};

addEventListener("keydown", e => {
  if (e.key === "Escape") {
    if (closeTalk()) return;
    if (!$("typing").hidden) return typing(false);
    if (!$("options").hidden) return settings(false);
    if (document.querySelector(".note, .meaning")) { scroll.closeNote(); return paper.closeMeaning(); }
    return byHand(goBack)();
  }
  if (e.target.matches("input, select") || e.ctrlKey || e.metaKey || e.altKey) return;
  const way = { ArrowRight: 1, PageDown: 1, " ": 1, ArrowLeft: -1, PageUp: -1 }[e.key];
  if (!way || !reading() || !held() || e.key === " " && e.target.matches("button, a")) return;
  e.preventDefault();
  inTurn(paper.turn)(way);
});

async function begin() {
  const [info] = await Promise.all([get("/api/info"), refresh().catch(() => {})]);
  state.languages = info.languages;
  $("language").replaceChildren(...info.languages.map(([code, name]) => Object.assign(make("option", languageName(code, code) || name), { value: code })));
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
