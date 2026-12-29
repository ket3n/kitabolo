import { $, SPENT, between, held, isArticle, letterSize, make, memory, nap, own, plainly, reading, remember, send, state, t } from "./base.js";
import * as paper from "./book.js";
import { add as addNote, improve, notesHere, remove as removeNote } from "./notes.js";
import { offer, redraw } from "./adding.js";
import { doze, ignored, mute, silence, toggle, understood } from "./ear.js";
import { showFeatures } from "./features.js";
import { languageName } from "./locale.js";
import { Light } from "./light.js";
import { aloud, busy, confirm, hush, moment, moodNow, reason, setMood, tell, trouble } from "./mood.js";
import { chooseWay, finished, goBack, goHome, listen, moveChapters, movePages, openFound, opening, original, pageHere, pause, placeNow, reached, readOnceOpen, relay, reload, setMode, stopOpening, take, waiting, waitToOpen, toStory } from "./reader.js";
import { explore, itemsOf, onScreen, current, partly, redress, results, showHistory, showResults } from "./results.js";
import { all, drop, showShelf } from "./shelf.js";
import { begin, close, draw as drawTalk, finish, follow, hearing, goOnWith, interrupt, latest, show as showTalk, takeBack, working } from "./talk.js";
import { answer, askWay, choices, heardAs, settleDown } from "./stage.js";
import { numberOf, open, sentenceAt, shown } from "./text.js";
import { remembered } from "./recall.js";
import { backTo, enter, show, way } from "./trail.js";
import { changed, view } from "./view.js";
import { halt, loudness, player, playing, speak, voice } from "./voice.js";

const COMMAND_TIME = 800, SHOW_SEARCH = 700, UNDO_BY_VOICE = 40000, TALK_TIME = 45000, ANSWER_TIME = 6000;
const MOST_CHAT = 8, RECENT = 4, RECENT_TIME = 600000, LONGEST = 600;
const WAYS = [["own", "read_myself"], ["tome", "listen"]];
const asking = () => way.here.place === "ask" ? waiting.item : null;
const clarifying = () => way.here.place === "ask" && !waiting.item;
const bare = () => way.here.place === "home" || clarifying();
const isCommand = found => found.act === "do" && !found.cards && !found.question;
let turns = 0, settled = 0, flight = null, typing = null, resuming = null, talk = null, request = "", readNext = null, busyWith = 0, silent = null;

const cut = text => text.slice(0, LONGEST);
const wasReading = () => aloud.on || Boolean(resuming?.reading);
const lately = () => memory.history.filter(entry => Date.now() - entry.when < RECENT_TIME);
// The conversation itself, without the commands. A search has no answer in words, because its results are on the screen.
const conversation = () => lately().filter(entry => entry.said || entry.looked).slice(-MOST_CHAT).map(({ heard, said }) => [cut(heard), cut(said || "")]);
const recent = () => lately().filter(entry => entry.steps || entry.said).slice(-RECENT)
  .map(({ heard, steps, said, kind }) => `Reader: ${heard} ${said ? `Kitabolo: ${said}` : `Steps: ${steps || kind}`}.`.slice(0, 500));

// What the reader sees, which the server needs to understand words such as "the second one" or "a bit more".
function screen(said) {
  const last = latest(), item = reading() ? open.item : asking(), inside = reading() && open.item;
  return {
    open: item ? cut(`${item.title}, page ${item.at ?? 1} of ${item.of}`) : null,
    cards: asking() ? WAYS.map(([, name]) => t(name)) : onScreen().slice(0, 12).map(one => cut(one.kind === "article" ? `${one.title}, from ${one.by}` : `${one.title}, page ${one.at ?? 1}`)),
    past: remembered(said, (one, n) => `${one.title}: ${one.by}${inside && !n ? ", open now" : ""}`).map(cut),
    aloud: wasReading() || playing(),
    confirming: state.asking?.text ?? null,
    last: last && Date.now() - last.when < UNDO_BY_VOICE ? cut(`${last.steps}, asked with the words: ${last.heard}`).slice(0, 300) : null,
    recent: recent(),
    talk: talk && Date.now() - talk.when < TALK_TIME ? talk.text : null,
    back: backTo() || null,
    search: onScreen().length ? cut(current.request) : null,
    search_kind: onScreen().length ? current.kind : null,
    now: {
      title: item ? cut(item.title) : "", page: inside ? item.at : 0, of: inside ? item.of : 0, language: inside ? shown() : memory.language,
      speed: memory.speed, volume: Math.round(memory.volume * 100), letters: memory.letters, lights: memory.lights, night: memory.paper === "night", paper: memory.day, held: Boolean(inside) && own(),
    },
  };
}

