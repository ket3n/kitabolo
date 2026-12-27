import { SPENT, call, memory, patience, reading, remember, state, t } from "./base.js";
import { Light } from "./light.js";
import { aloud, label, moodNow, setMood, trouble } from "./mood.js";
import { working } from "./talk.js";
import { chime, lower, playing, voice } from "./voice.js";

const QUIET = 850, EARLY = 380, GUESSES = 2, LONGEST = 24000, SHORTEST = 200, FAINT = .3, RUMBLE = 110, JOIN = 2600, CALL = 6000, PATIENCE = 12, SAME = .5, PASSAGE = 6, WHOLE = .75, WRITING = 45_000, SOON = 3000;
const ear = { floor: .004, before: [], sound: [], loud: 0, voiced: 0, quiet: 0, talking: false, ignored: 0, ended: 0, waiting: [], early: null, guesses: 0 };
let onheard = () => {}, onchange = () => {}, passage = () => "";

const TAP = `registerProcessor("tap", class extends AudioWorkletProcessor {
  constructor() { super(); this.box = new Float32Array(1024); this.at = 0; }
  process([[channel]]) {
    if (channel) for (const v of channel) { this.box[this.at++] = v; if (this.at === 1024) { this.port.postMessage(this.box.slice()); this.at = 0; } }
    return true;
  }
})`;

// `change` is told whenever the ear opens or closes, and `text` gives the words on the page, which a voice may be reading.
export function hears(heard, change, text) { onheard = heard; onchange = change; passage = text; }

// asleep: not started, blocked: refused by the reader or the browser, missing: no microphone here, taken: another app may be using it, off: muted, dozing: waits for its name, on
export function earState() {
  if (ear.stream) return ear.context.state !== "running" ? "asleep" : ear.dozing ? "dozing" : "on";
  if (ear.refused) return ear.refused;
  return memory.ear && !resting() ? "asleep" : "off";
}

function show() {
  document.body.dataset.ear = earState();
  onchange(earState());
  if (["ready", "still", "asleep"].includes(moodNow())) setMood(earState() === "dozing" ? "asleep" : "ready");
  else label();
}

export async function listenIfAllowed() {
  const allowed = await navigator.permissions?.query({ name: "microphone" }).then(p => p.state, () => "prompt");
  if (allowed === "granted" && memory.ear && memory.met) await wake();
  show();
}

export async function wake() {
  if (ear.stream) { await ear.context.resume(); return show(); }
  if (ear.starting || document.hidden || !memory.met || !t("privacy")) return;
  ear.starting = true;
  Object.assign(ear, { refused: false, dozing: false, ignored: 0, rests: null });
  try {
    ear.stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
    const context = ear.context = new AudioContext();
    context.onstatechange = show;
    const file = URL.createObjectURL(new Blob([TAP], { type: "text/javascript" }));
    await context.audioWorklet.addModule(file);
    URL.revokeObjectURL(file);
    const tap = new AudioWorkletNode(context, "tap"), mute = new GainNode(context, { gain: 0 });
    context.createMediaStreamSource(ear.stream).connect(tap).connect(mute).connect(context.destination);
    tap.port.onmessage = e => hearing(e.data, 1024 / context.sampleRate * 1000);
    Object.assign(memory, { ear: true, met: true });
    remember();
  } catch (error) {
    close();
    ear.refused = !navigator.mediaDevices || error.name === "NotFoundError" ? "missing" : error.name === "NotReadableError" ? "taken" : "blocked";
    // Once it was refused, only a tap asks for the microphone again.
    memory.ear = false;
    remember();
  }
  ear.starting = false;
  show();
}

function close() {
  ear.stream?.getTracks().forEach(track => track.stop());
  ear.context?.close();
  forgo();
  Object.assign(ear, { stream: null, context: null, before: [], sound: [], loud: 0 });
  hush(false);
}

