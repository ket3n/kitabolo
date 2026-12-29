import { SPENT, call, memory, patience, reading, remember, state, t } from "./base.js";
import { Light } from "./light.js";
import { aloud, label, moodNow, setMood, tell, trouble } from "./mood.js";
import { working } from "./talk.js";
import { chime, lower, playing, voice } from "./voice.js";

const QUIET = 850, EARLY = 380, GUESSES = 2, LONGEST = 24000, SHORTEST = 200, FAINT = .3, RUMBLE = 110, JOIN = 2600, CALL = 6000, PATIENCE = 12, SAME = .5, PASSAGE = 6, WHOLE = .75, WRITING = 45_000, SOON = 3000, HOLD = 300, TAIL = 200, SPARE = 1000, NOTHING = 7000, WARM = 30_000, LONGEST_TAP = 15_000, MUCH = .6, LITTLE = .2, OVER_ROOM = 3.5;
const ear = { floor: .004, before: [], sound: [], loud: 0, voiced: 0, quiet: 0, talking: false, ignored: 0, ended: 0, waiting: [], early: null, guesses: 0, open: null, level: 0, peak: 0, room: 0, levels: [] };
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
  if (!memory.free) return ear.open?.since && ear.context?.state === "running" ? "on" : ear.refused || "asleep";
  if (ear.stream) return ear.context.state !== "running" ? "asleep" : ear.dozing ? "dozing" : "on";
  if (ear.refused) return ear.refused;
  return memory.ear && !resting() ? "asleep" : "off";
}

function show() {
  document.body.dataset.ear = earState();
  document.body.toggleAttribute("data-held", held());
  onchange(earState());
  if (["ready", "still", "asleep"].includes(moodNow())) setMood(earState() === "dozing" ? "asleep" : "ready");
  else label();
}

export async function listenIfAllowed() {
  const allowed = await navigator.permissions?.query({ name: "microphone" }).then(p => p.state, () => "prompt");
  if (allowed === "granted" && memory.free && memory.ear && memory.met) await wake();
  show();
}

export async function wake() {
  if (ear.starting) return ear.starting;
  if (ear.stream) { await ear.context.resume(); return show(); }
  if (document.hidden || !memory.met || !t("privacy")) return;
  ear.starting = start();
  await ear.starting;
}
async function start() {
  const { free } = memory;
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
  ear.starting = null;
  // The reader may have changed their mind while the microphone was starting.
  if (ear.stream && (document.hidden || memory.free !== free)) close();
  else if (ear.stream && !free && !ear.open) shut();
  show();
}

function close() {
  clearTimeout(ear.idle);
  ear.stream?.getTracks().forEach(track => track.stop());
  ear.context?.close();
  forgo();
  Object.assign(ear, { stream: null, context: null, before: [], sound: [], loud: 0, open: null });
  hush(false);
}

export function mute() { setFree(false); }
// Either listens all the time, or only while the button is held.
export function setFree(on) {
  close();
  Object.assign(memory, { free: on, ear: true });
  remember();
  show();
  return on ? Promise.resolve(ear.starting).then(() => memory.free && wake()) : undefined;
}