// What the reader said out loud. Speech soon after an unfinished request continues that request.
// It returns once the request has begun, because an answer waits until the ear is free again.
export async function heard(text, joined, language, call, sound) {
  if (call) return void called(text, call).catch(trouble);
  const older = joined && flight ? flight : null, before = older && await Promise.race([older.reply.catch(() => null), nap(COMMAND_TIME)]);
  if (before && isCommand(before)) return void run({ text, voice: true, language, sound });
  if (older) older.replaced = true;
  run({ text: cut(older ? `${older.text} ${text}` : text), older, voice: true, language, sound: older ? null : sound });
}
export function typed(text, agreed) {
  text = text.trim();
  if (!text || typing?.text === text) return;
  const job = typing = { text, voice: false, agreed };
  return run(job).finally(() => { if (typing === job) typing = null; });
}
// Forgets a request that is still running, because the reader has moved on.
export function cancel() { settled = ++turns; flight = resuming = talk = typing = null; interrupt(); calm(); }

const calm = () => { clearTimeout(busyWith); hearing(null); if (moodNow() === "thinking") setMood("ready"); };
const quote = text => make("q", text);

// Writes the request down, once it is clear that it was meant for the app.
const note = job => { hearing(null); return job.entry ??= begin(job.text, job.voice ? "voice" : job.source ?? "typed", job.language || memory.language); };

async function run(job) {
  const turn = ++turns;
  // A language that was chosen stays until the reader begins to speak another one.
  job.tongue ??= job.language && job.language !== (memory.spoken || memory.language) ? job.language : memory.language;
  job.request = job.text;
  job.meant ??= job.voice && !memory.free;
  // A question is about the page that was open when it was asked, even if its answer comes later.
  if (reading() && open.item && !job.about) Object.assign(job, seenNow());
  if (job.voice) flight = job; else settled = turn;
  clearTimeout(busyWith);
  if (!job.voice) note(job);
  else if (!reading()) hearing(job);
  busyWith = setTimeout(() => { if ((flight === job || !job.voice) && moodNow() !== "listening" && !playing()) setMood("thinking"); }, job.voice && reading() ? SHOW_SEARCH : 0);
  job.reply = send("/api/ask", { text: job.request, language: job.tongue, chat: conversation(), taste: memory.taste, voice: job.voice, meant: job.meant, screen: screen(job.text), agreed: job.agreed ?? null });
  let decided;
  waitToOpen(new Promise(go => { decided = go; }));
  try {
    let found = await job.reply;
    if (!isCommand(found)) await silence();
    if (job.replaced || turn < settled) return drawTalk();
    if (found.act === "ignore" && job.older) { job = job.older; found = await job.reply; }
    if (flight === job) flight = null;
    if (found.act === "ignore") { ignored(); return calm(); }
    if (onScreen().length && movesOn(found.steps)) changed();
    decided();
    understood();
    if (job.language) await followLanguage(job, found);
    if (turn < settled) return drawTalk();
    close(true);
    const { kind, sure } = found.intent;
    if (found.intent.taste) learn(job);
    Object.assign(note(job), { act: found.act, kind, sure });
    if (found.act === "reply") { settled = turn; job.entry.said = found.text; finish(job.entry, found.text); return sayBack(found.text, job); }
    if (found.act === "check") return check(found, job);
    settled = turn;
    talk = null;
    await act(found, job, turn);
  } catch (error) {
    if (flight === job) flight = null;
    if (job.replaced || turn < settled) return;
    calm();
    if (!job.voice) $("words").value = job.text;
    const again = () => { hush(); return run({ source: job.source, text: job.text, voice: job.voice, language: job.language, tongue: job.tongue, agreed: job.agreed }).catch(trouble); };
    if (job.entry) finish(job.entry, reason(error), { status: "failed", again: { name: t("retry"), act: again } });
    const over = SPENT.includes(error.code);
    if (over || !job.voice || !playing()) trouble(error, over ? [] : [[t("retry"), again]], over ? 7000 : 0);
  } finally { decided(); if (turn === turns || !flight && !working()) calm(); if (working() && moodNow() === "ready") setMood("thinking"); }
}

// Notes what the reader said about their taste, for choosing books later.
async function learn({ text, language }) {
  try { memory.taste = await send("/api/taste", { text, language: language || memory.language, taste: memory.taste }); } catch { return; }
  remember();
  drawTalk();
}

