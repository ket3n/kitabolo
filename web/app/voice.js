import { $, Trouble, memory, nap, send, t } from "./base.js";
import { Light } from "./light.js";
import { moodNow, setMood } from "./mood.js";

const LOW = .18;
export const player = new Audio();
player.preservesPitch = true;
export const voice = { run: 0, saying: "", low: false };

export const playing = () => !player.paused && !player.ended;
export function loudness() { player.volume = memory.volume * (voice.low ? LOW : 1); }
export function lower(low) { voice.low = low; loudness(); }

const halts = [];
export const onHalt = act => halts.push(act);
export function halt() {
  voice.run++;
  player.pause();
  Light.level(0);
  halts.forEach(act => act());
  if (moodNow() === "speaking") setMood("ready");
}

export function sing(sound, run, onword = () => {}) {
  if (run !== voice.run) return;
  player.src = sound.audio;
  player.playbackRate = memory.speed;
  loudness();
  return new Promise((resolve, reject) => {
    let last = -1, beat = 0;
    const follow = () => {
      if (run !== voice.run || player.ended) { Light.level(0); return resolve(); }
      const at = Math.max(0, sound.words.findLastIndex(time => time <= player.currentTime));
      if (at !== last) { onword(at); last = at; beat = .45 + Math.random() * .5; }
      if (["speaking", "reading"].includes(moodNow())) Light.level(beat *= .94);
      setTimeout(follow, 30);
    };
    player.onerror = () => run === voice.run && reject(new Trouble("trouble"));
    player.play().then(follow, error => run === voice.run ? reject(error) : resolve());
  });
}

// Two short notes, for when words cannot be spoken but the screen has something to say.
export function chime() {
  const sound = new AudioContext(), loud = new GainNode(sound, { gain: memory.volume * .15 });
  loud.connect(sound.destination);
  [523, 392].forEach((frequency, n) => {
    const note = new OscillatorNode(sound, { frequency });
    note.connect(loud);
    note.start(n * .16);
    note.stop(n * .16 + .14);
    if (n) note.onended = () => sound.close();
  });
}

function written(text, line) {
  const spans = text.split(/\s+/).filter(Boolean).map(word => Object.assign(document.createElement("span"), { textContent: word, className: "wait" }));
  line.classList.add("say");
  line.lang = memory.language;
  line.replaceChildren(...spans.flatMap(span => [span, " "]));
  return { word: at => spans.forEach((span, n) => { if (n <= at) span.className = ""; }), all: () => spans.forEach(span => { span.className = ""; }) };
}

export async function speak(text, line = null, spoken = true) {
  if (!text) return;
  halt();
  const run = voice.run, words = line && written(text, line);
  if (!spoken) { words?.all(); return; }
  setMood("speaking");
  try {
    const sound = await send("/api/speak", { text, language: memory.language });
    voice.saying = text;
    await sing(sound, run, words?.word);
    if (run === voice.run) await nap(150);
  } catch { if (run === voice.run) chime(); }
  words?.all();
  if (run === voice.run && moodNow() === "speaking") setMood("ready");
}
