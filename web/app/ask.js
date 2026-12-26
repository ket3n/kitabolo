import { $, between, held, isArticle, make, memory, nap, own, plainly, reading, remember, send, state, t } from "./base.js";
import * as paper from "./book.js";
import { offer } from "./adding.js";
import { doze, ignored, mute, silence, understood } from "./ear.js";
import { Light } from "./light.js";
import { aloud, busy, confirm, hush, moodNow, reason, setMood, tell, trouble } from "./mood.js";
import { chooseWay, dressReader, finished, goBack, goHome, listen, moveChapters, movePages, openFound, opening, original, pause, placeNow, relay, reload, setMode, take, waiting } from "./reader.js";
import { explore, onScreen, current, results, showHistory } from "./results.js";
import { all, drop, showShelf } from "./shelf.js";
import { answer, choices, heardAs, settleDown } from "./stage.js";
import { open, shown } from "./text.js";
import { backTo, enter, show, way } from "./trail.js";
import { view } from "./view.js";
import { halt, loudness, player, playing, speak, voice } from "./voice.js";

const COMMAND_TIME = 800, SHOW_SEARCH = 700, UNDO_TIME = 7000, UNDO_BY_VOICE = 40000, TALK_TIME = 45000, ANSWER_TIME = 6000;
const RECENT = 4, RECENT_TIME = 600000, LONGEST = 600;
const WAYS = [["own", "read_myself"], ["tome", "listen"]];
const asking = () => way.here.place === "ask" ? waiting.item : null;
const clarifying = () => way.here.place === "ask" && !waiting.item && chat.at(-1)?.[1] === "";
const bare = () => way.here.place === "home" || clarifying();
const isCommand = found => found.act === "do" && !found.cards && !found.question;
let turns = 0, settled = 0, flight = null, last = null, typing = "", resuming = null, talk = null, chat = [], request = "", readNext = false, busyWith = 0;

const cut = text => text.slice(0, LONGEST);
const wasReading = () => aloud.on || Boolean(resuming?.reading);
const log = entry => { memory.history.push(entry); remember(); };
const recent = () => memory.history.slice(-RECENT).filter(entry => Date.now() - entry.when < RECENT_TIME)
  .map(({ heard, steps, said, kind }) => `Reader: ${heard} ${said ? `Kitabolo: ${said}` : `Steps: ${steps || kind}`}.`.slice(0, 500));

// What the reader sees, which the server needs to understand words such as "the second one" or "a bit more".
function screen() {
  const item = reading() ? open.item : asking(), inside = reading() && open.item;
  return {
    open: item ? cut(`${item.title}, page ${item.at ?? 1} of ${item.of}`) : null,
    cards: asking() ? WAYS.map(([, name]) => t(name)) : onScreen().slice(0, 12).map(one => cut(one.kind === "article" ? `${one.title}, from ${one.by}` : `${one.title}, page ${one.at ?? 1}`)),
    past: memory.shelf.slice(0, 10).map((one, n) => cut(`${one.title}: ${one.by}${inside && !n ? ", open now" : ""}`)),
    aloud: wasReading() || playing(),
    confirming: state.asking?.text ?? null,
    last: last && Date.now() - last.when < UNDO_BY_VOICE ? last.about : null,
    recent: recent(),
    talk: talk && Date.now() - talk.when < TALK_TIME ? talk.text : null,
    back: backTo() || null,
    now: {
      title: item ? cut(item.title) : "", page: inside ? item.at : 0, of: inside ? item.of : 0, language: inside ? shown() : memory.language,
      speed: memory.speed, volume: Math.round(memory.volume * 100), letters: memory.letters, lights: memory.lights, night: memory.paper === "night", held: Boolean(inside) && own(),
    },
  };
}

// What the reader said out loud. Speech soon after an unfinished request continues that request.
// It returns once the request has begun, because an answer waits until the ear is free again.
export async function heard(text, joined, language, call) {
  if (call) return void called(text, call).catch(trouble);
  const older = joined && flight ? flight : null, before = older && await Promise.race([older.reply.catch(() => null), nap(COMMAND_TIME)]);
  if (before && isCommand(before)) return void run({ text, voice: true, language });
  if (older) older.replaced = true;
  run({ text: cut(older ? `${older.text} ${text}` : text), older, voice: true, language });
}
export function typed(text, agreed) {
  text = text.trim();
  if (!text || typing === text) return;
  typing = text;
  return run({ text, voice: false, agreed }).finally(() => { typing = ""; });
}
// Forgets a request that is still running, because the reader has moved on.
export function cancel() { settled = ++turns; flight = resuming = talk = null; }

