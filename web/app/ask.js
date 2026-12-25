import { $, button, get, history, log, make, memory, mine, mood, nap, remember, saveHistory, send, state, t, tabNow } from "./base.js";
import { halt, loudness, playing, speak, voice } from "./voice.js";
import { doze, earState, ignored, mute, silence, understood } from "./ear.js";
import { firstId, goPage, openTab, showPage, shown, shutTab, turnBy } from "./page.js";
import { finish, listen, question, speed } from "./reading.js";
import { openPast, showLibrary } from "./library.js";
import { confirm, line, minutes, notice, quiet, status, tell, view } from "./screen.js";
import { dress, home, letters, look, offers, original, showEar, showHelp } from "./home.js";

const COMMAND_TIME = 800, SHOW_SEARCH = 700, UNDO_TIME = 7000, UNDO_BY_VOICE = 40000, TALK_TIME = 45000, ANSWER_TIME = 6000;
const isCommand = found => found.act === "do" && !found.cards && !found.question;
let turns = 0, settled = 0, flight = null, last = null, typing = "", searching = false, resuming = null, talk = null, readNext = false;

/// Whether a book is being read aloud, or will be again once the app has finished speaking.
const wasReading = () => voice.reading || Boolean(resuming?.reading);
const working = () => state.view === "work" && state.page;

const RECENT = 4, RECENT_TIME = 600000;
const recent = () => history.slice(-RECENT).filter(entry => Date.now() - entry.when < RECENT_TIME)
  .map(({ heard, steps, said, kind }) => `Reader: ${heard} ${said ? `Kitabolo: ${said}` : `Steps: ${steps || kind}`}.`.slice(0, 500));

function screen() {
  return {
    open: working() ? `${state.page.title}, page ${state.page.number} of ${state.page.of}` : null,
    cards: state.cards.map(card => card.url ? `${card.name}, from ${card.from}` : `${card.title}, page ${card.number}`),
    past: memory.past.slice(0, 10).map(book => `${book.title}: ${book.wish}${memory.tabs.some(tab => tab.title === book.title) ? ", open now" : ""}`.slice(0, 300)),
    aloud: wasReading() || playing(),
    confirming: state.asking?.text ?? null,
    last: last && Date.now() - last.when < UNDO_BY_VOICE ? last.about : null,
    recent: recent(),
    now: {
      title: working() ? state.page.title : "", page: working() ? state.page.number : 0, of: working() ? state.page.of : 0, language: working() ? shown() : memory.language,
      speed: memory.speed, volume: Math.round(memory.volume * 100), letters: memory.size, lights: memory.lights, night: memory.night,
    },
    talk: talk && Date.now() - talk.when < TALK_TIME ? talk.text : null,
  };
}

/// What the reader said out loud. Speech soon after an unfinished request continues that request.
export async function heard(text, joined, language, call) {
  if (call) return called(text, call);
  const older = joined && flight ? flight : null;
  const first = older && await Promise.race([older.reply.catch(() => null), nap(COMMAND_TIME)]);
  if (first && isCommand(first)) { run({ text, voice: true, language }); return; }
  if (older) older.replaced = true;
  run({ text: older ? `${older.text} ${text}` : text, older, voice: true, language });
}

export function typed(text, agreed) {
  text = text.trim();
  if (!text || typing === text) return;
  halt();
  typing = text;
  run({ text, voice: false, agreed }).finally(() => { typing = ""; });
}

/// Forgets a search that is still running, because the reader has moved on.
export function cancel() { settled = ++turns; flight = resuming = talk = null; }