// The app answers in the language the reader now speaks. An open book stays in the language it is shown in.
let dress = async () => {};
export const onDress = act => { dress = act; };
async function followLanguage({ language, tongue }, found) {
  // A note may be in any language, and says nothing about the one to read in.
  if (found.steps?.some(step => step.do === "note")) return;
  if (memory.spoken !== language) { memory.spoken = language; remember(); }
  if (found.act === "do" && found.steps?.some(step => step.do === "language")) return;
  if (tongue === memory.language || !state.languages.some(([known]) => known === tongue)) return;
  if (reading() && open.item) open.item.shown ||= memory.language;
  if (await dress(tongue) === false) return;
  const replacing = found.question || found.cards?.length || found.pieces?.length || found.missing?.length || found.steps?.some(step => step.do === "find");
  if (onScreen().length && !replacing) redress();
  else if (["shelf", "history"].includes(way.here.place)) show(way.here);
}
export async function changeLanguage(code, replacing = false) {
  const item = reading() ? open.item : null;
  const same = !item && code === memory.language;
  try { if (await dress(code) === false || same) return; } catch (error) { $("language").value = memory.language; throw error; }
  if (item) Object.assign(item, { shown: code }).first === open.item.first && (open.original = false);
  if (reading()) await reload().catch(error => trouble(error, [[t("retry"), () => { hush(); return reload().catch(trouble); }]], 0));
  else if (onScreen().length && !replacing) redress();
  else if (asking()) await askWay(waiting.item, null, false, chooseWay);
  else if (clarifying()) { const text = request; goHome(); await typed(text); }
  else if (way.here.place === "add") redraw();
  else if (["home", "shelf", "history"].includes(way.here.place)) show(way.here);
}

const ASK = { close: "ask_close", home: "ask_home", mute: "ask_mute", remove: "ask_remove", language: "ask_language", done: "ask_done", scene: "ask_find", book: "ask_find", material: "ask_find", mood: "ask_find", unsure: "ask_find", beyond: "ask_beyond" };
function check(found, job) {
  const { kind } = found.intent, was = wasReading(), text = t(ASK[kind] || "ask_do", found.beyond);
  const yes = () => {
    if (!found.steps) return run({ text: job.text, voice: job.voice, entry: job.entry, agreed: kind });
    settled = ++turns;
    resuming = was ? { reading: true } : null;
    goOnWith(job.entry);
    return act({ ...found, act: "do" }, job, turns);
  };
  job.entry.said = text;
  finish(job.entry, text);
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
  if (job) job.sorry = t(name);
  tell(t(name));
  await moment("unsure", () => job?.voice ? speak(t(name)) : nap(900));
  return false;
}

function snapshot() {
  const { language, speed, volume, letters, lights, paper, day, opens } = memory, item = reading() ? open.item : null;
  return { settings: { language, speed, volume, letters, lights, paper, day, opens }, here: way.here, trail: [...way.trail], mode: document.body.dataset.mode, original: open.original, item, place: item && placeNow(), shown: item?.shown, done: item?.done, reading: wasReading() };
}
// Takes back only what that request changed, and keeps whatever the reader has done since.
async function restore(before, after, turned) {
  const settings = Object.keys(before.settings).filter(name => before.settings[name] !== after.settings[name] && memory[name] === after.settings[name]);
  for (const name of settings) memory[name] = before.settings[name];
  const { item } = before, went = after.here !== before.here, back = went && way.here !== before.here, inside = item && reading() && open.item.first === item.first;
  const mode = before.mode !== after.mode, shows = item && (before.shown !== after.shown || before.original !== after.original), done = item && before.done !== after.done;
  if (done) item.done = before.done;
  if (shows) item.shown = before.shown;
  remember();
  if (settings.includes("language")) {
    await dress(memory.language);
    if (!back && onScreen().length) redress();
    else if (!back && ["home", "shelf", "history"].includes(way.here.place)) show(way.here);
  }
  look();
  if (back) {
    halt();
    const gone = ["ask", "add"].includes(before.here.place);
    Object.assign(way, { here: gone ? { place: "home" } : before.here, trail: [...before.trail] });
  }
  if (back && !item) { show(way.here); return true; }
  if (back || inside && (turned || mode || shows)) {
    const place = back || turned ? before.place : placeNow(), listening = back ? before.reading : wasReading();
    halt();
    await opening(item, back || mode ? before.mode : document.body.dataset.mode, { place, quiet: inside, original: back || shows ? before.original : open.original });
    if (back) way.trail = [...before.trail];
    if (listening) listen();
  } else if (settings.includes("letters")) await relay();
  return Boolean(settings.length || back || done || inside && (turned || mode || shows));
}
async function undo(job) {
  const one = latest();
  if (!one || !await takeBack(one)) return sorry("nothing", job);
  tell(t("undone"), [], 2500);
}

