import { $, button, get, make, memory, mine, mood, nap, remember, send, state, t } from "./base.js";
import { halt, loudness, playing, speak, voice } from "./voice.js";
import { earState, ignored, mute, silence, understood } from "./ear.js";
import { firstId, goPage, openTab, showPage, shutTab, turnBy } from "./page.js";
import { finish, listen, question, speed } from "./reading.js";
import { openPast, showLibrary } from "./library.js";
import { confirm, line, minutes, notice, quiet, status, tell, view } from "./screen.js";
import { dress, home, letters, look, offers, original, showEar, showHelp } from "./home.js";

const COMMAND_TIME = 400, SHOW_SEARCH = 700, UNDO_TIME = 7000, UNDO_BY_VOICE = 40000;
const isCommand = found => found.act === "do" && !found.cards && !found.question;
let turns = 0, settled = 0, flight = null, last = null, typing = "", searching = false, resuming = null;

const working = () => state.view === "work" && state.page;

function screen() {
  return {
    open: working() ? `${state.page.title}, page ${state.page.number} of ${state.page.of}` : null,
    cards: state.cards.map(card => `${card.title}, page ${card.number}`),
    past: memory.past.slice(0, 10).map(book => `${book.title}: ${book.wish}${memory.tabs.some(tab => tab.title === book.title) ? ", open now" : ""}`.slice(0, 300)),
    aloud: voice.reading || playing() || Boolean(resuming),
    confirming: state.asking?.text ?? null,
    last: last && Date.now() - last.when < UNDO_BY_VOICE ? last.about : null,
  };
}

/// What the reader said out loud. Speech soon after an unfinished request continues that request.
export async function heard(text, joined) {
  const older = joined && flight ? flight : null;
  const first = older && await Promise.race([older.reply.catch(() => null), nap(COMMAND_TIME)]);
  if (first && isCommand(first)) return run({ text, voice: true });
  if (older) older.replaced = true;
  run({ text: older ? `${older.text} ${text}` : text, older, voice: true });
}

export function typed(text, agreed) {
  text = text.trim();
  if (!text || typing === text) return;
  halt();
  typing = text;
  run({ text, voice: false, agreed }).finally(() => { typing = ""; });
}

/// Forgets a search that is still running, because the reader has moved on.
export function cancel() { settled = ++turns; flight = null; }

async function run(job) {
  const turn = ++turns;
  const chatting = state.view === "home" && state.chat.at(-1)?.[1] === "";
  job.chat = chatting ? [...state.chat.slice(0, -1), [state.chat.at(-1)[0], job.text]] : [];
  job.request = chatting ? state.request : job.text;
  if (job.voice) flight = job;
  if (!playing()) mood("thinking");
  if (!job.voice) { settled = turn; working() ? tell(`“${job.text}”`) : status(t("think")); }
  else setTimeout(() => { if (flight === job && !working()) { searching = true; status(t("think")); } }, SHOW_SEARCH);
  job.reply = send("/api/ask", { text: job.request, language: memory.language, chat: job.chat, voice: job.voice, screen: screen(), agreed: job.agreed ?? null });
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
    if (found.act === "check") { calm(); return check(found, job); }
    settled = turn;
    await act(found, job, turn);
  } catch (error) {
    if (flight === job) flight = null;
    if (job.replaced || turn < settled) return;
    calm();
    if (error.code === "used" || !job.voice || !playing()) trouble(error);
  }
}
function calm() {
  mood(playing() ? "speaking" : "ready");
  if (!searching) return;
  searching = false;
  state.view === "home" ? showEar(earState()) : status("");
}
export const trouble = error => notice(error.message);

const ASK = { close: "ask_close", home: "ask_home", mute: "ask_mute", language: "ask_language", done: "ask_done", scene: "ask_find", book: "ask_find", mood: "ask_find", unsure: "ask_find" };
function check(found, job) {
  const { kind } = found.intent;
  const yes = kind in ASK && ASK[kind] === "ask_find" ? () => typed(job.text, kind) : () => act({ ...found, act: "do" }, job, turns);
  confirm(t(ASK[kind] || "ask_do"), yes);
}

function snapshot() {
  const { tabs, on, past, places, language, speed, volume, size, lights, night } = memory;
  const kept = structuredClone({ memory: { tabs, on, past, places, language, speed, volume, size, lights, night }, mine });
  return { ...kept, view: state.view, original: state.original, cards: state.shown, request: state.request, reading: voice.reading || Boolean(resuming) };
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
  if (!last) return tell(t("nothing"), [], 4000);
  const { before } = last;
  last = null;
  await restore(before);
  tell(t("undone"), [], 4000);
  if (before.reading) listen();
}

const LASTING = ["next", "back", "goto", "chapter", "chapter_back", "start", "close", "home", "library", "finished", "language", "original", "past", "own", "pick", "scene", "book", "mood", "unsure", "done", "bigger", "smaller", "slower", "faster", "louder", "softer", "lights", "yes"];