const calm = () => { clearTimeout(busyWith); if (moodNow() === "thinking") setMood("ready"); };
const quote = text => make("q", text);

async function run(job) {
  const turn = ++turns, chatting = clarifying();
  job.chat = chatting ? [...chat.slice(0, -1), [chat.at(-1)[0], job.text]] : [];
  job.request = chatting ? request : job.text;
  if (job.voice) flight = job; else settled = turn;
  clearTimeout(busyWith);
  busyWith = setTimeout(() => { if ((flight === job || !job.voice) && moodNow() !== "listening" && !playing()) setMood("thinking"); }, job.voice ? SHOW_SEARCH : 0);
  job.reply = send("/api/ask", { text: job.request, language: job.language || memory.language, chat: job.chat, voice: job.voice, screen: screen(), agreed: job.agreed ?? null });
  try {
    let found = await job.reply;
    if (!isCommand(found)) await silence();
    if (job.replaced || turn < settled) return;
    if (found.act === "ignore" && job.older) { job = job.older; found = await job.reply; }
    if (flight === job) flight = null;
    if (found.act === "ignore") { ignored(); return calm(); }
    understood();
    if (job.language) await followLanguage(job.language);
    const { kind, sure } = found.intent;
    const entry = { when: Date.now(), heard: job.text, voice: job.voice, act: found.act, kind, sure, steps: found.wrote || `${kind} ${job.text}` };
    if (found.act === "reply") { settled = turn; log({ ...entry, said: found.text }); return sayBack(found.text, job); }
    if (found.act === "check") return check(found, job, entry);
    settled = turn;
    talk = null;
    if (found.wrote !== "undo") log(entry);
    await act(found, job, turn);
  } catch (error) {
    if (flight === job) flight = null;
    if (job.replaced || turn < settled) return;
    calm();
    if (error.code === "used" || !job.voice || !playing()) trouble(error);
  } finally { if (turn === turns) calm(); }
}

// The app answers in the language the reader now speaks. An open book stays in the language it is shown in.
let dress = async () => {};
export const onDress = act => { dress = act; };
async function followLanguage(code) {
  if (memory.spoken !== code) { memory.spoken = code; remember(); }
  if (code === memory.language || !state.languages.some(([known]) => known === code)) return;
  if (reading() && open.item) open.item.shown ||= memory.language;
  await dress(code);
}
export async function changeLanguage(code) {
  const item = reading() ? open.item : null;
  try { await dress(code); } catch (error) { $("language").value = memory.language; throw error; }
  if (item) Object.assign(item, { shown: code }).first === open.item.first && (open.original = false);
  if (reading()) await reload().catch(error => trouble(error, [[t("retry"), () => { hush(); return reload().catch(trouble); }]], 0));
  else if (!onScreen().length && ["home", "shelf", "history"].includes(way.here.place)) show(way.here);
}

const ASK = { close: "ask_close", home: "ask_home", mute: "ask_mute", remove: "ask_remove", language: "ask_language", done: "ask_done", scene: "ask_find", book: "ask_find", material: "ask_find", mood: "ask_find", unsure: "ask_find" };
function check(found, job, entry) {
  const { kind } = found.intent, was = wasReading(), text = t(ASK[kind] || "ask_do");
  const yes = () => {
    if (!found.steps) return run({ text: job.text, voice: job.voice, agreed: kind });
    settled = ++turns;
    resuming = was ? { reading: true } : null;
    log({ ...entry, when: Date.now(), act: "do" });
    return act({ ...found, act: "do" }, job, turns);
  };
  log({ ...entry, steps: "", said: text });
  return waitFor(text, job, () => confirm(text, yes, () => { if (was) listen(); }));
}
function sayBack(text, job) {
  if (!bare()) return waitFor(text, job, () => tell(text, [], 9000));
  settleDown();
  $("said").textContent = "";
  return waitFor(text, job, () => {}, $("main"));
}
async function waitFor(text, job, present, line = null) {
  const paused = wasReading() ? { reading: true } : null;
  if (job.voice || aloud.on) halt();
  calm();
  resuming = paused;
  talk = { when: Date.now(), text: cut(`Reader: ${job.text} Kitabolo: ${text}`) };
  present();
  if (line) line.className = "";
  await speak(text, line, job.voice);
  if (talk) talk.when = Date.now();
  if (!paused) return;
  await nap(ANSWER_TIME);
  await silence();
  if (resuming === paused) { resuming = null; hush(); listen(); }
}
async function sorry(name, job) {
  setMood("unsure");
  tell(t(name));
  if (job?.voice) await speak(t(name)); else await nap(900);
  setMood("ready");
  return false;
}