// What a step really did, in the reader's words, and the name of the way back.
const pagesSeen = () => $("number").textContent.split(" / ")[0];
const pageOf = place => t("page_n", { page: numberOf(place.id) });
const samePlace = (one, other) => one?.id === other?.id && one?.i === other?.i && one?.offset === other?.offset;
function outcome(step, before, after) {
  const was = before.settings, now = after.settings, back = x => t("talk_back_to", { x }), changed = was[step.do] !== now[step.do];
  switch (step.do) {
    case "page": case "chapter":
      if (!reading()) return [""];
      if (samePlace(before.place, after.place) && !isArticle()) return [t(step.by < 0 ? "first_page" : "last_page")];
      if (isArticle()) return [t(step.by < 0 ? "talk_up" : "talk_down")];
      return [t(pagesSeen().includes("–") ? "talk_on_pages" : "talk_on_page", { x: pagesSeen() }), ...numberOf(before.place.id) === numberOf(after.place.id) ? [t("undo")] : [back(pageOf(before.place))], pageOf(before.place)];
    case "story": return [t(pagesSeen().includes("–") ? "talk_on_pages" : "talk_on_page", { x: pagesSeen() }), ...samePlace(before.place, after.place) ? [] : [back(pageOf(before.place)), pageOf(before.place)]];
    case "speed": return changed ? [t("talk_speed", { x: now.speed }), t("talk_to_speed", { x: was.speed }), t("talk_speed", { x: was.speed })] : [now.speed < 1 ? t("talk_slowest") : t("talk_speed", { x: now.speed })];
    case "volume": return [`${t("volume")} ${Math.round(now.volume * 100)}`];
    case "letters": return now.letters > was.letters ? [t("talk_bigger"), t("talk_smaller"), t("talk_as_before")] : [`${t("letters")} ${now.letters}`];
    case "night": return step.to ? [t("talk_dark"), t("talk_paper_back"), t("talk_paper_was")] : [t("talk_paper_was")];
    case "paper": return [t(`paper_${step.to}`), t("talk_paper_back"), t("talk_paper_was")];
    case "lights": return [`${t("lights")}: ${t(step.to ? "on" : "off")}`];
    case "language": return [languageName(step.to), back(languageName(before.shown || was.language)), languageName(before.shown || was.language)];
    case "original": return [languageName(open.item.language), back(languageName(before.shown || was.language))];
    case "read": case "again": return [t("talk_reading")];
    case "stop": return [t("talk_paused")];
    case "myself": return [t("talk_own")];
    case "library": case "finished": return [t("talk_shelf")];
    case "searches": return [t("talk_searches")];
    case "add": return [t("talk_add")];
    case "home": return [back(t("home"))];
    case "goback": case "close": return [back({ home: t("home"), results: t("results"), shelf: t("shelf"), history: t("searches"), features: t("features") }[way.here.place] ?? way.here.data?.title ?? "")];
    case "open": case "pick": return way.here.data?.title ? [t(way.here.place === "ask" ? "talk_chose" : "talk_opened", { x: way.here.data.title })] : [""];
    case "done": return [t("finished_one")];
    case "help": return [t("talk_helped")];
    case "sleep": return [t("goodnight")];
    case "mute": return [t("ear_off")];
    case "undo": return [t("undone")];
    case "more": return [t("talk_found", { x: onScreen().length })];
    case "yes": return [t("yes")];
    case "no": return [t("talk_stopped")];
    default: return [""];
  }
}
function settle(job, steps, way) {
  const { entry } = job;
  if (entry?.status !== "working") return;
  if (job.sorry) return finish(entry, job.sorry, { status: "unsure" });
  if (!steps.length && !way.did) return finish(entry, t("talk_stopped"), { status: "stopped" });
  const { before, after } = way, told = steps.map(step => outcome(step, before, after)), did = [...new Set(told.map(one => one[0]).filter(Boolean))].join(", ") || t("finished_one");
  const about = [...Object.keys(before.settings).filter(name => before.settings[name] !== after.settings[name]), ...way.turned && !samePlace(before.place, after.place) || before.here !== after.here || before.mode !== after.mode || before.original !== after.original || before.shown !== after.shown ? ["place"] : []];
  if (way.act) about.push("mark");
  const undo = way.lasting && (about.length || before.done !== after.done) ? () => way.act ? way.act() : restore(before, after, way.turned) : null;
  const named = told.length === 1 ? told[0] : [];
  finish(entry, way.did ?? did, { undo, about, name: way.name ?? named[1] ?? t("undo"), then: way.then ?? named[2] ?? "" });
}

const PASSING = ["read", "again", "stop", "help", "explain", "define", "mute", "sleep", "undo", "more"];
const STEADY = ["speed", "volume", "lights", "night", "paper", "mute"];
// These leave a book that is still opening alone.
const QUIET = [...STEADY, "letters", "language", "read"];
const movesOn = steps => !steps?.length || steps.some(step => !QUIET.includes(step.do));
const LEAVES = ["stop", "sleep", "close", "home", "library", "finished", "help", "find", "open", "pick", "undo", "myself", "goback", "searches", "add", "remove"];

