import { $, level, memory, mood, nap, send, t } from "./base.js";

const LOW = .18;
export const player = new Audio();
export const voice = { run: 0, reading: false, turning: false, saying: "", low: false };

export const playing = () => !player.paused && !player.ended;
export function loudness() { player.volume = memory.volume * (voice.low ? LOW : 1); }
export function lower(low) { voice.low = low; loudness(); }

/// Stops the voice. A page turn that is part of reading aloud passes true, so that reading goes on after it.
export function halt(turning = false) {
  voice.turning &&= turning;
  voice.run++;
  voice.reading = false;
  player.pause();
  document.querySelectorAll(".now").forEach(word => word.classList.remove("now"));
  if (document.body.dataset.mood === "speaking") mood("ready");
  $("listen").textContent = t("listen");
}

export function sing(sound, run, onword = () => {}) {
  if (run !== voice.run) return;
  mood("speaking");
  player.src = sound.audio;
  player.playbackRate = memory.speed;
  loudness();
  return new Promise((resolve, reject) => {
    let last = -1, beat = 0;
    const follow = () => {
      if (run !== voice.run || player.ended) return resolve();
      const at = Math.max(0, sound.words.findLastIndex(time => time <= player.currentTime));
      if (at !== last) { onword(at); last = at; beat = .55 + Math.random() * .45; }
      if (document.body.dataset.mood === "speaking") level(beat *= .94);
      setTimeout(follow, 30);
    };
    player.onerror = () => run === voice.run && reject(new Error(t("trouble")));
    player.play().then(follow, error => run === voice.run ? reject(error) : resolve());
  });
}

/// Two short notes, for when words cannot be spoken but the screen has something to say.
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

export async function speak(text) {
  if (!text) return;
  halt();
  const run = voice.run;
  try {
    const sound = await send("/api/speak", { text, language: memory.language });
    voice.saying = text;
    await sing(sound, run);
    if (run === voice.run) await nap(150);
  } catch { if (run === voice.run) chime(); }
  if (run === voice.run && document.body.dataset.mood === "speaking") mood("ready");
}
