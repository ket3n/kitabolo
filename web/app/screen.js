import { $, button, make, memory, state, t } from "./base.js";

export function view(name) {
  state.view = document.body.dataset.view = name;
  $("meet").hidden = name === "work" || name === "library";
  $("finds").hidden = name !== "cards";
  $("start").hidden = name !== "home";
  $("own").hidden = name !== "library";
  $("work").hidden = $("dock").hidden = name !== "work";
  $("resume").hidden = name !== "home" || !memory.past.length;
  if (name !== "cards") state.cards = [];
  scrollTo(0, 0);
}

export const status = text => { $("status").textContent = text; };

export const notice = text => ["home", "cards"].includes(state.view) ? status(text) : tell(text);

let timer;
export function tell(text, buttons = [], time = 0) {
  clearTimeout(timer);
  $("tell").hidden = false;
  $("told").textContent = text;
  $("answers").replaceChildren(...buttons.map(([label, act]) => button(label, act)));
  if (time) timer = setTimeout(quiet, time);
}
export function quiet() {
  clearTimeout(timer);
  $("tell").hidden = true;
  state.asking = null;
}

/// Asks a yes or no question that can be answered by tapping or by voice.
export function confirm(text, yes, time = 9000) {
  const answer = act => () => { quiet(); act?.(); };
  tell(text, [[t("yes"), answer(yes)], [t("no"), answer()]], time);
  state.asking = { text, yes };
}

export function minutes(card) {
  const time = Math.max(1, Math.round(card.parts.flat().join(" ").split(" ").length / 200));
  return new Intl.NumberFormat(memory.language, { style: "unit", unit: "minute", unitDisplay: "long" }).format(time);
}
export const line = (text, className) => make("span", text, className);