async function act(found, job, turn) {
  const { kind } = found.intent, steps = found.steps ?? [], before = snapshot();
  if (kind !== "yes") hush();
  if (steps[0]?.do === "undo") {
    if (await undo(job) !== false) record(job, steps[0]);
    if (steps.length > 1) return act({ ...found, steps: steps.slice(1) }, job, turn);
    return settle(job, steps, { before, after: snapshot() });
  }
  const lasting = found.steps ? steps.some(step => !PASSING.includes(step.do)) : !["question", "no"].includes(kind);
  job.way = { before, lasting, turned: steps.some(step => ["page", "chapter", "story"].includes(step.do)) };
  if (!steps.length || steps.some(step => !STEADY.includes(step.do))) { halt(); resuming = null; }
  calm();
  if (found.question) return askMore(found, job);
  if (found.cards) return shows(found, job, turn);
  let done = [];
  if (found.steps && !steps.length) await sorry("not_sure", job);
  else if (found.steps) done = await perform(steps, before.reading, job);
  else if (replies[kind] && await replies[kind](found, job, before) !== false) {
    const step = { do: { own: "open", other: "home" }[kind] ?? kind, to: kind === "pick" ? found.intent.item : undefined };
    record(job, step);
    done.push(step);
  }
  settle(job, done, { ...job.way, after: snapshot() });
}
const written = ({ do: name, by, to, text, part, last }) => `${name}${by !== undefined ? ` ${by > 0 ? "+" : ""}${by}` : part !== undefined ? ` =${part}%` : last !== undefined ? " =last" : typeof to === "boolean" ? ` ${to ? "on" : "off"}` : to !== undefined ? ` ${typeof to === "string" || name === "pick" ? "" : "="}${to}` : text ? ` ${text}` : ""}`;
function record({ entry }, step) {
  if (entry.status === "working") entry.steps = [entry.steps, written(step)].filter(Boolean).join("; ");
}
// Something that was tapped is carried out at once, without asking the server what it means.
export function tapped(key, text, step) {
  cancel();
  if (onScreen().length && movesOn(step && [step])) changed();
  if (key === "wake") return toggle();
  if (!step) return run({ text, voice: false, source: "tap" });
  const job = { text, voice: false, source: "tap" }, steps = [step];
  settled = ++turns;
  Object.assign(note(job), { act: "do", kind: "tapped" });
  return act({ act: "do", intent: { kind: "tapped" }, steps }, job, turns);
}
// Stops the voice where it is while the reader types. The answer is true if the voice was reading.
export function waitForTyping() {
  if (!aloud.on) return false;
  pause();
  resuming = silent = { reading: true, first: open.item.first, place: placeNow() };
  return true;
}
// Nothing was asked, so the voice goes on, unless the reader has moved or done something else since.
export function typedNothing() {
  const mine = silent;
  silent = null;
  if (!mine || resuming !== mine || !reading() || open.item.first !== mine.first) return;
  resuming = null;
  if (samePlace(mine.place, placeNow())) listen();
}

async function perform(steps, was, job) {
  job.steps = steps.length;
  job.replacing = steps.some(step => step.do === "find");
  if (job.replacing) { job.read = steps.some(step => step.do === "read"); steps = steps.filter(step => step.do !== "read"); }
  const mine = resuming = { reading: was }, halted = steps.some(step => !STEADY.includes(step.do)), read = steps.some(step => step.do === "read");
  let went = true;
  const done = [];
  for (const step of steps) {
    const result = does[step.do] ? await does[step.do](step, job, read) : false, ok = result !== false;
    if (resuming !== mine) {
      // Another request came in between, but the book it waited for did open.
      if (result === true && !job.sorry) { record(job, step); done.push(step); }
      return done;
    }
    if (ok && !job.sorry) { record(job, step); done.push(step); }
    // The reader stays where they are, so a voice that was reading goes on.
    else if (step.do !== "story" || !job.sorry) went = false;
    // What was asked for next was meant for the book that did not open.
    if (!went && ["pick", "open"].includes(step.do)) break;
    if (LEAVES.includes(step.do)) mine.reading = false;
    if (step.do === "read" || step.do === "again") mine.reading = true;
  }
  resuming = null;
  if (went && asking() && read) { await chooseWay("tome"); return done; }
  if ((halted || !aloud.on) && mine.reading && reading() && (went || read) && !aloud.on) listen(steps.length === 1 && steps[0].do === "again");
  return done;
}

const amount = (step, now) => step.to ?? now + step.by;
const inBook = doing => (step, job, read) => reading() ? doing(step, job, read) : sorry("no_book", job);
const sizeLetters = () => $("app").style.setProperty("--letters", `${letterSize()}px`);
addEventListener("resize", sizeLetters);
export function look() {
  const app = $("app");
  app.dataset.paper = memory.paper;
  if (memory.paper !== "night") memory.day = memory.paper;
  app.dataset.follow = memory.follow;
  sizeLetters();
  document.querySelectorAll("#papers button").forEach(el => el.setAttribute("aria-pressed", el.value === memory.paper));
  $("speed").value = memory.speed;
  $("pace").textContent = memory.speed;
  $("follow").value = memory.follow;
  $("opens").value = memory.opens;
  $("rustle").checked = memory.rustle;
  $("always").checked = memory.free;
  player.playbackRate = memory.speed;
  Light.lit(memory.lights);
  loudness();
  remember();
}
export function changeSpeed(to) { memory.speed = Math.round(between(.7, to, 1.3) * 10) / 10; look(); }
export async function changeLetters(to) { memory.letters = between(-3, Math.round(to), 6); look(); await relay(); }
export function changePaper(to) { memory.paper = to; look(); }