async function run(job) {
  const turn = ++turns;
  const chatting = state.view === "home" && state.chat.at(-1)?.[1] === "";
  job.chat = chatting ? [...state.chat.slice(0, -1), [state.chat.at(-1)[0], job.text]] : [];
  job.request = chatting ? state.request : job.text;
  if (job.voice) flight = job;
  if (!playing()) mood("thinking");
  if (!job.voice) { settled = turn; working() ? tell(`“${job.text}”`) : status(t("think")); }
  else setTimeout(() => { if (flight === job && !working()) { searching = true; status(t("think")); } }, SHOW_SEARCH);
  job.reply = send("/api/ask", { text: job.request, language: job.language || memory.language, chat: job.chat, voice: job.voice, screen: screen(), agreed: job.agreed ?? null });
  try {
    let found = await job.reply;
    if (!isCommand(found)) await silence();
    if (job.replaced || turn < settled) return;
    if (found.act === "ignore" && job.older) {
      job = job.older;
      found = await job.reply;
    }
    if (flight === job) flight = null;
    if (found.act === "ignore") { ignored(); return calm(); }
    understood();
    if (job.language) await follow(job.language);
    const { kind, sure } = found.intent;
    const entry = { when: Date.now(), heard: job.text, voice: job.voice, act: found.act, kind, sure, steps: found.wrote || `${NAMES[kind] ?? kind} ${job.text}` };
    if (found.act === "reply") { settled = turn; log({ ...entry, said: found.text }); return askBack(found.text, job, () => tell(found.text, [], 9000)); }
    if (found.act === "check") return check(found, job, entry);
    settled = turn;
    talk = null;
    if (found.wrote !== "undo") log(entry);
    await act(found, job, turn);
    if (turn === turns) Object.assign(entry, working() ? { book: state.page.title, page: state.page.number } : {});
    saveHistory();
  } catch (error) {
    if (flight === job) flight = null;
    if (job.replaced || turn < settled) return;
    calm();
    if (error.code === "used" || !job.voice || !playing()) trouble(error);
  }
}
/// The app answers in the language the reader now speaks. Open books stay in the language they are shown in.
async function follow(code) {
  if (memory.spoken !== code) { memory.spoken = code; remember(); }
  if (code === memory.language || !state.languages.some(([known]) => known === code)) return;
  for (const tab of memory.tabs) tab.language ||= memory.language;
  await dress(code);
  if (state.view === "home" && !state.chat.length) home();
}

function calm() {
  mood(playing() ? "speaking" : "ready");
  if (!searching) return;
  searching = false;
  state.view === "home" ? showEar(earState()) : status("");
}
export const trouble = error => notice(error.message);

const ASK = { close: "ask_close", home: "ask_home", mute: "ask_mute", language: "ask_language", done: "ask_done", scene: "ask_find", book: "ask_find", mood: "ask_find", unsure: "ask_find" };
function check(found, job, entry) {
  const { kind } = found.intent, reading = wasReading();
  const yes = () => {
    if (!found.steps) return run({ text: job.text, voice: job.voice, agreed: kind });
    settled = ++turns;
    resuming = reading ? { reading } : null;
    log({ ...entry, when: Date.now(), act: "do" });
    return act({ ...found, act: "do" }, job, turns);
  };
  const text = t(ASK[kind] || "ask_do");
  log({ ...entry, steps: "", said: text });
  askBack(text, job, () => confirm(text, yes));
}

/// Shows and says a question or reply, waits for an answer, and then goes on reading if nobody gives one.
async function askBack(text, job, show) {
  const paused = wasReading() ? { reading: true } : null;
  if (job.voice) halt();
  calm();
  resuming = job.voice ? paused : null;
  talk = { when: Date.now(), text: `Reader: ${job.text} Kitabolo: ${text}`.slice(0, 600) };
  show();
  if (!job.voice) return;
  await speak(text);
  if (talk) talk.when = Date.now();
  await nap(ANSWER_TIME);
  await silence();
  if (paused && resuming === paused) { resuming = null; quiet(); listen(); }
}

/// Tells the reader that something could not be done, aloud if they asked aloud.
async function sorry(name) {
  tell(t(name), [], 5000);
  if (state.aloud) await speak(t(name));
  return false;
}

function snapshot() {
  const { tabs, on, past, places, language, speed, volume, size, lights, night } = memory;
  const kept = structuredClone({ memory: { tabs, on, past, places, language, speed, volume, size, lights, night }, mine });
  return { ...kept, view: state.view, original: state.original, cards: state.shown, request: state.request, reading: wasReading() };
}

async function restore(before) {
  halt();
  const language = before.memory.language !== memory.language;
  Object.assign(memory, before.memory);
  mine.splice(0, mine.length, ...before.mine);
  Object.assign(state, { original: before.original, request: before.request });
  remember();
  if (language) await dress(memory.language);
  look();
  if (before.view === "work" && memory.tabs.length) await showPage(-1);
  else if (before.view === "cards" && before.cards) showCards(before.cards, false);
  else if (before.view === "library") await showLibrary();
  else home();
}

export async function undo() {
  if (!last) return sorry("nothing");
  const { before } = last;
  last = null;
  log({ when: Date.now(), heard: t("undo"), act: "do", kind: "undo", steps: "undo" });
  await restore(before);
  tell(t("undone"), [], 4000);
  if (before.reading) listen();
}

const PASSING = ["read", "again", "stop", "help", "explain", "mute", "sleep", "undo"];
const STEADY = ["speed", "volume", "lights", "night", "mute"];
const NAMES = { scene: "find", book: "find", mood: "find", unsure: "find", question: "explain" };
const LEAVES = ["stop", "sleep", "close", "home", "library", "finished", "help", "find", "open", "pick", "undo"];

