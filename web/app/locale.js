import { memory } from "./base.js";

// Chrome has no words of its own for Odia and would show English ones.
const LANGUAGES = { hi: "ହିନ୍ଦୀ", mr: "ମରାଠୀ", ta: "ତାମିଲ", bn: "ବଙ୍ଗଳା", te: "ତେଲୁଗୁ", kn: "କନ୍ନଡ଼", gu: "ଗୁଜରାଟୀ", pa: "ପଞ୍ଜାବୀ", ml: "ମାଲାୟାଲମ", or: "ଓଡ଼ିଆ", en: "ଇଂରାଜୀ" };
const UNITS = { minute: "ମିନିଟ୍", hour: "ଘଣ୍ଟା" };
const DAYS = ["ରବିବାର", "ସୋମବାର", "ମଙ୍ଗଳବାର", "ବୁଧବାର", "ଗୁରୁବାର", "ଶୁକ୍ରବାର", "ଶନିବାର"];
const MONTHS = ["ଜାନୁଆରୀ", "ଫେବୃଆରୀ", "ମାର୍ଚ୍ଚ", "ଅପ୍ରେଲ", "ମଇ", "ଜୁନ", "ଜୁଲାଇ", "ଅଗଷ୍ଟ", "ସେପ୍ଟେମ୍ବର", "ଅକ୍ଟୋବର", "ନଭେମ୍ବର", "ଡିସେମ୍ବର"];
const spoken = () => memory.language || "en-IN";
const missing = code => code === "or-IN" && !Intl.DisplayNames.supportedLocalesOf(code).length;

export function languageName(code, into = spoken()) {
  const short = code.slice(0, 2);
  return missing(into) ? LANGUAGES[short] : new Intl.DisplayNames(into, { type: "language" }).of(short);
}
export const number = (n, options) => new Intl.NumberFormat(missing(spoken()) ? "en-IN" : spoken(), options).format(n);
export const unit = (n, name) => missing(spoken()) ? `${number(n)} ${UNITS[name]}` : number(n, { style: "unit", unit: name, unitDisplay: "long" });
export function longDay(when) {
  const day = new Date(when);
  return missing(spoken()) ? `${DAYS[day.getDay()]}, ${day.getDate()} ${MONTHS[day.getMonth()]}` : day.toLocaleDateString(spoken(), { weekday: "long", day: "numeric", month: "long" });
}
export const clock = when => new Date(when).toLocaleTimeString(missing(spoken()) ? "en-GB" : spoken(), { hour: "numeric", minute: "2-digit" });
