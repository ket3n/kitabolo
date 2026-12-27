import { make, minutes, progress, t } from "./base.js";

const HUES = [["#6f8fdc", "#8fc4ea"], ["#8b85d8", "#d79cc4"], ["#7fbfe6", "#a596e2"], ["#a08bd8", "#e0a3b8"], ["#6d86d6", "#b39ae0"]];
// Book cloth and the foil stamped on it, each pair dark or light enough to read the title.
const CLOTHS = [["#2b3a78", "#f3dfae"], ["#9c3530", "#f8dcc0"], ["#12676b", "#d8efdc"], ["#e2a72c", "#33230c"], ["#6a3461", "#f3cfdc"], ["#3d6640", "#eee3b4"], ["#e6a39c", "#4a1b2c"], ["#86b0c8", "#14304a"], ["#7b4a2c", "#f6e2c0"], ["#4c5260", "#ece0c6"], ["#cdbb93", "#3a2a18"], ["#8d2f56", "#f8dccb"]];
// Chosen so that well-known titles get different cloths.
const SPREAD = 37423;
const LOOKS = ["high", "label", "low"];
const LINES = 12, POINTS = 31;
let drawn = 0;

function seedOf(title) {
  let seed = 7;
  for (const letter of title) seed = (seed * 31 + letter.codePointAt(0)) % 9973;
  return seed;
}
// Spreads even similar titles over all cloths.
function clothOf(title) {
  let mixed = SPREAD;
  for (const letter of title) mixed = Math.imul(mixed ^ letter.codePointAt(0), 16777619);
  return (mixed ^ mixed >>> 15) >>> 0;
}
// A cover drawn with the same fine lines as the ribbon. The title decides the shape and the cloth, so a book always looks the same.
export function art(title) {
  const seed = seedOf(title);
  const [from, to] = HUES[seed % 5], rise = seed % 7 / 7, bends = 1 + seed % 3 * .5, id = `art${++drawn}`;
  const line = n => `M${Array.from({ length: POINTS }, (_, i) => {
    const x = i / (POINTS - 1);
    return `${(x * 100).toFixed(1)} ${(24 + 15 * Math.sin(x * Math.PI * bends + rise * 6 + n * .17) * Math.cos(x * 2.2 + n * .11 + rise * 3) + n * .55).toFixed(2)}`;
  }).join("L")}`;
  const box = make("span", "", "art");
  box.setAttribute("aria-hidden", "true");
  box.innerHTML = `<svg viewBox="0 0 100 56" preserveAspectRatio="none"><linearGradient id="${id}"><stop stop-color="${from}"/><stop offset="1" stop-color="${to}"/></linearGradient>${Array.from({ length: LINES }, (_, n) => `<path pathLength="1" d="${line(n)}" stroke="url(#${id})"/>`).join("")}</svg>`;
  return box;
}

export const clothes = title => CLOTHS[clothOf(title) % CLOTHS.length];

export function cover({ title, by }) {
  const pick = clothOf(title), [cloth, foil] = clothes(title), el = make("span", "", `cover ${LOOKS[(pick >>> 9) % LOOKS.length]}`), name = make("b", title), longest = Math.max(...title.split(/\s/).map(word => word.length));
  const room = el.classList.contains("label") ? 9 : 11;
  if (longest > room) name.style.fontSize = `${(1.14 * room / longest).toFixed(2)}em`;
  el.style.setProperty("--cloth", cloth);
  el.style.setProperty("--foil", foil);
  el.append(name, make("small", by), art(title));
  return el;
}

export function small(item) {
  const el = make("span", "", `small ${item.kind === "book" ? "volume" : "article"}`);
  el.setAttribute("aria-hidden", "true");
  el.append(...item.kind === "book" ? [art(item.title)] : Array.from({ length: 5 }, () => make("i")));
  return el;
}

export const part = item => item.done ? 1 : item.of ? (item.at ?? 0) / item.of : 0;
export const line = item => progress(part(item));
export function where(item) {
  if (item.done) return t("finished_one");
  if (item.kind === "article") return t("time_left", { time: minutes((item.minutes ?? 3) * (1 - part(item))) });
  return item.at ? t("page_of", { page: item.at, of: item.of }) : t("pages", { n: item.of });
}
