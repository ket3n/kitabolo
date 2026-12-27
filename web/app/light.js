import { $, still } from "./base.js";
import { Orb } from "./orb.js";

export const RIBBON = { width: 1, speed: 1, lines: 13, voice: 1, strength: 1, reading: .5, hues: ["#4668cf", "#6aa9d8", "#8fcadb", "#a58fd6", "#c65a86", "#cf9ade", "#b98fe0", "#6c7fd6", "#4668cf"] };

// seen: how clearly it shows. band: width. sway: how far it bends. voice: how far a voice moves it. pace: speed along the edge.
// carry: the voice travels outwards from the bar. chase: two swells run around. tremble: sideways shake.
const MOODS = {
  ready: { seen: .78, band: 36, sway: 7, voice: 0, pace: .4, carry: 0, chase: 0, tremble: 0 },
  listening: { seen: .95, band: 28, sway: 6, voice: 1, pace: .9, carry: 0, chase: 0, tremble: 0 },
  thinking: { seen: .8, band: 6, sway: 2, voice: 0, pace: .7, carry: 0, chase: 1, tremble: 0 },
  speaking: { seen: .95, band: 25, sway: 5, voice: 1.1, pace: -.9, carry: 1, chase: 0, tremble: 0 },
  done: { seen: .9, band: 5, sway: 0, voice: 0, pace: .3, carry: 0, chase: 0, tremble: 0 },
  unsure: { seen: .95, band: 26, sway: 5, voice: 0, pace: .3, carry: 0, chase: 0, tremble: 1 },
  asleep: { seen: .4, band: 4, sway: 0, voice: 0, pace: .1, carry: 0, chase: 0, tremble: 0 },
  still: { seen: 0, band: 4, sway: 0, voice: 0, pace: .3, carry: 0, chase: 0, tremble: 0 },
  reading: { seen: .5, band: 13, sway: 4, voice: .7, pace: -.6, carry: 0, chase: 0, tremble: 0 },
};
const STEP = 7, TRAVEL = 70, TAU = Math.PI * 2;
const canvas = $("light"), pen = canvas.getContext("2d");
const now = { ...MOODS.ready }, past = new Float32Array(TRAVEL + 2);
let mood = "ready", since = 0, before = 0, flow = 0, drift = 0, loud = 0, target = 0, room = 1, roomTo = 1, owed = 0, path = [], wide = 0, high = 0, running = false;

// Points along a rounded frame, starting at the bottom centre, each with the direction that leads into the page.
function trace() {
  const small = wide < 760, r = small ? 46 : 84, l = small ? 3 : 5, right = wide - l, base = high - l;
  path = [];
  const line = (x1, y1, x2, y2, nx, ny) => {
    const n = Math.max(1, Math.round(Math.hypot(x2 - x1, y2 - y1) / STEP));
    for (let i = 0; i < n; i++) path.push([x1 + (x2 - x1) * i / n, y1 + (y2 - y1) * i / n, nx, ny]);
  };
  const bend = (x, y, from) => {
    const n = Math.round(r * Math.PI / 2 / STEP);
    for (let i = 0; i < n; i++) { const a = from - i / n * Math.PI / 2; path.push([x + r * Math.cos(a), y + r * Math.sin(a), -Math.cos(a), -Math.sin(a)]); }
  };
  line(wide / 2, base, right - r, base, 0, -1); bend(right - r, base - r, Math.PI / 2);
  line(right, base - r, right, l + r, -1, 0); bend(right - r, l + r, 0);
  line(right - r, l, l + r, l, 0, 1); bend(l + r, l + r, -Math.PI / 2);
  line(l, l + r, l, base - r, 1, 0); bend(l + r, base - r, Math.PI);
  line(l + r, base, wide / 2, base, 0, -1);
}