// Turns the microphone on ahead of the first request, so that the browser asks before anyone speaks.
export async function prepare() { await wake(); return Boolean(ear.stream); }
// Opens the ear for one request, which ends when the button is let go. Assistive tools can only click, so then a pause ends it.
export async function press(down = false) {
  ear.down = down ? performance.now() : 0;
  if (ear.open?.ending) finish();
  if (ear.open) return;
  const mine = ear.open = { since: 0, held: down, waits: !ear.stream && !working() && moodNow() !== "thinking" };
  if (mine.waits) setMood("thinking");
  await wake();
  waited(mine);
  if (ear.open !== mine) return;
  if (!ear.stream) { ear.open = null; return show(); }
  clearTimeout(ear.idle);
  forgo();
  Object.assign(ear, { sound: [], before: [], voiced: 0, quiet: 0, loud: 0, level: 0, peak: 0, room: 0, levels: [], guesses: 0, joined: false, ours: playing() });
  mine.since = performance.now();
  hush(true);
  show();
  // Counted by the clock, because a microphone that gives no sound would never end the request.
  setTimeout(() => { if (ear.open === mine && !held() && ear.voiced < SHORTEST) giveUp(true); }, NOTHING + SPARE);
  setTimeout(() => { if (ear.open === mine) finish(); }, LONGEST + SPARE);
}
function waited(open) {
  if (open?.waits && moodNow() === "thinking" && !working()) setMood("ready");
  if (open) open.waits = false;
}
export function letGo() {
  if (!ear.down) return;
  const mine = ear.open, short = performance.now() - ear.down < HOLD, silent = ear.context?.state === "suspended";
  ear.down = 0;
  // Some phones allow sound only once the finger is lifted.
  if (silent) ear.context.resume().catch(() => {});
  if (!mine) return;
  if (short || silent || !mine.since) { giveUp(false); return tell(t("hold_on")); }
  // The end of the last word is still on its way.
  mine.ending = true;
  setTimeout(() => { if (ear.open === mine) finish(); }, TAIL);
}
// The phone or the browser took the finger away, so nobody knows whether the reader had finished.
export function drop() {
  if (!ear.down) return;
  ear.down = 0;
  if (ear.open) { giveUp(false); tell(t("hold_on")); }
}
function shut() {
  ear.open = null;
  // The microphone stays ready for a moment, so that the next first word is not cut. What it hears then is thrown away.
  clearTimeout(ear.idle);
  ear.idle = setTimeout(() => { if (!memory.free && !ear.open) { close(); show(); } }, WARM);
}
function giveUp(told) { const { open } = ear; forgo(); shut(); hush(false); waited(open); show(); if (told) tell(t("not_heard"), [], 5000); }
// The credits start again with the next day in India, so the reader's own choice to listen is kept.
const today = () => Math.floor((Date.now() + 19_800_000) / 86_400_000);
const resting = () => ear.rests === today();
function rest() { ear.rests = today(); close(); show(); }
// Goes on hearing, but only its name wakes it. The server drops everything else it hears.
export function doze() {
  if (!memory.free) return ear.open && giveUp(false);
  ear.dozing = true; hush(false);
  show();
}
export function toggle() {
  if (!memory.free) return !ear.open ? press() : ear.open.since && ear.voiced >= SHORTEST ? finish() : giveUp(false);
  const now = earState();
  if (now === "on") return doze();
  if (now !== "dozing") { memory.ear = true; return wake(); }
  Object.assign(ear, { dozing: false, ignored: 0 });
  show();
}
document.addEventListener("visibilitychange", () => {
  if (document.hidden) { if (ear.open?.ending) finish(); drop(); if (ear.stream) { ear.slept = ear.dozing; close(); show(); } }
  else if (memory.free && memory.met && memory.ear && !resting()) wake().then(() => { if (ear.slept) doze(); });
});

export function ignored() { if (memory.free && ++ear.ignored >= PATIENCE) doze(); }
export function understood() { ear.ignored = 0; }

const held = () => Boolean(ear.open?.held);
const release = () => ear.waiting.splice(0).forEach(go => go());
function hush(talking, more = false) {
  ear.talking = talking;
  lower(talking && !ear.dozing, talking && held());
  if (talking) return ear.dozing || setMood("listening");
  Light.level(0);
  if (moodNow() === "listening") setMood(playing() && !aloud.on ? "speaking" : "ready");
  if (!more) release();
  else ear.writing = true;
}
// Resolves once nobody is in the middle of a sentence, so a result never appears over the reader's words.
export const silence = () => ear.talking || ear.writing ? new Promise(go => ear.waiting.push(go)) : Promise.resolve();

