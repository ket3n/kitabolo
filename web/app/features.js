import { $, button, make, state, t } from "./base.js";
import { setMood } from "./mood.js";
import { settleDown } from "./stage.js";
import { enter, showsAs } from "./trail.js";
import { clear, view } from "./view.js";
import { halt } from "./voice.js";

// What the librarian does, each with a drawing. Those with a key can be tried at once, the others need an open book.
const FEATURES = [
  ["find", "lamp", "find"], ["talk", "garden", "find"], ["aloud", "night"], ["tongue", "town"], ["answer", "sea"],
  ["who", "castle"], ["note", "letter"], ["page", "book"], ["own", "house", "add"],
];
export const HASH = "#features";

let act = () => {};
export function onExample(does) { act = does; }

const labelled = (tag, name, className = "") => {
  const el = make(tag, "", className);
  el.dataset.t = name;
  if (state.labels[name]) el.textContent = t(name);
  return el;
};
function feature([name, drawing, key]) {
  const li = make("li"), picture = make("i", "", "sketch");
  picture.style.setProperty("--sketch", `url("/sketch/${drawing}.svg")`);
  picture.setAttribute("aria-hidden", true);
  const words = key === "add" ? "upload" : `f_${name}_say`, step = key === "add" ? { do: "add" } : undefined;
  let example;
  if (key) {
    example = button("", () => act(key, t(words), step), "word");
    example.dataset.t = words;
  } else example = labelled("q", words);
  li.append(picture, labelled("h3", `f_${name}`), labelled("p", `f_${name}_about`), example);
  return li;
}
$("able").append(...FEATURES.map(feature));

export function showFeatures() {
  halt();
  settleDown();
  view("features");
  clear();
  enter("features");
  setMood("ready");
  $("features").scrollTop = 0;
}
showsAs("features", showFeatures);