export function mute() { memory.ear = false; remember(); close(); show(); }
// The credits start again with the next day in India, so the reader's own choice to listen is kept.
const today = () => Math.floor((Date.now() + 19_800_000) / 86_400_000);
const resting = () => ear.rests === today();
function rest() { ear.rests = today(); close(); show(); }
// Goes on hearing, but only its name wakes it. The server drops everything else it hears.
export function doze() { ear.dozing = true; hush(false); show(); }
export function toggle() {
  const now = earState();
  if (now === "on") return doze();
  if (now !== "dozing") { memory.ear = true; return wake(); }
  Object.assign(ear, { dozing: false, ignored: 0 });
  show();
}
document.addEventListener("visibilitychange", () => {
  if (document.hidden) { if (ear.stream) { ear.slept = ear.dozing; close(); show(); } }
  else if (memory.met && memory.ear && !resting()) wake().then(() => { if (ear.slept) doze(); });
});

export function ignored() { if (++ear.ignored >= PATIENCE) doze(); }
export function understood() { ear.ignored = 0; }

const release = () => ear.waiting.splice(0).forEach(go => go());
function hush(talking, more = false) {
  ear.talking = talking;
  lower(talking && !ear.dozing);
  if (talking) return ear.dozing || setMood("listening");
  Light.level(0);
  if (moodNow() === "listening") setMood(playing() && !aloud.on ? "speaking" : "ready");
  if (!more) release();
  else ear.writing = true;
}
// Resolves once nobody is in the middle of a sentence, so a result never appears over the reader's words.
export const silence = () => ear.talking || ear.writing ? new Promise(go => ear.waiting.push(go)) : Promise.resolve();

function hearing(chunk, time) {
  let power = 0;
  for (const v of chunk) power += v * v;
  const loud = Math.sqrt(power / chunk.length), ours = playing();
  const bar = Math.max(.009, ear.floor * 3.2) * (ours ? 1.8 : 1);
  if (!ear.talking) {
    ear.before.push(chunk);
    if (ear.before.length * time > 550) ear.before.shift();
    if (!ours) ear.floor += (loud - ear.floor) * (loud < ear.floor ? .2 : .008);
    ear.loud = loud > bar ? ear.loud + time : Math.max(0, ear.loud - time);
    if (ear.loud < (ours ? 170 : 150)) return;
    const joined = performance.now() - ear.ended < JOIN;
    Object.assign(ear, { sound: ear.before, before: [], voiced: ear.loud, quiet: 0, loud: 0, joined, ours, guesses: 0 });
    return hush(true);
  }
  ear.sound.push(chunk);
  if (!ear.dozing) Light.level(Math.min(1, loud * 8));
  if (loud > bar * .6) { ear.voiced += time; ear.quiet = 0; forgo(); } else ear.quiet += time;
  const rate = ear.context.sampleRate;
  // Words are written down while the reader may still go on, so that a finished request waits less. Each try costs, so a hesitant one gets few.
  if (!ear.early && !ear.dozing && ear.guesses < GUESSES && ear.quiet >= EARLY && ear.voiced >= SHORTEST) {
    const stop = new AbortController(), late = setTimeout(() => stop.abort(new DOMException("", "TimeoutError")), WRITING), heard = write([...ear.sound], rate, ear.quiet, stop.signal);
    heard.catch(() => {}).then(() => clearTimeout(late));
    Object.assign(ear, { early: { stop, heard }, guesses: ear.guesses + 1 });
  }
  if (ear.quiet < QUIET && ear.sound.length * time < LONGEST) return;
  const { sound, voiced, joined, ours: over, early, quiet } = ear;
  Object.assign(ear, { sound: [], before: sound.slice(-8), early: null });
  if (voiced < SHORTEST) return hush(false);
  ear.ended = performance.now();
  understand(written(early?.heard, sound, rate, quiet), joined, over);
}
function forgo() { ear.early?.stop.abort(); ear.early = null; }

async function understand(writing, joined, ours) {
  hush(false, joined);
  const waits = !ear.dozing && !reading() && !playing();
  if (waits) setMood("thinking");
  const told = await writing;
  const over = !told.text || echo(told.text, ours);
  if (over && waits && moodNow() === "thinking" && !working()) setMood("ready");
  if (!over) await onheard(told.text, joined, told.language, told.call);
  ear.writing = false;
  if (!ear.talking) release();
}