const SMALL = ["the", "a", "an", "of", "and", "in"];
const wordsOf = text => plainly(text).split(/\s+/).filter(word => word && !SMALL.includes(word));
// The row whose title is in what was said, or the other way round, if no other row fits as well.
function rowNamed(text) {
  const asked = wordsOf(text), fit = title => {
    const has = wordsOf(title), [few, many] = has.length < asked.length ? [has, asked] : [asked, has];
    return few.length && few.every(word => many.includes(word)) ? few.length / many.length : 0;
  };
  const fits = onScreen().map(({ title, name }, at) => ({ at, fit: Math.max(fit(title), fit(name ?? "")) })).sort((one, other) => other.fit - one.fit);
  return fits[0]?.fit > (fits[1]?.fit ?? 0) ? fits[0].at : -1;
}
const named = text => { const alike = title => title && (plainly(title).includes(plainly(text)) || plainly(text).includes(plainly(title))); return one => alike(one.title) || alike(one.name); };
async function openNamed({ text }, job, read) {
  const index = rowNamed(text);
  if (index >= 0) return pick(index + 1, job, read);
  const old = all().find(named(text));
  if (old) return take(old, null, { spoken: job.voice, read });
  resuming = null;
  return run({ text, voice: job.voice, entry: job.entry, agreed: "book", opens: true, read });
}
async function pick(number, job, read) {
  if (asking()) { const way = WAYS[number - 1]; return way ? chooseWay(way[0]) : sorry("which_way", job); }
  const item = onScreen()[number - 1];
  if (!item) return sorry("which", job);
  if (item.away === "link") return sorry(item.kind === "book" ? "no_copy" : "outside", job);
  read ||= readNext === current;
  readNext = null;
  const opened = () => {
    if (!["failed", "stopped"].includes(job.entry.status)) return;
    goOnWith(job.entry);
    const steps = [{ do: "pick", to: number }, ...read ? [{ do: "read" }] : []];
    for (const step of steps) record(job, step);
    settle(job, steps, { ...job.way, after: snapshot() });
  };
  return openFound(item, $("cards").children[number - 1], { spoken: job.voice, read, opened, failed: error => finish(job.entry, reason(error), { status: "failed" }) });
}
// The planner may shorten a scene, and every detail helps the search, so its words are used only when it added some.
const sceneIn = (text, words) => text.split(/\s+/).every(word => words.includes(word)) ? words : text;

function keepPlace(job) {
  if (isArticle()) { job.way.did = t("always_kept"); tell(t("always_kept"), [], 3000); return true; }
  if (!held()) return setMode("own").then(() => keepPlace(job));
  const { on, undo: back } = paper.mark();
  moment("done", 1200);
  const page = { x: numberOf(paper.place().id) };
  Object.assign(job.way, { act: back, did: t(on ? "talk_marked" : "talk_unmarked", page), name: t(on ? "talk_unmark" : "talk_remark"), then: t(on ? "talk_unmarked" : "talk_marked", page) });
  return true;
}
// The note is kept at once, so that nothing the reader does next can lose it, and Dictate makes its words better a moment later.
async function jot(words, job) {
  if (!words) {
    const asked = job.way.did = job.entry.said = t("note_what");
    await sayBack(asked, job);
    return true;
  }
  const place = placeNow(), note = addNote(words, place);
  if (!note) return sorry("notes_full", job);
  const page = { x: numberOf(place.id) }, line = quote(words);
  if (job.steps === 1 && job.sound) improve(note, job.sound).then(text => { if (line.isConnected) line.textContent = text; });
  moment("done", 1200);
  tell([t("talk_noted", page), line], [], 6000);
  Object.assign(job.way, { act: () => removeNote(note), did: t("talk_noted", page), then: t("talk_unnoted", page) });
  return true;
}
function showNotes(job) {
  if (!notesHere().length) return sorry("no_notes", job);
  if ($("options").hidden) $("aa").click();
  $("notes").scrollIntoView({ block: "nearest" });
  job.way.did = t("notes");
  return true;
}
function remove({ text }, job) {
  const item = text ? all().find(named(text)) : reading() ? open.item : null;
  if (!item) return sorry("which", job);
  const sure = t("ask_delete", { title: item.title }), paused = wasReading();
  if (item.own) finish(job.entry, sure);
  if (item.own) return waitFor(sure, job, () => confirm(sure, () => { const mine = { ...job, entry: null }; note(mine); Object.assign(mine.entry, { steps: "remove" }); mine.way = { before: snapshot(), lasting: true }; takeOff(item, mine); settle(mine, [], { ...mine.way, after: snapshot() }); }, () => { if (paused) listen(); }));
  return takeOff(item, job);
}
function takeOff(item, job) {
  if (reading() && open.item.first === item.first) showShelf();
  const back = drop(item);
  Object.assign(job.way, { act: back, did: t(item.own ? "deleted" : "off_shelf", { title: item.title }), then: t("now_on_shelf", { title: item.title }) });
  return true;
}
async function help(job) { settle(job, [{ do: "help" }], { ...job.way, after: snapshot() }); if (reading()) showTalk("can"); else showFeatures(); if (job.voice) await speak(t("can")); }

