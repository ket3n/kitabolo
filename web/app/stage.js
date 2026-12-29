import { $, button, fly, make, memory, nap, state, still, t } from "./base.js";
import { cover } from "./covers.js";
import { hush, setMood } from "./mood.js";
import { speak } from "./voice.js";
import { enter, showsAs } from "./trail.js";
import { clear, view } from "./view.js";

// The name of the app stays in English, and the other languages change below it.
export const ENGLISH = "en-IN";
let run = 0;
export const settleDown = () => { run++; };

export function home() {
  view("home");
  clear();
  enter("home");
  setMood("ready");
  run++;
  const asleep = document.body.dataset.ear === "dozing";
  Object.assign($("main"), asleep ? { className: "small", lang: memory.language, textContent: t("dozing") } : { className: "lit", lang: ENGLISH, textContent: state.hello?.[ENGLISH].title ?? "Kitabolo" });
}
showsAs("home", home);

// Writes what the reader said. On the home screen it then moves up, to make room for the answer.
export async function heardAs(words) {
  run++;
  clear();
  const line = $("main"), spans = words.split(/\s+/).map((word, n) => { const el = make("span", word, "yours"); el.style.animationDelay = `${Math.min(n * 45, 500)}ms`; return el; });
  line.append(...spans.flatMap(span => [span, " "]));
  await nap(still.matches ? 0 : Math.min(spans.length * 45, 500) + 380);
  if (!line.contains(spans[0])) return;
  const from = line.getBoundingClientRect();
  line.replaceChildren();
  $("said").textContent = words;
  const to = $("said").getBoundingClientRect();
  if (!still.matches && to.height) $("said").animate([{ transform: `scale(${Math.min(1.9, from.height / to.height)})` }, { transform: "none" }], { duration: 500, easing: "cubic-bezier(.3,.75,.2,1)" });
}

export function answer(text, spoken, small = true) {
  run++;
  const line = $("main");
  line.className = small ? "small" : "";
  return speak(text, line, spoken);
}
export function choices(list) {
  $("cards").replaceChildren(...list.map(([text, act], n) => {
    const li = make("li", "", "more");
    li.style.setProperty("--i", n);
    li.append(button(text, act, "act lined"));
    return li;
  }));
}

export function askWay(item, from, spoken, chosen) {
  run++;
  hush();
  const byKeys = Boolean(document.activeElement?.matches("button:focus-visible"));
  view("home");
  clear();
  enter("ask", item);
  if (item.kind !== "article") $("front").replaceChildren(cover(item));
  Object.assign($("said"), { className: "chosen", textContent: item.title });
  fly($("said"), from);
  const speaking = answer(t("which_way"), spoken);
  $("cards").replaceChildren(...[["own", t("read_myself"), t(item.kind === "article" ? "own_article" : "own_book")], ["tome", t("listen"), t("tome_about")]].map(([mode, name, about], n) => {
    const li = make("li", "", "way"), choice = button("", () => chosen(mode));
    li.style.setProperty("--i", n + 2);
    li.dataset.mode = mode;
    choice.append($(mode).querySelector("svg").cloneNode(true), make("b", name), make("small", about, "why"));
    li.append(choice);
    return li;
  }));
  if (byKeys) $("cards").querySelector("button").focus({ preventScroll: true });
  return speaking;
}
export function choseWay(mode) {
  $("cards").querySelectorAll("li.way").forEach(li => { li.className = li.dataset.mode === mode ? "way chosen" : "way passed"; });
  setMood("done");
  return nap(still.matches ? 0 : 500);
}
