import { $, memory, nap, state, still } from "./base.js";
import { label } from "./mood.js";
import { ENGLISH } from "./stage.js";

const OWN = 4500, OTHER = 3200, FADE = 260;
let round = 0;

const mouse = matchMedia("(hover: hover)"), body = document.body, begin = [$("greets"), $("state")];
const resting = () => body.dataset.view === "home" && body.dataset.mood === "ready" && !["on", "dozing"].includes(body.dataset.ear) && $("main").matches(".lit") && !$("cards").hasChildNodes() && $("typing").hidden && !$("notice").open && !$("caption").hasChildNodes() && !document.hidden && !$("ear").matches(":focus-visible") && !(mouse.matches && $("ear").matches(":hover"));

function say(code) {
  const own = code === memory.language, words = own ? { title: state.labels.home_title } : state.hello[code];
  state.greeting = own ? null : words;
  // The English title above it says the same already.
  if (code !== ENGLISH) Object.assign($("greets"), { lang: code, textContent: words.title });
  // The small letters stay until the last foreign word is gone, or the whole font would be fetched for it.
  if (!own) begin.forEach(el => el.classList.add("hello"));
  $("state").lang = code;
  label();
  if (own) begin.forEach(el => el.classList.remove("hello"));
}

// The greeting goes through the languages while nobody does anything, always beginning with the reader's own. English stands above it all the time.
export async function greet() {
  const mine = ++round;
  begin.forEach(el => el.classList.remove("fading"));
  if (state.hello) say(memory.language);
  if (still.matches || !state.hello || !resting()) return;
  const others = state.languages.map(([code]) => code).filter(code => ![memory.language, ENGLISH].includes(code)), all = memory.language === ENGLISH ? others : [...others, memory.language];
  for (let n = 0; ; n++) {
    const code = all[n % all.length];
    // The letters are here before their turn, so that no greeting changes its shape while it is read.
    if (code !== memory.language) document.fonts.load("550 1em Hello", Object.values(state.hello[code]).join("")).catch(() => {});
    await nap(n % all.length ? OTHER : memory.language === ENGLISH ? n && OTHER : OWN);
    if (mine !== round) return;
    begin.forEach(el => el.classList.add("fading"));
    await nap(FADE);
    if (mine !== round) return;
    say(code);
    begin.forEach(el => el.classList.remove("fading"));
  }
}

let was = false;
function look() {
  const now = resting();
  if (now === was) return;
  was = now;
  greet();
}
export function watchGreeting() {
  new MutationObserver(look).observe(body, { attributes: true, attributeFilter: ["data-view", "data-mood", "data-ear"] });
  for (const id of ["cards", "caption"]) new MutationObserver(look).observe($(id), { childList: true });
  new MutationObserver(look).observe($("main"), { attributeFilter: ["class"] });
  new MutationObserver(look).observe($("typing"), { attributeFilter: ["hidden"] });
  new MutationObserver(look).observe($("notice"), { attributeFilter: ["open"] });
  for (const kind of ["pointerenter", "pointerleave", "focus", "blur"]) $("ear").addEventListener(kind, look);
  document.addEventListener("visibilitychange", look);
  still.addEventListener("change", greet);
  look();
}
