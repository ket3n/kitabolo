import { $, get, make, memory, onPaid, progress, t } from "./base.js";
import { tell } from "./mood.js";

const SETTLED = 1500, LOW = .8;
const known = { used: 0, most: null };
let asking = 0, warned = false;

const number = n => new Intl.NumberFormat(memory.language || "en-IN", { maximumFractionDigits: 1 }).format(n);
const words = () => t(known.most ? "credits" : "credits_open", { used: number(Math.min(known.used, known.most ?? Infinity)), most: number(known.most ?? 0) });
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
  const low = known.most && known.used >= known.most * LOW && known.used < known.most;
  if (low && !warned) tell(t("credits_low", { left: number(known.most - known.used) }), [], 7000);
  warned = Boolean(low) || warned && known.used >= known.most;
}
// What a request cost is known a moment after its answer, so several requests in a row are counted once.
onPaid(() => { clearTimeout(asking); asking = setTimeout(count, SETTLED); });
export const beginCredits = count;