function hearing(chunk, time) {
  if (!memory.free && !ear.open?.since) return;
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
  if (loud > (ear.open ? Math.max(bar * .6, besideVoice(loud)) : bar * .6)) { ear.voiced += time; ear.quiet = 0; forgo(); } else ear.quiet += time;
  const rate = ear.context.sampleRate;
  // Words are written down while the reader may still go on, so that a finished request waits less. Each try costs, so a hesitant one gets few.
  if (!ear.early && !ear.dozing && !held() && ear.guesses < GUESSES && ear.quiet >= EARLY && ear.voiced >= SHORTEST) {
    const stop = new AbortController(), late = setTimeout(() => stop.abort(new DOMException("", "TimeoutError")), WRITING), heard = write([...ear.sound], rate, ear.quiet, stop.signal);
    heard.catch(() => {}).then(() => clearTimeout(late));
    Object.assign(ear, { early: { stop, heard }, guesses: ear.guesses + 1 });
  }
  if (ear.open && ear.voiced < SHORTEST && !held() && ear.sound.length * time > NOTHING) return giveUp(true);
  const paused = ear.quiet >= QUIET && !(ear.open && (held() || ear.voiced < SHORTEST));
  if (paused || ear.sound.length * time >= (ear.open && !held() ? LONGEST_TAP : LONGEST)) finish();
}
// After a click the reader's voice is the closest, so other voices and noise that stay well below it count as a pause.
function besideVoice(loud) {
  ear.level += (loud - ear.level) * .3;
  ear.peak = Math.max(ear.level, ear.peak * .992);
  ear.levels.push(ear.level);
  if (ear.levels.length % 8 === 0) ear.room = ear.levels.length < 40 ? 0 : [...ear.levels].sort((a, b) => a - b)[Math.floor(ear.levels.length / 5)];
  return Math.max(ear.peak * LITTLE, Math.min(ear.peak * MUCH, ear.room * OVER_ROOM));
}
function finish() {
  const rate = ear.context.sampleRate, pressed = Boolean(ear.open);
  if (pressed && ear.voiced < SHORTEST) return giveUp(true);
  const { sound, voiced, joined, ours: over, early, quiet } = ear;
  Object.assign(ear, { sound: [], before: sound.slice(-8), early: null });
  if (voiced < SHORTEST) return hush(false);
  ear.ended = performance.now();
  if (pressed) shut();
  understand(written(early?.heard, sound, rate, quiet, pressed), joined, over, pressed);
  if (pressed) show();
}
function forgo() { ear.early?.stop.abort(); ear.early = null; }

async function understand(writing, joined, ours, pressed) {
  hush(false, joined);
  const waits = !ear.dozing && !reading() && !playing();
  if (waits) setMood("thinking");
  const told = await writing;
  const over = !told.text || !pressed && echo(told.text, ours);
  if (over && waits && moodNow() === "thinking" && !working()) setMood("ready");
  if (pressed && told.text === "") tell(t("not_heard"), [], 5000);
  if (!over) await onheard(told.text, joined, told.language, told.call, told.sound);
  ear.writing = false;
  if (!ear.talking) release();
}

async function write(chunks, rate, quiet, signal = patience(WRITING)) {
  const long = Math.max(0, Math.round(chunks.length * 1024 / rate * 1000 - quiet)), asleep = Boolean(ear.dozing);
  if (asleep && long > CALL) return {};
  const about = new URLSearchParams({ language: memory.spoken || memory.language, hint: ear.hint || "", long, asleep });
  return (await call(`/api/hear?${about}`, { signal, method: "POST", headers: { "content-type": "audio/wav" }, body: wav(chunks, rate) })).json();
}
async function written(early, chunks, rate, quiet, pressed) {
  const began = performance.now(), asleep = Boolean(ear.dozing);
  try {
    const heard = await early?.catch(error => { if (!["offline", "busy"].includes(error.code) || performance.now() - began > SOON) throw error; }) ?? await write(chunks, rate, quiet);
    voice.heardIn = performance.now() - began;
    ear.hint = heard.hint;
    if (asleep && heard.text && heard.call !== "sleep") { Object.assign(ear, { dozing: false, ignored: 0 }); show(); }
    return Object.assign(heard, { sound: () => wav(chunks, rate) });
  } catch (error) {
    if (["quiet", ...SPENT].includes(error.code)) rest();
    if (pressed || !playing()) { trouble(error); chime(); }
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
