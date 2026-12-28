import { $, get, nap, remember, state } from "./base.js";

const PATIENT = 2500, SAMPLE = "Aअ";
let worn = 0;
// Gives an open book the paper, ornaments and heading letters of its kind.
export function dress(item) {
  const app = $("app"), run = ++worn, isBook = item.kind === "book";
  app.dataset.look = isBook && item.look || "";
  delete app.dataset.face;
  state.dressed = null;
  if (!isBook) return;
  let late = false;
  const suits = item.look !== undefined ? Promise.resolve(item.look) : get(`/api/page/${item.first}/look`).then(told => { item.look = told.look ?? ""; remember(); return item.look; });
  const dressing = suits.then(async look => {
    if (run !== worn) return;
    app.dataset.look = look;
    if (!look) return;
    const faces = await document.fonts.load(`1em "Look ${look}"`, SAMPLE);
    // Other letters would move the words of a page that is already laid out, so late ones wait for the next time.
    if (run === worn && !late && faces.length) app.dataset.face = look;
  }).catch(() => {});
  state.dressed = Promise.race([dressing, nap(PATIENT).then(() => { late = true; })]);
}