// Words that turn out not to be meant for the app do not count as something newer.
const asLongAs = (at = settled) => () => settled === at;

const does = {
  page: inBook(step => movePages(step)),
  chapter: inBook(step => moveChapters(step, asLongAs())),
  story: inBook(async (step, job) => await toStory(asLongAs()) ?? sorry("no_opening", job)),
  speed: step => changeSpeed(amount(step, memory.speed)),
  volume: step => { memory.volume = between(.1, amount(step, memory.volume * 100) / 100, 1); look(); },
  letters: step => changeLetters(amount(step, memory.letters)),
  lights: ({ to }) => { memory.lights = to; look(); },
  night: ({ to }) => changePaper(to ? "night" : memory.day),
  paper: ({ to }) => changePaper(to),
  language: ({ to }, job) => { memory.spoken ||= memory.language; return changeLanguage(to, job.replacing); },
  pick: ({ to }, job, read) => pick(to, job, read),
  note: inBook(({ text }, job) => jot(text, job)), notes: inBook((step, job) => showNotes(job)),
  original: inBook(() => original(true)),
  read: (step, job) => asking() || reading() || readOnceOpen() ? true : sorry("no_book", job),
  again: inBook(() => true),
  stop: () => { if (reading()) pause(); },
  myself: (step, job) => asking() ? chooseWay("own") : reading() ? setMode("own") : sorry("no_book", job),
  find: ({ text }, job) => { resuming = null; return run({ text: sceneIn(text, job.text), voice: job.voice, entry: job.entry, agreed: "find", read: job.read }); },
  open: openNamed,
  explain: inBook(({ text }, job) => question(text, job)),
  define: inBook(({ text }, job) => question(job.text, job, meant(text))),
  library: () => showShelf(), finished: () => showShelf(), home: () => goHome(), help: (step, job) => help(job), searches: () => showHistory(), add: () => offer(),
  goback: (step, job) => goBack() || sorry("nothing", job),
  more: (step, job) => onScreen().length ? explore(job.voice) : current && way.trail.some(one => one.place === "results") ? (goBack(), explore(job.voice)) : sorry("not_sure", job),
  close: inBook(() => { if (!goBack()) goHome(); }), done: inBook(() => finished()), bookmark: inBook((step, job) => keepPlace(job)), remove,
  mute: () => mute(), sleep: (step, job) => sleep(job), undo: (step, job) => undo(job),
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
  if (onScreen().length) changed();
  const entry = begin(text, "voice", memory.spoken || memory.language);
  Object.assign(entry, { act: "do", kind: call, steps: call });
  finish(entry, t(call !== "sleep" ? "awake" : memory.free ? "goodnight" : "talk_stopped"));
  close(true);
  if (call === "sleep") return sleep({ voice: true });
  if (aloud.on) return;
  if (reading() || way.here.place !== "home") { tell(t("awake"), [], 5000); return speak(t("awake")); }
  return answer(t("awake"), true, false);
}
// Says goodnight first, because a sleeping app does not lower its voice or answer.
export async function sleep(job) {
  halt();
  if (!memory.free) { doze(); return tell(t("talk_stopped"), [], 3000); }
  tell(t("goodnight"), [], 6000);
  if (job?.voice) await speak(t("goodnight"));
  doze();
}

