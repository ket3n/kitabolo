import { $, button, fly, make, memory, nap, still, t } from "./base.js";
import { hush, setMood } from "./mood.js";
import { speak } from "./voice.js";
import { enter, showsAs } from "./trail.js";
import { clear, view } from "./view.js";

// What to do in every language, first while it is listening and then while the microphone is off.
const GREETINGS = [
  ["en-IN", "Hey, I’m your librarian. Just start talking.", "I’m your librarian. Tap below to talk, or type."],
  ["hi-IN", "नमस्ते, मैं किताबोलो हूँ। बस बोलना शुरू कीजिए।", "मैं आपकी लाइब्रेरियन हूँ। बोलने के लिए नीचे छुएँ, या लिखें।"],
  ["ta-IN", "வணக்கம், நான் கிதாபோலோ. பேசத் தொடங்குங்கள்.", "நான் உங்கள் நூலகர். பேச கீழே தட்டுங்கள், அல்லது எழுதுங்கள்."],
  ["bn-IN", "নমস্কার, আমি কিতাবোলো। কথা বলা শুরু করুন।", "আমি আপনার গ্রন্থাগারিক। কথা বলতে নিচে ছুঁন, অথবা লিখুন।"],
  ["mr-IN", "नमस्कार, मी किताबोलो. फक्त बोलायला सुरुवात करा.", "मी तुमची ग्रंथपाल आहे. बोलण्यासाठी खाली टॅप करा, किंवा लिहा."],
  ["te-IN", "నమస్తే, నేను కితాబోలో. మాట్లాడటం మొదలుపెట్టండి.", "నేను మీ లైబ్రేరియన్‌ని. మాట్లాడటానికి కింద తాకండి, లేదా రాయండి."],
  ["gu-IN", "નમસ્તે, હું કિતાબોલો છું. બસ બોલવાનું શરૂ કરો.", "હું તમારી ગ્રંથપાલ છું. બોલવા માટે નીચે અડો, અથવા લખો."],
  ["kn-IN", "ನಮಸ್ಕಾರ, ನಾನು ಕಿತಾಬೋಲೋ. ಮಾತನಾಡಲು ಶುರು ಮಾಡಿ.", "ನಾನು ನಿಮ್ಮ ಗ್ರಂಥಪಾಲಕಿ. ಮಾತನಾಡಲು ಕೆಳಗೆ ಒತ್ತಿ, ಅಥವಾ ಬರೆಯಿರಿ."],
  ["pa-IN", "ਸਤ ਸ੍ਰੀ ਅਕਾਲ, ਮੈਂ ਕਿਤਾਬੋਲੋ ਹਾਂ। ਬੱਸ ਬੋਲਣਾ ਸ਼ੁਰੂ ਕਰੋ।", "ਮੈਂ ਤੁਹਾਡੀ ਲਾਇਬ੍ਰੇਰੀਅਨ ਹਾਂ। ਬੋਲਣ ਲਈ ਹੇਠਾਂ ਛੂਹੋ, ਜਾਂ ਲਿਖੋ।"],
  ["ml-IN", "നമസ്കാരം, ഞാൻ കിതാബോലോ. സംസാരിച്ചു തുടങ്ങൂ.", "ഞാൻ നിങ്ങളുടെ ലൈബ്രേറിയൻ. പറയാൻ താഴെ തൊടൂ, അല്ലെങ്കിൽ എഴുതൂ."],
  ["or-IN", "ନମସ୍କାର, ମୁଁ କିତାବୋଲୋ। କଥା କହିବା ଆରମ୍ଭ କରନ୍ତୁ।", "ମୁଁ ଆପଣଙ୍କ ଲାଇବ୍ରେରିଆନ। କଥା କହିବାକୁ ତଳେ ଛୁଅନ୍ତୁ, କିମ୍ବା ଲେଖନ୍ତୁ।"],
];
const STAYS = 4400, LEAVES = 560;
let run = 0;
export const settleDown = () => { run++; };

export async function home() {
  view("home");
  clear();
  enter("home");
  setMood("ready");
  const mine = ++run, line = $("main");
  let greeting = Math.max(0, GREETINGS.findIndex(([code]) => code === memory.language));
  if (document.body.dataset.ear === "dozing") return void Object.assign(line, { className: "small", lang: memory.language, textContent: t("dozing") });
  while (mine === run) {
    const [code, listening, quiet] = GREETINGS[greeting++ % GREETINGS.length];
    Object.assign(line, { className: "lit", lang: code, textContent: document.body.dataset.ear === "on" ? listening : quiet });
    await nap(STAYS);
    if (mine !== run) return;
    line.className = "unlit";
    await nap(LEAVES);
  }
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
  const byKeys = $("cards").contains(document.activeElement) || $("standing").contains(document.activeElement);
  view("home");
  clear();
  enter("ask", item);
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