async function act(found, job, turn) {
  const { kind } = found.intent, before = snapshot();
  state.aloud = job.voice;
  searching = false;
  if ($("help").open) $("help").close();
  if (kind !== "yes") quiet();
  if (kind === "undo") return undo();
  const spoken = job.voice ? `${t("heard")}: “${job.text}”` : "";
  if (LASTING.includes(kind)) last = { before, when: Date.now(), about: `${kind.replace("_", " ")}, asked with the words: ${job.text}`.slice(0, 300) };
  const steady = ["slower", "faster", "louder", "softer", "lights", "mute"].includes(kind);
  if (!steady) { halt(); resuming = null; }
  mood(playing() ? "speaking" : "ready");
  if (found.question) return talkMore(found, job);
  if (found.cards) return results(found, job, turn);
  const doing = commands[kind]?.(found, job);
  if (doing === false || !spoken || !LASTING.includes(kind)) return;
  tell(spoken, [[t("undo"), undo]], UNDO_TIME);
  if (await doing === false && $("told").textContent === spoken) quiet();
}

const inBook = act => (...given) => working() ? act(...given) : false;
const again = act => async (...given) => {
  const goingOn = last?.before.reading ? {} : null;
  resuming = goingOn;
  const moved = await act(...given);
  if (goingOn && resuming === goingOn) { resuming = null; if (moved !== false) listen(); }
  return moved;
};
const jump = (to, missing) => async () => {
  const place = await get(`/api/page/${state.page.id}/go/${to}`);
  if (!place) { tell(t(missing), [], 5000); return false; }
  return goPage(place.id - firstId() + 1, place.scene, undefined, place.scene);
};
const turn = way => async () => {
  const moved = await turnBy(way);
  if (moved === false && way > 0) tell(t("last_page"), [], 5000);
  return moved;
};

const pace = by => () => {
  speed(memory.speed + by);
  if (working() && !voice.reading && !playing()) listen();
};

const commands = {
  next: inBook(again(turn(1))), back: inBook(again(turn(-1))),
  goto: inBook(again(async ({ intent }) => {
    const moved = intent.number ? await goPage(intent.number) : false;
    if (moved === false) tell(t("no_page"), [], 5000);
    return moved;
  })),
  chapter: inBook(again(jump("next", "no_chapter"))), chapter_back: inBook(again(jump("back", "no_chapter"))), start: inBook(again(jump("start", "no_chapter"))),
  read: inBook(() => { listen(); return false; }), again: inBook(() => { listen(true); return false; }), stop: () => false,
  slower: pace(-.1), faster: pace(.1),
  louder: () => volume(memory.volume + .25), softer: () => volume(memory.volume - .25),
  bigger: () => letters(1), smaller: () => letters(-1), lights: () => { memory.lights = !memory.lights; look(); },
  original: inBook(() => original()), done: inBook(() => { finish(); }),
  close: inBook(() => shutTab(memory.on, home)), home, other: home, mute: () => { mute(); return false; },
  library: () => showLibrary(), finished: () => showLibrary("", "finished"), help: () => { showHelp(); return false; },
  language: async ({ intent }) => {
    if (!intent.language) return false;
    await change(intent.language);
  },
  past: ({ intent }) => {
    const others = memory.past.filter(book => !working() || book.first !== firstId());
    const book = memory.past[intent.item - 1] ?? others[0];
    return book ? openPast(book) : false;
  },
  own: ({ book }) => book ? openPast(book) : showLibrary(),
  pick: ({ intent }) => {
    const card = state.cards[intent.item - 1];
    if (card) return openCard(card);
    status(t("which"));
    speak(t("which"));
    return false;
  },
  question: inBook((found, job) => { question(job.text); return false; }),
  yes: () => { const yes = state.asking?.yes; quiet(); yes?.(); return false; },
  no: () => { if (state.view === "cards") home(); return false; },
};

function volume(value) {
  memory.volume = Math.min(1, Math.max(.25, value));
  $("volume").value = memory.volume;
  loudness();
  remember();
}

export async function change(code) {
  const place = state.view;
  halt();
  memory.tabs.forEach(tab => { tab.at = 0; });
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
  const { missing } = found, list = found.cards, how = { heard: job.voice ? voice.heardIn : 0, ...found.ms };
  if (!list.length && !missing) {
    home();
    $("wish").value = state.request;
    status(t("none"));
    return state.aloud && speak(t("none"));
  }
  if (!list.length && missing.add) return bringBook(found, job, turn);
  const wanted = missing && !missing.add && found.intent.kind === "book";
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

export function openCard(card) {
  return openTab({ id: card.id, scene: card.scene, wish: state.request, title: card.title });
}

function cardOf(card) {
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

function showCards(shown, aloud) {
  const { list, name, missing, how } = shown, books = list.map(cardOf);
  if (missing) books[name === "elsewhere" ? "unshift" : "push"](missingBox(shown));
  if (name !== "getting") books.push(button(t("other"), () => { home(); $("wish").value = state.request; $("wish").focus(); }, "none"));
  if (how) books.push(howFound(how));
  $("greet").textContent = t(name);
  $("wish").value = state.request;
  status("");
  $("finds").replaceChildren(...books);
  view("cards");
  Object.assign(state, { cards: list, shown });
  if (list.length === 1) state.asking = { text: t("one"), yes: () => openCard(list[0]) };
  if (aloud) speak(t(name));
}