async function act(found, job, turn) {
  const { kind } = found.intent, steps = found.steps ?? [], before = snapshot();
  state.aloud = job.voice;
  searching = false;
  if ($("help").open) $("help").close();
  if (kind !== "yes") quiet();
  if (steps[0]?.do === "undo") {
    await undo();
    if (steps.length === 1) return;
    return act({ ...found, steps: steps.slice(1) }, job, turn);
  }
  const lasting = found.cards || found.question || (found.steps ? steps.some(step => !PASSING.includes(step.do)) : !["question", "no"].includes(kind));
  if (lasting) last = { before, when: Date.now(), about: `${found.wrote || kind}, asked with the words: ${job.text}`.slice(0, 300) };
  if (!steps.length || steps.some(step => !STEADY.includes(step.do))) { halt(); resuming = null; }
  mood(playing() ? "speaking" : "ready");
  if ((found.question || found.cards) && !job.agreed) readNext = false;
  if (found.question) return talkMore(found, job);
  if (found.cards) return results(found, job, turn);
  if (!found.steps) return replies[kind]?.(found, job, before);
  if (!steps.length) return sorry("not_sure");
  const heard = `${t("heard")}: “${job.text}”`;
  const doing = perform(steps, before.reading, job);
  if (job.voice && lasting) tell(heard, [[t("undo"), undo]], UNDO_TIME);
  if (!await doing && $("told").textContent === heard) quiet();
}

/// Carries out the steps in order, then goes on reading aloud if it was reading and nothing ended that.
async function perform(steps, reading, job) {
  if (steps.some(step => step.do === "find")) {
    readNext = steps.some(step => step.do === "read");
    steps = steps.filter(step => step.do !== "read");
  }
  const mine = resuming = { reading }, halted = steps.some(step => !STEADY.includes(step.do));
  let went = true;
  for (const step of steps) {
    if (await does[step.do](step, job) === false) went = false;
    if (resuming !== mine) return went;
    if (LEAVES.includes(step.do)) reading = false;
    if (step.do === "read" || step.do === "again") reading = true;
    mine.reading = reading;
  }
  resuming = null;
  const stuck = !went && state.page?.number === state.page?.of;
  if ((halted || !voice.reading) && reading && working() && !stuck) listen(steps.at(-1).do === "again" && steps.length === 1);
  return went;
}

const inBook = act => (...given) => working() ? act(...given) : sorry("no_book");
const between = (low, value, high) => Math.min(high, Math.max(low, value));
const amount = (step, now) => step.to ?? now + step.by;

async function walk(ways) {
  let place = null;
  for (const way of ways) {
    const at = place ? place.scene : tabNow().place;
    place = await get(`/api/page/${place?.id ?? state.page.id}/go/${way}${Number.isInteger(at) ? `?scene=${at}` : ""}`);
    if (!place) return sorry("no_chapter");
  }
  return place ? goPage(place.id - firstId() + 1, place.scene, undefined, place.scene) : false;
}
const MOST_CHAPTERS = 100;
const times = (way, count) => Array(between(0, Math.round(count), MOST_CHAPTERS)).fill(way);

async function movePages({ by, to, part, last }) {
  const { number, of } = state.page;
  if (Math.abs(by) === 1) return await turnBy(by) !== false || sorry(by > 0 ? "last_page" : "first_page");
  if (by > 0 && number === of) return sorry("last_page");
  const goal = Math.round(by ? between(1, number + by, of) : part !== undefined ? between(1, of * part / 100, of) : to ?? between(1, of - last, of));
  return goal === number || (await goPage(goal) !== false || sorry("no_page"));
}

async function openNamed({ text }, job) {
  const flat = name => ` ${(name.toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu) ?? []).join(" ")} `;
  const like = title => title && (flat(title).includes(flat(text)) || flat(text).includes(flat(title)));
  const card = state.cards.find(card => like(card.title) || like(card.name));
  if (card) return openCard(card);
  const book = memory.past.find(book => like(book.title)) ?? (await get("/api/library").catch(() => [])).find(book => like(book.title));
  if (book) return openPast(book);
  resuming = null;
  return run({ text, voice: job.voice, agreed: "book" });
}

const pick = number => state.cards[number - 1] ? openCard(state.cards[number - 1]) : sorry("which");

/// The planner may shorten a scene, and every detail helps the search, so its words are used only when it added some.
const sceneIn = (text, said) => text.split(/\s+/).every(word => said.includes(word)) ? said : text;

