import { $, get, make, memory, state } from "./base.js";
import { halt, loudness, voice } from "./voice.js";
import { hears, listenIfAllowed, mute, toggle } from "./ear.js";
import { onShut, pickTab, resettle, sentences, shutTab, turnBy, wordsOf } from "./page.js";
import { finish, listen, question, speed } from "./reading.js";
import { bring, openPast, showLibrary } from "./library.js";
import { quiet, status } from "./screen.js";
import { cancel, change, heard, trouble, typed } from "./ask.js";
import { dress, forget, home, letters, look, original, showEar, showHelp, start } from "./home.js";

const byHand = way => { cancel(); halt(); quiet(); turnBy(way); };

hears(heard, showEar);
onShut(n => shutTab(n, home));
$("book").onclick = $("talk").onclick = $("wake").onclick = $("ear").onclick = toggle;
$("micoff").onclick = mute;
$("home").onclick = () => { cancel(); home(); };
$("library").onclick = () => { cancel(); showLibrary(); };
$("resume").onclick = () => { cancel(); memory.tabs.length ? pickTab(memory.on) : openPast(memory.past[0]); };
$("listen").onclick = () => { cancel(); return voice.reading ? halt() : listen(); };
$("next").onclick = () => byHand(1);
$("back").onclick = () => byHand(-1);
$("done").onclick = () => finish(true);
$("smaller").onclick = () => letters(-1);
$("larger").onclick = () => letters(1);
$("original").onclick = original;
$("speed").oninput = () => speed(+$("speed").value);
$("volume").oninput = () => { memory.volume = +$("volume").value; loudness(); look(); };
$("lights").onchange = () => { memory.lights = $("lights").checked; look(); };
$("night").onchange = () => { memory.night = $("night").checked; look(); };
$("forget").onclick = forget;
$("hush").onclick = () => { halt(); quiet(); };
$("ask").onclick = $("ask2").onclick = showHelp;
$("help").querySelector(".close").onclick = () => $("help").close();
const settings = open => { $("options").hidden = !open; $("aa").setAttribute("aria-expanded", open); };
$("aa").onclick = () => { quiet(); settings($("options").hidden); };
document.addEventListener("click", e => {
  if ($("options").hidden || e.target.closest("#dock")) return;
  settings(false);
  e.stopPropagation();
}, true);
document.addEventListener("keydown", e => { if (e.key === "Escape") settings(false); });
$("language").onchange = () => change($("language").value).catch(error => { $("language").value = memory.language; trouble(error); });
$("form").onsubmit = e => { e.preventDefault(); typed($("wish").value); };
$("form2").onsubmit = e => { e.preventDefault(); typed($("wish2").value); $("wish2").value = ""; };
$("text").onclick = e => {
  if (e.target.tagName !== "SPAN") return;
  const word = e.target.textContent.replace(/^[^\p{L}\p{M}]+|[^\p{L}\p{M}]+$/gu, "");
  const line = sentences().find(words => words.includes(e.target)) || [...e.target.parentNode.children];
  if (word) question(word, wordsOf(line));
};

document.addEventListener("keydown", e => {
  if (state.view !== "work" || e.target.matches("input, select") || $("help").open) return;
  if (e.key === "ArrowRight" && !$("next").disabled) byHand(1);
  if (e.key === "ArrowLeft" && !$("back").disabled) byHand(-1);
});
let grip;
$("spread").onpointerdown = e => { grip = e.pointerType === "mouse" ? null : [e.clientX, e.clientY]; };
$("spread").onpointerup = e => {
  if (!grip) return;
  const [x, y] = [e.clientX - grip[0], e.clientY - grip[1]];
  if (Math.abs(x) > 50 && Math.abs(x) > 2 * Math.abs(y) && !$(x < 0 ? "next" : "back").disabled) byHand(x < 0 ? 1 : -1);
};
addEventListener("resize", () => { if (state.view === "work" && state.page) resettle(); });

document.ondragover = e => { e.preventDefault(); document.body.classList.toggle("dropping", state.view === "library"); };
document.ondragleave = () => document.body.classList.remove("dropping");
document.ondrop = e => {
  e.preventDefault();
  document.body.classList.remove("dropping");
  const files = [...e.dataTransfer.files];
  if (files.length) showLibrary().then(() => bring(files));
};

try {
  const info = await get("/api/info");
  state.languages = info.languages;
  $("language").append(...info.languages.map(([code, name]) => Object.assign(make("option", new Intl.DisplayNames(code, { type: "language" }).of(code.slice(0, 2)) || name), { value: code })));
  const local = info.languages.find(([code]) => code.slice(0, 2) === navigator.language.slice(0, 2) && code !== "en-IN");
  look();
  await dress(memory.language || local?.[0] || "hi-IN");
  await start();
  await listenIfAllowed();
} catch (error) {
  $("greet").textContent = "Kitabolo";
  status(error.message);
}