function snapshot() {
  const { language, speed, volume, letters, lights, paper, opens } = memory, item = reading() ? open.item : null;
  return { settings: { language, speed, volume, letters, lights, paper, opens }, here: way.here, trail: [...way.trail], mode: document.body.dataset.mode, original: open.original, item, place: item && placeNow(), shown: item?.shown, done: item?.done, reading: wasReading() };
}
async function restore(before) {
  halt();
  const changed = before.settings.language !== memory.language;
  Object.assign(memory, before.settings);
  if (before.item) { before.item.shown = before.shown; before.item.done = before.done; }
  const there = way.here, gone = there !== before.here && ["ask", "add"].includes(before.here.place);
  Object.assign(way, { here: gone ? { place: "home" } : before.here, trail: [...before.trail] });
  remember();
  if (changed) await dress(memory.language);
  look();
  if (before.item) {
    await opening(before.item, before.mode, { place: before.place, quiet: there.place === "read", original: before.original });
    way.trail = [...before.trail];
    if (before.reading) listen();
  } else if (there !== before.here) show(way.here);
}
export async function undo() {
  if (!last) return sorry("nothing");
  const { before, act } = last;
  last = null;
  log({ when: Date.now(), heard: t("undo"), act: "do", kind: "undo", steps: "undo" });
  if (!act) await restore(before); else if (act() === false) return sorry("nothing");
  tell(t("undone"), [], 2500);
}

const NAMES = { speed: "speed", volume: "volume", letters: "letters", page: "page", language: "language", lights: "lights", night: "paper_night" };
const said = value => typeof value === "string" ? new Intl.DisplayNames(value, { type: "language" }).of(value.slice(0, 2)) : String(Math.round(value * 10) / 10);
function told(found, job) {
  const parts = (found.feedback?.did ?? []).filter(done => NAMES[done.do] && done.to !== undefined && done.to !== null && done.from !== done.to).map(done => {
    const el = make("span", typeof done.to === "boolean" ? `${t(NAMES[done.do])} ` : done.do === "language" ? `${said(done.from || memory.language)} → ` : `${t(NAMES[done.do])} ${said(done.from)} → `, "change");
    el.append(make("strong", typeof done.to === "boolean" ? t(done.to ? "on" : "off") : said(done.to)));
    return el;
  });
  tell(parts.length ? parts : quote(job.text), [[t("undo"), () => undo().catch(trouble)]], UNDO_TIME);
}

const PASSING = ["read", "again", "stop", "help", "explain", "mute", "sleep", "undo", "more", "goback"];
const STEADY = ["speed", "volume", "lights", "night", "mute"];
const LEAVES = ["stop", "sleep", "close", "home", "library", "finished", "help", "find", "open", "pick", "undo", "myself", "goback", "searches", "add", "remove"];
const OWN_WORDS = ["bookmark", "remove", "done", "undo", "more", "stop", "find", "open", "pick", "goback", "library", "home", "finished", "searches", "add", "help", "sleep", "mute", "explain", "read", "again", "myself", "close"];

async function act(found, job, turn) {
  const { kind } = found.intent, steps = found.steps ?? [], before = snapshot();
  if (kind !== "yes") hush();
  if (steps[0]?.do === "undo") {
    await undo();
    return steps.length > 1 ? act({ ...found, steps: steps.slice(1) }, job, turn) : undefined;
  }
  const lasting = found.cards || found.question || (found.steps ? steps.some(step => !PASSING.includes(step.do)) : !["question", "no"].includes(kind));
  if (lasting) last = { before, when: Date.now(), about: cut(`${found.wrote || kind}, asked with the words: ${job.text}`).slice(0, 300) };
  if (!steps.length || steps.some(step => !STEADY.includes(step.do))) { halt(); resuming = null; }
  calm();
  if ((found.question || found.cards) && !job.agreed) readNext = Boolean(found.read);
  if (found.question) return askMore(found, job);
  if (found.cards) return shows(found, job, turn);
  if (!found.steps) return replies[kind]?.(found, job, before);
  if (!steps.length) return sorry("not_sure", job);
  const done = await perform(steps, before.reading, job);
  if (done !== false && lasting && steps.some(step => !OWN_WORDS.includes(step.do)) && turn === turns) told(found, job);
}

