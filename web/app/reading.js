import { $, memory, mine, mood, remember, send, state, t, tabNow } from "./base.js";
import { halt, player, sing, speak, voice } from "./voice.js";
import { ahead, inSight, lastSpread, loading, notePlace, sentences, showDone, shown, showPage, spreadOf, spreadTo, turnBy, wordsOf } from "./page.js";
import { finishedAlready } from "./library.js";
import { confirm, quiet, tell } from "./screen.js";

const SCENE_LETTERS = 700, SHORT_SCENE = 450, MOST_WORDLESS = 3;
let ended = 0, from = 0, wordless = 0;

function startLine(lines, tab) {
  if (tab.at && tab.at < lines.length && lines[tab.at].some(inSight)) return tab.at;
  const scene = lines.findIndex(line => line[0].parentNode.classList.contains("scene"));
  if (scene >= 0 && lines[scene].some(inSight)) return scene;
  return Math.max(0, lines.findIndex(line => inSight(line[0])));
}

/// Goes on after a scanned page without words, and says so when the words could not be read.
async function pastPage(page, spent) {
  const spoken = state.page.state === "failed" && memory.ear ? speak(t("unclear")) : null, run = voice.run;
  await spoken;
  if (run !== voice.run || state.page.id !== page) return;
  ended = page;
  if (state.page.number === state.page.of) return;
  if (++wordless < MOST_WORDLESS) return listen(false, spent);
  wordless = 0;
  askOn();
}

function askOn() {
  confirm(t("go_on"), () => listen(), 15000);
  if (memory.ear) speak(t("go_on"));
}

export async function listen(again = false, spent = 0) {
  halt();
  if (state.asking) quiet();
  if (!again && ended === state.page.id && state.page.number < state.page.of) {
    lastSpread();
    voice.turning = true;
    await turnBy(1);
    if (!voice.turning) return;
    voice.turning = false;
  }
  if (!sentences().length && !loading() && !await showPage(0)) return;
  const tab = tabNow(), lines = sentences(), language = shown(), page = state.page.id;
  if (lines.length) wordless = 0;
  if (!lines.length) return /\p{L}/u.test(state.page.parts.flat().join("")) ? tell(t("think"), [], 4000) : pastPage(page, spent);
  let at = again ? Math.min(from, lines.length - 1) : startLine(lines, tab), letters = spent;
  from = at;
  const run = ++voice.run;
  voice.reading = true;
  $("listen").textContent = t("pause");
  ahead();
  const fetchLine = n => {
    if (!lines[n]) return null;
    const sound = send("/api/speak", { text: wordsOf(lines[n]), language, page });
    sound.catch(() => {});
    return sound;
  };
  try {
    for (let ready = fetchLine(at); at < lines.length && letters < SCENE_LETTERS;) {
      const line = lines[at], sound = await ready;
      if (run !== voice.run) return;
      voice.saying = wordsOf(line);
      letters += voice.saying.length;
      ready = letters < SCENE_LETTERS ? fetchLine(at + 1) : null;
      await sing(sound, run, n => light(line[n]));
      if (run !== voice.run) return;
      tab.at = ++at;
      remember();
    }
  } catch (error) {
    if (run !== voice.run) return;
    halt();
    return tell(error.message);
  }
  halt();
  finish();
  notePlace();
  ended = at >= lines.length ? page : 0;
  if (ended && letters < SHORT_SCENE && state.page.number < state.page.of) return listen(false, letters);
  $("listen").textContent = t("more");
  if (state.page.number === state.page.of && ended) return;
  askOn();
}

function light(word) {
  document.querySelectorAll(".now").forEach(w => w.classList.remove("now"));
  if (!word) return;
  word.classList.add("now");
  const to = spreadOf(word), here = inSight(word);
  if (!here) { spreadTo(to); ahead(); }
}

export function finish(loud = false) {
  const tab = tabNow();
  if (!finishedAlready(tab.id)) mine.push({ id: tab.id, scene: tab.scene, wish: tab.wish, title: tab.title, when: Date.now() });
  remember();
  showDone();
  if (loud) tell(t("goal"), [], 4000);
}

export async function question(text, sentence) {
  halt();
  const run = voice.run;
  mood("thinking");
  try {
    const got = await send("/api/answer", { page: state.page.id, text, sentence, language: memory.language });
    if (run !== voice.run) return;
    mood("ready");
    tell(sentence ? `${text}: ${got.text}` : got.text);
    if (!sentence) await speak(got.text);
  } catch (error) {
    if (run !== voice.run) return;
    mood("ready");
    tell(error.message);
  }
}

export function speed(value) {
  memory.speed = Math.round(Math.min(1.3, Math.max(.7, value)) * 10) / 10;
  player.playbackRate = memory.speed;
  $("speed").value = memory.speed;
  remember();
}