async function write(chunks, rate, quiet, signal = patience(WRITING)) {
  const long = Math.max(0, Math.round(chunks.length * 1024 / rate * 1000 - quiet)), asleep = Boolean(ear.dozing);
  if (asleep && long > CALL) return {};
  const about = new URLSearchParams({ language: memory.spoken || memory.language, hint: ear.hint || "", long, asleep });
  return (await call(`/api/hear?${about}`, { signal, method: "POST", headers: { "content-type": "audio/wav" }, body: wav(chunks, rate) })).json();
}
async function written(early, chunks, rate, quiet) {
  const began = performance.now(), asleep = Boolean(ear.dozing);
  try {
    const heard = await early?.catch(error => { if (!["offline", "busy"].includes(error.code) || performance.now() - began > SOON) throw error; }) ?? await write(chunks, rate, quiet);
    voice.heardIn = performance.now() - began;
    ear.hint = heard.hint;
    if (asleep && heard.text && heard.call !== "sleep") { Object.assign(ear, { dozing: false, ignored: 0 }); show(); }
    return heard;
  } catch (error) {
    if (["quiet", ...SPENT].includes(error.code)) rest();
    if (!playing()) { trouble(error); chime(); }
    return {};
  }
}

const words = text => text.toLowerCase().match(/[\p{L}\p{M}]+/gu) || [];
const pairs = said => said.slice(1).map((word, i) => `${said[i]} ${word}`);

// Compares neighbouring words, because common words alone also make up requests such as "no, not this one".
function repeats(said, source) {
  const known = new Set(pairs(words(source))), all = pairs(said);
  return all.filter(pair => known.has(pair)).length >= all.length * SAME;
}

function echo(text, over) {
  const said = words(text);
  const enough = state.asking ? words(voice.saying).length * WHOLE : 2;
  if (over && said.length > 1 && said.length >= enough && repeats(said, voice.saying)) return true;
  return said.length >= PASSAGE && repeats(said, passage());
}

const power = sound => sound.reduce((sum, v) => sum + v * v, 0);

// Takes out a low rumble, such as a fan, and lifts a faint voice. Clear sound is left as it is.
function tidy(sound, rate) {
  const turn = 2 * Math.PI * RUMBLE / rate, slope = Math.sin(turn) / Math.SQRT2, cos = Math.cos(turn), all = 1 + slope;
  const high = new Float32Array(sound.length);
  for (let i = 0, x1 = 0, x2 = 0, y1 = 0, y2 = 0; i < sound.length; i++) {
    const x = sound[i], y = ((1 + cos) / 2 * (x - 2 * x1 + x2) + 2 * cos * y1 - (1 - slope) * y2) / all;
    [x2, x1, y2, y1] = [x1, x, y1, y];
    high[i] = y;
  }
  const best = power(high) < power(sound) * .7 ? high : sound;
  const peak = best.map(Math.abs).sort()[Math.floor(best.length * .995)];
  return peak > 0 && peak < FAINT ? best.map(v => v * Math.min(12, .5 / peak)) : best;
}

function wav(chunks, rate) {
  const step = rate / 16000, joined = new Float32Array(chunks.length * 1024);
  chunks.forEach((chunk, i) => joined.set(chunk, i * 1024));
  const whole = tidy(joined, rate);
  const count = Math.floor(whole.length / step), view = new DataView(new ArrayBuffer(44 + count * 2));
  const word = (at, text) => [...text].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  word(0, "RIFF"); view.setUint32(4, 36 + count * 2, true); word(8, "WAVEfmt ");
  view.setUint32(16, 16, true); view.setUint16(20, 1, true); view.setUint16(22, 1, true);
  view.setUint32(24, 16000, true); view.setUint32(28, 32000, true); view.setUint16(32, 2, true); view.setUint16(34, 16, true);
  word(36, "data"); view.setUint32(40, count * 2, true);
  for (let i = 0; i < count; i++) {
    const from = Math.floor(i * step), to = Math.max(from + 1, Math.floor((i + 1) * step));
    let sum = 0;
    for (let k = from; k < to; k++) sum += whole[k];
    view.setInt16(44 + i * 2, Math.max(-1, Math.min(1, sum / (to - from))) * 32767, true);
  }
  return view.buffer;
}