async function perform(steps, was, job) {
  if (steps.some(step => step.do === "find")) { readNext = steps.some(step => step.do === "read"); steps = steps.filter(step => step.do !== "read"); }
  const mine = resuming = { reading: was }, halted = steps.some(step => !STEADY.includes(step.do)), read = steps.some(step => step.do === "read");
  let went = true;
  for (const step of steps) {
    if (await does[step.do]?.(step, job, read) === false) went = false;
    if (resuming !== mine) return went;
    if (LEAVES.includes(step.do)) mine.reading = false;
    if (step.do === "read" || step.do === "again") mine.reading = true;
  }
  resuming = null;
  if (asking() && read) { await chooseWay("tome"); return went; }
  if ((halted || !aloud.on) && mine.reading && reading() && (went || read) && !aloud.on) listen(steps.length === 1 && steps[0].do === "again");
  return went;
}

const amount = (step, now) => step.to ?? now + step.by;
const inBook = doing => (step, job, read) => reading() ? doing(step, job, read) : sorry("no_book", job);
export function look() {
  const app = $("app");
  app.dataset.paper = memory.paper;
  app.dataset.follow = memory.follow;
  app.style.setProperty("--letters", `${20 + memory.letters * 2}px`);
  document.querySelectorAll("#papers button").forEach(el => el.setAttribute("aria-pressed", el.value === memory.paper));
  $("speed").value = memory.speed;
  $("pace").textContent = memory.speed;
  $("follow").value = memory.follow;
  $("opens").value = memory.opens;
  $("rustle").checked = memory.rustle;
  player.playbackRate = memory.speed;
  Light.lit(memory.lights);
  loudness();
  remember();
}
export function changeSpeed(to) { memory.speed = Math.round(between(.7, to, 1.3) * 10) / 10; look(); }
export async function changeLetters(to) { memory.letters = between(-3, Math.round(to), 6); look(); await relay(); }
export function changePaper(to) { memory.paper = to; look(); }

const named = text => { const alike = title => title && (plainly(title).includes(plainly(text)) || plainly(text).includes(plainly(title))); return one => alike(one.title) || alike(one.name); };
async function openNamed({ text }, job, read) {
  const item = onScreen().find(named(text)), old = all().find(named(text)), options = { spoken: job.voice, read };
  if (item) return openFound(item, rowOf(item), options);
  if (old) { await take(old, null, options); return true; }
  resuming = null;
  readNext = read;
  return run({ text, voice: job.voice, agreed: "book" });
}
const rowOf = item => $("cards").children[current.found.indexOf(item)];
async function pick(number, job, read) {
  if (asking()) { const way = WAYS[number - 1]; return way ? chooseWay(way[0]) : sorry("which_way", job); }
  const item = onScreen()[number - 1];
  if (!item) return sorry("which", job);
  if (item.away === "link") return sorry("outside", job);
  return openFound(item, rowOf(item), { spoken: job.voice, read: read || readNext });
}
// The planner may shorten a scene, and every detail helps the search, so its words are used only when it added some.
const sceneIn = (text, words) => text.split(/\s+/).every(word => words.includes(word)) ? words : text;

function keepPlace(job) {
  if (isArticle()) { tell(t("always_kept"), [], 3000); return true; }
  if (!held()) return setMode("own").then(() => keepPlace(job));
  const { on, undo: back } = paper.mark();
  setMood("done");
  last = { act: back, when: Date.now(), about: "bookmark" };
  tell(t(on ? "bookmark_on" : "bookmark_off"), [[t("undo"), () => undo().catch(trouble)]], 4000);
  setTimeout(() => setMood("ready"), 1200);
  return true;
}
function remove({ text }, job) {
  const item = text ? all().find(named(text)) : reading() ? open.item : null;
  if (!item) return sorry("which", job);
  if (reading() && open.item.first === item.first) showShelf();
  const back = drop(item);
  last = { act: back, when: Date.now(), about: `took ${item.title} off the shelf`.slice(0, 300) };
  return true;
}
async function help(job) { tell(t("can"), [], 14000); if (job.voice) await speak(t("can")); }

