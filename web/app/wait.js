import { $, nap, still, t } from "./base.js";

const SOON = 180;
let running = 0, shows = 0;
// Whether a page is on its way, and further taps on the page controls would only pile up.
export const changing = () => running > 0;

function begin(low) {
  document.body.classList.add("changing");
  $("changing").classList.toggle("low", low);
  $("changing").hidden = false;
  const line = $("changing").querySelector(".progress");
  line.style.setProperty("--read", 0);
  line.getBoundingClientRect();
  line.style.setProperty("--read", .92);
}
function end() {
  clearTimeout(shows);
  document.body.classList.remove("changing");
  $("changing").querySelector(".progress").style.setProperty("--read", 1);
  const gone = () => { if (!running) $("changing").hidden = true; };
  if ($("changing").hidden || still.matches) return gone();
  $("changing").animate([{ opacity: 1 }, { opacity: 0 }], { duration: 260 }).onfinish = gone;
}
const LEAST = 550, SLOW = 2500;
let switches = 0, offers = 0;
// A change of language is announced at once with the name of the new one, and long enough to be noticed. A slow one can be called off.
export async function switching(name, work, stop) {
  const least = nap(LEAST);
  switches++;
  running++;
  clearTimeout(shows);
  $("changing").firstElementChild.textContent = name;
  document.body.classList.add("switching");
  clearTimeout(offers);
  $("quit").onclick = stop;
  offers = setTimeout(() => { $("quit").hidden = false; }, SLOW);
  begin(false);
  try { return await work(); } finally {
    await least;
    if (!--switches) {
      clearTimeout(offers);
      $("quit").hidden = true;
      document.body.classList.remove("switching");
    }
    if (!--running) end();
  }
}
// The old page steps back and a line fills while `work` brings the new one. `low` leaves the middle free for a closed book.
export async function during(words, work, low = false) {
  $("changing").firstElementChild.textContent = words || t("opening_page");
  if (!running++) shows = setTimeout(begin, SOON, low);
  try { return await work(); } finally { if (!--running) end(); }
}
