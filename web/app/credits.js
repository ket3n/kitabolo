import { $, get, make, memory, onPaid, progress, t } from "./base.js";
import { number } from "./locale.js";
import { tellWhenFree } from "./mood.js";

const SETTLED = 1500, LOW = .8;
const known = { used: 0, most: null };
let asking = 0, warned = false;

const amount = n => number(n, { maximumFractionDigits: 1 });
const words = () => t(known.most ? "credits" : "credits_open", { used: amount(Math.min(known.used, known.most ?? Infinity)), most: amount(known.most ?? 0) });
const line = () => known.most ? [progress(Math.min(1, known.used / known.most))] : [];

export function drawCredits() { $("credits").replaceChildren(make("span", words()), ...line()); }
export function aboutCredits() {
  const part = make("div", "", "credits");
  part.append(make("b", words()), ...line(), make("small", t("credits_about")));
  return part;
}

async function count() {
  let told;
  try { told = await get("/api/spent"); } catch { return; }
  Object.assign(known, told);
  drawCredits();
  const near = Boolean(known.most) && known.used >= known.most * LOW;
  if (near && !warned) tellWhenFree(() => known.used < known.most ? t("credits_low", { left: amount(known.most - known.used) }) : null);
  warned = near;
}
// What a request cost is known a moment after its answer, so several requests in a row are counted once.
onPaid(() => { clearTimeout(asking); asking = setTimeout(count, SETTLED); });
export const beginCredits = count;