const does = {
  page: inBook(movePages),
  chapter: inBook(({ by, to }) => walk(to !== undefined ? ["start", ...times("next", to - 1)] : times(by < 0 ? "back" : "next", Math.abs(by)))),
  speed: step => speed(amount(step, memory.speed)),
  volume: step => volume(amount(step, memory.volume * 100) / 100),
  letters: step => letters(amount(step, memory.size) - memory.size),
  lights: ({ to }) => { memory.lights = to; look(); },
  night: ({ to }) => { memory.night = to; look(); },
  language: ({ to }) => { memory.spoken ||= memory.language; return change(to); },
  pick: ({ to }) => pick(to), original: inBook(() => original()), read: inBook(() => true), again: inBook(() => true), stop: () => true,
  find: ({ text }, job) => { resuming = null; return run({ text: sceneIn(text, job.text), voice: job.voice, agreed: "find" }); },
  open: openNamed,
  explain: inBook(({ text }) => question(text)),
  library: () => showLibrary(), finished: () => showLibrary("", "finished"), home: () => home(), help: () => { showHelp(); return state.aloud ? speak(t("can")) : true; },
  close: inBook(() => shutTab(memory.on, home)), done: inBook(() => finish()), mute: () => mute(), sleep: () => sleep(), undo: () => undo(),
};

const replies = {
  other: () => home(),
  own: ({ book }) => book ? openPast(book) : showLibrary(),
  pick: ({ intent }) => pick(intent.item),
  question: (found, job, before) => perform([{ do: "explain", text: job.text }], before.reading, job),
  yes: () => { const yes = state.asking?.yes; quiet(); yes?.(); },
  no: (found, job, before) => { if (state.view === "cards") home(); else if (before.reading) listen(); },
};

/// Sleep and wake are matched by their words on the server, so they need no model and act at once.
function called(text, call) {
  cancel();
  state.aloud = true;
  log({ when: Date.now(), heard: text, act: "do", kind: call, steps: call });
  if (call === "sleep") sleep();
  else if (!voice.reading) { tell(t("awake"), [], 5000); speak(t("awake")); }
}

/// Says goodnight first, because a sleeping app does not lower its voice or answer.
async function sleep() {
  halt();
  doze();
  tell(t("goodnight"), [], 6000);
  if (state.aloud) await speak(t("goodnight"));
}

function volume(value) {
  memory.volume = between(.1, value, 1);
  $("volume").value = memory.volume;
  loudness();
  remember();
}

export async function change(code) {
  const place = state.view;
  halt();
  memory.tabs.forEach(tab => { tab.at = 0; tab.language ||= memory.language; });
  if (place === "work") tabNow().language = code;
  await dress(code);
  if (place === "work") return showPage(0);
  if (place === "library") return showLibrary();
  if (place === "cards" && state.shown) return showCards(state.shown, false);
  return home();
}

function talkMore(found, job) {
  Object.assign(state, { request: job.request, chat: [...job.chat, [found.question, ""]] });
  view("home");
  $("resume").hidden = true;
  $("greet").textContent = found.question;
  $("wish").value = "";
  status("");
  $("examples").hidden = true;
  offers(found.answers.map(text => [text, () => typed(text)]));
  if (state.aloud) speak(found.question);
}

async function results(found, job, turn) {
  Object.assign(state, { request: job.request, chat: job.chat });
  const { missing } = found, list = [...found.cards, ...(found.pieces ?? [])], how = { heard: job.voice ? voice.heardIn : 0, ...found.ms };
  if (!list.length && !missing) {
    home();
    $("wish").value = state.request;
    status(t("none"));
    return state.aloud && speak(t("none"));
  }
  if (!list.length && missing.add) return bringBook(found, job, turn);
  const wanted = missing && !missing.add && found.intent.kind === "book" && !found.pieces?.length;
  const name = !list.length || wanted ? "elsewhere" : !found.exact ? "near" : list.length === 1 ? "one" : "found";
  showCards({ list, name, missing, found, job, how }, state.aloud);
}

async function bringBook(found, job, turn) {
  const { missing } = found;
  showCards({ list: [], name: "getting", missing, found, job, how: null }, state.aloud);
  mood("thinking");
  const more = await send("/api/bring", { id: missing.add, text: state.request, language: memory.language, wanted: found.intent.kind, plan: found.plan }).catch(() => null);
  if (turn < settled || state.view !== "cards") return;
  mood("ready");
  if (!more) return showCards({ list: [], name: "elsewhere", missing: { ...missing, add: null }, how: null }, state.aloud);
  if (!more.cards.length) return results({ cards: [], missing: null, ms: {} }, job, turn);
  showCards({ list: more.cards, name: more.exact ? "found" : "near", missing: null, how: { ...found.ms, find: found.ms.find + more.ms.all } }, state.aloud);
}