const strength = () => mood === "reading" ? RIBBON.reading : MOODS[mood].seen;
function draw(ms) {
  const step = Math.min(.05, (ms - before) / 1000), scale = Math.min(2, devicePixelRatio || 1);
  before = ms;
  if (wide !== canvas.clientWidth || high !== canvas.clientHeight || canvas.width !== Math.round(wide * scale)) {
    wide = canvas.clientWidth; high = canvas.clientHeight;
    canvas.width = Math.round(wide * scale); canvas.height = Math.round(high * scale);
    trace();
  }
  const ease = 1 - Math.exp(-step * 4.5), goal = on ? strength() : 0;
  for (const key in now) now[key] += ((key === "seen" ? goal : MOODS[mood][key]) - now[key]) * ease;
  room += (roomTo - room) * ease;
  loud += (target - loud) * (1 - Math.exp(-step * (target > loud ? 20 : 7)));
  $("ear").style.setProperty("--level", loud.toFixed(3));
  for (owed += step * 60; owed >= 1; owed--) { past.copyWithin(1, 0); past[0] = loud; }
  const slow = (still.matches ? .12 : 1) * RIBBON.speed;
  flow += step * slow * now.pace * 2; drift += step * slow;
  pen.setTransform(scale, 0, 0, scale, 0, 0);
  pen.clearRect(0, 0, wide, high);
  // Nothing moves on the screen while someone reads, so nothing is computed either.
  if (now.seen < .01) { if (goal || loud > .01 || target) return requestAnimationFrame(draw); running = false; return; }
  requestAnimationFrame(draw);

  const count = path.length, size = room * (wide < 760 ? .5 : 1), t = (ms - since) / 1000;
  const swells = Math.max(5, Math.round(count * STEP / 380)), beats = swells * 3 + 1;
  const shake = still.matches ? 0 : now.tremble * Math.sin(t * 24) * Math.exp(-t * 2.4) * 10;
  const shape = path.map((_, i) => {
    const at = i / count, a = at * TAU, out = Math.min(at, 1 - at) * 2;
    const heard = (loud + ((past[Math.floor(out * TRAVEL)] || 0) - loud) * now.carry) * now.voice * RIBBON.voice;
    const near = (at - drift * .17 % 1 + 1) % 1, swell = (Math.exp(-(((near - .5) / .08) ** 2)) + Math.exp(-((((near + .5) % 1 - .5) / .08) ** 2))) * now.chase;
    const fan = .56 + .44 * Math.sin(a * swells - flow * .8) * Math.cos(a * 2 + drift * .23);
    return { a, from: 3 + now.sway * (1 + Math.sin(a * swells + flow)) * .5, band: (now.band + heard * 24 + swell * 32) * fan * RIBBON.width, beat: heard * 9 + swell * 3 };
  });
  const hue = pen.createConicGradient(drift * .05 - 2.6, wide / 2, high / 2);
  RIBBON.hues.forEach((colour, i) => hue.addColorStop(i / (RIBBON.hues.length - 1), colour));
  pen.strokeStyle = hue; pen.lineWidth = .85; pen.lineJoin = "round";
  const lines = Math.round(RIBBON.lines * (wide < 760 ? .6 : 1));
  for (let n = 0; n < lines; n++) {
    const f = n / (lines - 1);
    pen.globalAlpha = Math.min(1, now.seen * RIBBON.strength) * (.95 - .4 * f);
    pen.beginPath();
    for (let i = 0; i <= count; i++) {
      const [x, y, nx, ny] = path[i % count], s = shape[i % count];
      const off = (s.from + s.band * f + now.sway * .7 * f * Math.sin(s.a * swells + flow - f * 1.3) + s.beat * f * Math.sin(s.a * beats - flow * 2.2 + f * 1.6)) * size;
      pen.lineTo(x + nx * off + shake, y + ny * off);
    }
    pen.stroke();
  }
  pen.globalAlpha = 1;
}
let on = true;
function run() { if (running) return; running = true; before = performance.now(); requestAnimationFrame(draw); }

export const Light = {
  mood(next) { Orb.mood(next); mood = next; since = performance.now(); run(); },
  level(value) { Orb.level(value); target = value; if (value) run(); },
  room(size) { roomTo = size; run(); },
  lit(value) { on = value; run(); },
};
addEventListener("resize", run);