function askMore(found, job) {
  finish(job.entry, found.question);
  job.entry.said = found.question;
  request = job.request;
  talk = { when: Date.now(), text: cut(`Reader: ${job.text} Kitabolo: ${found.question}`) };
  if (document.body.dataset.view !== "home" || onScreen().length) view("home");
  waiting.item = null;
  enter("ask");
  $("said").textContent = job.text;
  choices(found.answers.map(text => [text, () => typed(text)]));
  return answer(found.question, job.voice);
}
// The order in which itemsOf puts them.
const LISTS = ["cards", "missing", "pieces"];
async function shows(found, job, turn) {
  request = job.request = found.asked ?? found.wish ?? job.request;
  job.entry.looked = true;
  const { asked_for: wanted } = found, all = itemsOf(found), reads = Boolean(job.read || found.read || wanted?.read);
  const first = wanted && found[wanted.list]?.[wanted.at] && all[wanted.at + LISTS.slice(0, LISTS.indexOf(wanted.list)).reduce((sum, list) => sum + (found[list]?.length ?? 0), 0)];
  const items = first ? [first, ...all.filter(item => item !== first)] : all;
  if (!items.length) {
    const nothing = [t(found.silent ? "sites_silent" : "none"), partly(found)].filter(Boolean).join(" ");
    finish(job.entry, nothing, { status: "unsure" });
    if (!bare()) { tell(nothing, [], 9000); return job.voice && speak(nothing); }
    $("said").textContent = job.text;
    $("cards").replaceChildren();
    return answer(nothing, job.voice);
  }
  if (reading()) view("home");
  if (!$("said").textContent) await heardAs(job.text);
  if (turn < settled) return;
  const before = job.way.before, words = found.asked && current ? cut(`${current.words}, ${job.text}`) : job.text, opens = found.exact !== false && (first || items[0].kind === "book") && items[0].away !== "link" && Boolean(first && (wanted.open || wanted.read || job.opens) || !wanted && reads && items.length === 1), sold = first?.away === "link" ? first.title : undefined;
  // Someone may be speaking just now. Only words that turn out to be a request take the place of this.
  const told = async text => { await silence(); if (flight) { await flight.reply.catch(() => null); await nap(60); } if (turn < settled || current !== search) return false; job.entry.said = cut(text); talk = { when: Date.now(), text: cut(`Reader: ${job.text} Kitabolo: ${text}`) }; job.entry.full = text; drawTalk(); return true; };
  const shown = results(words, job.request, found, { items, spoken: job.voice, opens, named: Boolean(first), reads, sold, told }), search = current, after = snapshot();
  readNext = reads && !wanted && items.length > 1 ? search : null;
  record(job, { do: "find", text: request });
  finish(job.entry, t("talk_found", { x: search.found.length }), { full: $("main").textContent || t("found"), about: ["place"], undo: () => restore(before, { ...after, settings: before.settings }, false), name: t("undo"), again: { name: t("talk_again"), act: () => showResults(search) } });
  await shown;
  if (opens && turn >= settled && current === search && onScreen().length) return pick(1, job, reads);
}

// The word on the open page that was most likely said, with the sentence around it.
const beginning = (one, other) => { let n = 0; while (n < one.length && one[n] === other[n]) n++; return n; };
function meant(said) {
  const seen = pageHere(), asked = plainly(said).trim(), wanted = asked.split(" "), found = [...seen.matchAll(/[\p{L}\p{M}\p{N}’'-]+/gu)];
  let best = null;
  for (let n = 0; n + wanted.length <= found.length; n++) {
    const end = found[n + wanted.length - 1], from = found[n].index, to = end.index + end[0].length, words = plainly(seen.slice(from, to)).trim();
    const same = words === asked ? 1 : beginning(words, asked) / Math.max(words.length, asked.length);
    if (same > (best?.same ?? .6)) best = { same, from, to };
  }
  if (!best) return { word: said, sentence: "" };
  const around = sentenceAt(seen, best.from, best.to);
  return { word: seen.slice(best.from, best.to), sentence: seen.slice(around.from, around.to) };
}
// The page a question is about, and how far the reader has come on it, so that nothing later is given away.
function seenNow() {
  const upto = reached();
  return { about: upto?.id ?? placeNow().id, upto: upto && { page: upto.id, i: upto.i, share: upto.share } };
}
async function question(text, job, about = null) {
  if (!job.about) Object.assign(job, seenNow());
  halt();
  const spoken = voice.run, id = job.about, waits = job.waits || job.way.before.reading, goOn = waits ? [[t("talk_goon"), () => { hush(); return listen(); }]] : [];
  const stopped = () => job.entry.status === "stopped";
  busy();
  setMood("thinking");
  try {
    const got = await send("/api/answer", { page: id, text: about?.word ?? text, upto: job.upto, ...about ? { sentence: about.sentence } : { chat: conversation() }, language: memory.language });
    if (stopped() || spoken !== voice.run) return;
    busy();
    setMood("ready");
    job.entry.said = cut(got.text);
    if (!about) talk = { when: Date.now(), text: cut(`Reader: ${job.text} Kitabolo: ${got.text}`) };
    finish(job.entry, about ? t("talk_explained", { x: about.word }) : got.text, { full: got.text });
    if (resuming) resuming.reading = false;
    tell([quote(about?.word ?? text), make("span", got.text)], [...goOn, [t("close"), hush]], 0);
    if (job.voice) { await speak(got.text); await nap(1500); }
  } catch (error) {
    if (stopped()) return;
    job.sorry = reason(error);
    if (resuming) resuming.reading = false;
    if (spoken !== voice.run) return;
    const again = () => { hush(); return run({ source: job.source, text: job.text, voice: job.voice, language: job.language, about: job.about, upto: job.upto, waits }).catch(trouble); };
    trouble(error, [...SPENT.includes(error.code) ? [] : [[t("retry"), again]], ...goOn], 0);
  }
  finally { busy(); }
}
export async function explain({ word, sentence, page }, place) {
  place.textContent = "…";
  try { place.textContent = (await send("/api/answer", { page, text: word, sentence, upto: seenNow().upto, language: memory.language })).text; }
  catch (error) { place.textContent = reason(error); }
}
follow((...given) => Promise.resolve(tapped(...given)).catch(trouble), () => { halt(); setMood("ready"); }, () => listen(), pageHere, () => { cancel(); stopOpening(); hush(); });
