import { $, t } from "./base.js";

// Where the reader is, and the way they came. Home empties the trail, and a question or an upload is never returned to.
export const way = { here: { place: "home" }, trail: [] };
const shows = {};
export const showsAs = (place, show) => { shows[place] = show; };
export const show = to => shows[to.place]?.(to.data);

const alike = (one, other) => one?.place === other.place && (one.data === other.data || one.data?.first !== undefined && one.data.first === other.data?.first);
export function enter(place, data) {
  const next = { place, data };
  if (alike(way.here, next)) return drawBack();
  if (place === "home") way.trail = [];
  else if (!["ask", "add"].includes(way.here.place)) way.trail.push(way.here);
  if (alike(way.trail.at(-1), next)) way.trail.pop();
  way.here = next;
  drawBack();
}
// Leaves out the places where something that was removed would open again.
export function forgetPlace(first) { way.trail = way.trail.filter(one => one.data?.first !== first); drawBack(); }
export const backTo = () => {
  const to = way.trail.at(-1);
  return !to ? "" : { home: t("home"), results: t("results"), shelf: t("shelf"), history: t("searches") }[to.place] ?? to.data.title;
};
// The back button of the browser or the phone goes back inside the app first.
let leaving = false;
function guard() {
  if (leaving) return;
  if (way.trail.length && !history.state?.inside) history.pushState({ inside: true }, "");
  // At home there is nothing to go back to, so the next press leaves the app.
  else if (!way.trail.length && history.state?.inside) { leaving = true; history.back(); }
}
export const onBack = act => addEventListener("popstate", () => { if (leaving) leaving = false; else act(); guard(); });
export function drawBack() {
  guard();
  const name = backTo();
  $("goback").hidden = !name;
  $("goback").lastElementChild.textContent = name;
  $("goback").setAttribute("aria-label", t("back_to", { place: name }));
}