export async function openCard(card) {
  if (card.url && !card.site) return sorry("outside");
  const read = readNext;
  readNext = false;
  if (card.site) {
    const { site, language, title, name } = card, turn = turns;
    mood("thinking");
    status(t("think"));
    const page = await send("/api/article", { site, language, title }).catch(() => null);
    if (turn !== turns || state.view !== "cards") return;
    if (!page) { status(""); return sorry("unread"); }
    card = { id: page.id, scene: null, title: name };
  }
  const opened = await openTab({ id: card.id, scene: card.scene, wish: state.request, title: card.title });
  if (opened && read) listen();
  return opened;
}

function pieceOf(piece) {
  const spine = make("span", "", "spine"), inside = make("span", "", "inside");
  spine.append(make("strong", piece.name), make("small", piece.name === piece.title ? piece.from : `${piece.title}, ${piece.from}`));
  inside.append(line(piece.about), line(t(piece.site ? "open" : "visit"), "go"));
  const box = piece.site
    ? button("", () => { cancel(); last = null; openCard(piece); }, "find")
    : Object.assign(make("a", "", "find"), { href: piece.url, target: "_blank", rel: "noreferrer" });
  box.append(spine, inside);
  return box;
}

function cardOf(card) {
  if (card.url) return pieceOf(card);
  const box = button("", () => { cancel(); last = null; openCard(card); }, "find"), spine = make("span", "", "spine"), inside = make("span", "", "inside");
  spine.append(make("strong", card.title), make("small", card.author), make("small", `${card.number} / ${card.of}, ${minutes(card)}`));
  const before = card.parts.slice(0, card.part).flat().length, taste = line(card.parts.flat()[card.scene], "taste waiting");
  if (card.why) inside.append(line(card.why));
  inside.append(taste, line(t("open"), "go"));
  box.append(spine, inside);
  get(`/api/page/${card.id}/part/${card.part}?language=${memory.language}`)
    .then(lines => { taste.textContent = lines[card.scene - before]; }, () => {})
    .finally(() => taste.classList.remove("waiting"));
  return box;
}

function missingBox({ missing, list, found, job }) {
  const box = make("div", "", "find"), spine = make("span", "", "spine"), inside = make("div", "", "inside");
  spine.append(make("strong", missing.title), make("small", missing.author));
  if (missing.add && list.length) inside.append(button(t("open"), () => bringBook({ ...found, cards: [] }, job, settled = ++turns), "go"));
  else if (missing.add) inside.append(line(t("getting")));
  else {
    const about = encodeURIComponent(`${missing.title} ${missing.author}`);
    for (const [name, url] of [["Open Library", `https://openlibrary.org/search?q=${about}`], ["Google Books", `https://www.google.com/search?tbm=bks&q=${about}`]]) {
      inside.append(Object.assign(make("a", name), { href: url, target: "_blank", rel: "noreferrer" }));
    }
  }
  box.append(spine, inside);
  return box;
}

function howFound(how) {
  const box = make("details", "", "how"), list = make("ol"), seconds = ms => `${(ms / 1000).toFixed(1)} s`;
  const steps = [["step_hear", how.heard, "Saaras v4"], ["step_want", how.understand, "Sarvam Prism"], ["step_find", how.find, "Sarvam-105B"]];
  for (const [name, time, model] of steps) if (time) {
    const step = make("li");
    step.append(line(t(name)), make("small", `${model}, ${seconds(time)}`));
    list.append(step);
  }
  box.append(make("summary", t("how")), list);
  return box;
}

function showCards(found, aloud) {
  const { list, name, missing, how } = found, books = list.map(cardOf);
  if (missing) books[name === "elsewhere" ? "unshift" : "push"](missingBox(found));
  if (name !== "getting") books.push(button(t("other"), () => { home(); $("wish").value = state.request; $("wish").focus(); }, "none"));
  if (how) books.push(howFound(how));
  $("greet").textContent = t(name);
  $("wish").value = state.request;
  status("");
  $("finds").replaceChildren(...books);
  view("cards");
  Object.assign(state, { cards: list, shown: found });
  if (list.length === 1) state.asking = { text: t("one"), yes: () => openCard(list[0]) };
  if (aloud) speak(t(name));
}