const does = {
  page: inBook(step => movePages(step)),
  chapter: inBook(step => moveChapters(step)),
  speed: step => changeSpeed(amount(step, memory.speed)),
  volume: step => { memory.volume = between(.1, amount(step, memory.volume * 100) / 100, 1); look(); },
  letters: step => changeLetters(amount(step, memory.letters)),
  lights: ({ to }) => { memory.lights = to; look(); },
  night: ({ to }) => changePaper(to ? "night" : "white"),
  language: ({ to }) => { memory.spoken ||= memory.language; return changeLanguage(to); },
  pick: ({ to }, job, read) => pick(to, job, read),
  original: inBook(() => original(true)),
  read: (step, job) => asking() || reading() ? true : sorry("no_book", job),
  again: inBook(() => true),
  stop: () => { if (reading()) pause(); },
  myself: (step, job) => asking() ? chooseWay("own") : reading() ? setMode("own") : sorry("no_book", job),
  find: ({ text }, job) => { resuming = null; return run({ text: sceneIn(text, job.text), voice: job.voice, agreed: "find" }); },
  open: openNamed,
  explain: inBook(({ text }, job) => question(text, job)),
  library: () => showShelf(), finished: () => showShelf(), home: () => goHome(), help: (step, job) => help(job), searches: () => showHistory(), add: () => offer(),
  goback: (step, job) => goBack() || sorry("nothing", job),
  more: (step, job) => onScreen().length ? explore() : current && way.trail.some(one => one.place === "results") ? (goBack(), explore()) : sorry("not_sure", job),
  close: inBook(() => { if (!goBack()) goHome(); }), done: inBook(() => finished()), bookmark: inBook((step, job) => keepPlace(job)), remove,
  mute: () => mute(), sleep: (step, job) => sleep(job), undo: () => undo(),
};

const replies = {
  other: () => goHome(),
  own: ({ book }) => { const item = book && all().find(one => one.own === book.book); return item ? take(item, null) : showShelf(); },
  pick: ({ intent }, job) => pick(intent.item, job),
  question: (found, job, before) => perform([{ do: "explain", text: job.text }], before.reading, job),
  yes: () => { const yes = state.asking?.yes; hush(); return yes?.(); },
  no: (found, job, before) => { const no = state.asking?.no; hush(); no?.(); if (!no && before.reading) listen(); },
};

// Sleep and wake are matched by their words on the server, so they need no model and act at once.
async function called(text, call) {
  cancel();
  log({ when: Date.now(), heard: text, act: "do", kind: call, steps: call });
  if (call === "sleep") return sleep({ voice: true });
  if (aloud.on) return;
  if (reading() || way.here.place !== "home") { tell(t("awake"), [], 5000); return speak(t("awake")); }
  return answer(t("awake"), true, false);
}
// Says goodnight first, because a sleeping app does not lower its voice or answer.
export async function sleep(job) {
  halt();
  tell(t("goodnight"), [], 6000);
  if (job?.voice) await speak(t("goodnight"));
  doze();
}

function askMore(found, job) {
  request = job.request;
  chat = [...job.chat, [found.question, ""]];
  if (document.body.dataset.view !== "home" || onScreen().length) view("home");
  waiting.item = null;
  enter("ask");
  $("said").textContent = job.text;
  choices(found.answers.map(text => [text, () => typed(text)]));
  return answer(found.question, job.voice);
}
async function shows(found, job, turn) {
  request = job.request;
  chat = [];
  if (!found.cards.length && !found.pieces?.length && !found.missing) {
    if (!bare() && !job.chat.length) { tell(t("none")); return job.voice && speak(t("none")); }
    $("said").textContent = job.text;
    $("cards").replaceChildren();
    return answer(t(found.silent ? "sites_silent" : "none"), job.voice);
  }
  if (reading()) view("home");
  if (!$("said").textContent) await heardAs(job.text);
  if (turn < settled) return;
  await results(job.text, job.request, found, job.voice);
  if (readNext && onScreen().length === 1) return pick(1, job, true);
}

async function question(text, job) {
  halt();
  const run = voice.run, id = placeNow().id;
  busy("think");
  setMood("thinking");
  try {
    const got = await send("/api/answer", { page: id, text, language: memory.language });
    if (run !== voice.run) return;
    busy();
    setMood("ready");
    tell([quote(text), make("span", got.text)], [[t("close"), hush]], 0);
    if (job.voice) { await speak(got.text); await nap(1500); }
  } catch (error) { if (run === voice.run) trouble(error); }
  finally { busy(); }
}
export async function explain({ word, sentence, page }, place) {
  place.textContent = "…";
  try { place.textContent = (await send("/api/answer", { page, text: word, sentence, language: memory.language })).text; }
  catch (error) { place.textContent = reason(error); }
}
