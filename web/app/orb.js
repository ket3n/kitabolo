import { $, still } from "./base.js";

// The librarian itself: soft shapes in the colours of the ribbon. `reach` is how far a voice moves it, `turn` how fast it goes round,
// `wave` how uneven its edge is, `size` how much of the button it fills, `pull` a swell that runs round while it works.
const MOODS = {
  ready: { size: .8, wave: .05, turn: .35, reach: 0, pull: 0, deep: .85 },
  listening: { size: .8, wave: .075, turn: .7, reach: 1, pull: 0, deep: 1 },
  thinking: { size: .7, wave: .05, turn: 2.6, reach: 0, pull: 1, deep: 1 },
  speaking: { size: .8, wave: .06, turn: .9, reach: 1.15, pull: 0, deep: 1 },
  done: { size: .88, wave: .03, turn: .5, reach: 0, pull: 0, deep: 1 },
  unsure: { size: .74, wave: .09, turn: .3, reach: 0, pull: 0, deep: .7 },
  still: { size: .8, wave: .05, turn: 0, reach: 0, pull: 0, deep: .8 },
  reading: { size: .8, wave: .06, turn: .5, reach: 1, pull: 0, deep: 1 },
  asleep: { size: .66, wave: .02, turn: .08, reach: 0, pull: 0, deep: .32 },
};
const LAYERS = [["#3d5fd6", "#4f9be0", "#7fd0e4"], ["#8f6fe0", "#d4558c", "#e79ad0"], ["#5a6fe0", "#86d3e6", "#b07fea"]], POINTS = 72, LINES = 5, TAU = Math.PI * 2, REST = 1 / 30, SETTLED = 1500;
const canvas = $("orb"), pen = canvas.getContext("2d"), now = { ...MOODS.ready };
let mood = "ready", since = 0, before = 0, turned = 0, time = 0, loud = 0, target = 0, running = false;

const calm = next => MOODS[next] ? next : "ready";
export const Orb = {
  mood(next) { mood = calm(next); since = performance.now(); run(); },
  level(value) { target = value; if (value) run(); },
};

function edge(layer, radius, swell) {
  const out = [];
  for (let n = 0; n < POINTS; n++) {
    const a = n / POINTS * TAU, near = Math.cos((a - turned * 1.6 - layer * 2.1) / 2) ** 16 * now.pull * .2;
    const wave = Math.sin(a * 3 + time * 1.1 + layer * 2) * .6 + Math.sin(a * 2 - time * .8 + layer * 1.3) * .5 + Math.sin(a * 5 + time * 1.9 - layer) * .25;
    const r = radius * (1 + wave * (now.wave + loud * now.reach * .13) + near + swell);
    out.push([Math.cos(a) * r, Math.sin(a) * r]);
  }
  return out;
}
function trace(points) {
  pen.beginPath();
  points.forEach(([x, y], n) => {
    const [nx, ny] = points[(n + 1) % POINTS];
    if (!n) pen.moveTo((x + points[POINTS - 1][0]) / 2, (y + points[POINTS - 1][1]) / 2);
    pen.quadraticCurveTo(x, y, (x + nx) / 2, (y + ny) / 2);
  });
  pen.closePath();
}
function draw(ms) {
  // Nothing moves beside a page that is being read.
  if (!canvas.clientWidth || document.hidden || mood === "still" && !target && loud < .01 && ms - since > SETTLED) { running = false; return; }
  requestAnimationFrame(draw);
  const step = (ms - before) / 1000, small = canvas.clientWidth < 90;
  if (step < (small ? REST : 0)) return;
  before = ms;
  const wide = canvas.clientWidth, scale = Math.min(2, devicePixelRatio || 1), side = Math.round(wide * scale), part = Math.min(.05, step), ease = 1 - Math.exp(-part * 5);
  if (canvas.width !== side) canvas.width = canvas.height = side;
  for (const key in now) now[key] += (MOODS[mood][key] - now[key]) * ease;
  loud += (target - loud) * (1 - Math.exp(-part * (target > loud ? 18 : 7)));
  const slow = still.matches ? .1 : 1;
  time += part * slow * (.8 + now.turn * .5); turned += part * slow * now.turn;
  const base = wide / 2 * now.size * .82, swell = loud * now.reach * .12;
  pen.setTransform(scale, 0, 0, scale, side / 2, side / 2);
  pen.clearRect(-wide, -wide, wide * 2, wide * 2);
  LAYERS.forEach((colours, layer) => {
    const a = turned * (layer % 2 ? -.8 : 1) + layer * 2.1, fill = pen.createLinearGradient(Math.cos(a) * base, Math.sin(a) * base, -Math.cos(a) * base, -Math.sin(a) * base);
    colours.forEach((colour, n) => fill.addColorStop(n / 2, colour));
    const points = edge(layer, base, swell);
    pen.globalAlpha = now.deep * (layer ? .42 : .95);
    pen.fillStyle = fill;
    trace(points); pen.fill();
    if (small || layer) return;
    pen.strokeStyle = fill; pen.lineWidth = .9;
    for (let line = 1; line <= LINES; line++) {
      pen.globalAlpha = now.deep * (.5 - line * .08);
      const far = 1 + line * (.028 + loud * now.reach * .035);
      trace(edge(line * .35, base * far, swell)); pen.stroke();
    }
  });
  const light = pen.createRadialGradient(-base * .32, -base * .4, 0, -base * .32, -base * .4, base * 1.1);
  light.addColorStop(0, "#ffffff66"); light.addColorStop(1, "#ffffff00");
  pen.globalAlpha = 1; pen.fillStyle = light;
  trace(edge(0, base, swell)); pen.fill();
}
function run() { if (running) return; running = true; before = performance.now(); requestAnimationFrame(draw); }
document.addEventListener("visibilitychange", run);
new ResizeObserver(run).observe(canvas);
