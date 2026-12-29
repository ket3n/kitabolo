use crate::{
    desk::{LANGUAGES, language_name},
    feedback::{moves, within},
    intent::{Intent, Now, Screen},
    sarvam::Sarvam,
};
use anyhow::Result;
use serde_json::{Value, json};

const SYSTEM: &str = include_str!("agent.txt");
const MOST_STEPS: usize = 6;
const PLAIN_ENOUGH: f32 = 0.85;
const SURE_MEANT: f32 = 0.8;
/// Wishes that need no plan, so they are carried out at once and also when no plan could be made.
const INSTANT: [&str; 6] = ["stop", "sleep", "undo", "help", "next", "back"];
const LEAVING: [&str; 3] = ["close", "home", "done"];
const SCREENS: [&str; 6] = ["library", "home", "searches", "add", "help", "goback"];
const VAGUE_WORDS: usize = 5;
const PLAIN: [&str; 21] = [
    "myself", "bookmark", "notes", "goback", "more", "searches", "add", "original", "read",
    "again", "stop", "library", "finished", "home", "help", "close", "done", "mute", "sleep",
    "undo", "story",
];
const PLACEHOLDERS: [&str; 4] = ["TITLE", "WORDS", "WORD", "QUESTION"];
const SHOTS: [(&str, &str); 12] = [
    (
        "The book \"Kim\" is open, silent, at page 31 of 200, shown in English. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: nothing\nReader: नोट बनाओ",
        "note",
    ),
    (
        "The book \"Kim\" is open, silent, at page 31 of 200, shown in English. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: Reader: नोट बनाओ. Steps: note.\nReader: लामा मुझे मेरे चाचा की याद दिलाता है, ये लिख ले",
        "note लामा मुझे मेरे चाचा की याद दिलाता है",
    ),
    (
        "The book \"Emma\" is being read aloud, at page 30 of 120, shown in Hindi. Its pace is 1.1, loudness 50, letter size 1, side lights lit, day colours. Earlier books: none.\nAlready done: Reader: अक्षर बड़े करो. Steps: letters +1. Reader: तेज़ पढ़ो. Steps: speed +0.1. Reader: यह कौन है. Steps: explain यह कौन है.\nReader: दो पन्ने आगे",
        "page +2",
    ),
    (
        "No book is open. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none. Found pages to pick from: 1: Emma, page 12. 2: Kim, page 3.\nAlready done: Reader: एक लड़का सड़क पर. Steps: find एक लड़का सड़क पर\nReader: आखिरी वाला, गुजराती में सुनाओ",
        "pick 2\nlanguage gu-IN\nread",
    ),
    (
        "The book \"Kim\" is open, silent, at page 9 of 200, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: nothing\nReader: चौथा अध्याय खोलो",
        "chapter =4",
    ),
    (
        "The book \"Kim\" is open, silent, at page 9 of 84, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: nothing\nReader: आधी किताब तक पहुँचा दो",
        "page =50%",
    ),
    (
        "The book \"Emma\" is being read aloud, at page 8 of 120, shown in Marathi. Its pace is 1, loudness 50, letter size 1, side lights lit, day colours. Earlier books: none.\nAlready done: nothing\nReader: पुढच्या चार पानांनंतर जा आणि अक्षरं लहान कर",
        "page +4\nletters -1",
    ),
    (
        "The book \"Emma\" is open, silent, at page 12 of 120, shown in English. Its pace is 1.1, loudness 50, letter size 0, side lights lit, day colours. Earlier books: \"Kim\".\nAlready done: Reader: faster. Steps: speed +0.1\nReader: a little more, and read to me",
        "speed +0.1\nread",
    ),
    (
        "The book \"Kim\" is being read aloud, at page 40 of 200, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: Reader: अगला पन्ना. Steps: page +1\nReader: इसे मेरे दोस्त को भेज दो",
        "say मैं किताब भेज नहीं सकती। क्या मैं यह पन्ना ज़ोर से पढ़ूँ?",
    ),
    (
        "The book \"Kim\" is open, silent, at page 40 of 200, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: nothing\nReader: ज़रा आगे ले चलो ना",
        "say कितने पन्ने आगे चलूँ?",
    ),
    (
        "The book \"Kim\" is open, silent, at page 9 of 200, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: Reader: किताब. Kitabolo: क्या मैं लाइब्रेरी खोलूँ?\nReader: हाँ",
        "library",
    ),
    (
        "The book \"Emma\" is open, silent, at page 32 of 120, shown in Hindi. Its pace is 1, loudness 75, letter size 0, side lights lit, day colours. Earlier books: none.\nAlready done: Reader: दो पन्ने आगे. Steps: page +2.\nReader: नहीं, मेरा मतलब पाँच था",
        "undo\npage +5",
    ),
];

impl Plan {
    pub fn only(&self, name: &str) -> bool {
        self.steps.len() == 1 && self.steps[0]["do"] == name
    }

    fn takes_back(&self) -> bool {
        self.steps.len() > 1 && self.steps[0]["do"] == "undo"
    }

    /// A search already answers in the language that was spoken, and a language that only names a book is
    /// no wish to change to it.
    pub fn without_language(&mut self, spoken: &str, changes: bool) {
        self.steps
            .retain(|s| s["do"] != "language" || changes && s["to"] != spoken);
        self.wrote = written(&self.steps);
    }

    /// "Show me in English" on the results is about all of them, and the model at times opens one.
    pub fn stay_on_results(&mut self) {
        self.steps.retain(|s| {
            !["pick", "open", "read", "goback"].contains(&s["do"].as_str().unwrap_or_default())
        });
        self.wrote = written(&self.steps);
    }

    /// Opens the result that was meant by its row, because its title may be said or written in another way.
    pub fn pick_instead(&mut self, intent: &Intent, screen: &Screen) {
        let known = intent.kind == "pick" && (1..=screen.cards.len()).contains(&intent.item);
        if !known {
            return;
        }
        let row = json!({"do": "pick", "to": intent.item as f64});
        let at = self
            .steps
            .iter()
            .position(|s| matches!(s["do"].as_str(), Some("pick" | "open" | "find" | "read")))
            .unwrap_or(self.steps.len());
        self.steps
            .retain(|s| !matches!(s["do"].as_str(), Some("pick" | "open" | "find")));
        self.steps.insert(at, row);
        self.say = None;
        self.wrote = written(&self.steps);
    }

    /// The model does not know where the story begins, so any other place it names is a guess.
    fn go_to_story(&mut self) {
        let keeps = |s: &Value| {
            let name = s["do"].as_str().unwrap_or_default();
            [
                "read", "myself", "language", "original", "speed", "volume", "letters", "lights",
                "night", "paper",
            ]
            .contains(&name)
        };
        if !self.has("story") {
            let guess = self.steps.iter().position(|s| !keeps(s)).unwrap_or(0);
            self.steps.insert(guess, json!({"do": "story"}));
        }
        self.steps.retain(|s| s["do"] == "story" || keeps(s));
        self.say = None;
        self.wrote = written(&self.steps);
    }

    /// Without a wish to leave the front pages, the story means the beginning of the book, unless
    /// another place is named as well.
    fn begin_instead(&mut self) {
        let elsewhere = self.has("page") || self.has("chapter");
        self.steps.retain(|s| s["do"] != "story" || !elsewhere);
        for step in self.steps.iter_mut().filter(|s| s["do"] == "story") {
            *step = json!({"do": "chapter", "to": 1.0});
        }
        self.wrote = written(&self.steps);
    }

    /// With no book open, reading can only go on in the latest one.
    fn open_latest(&mut self, screen: &Screen) {
        let opens = ["open", "pick", "find"].iter().any(|s| self.has(s));
        if screen.open.is_some() || !screen.cards.is_empty() || opens || !self.has("read") {
            return;
        }
        if let Some(book) = screen.past.first() {
            let title = book.split(": ").next().unwrap_or(book);
            self.steps.insert(0, json!({"do": "open", "text": title}));
            self.wrote = written(&self.steps);
        }
    }

    /// Opens the earlier book that was meant, because the model may name one from its examples.
    pub fn open_instead(&mut self, title: &str) {
        if self.steps.is_empty() && self.say.is_none() {
            self.steps.push(json!({"do": "open", "text": ""}));
        }
        for step in &mut self.steps {
            if step["do"] == "open" {
                step["text"] = title.into();
            }
        }
        self.wrote = written(&self.steps);
    }

    /// The first step that needs a yes, because the reader was not clearly heard to ask for it.
    pub fn unasked(&self, intent: &Intent) -> Option<&str> {
        let heard = intent.kind.as_str();
        self.steps
            .iter()
            .filter_map(|s| s["do"].as_str())
            .find(|&step| match step {
                "mute" | "remove" => heard != step,
                "sleep" => !["sleep", "stop", "mute"].contains(&heard),
                "language" => {
                    let command = !["none", "chat", "no"].contains(&heard);
                    heard != "language" && intent.meant < if command { 0.5 } else { SURE_MEANT }
                }
                step => LEAVING.contains(&step) && !LEAVING.contains(&heard),
            })
    }

    /// Whether this is only a search, which the finder does best from the reader's own words. Reading
    /// what was found aloud is left to the page.
    /// A book the reader has is opened where they stopped, unless they were heard to ask for a scene or a book.
    pub fn only_searches(&self, screen: &Screen, kind: &str) -> bool {
        let had = |s: &Value| {
            let title = s["text"].as_str().unwrap_or_default();
            let mut known = screen.past.iter().chain(&screen.own);
            known.any(|b| b.split(": ").next() == Some(title))
        };
        let wanted = ["scene", "book", "material"].contains(&kind);
        let searches = |s: &Value| s["do"] == "find" || s["do"] == "open" && (wanted || !had(s));
        // The planner cannot know the page of a scene, so a page it names there is a guess.
        let beside = |s: &Value| s["do"] == "read" || s["do"] == "page" && kind == "scene";
        self.steps.iter().any(searches) && self.steps.iter().all(|s| searches(s) || beside(s))
    }

    /// The page that was asked for, when the open book has no such page.
    pub fn beyond(&self, of: u32) -> Option<f64> {
        let [step] = self.steps.as_slice() else {
            return None;
        };
        let page = step["to"].as_f64().filter(|_| step["do"] == "page")?;
        (of > 0 && page > f64::from(of)).then_some(page)
    }

    /// The title of the book that is to be opened.
    pub fn opens(&self) -> Option<&str> {
        let step = self.steps.iter().find(|s| s["do"] == "open")?;
        step["text"].as_str().filter(|t| !t.is_empty())
    }

    pub fn has(&self, name: &str) -> bool {
        self.steps.iter().any(|s| s["do"] == name)
    }
}

pub struct Plan {
    pub steps: Vec<Value>,
    pub wrote: String,
    pub say: Option<String>,
}

pub fn written(steps: &[Value]) -> String {
    let line = |step: &Value| {
        let name = step["do"].as_str().unwrap_or_default();
        if let Some(text) = step["text"].as_str().or_else(|| step["to"].as_str()) {
            format!("{name} {text}")
        } else if let Some(by) = step["by"].as_f64() {
            format!("{name} {by:+}")
        } else if let Some(part) = step["part"].as_f64() {
            format!("{name} ={part}%")
        } else if !step["last"].is_null() {
            format!("{name} =last")
        } else if let Some(on) = step["to"].as_bool() {
            format!("{name} {}", if on { "on" } else { "off" })
        } else if let Some(to) = step["to"].as_f64() {
            let sign = if name == "pick" { "" } else { "=" };
            format!("{name} {sign}{to}")
        } else {
            name.to_owned()
        }
    };
    steps.iter().map(line).collect::<Vec<_>>().join("; ")
}

fn round(n: f64) -> f64 {
    (n * 100.0).round() / 100.0
}

fn step(line: &str) -> Option<Value> {
    let line = line.trim().trim_start_matches(['-', '*', ' ']);
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    let (name, rest) = (name.trim_end_matches(':').to_lowercase(), rest.trim());
    let amount = |rest: &str| -> Option<Value> {
        let (sign, number) = rest.split_at_checked(1)?;
        let number = number.trim().trim_end_matches('%').parse::<f64>().ok()?;
        if !number.is_finite() || sign != "=" && round(number) == 0.0 {
            return None;
        }
        Some(match sign {
            "+" => json!({"do": name, "by": round(number)}),
            "-" => json!({"do": name, "by": round(-number)}),
            "=" if rest.ends_with('%') && name == "page" => json!({"do": name, "part": number}),
            "=" => json!({"do": name, "to": round(number)}),
            _ => return None,
        })
    };
    match name.as_str() {
        "page" if rest == "=last" => Some(json!({"do": "page", "last": 0})),
        "pick" => amount(&format!("={rest}")),
        "page" | "chapter" | "speed" | "volume" | "letters" => amount(rest),
        "language" => LANGUAGES
            .iter()
            .any(|l| l.0 == rest)
            .then(|| json!({"do": name, "to": rest})),
        "lights" | "night" => ["on", "off"]
            .contains(&rest)
            .then(|| json!({"do": name, "to": rest == "on"})),
        "paper" => match rest.to_lowercase().as_str() {
            "yellow" | "cream" => Some("warm"),
            "brown" | "sepia" => Some("old"),
            "night" | "dark" | "black" => return Some(json!({"do": "night", "to": true})),
            "next" => Some("next"),
            other => PAPERS.into_iter().find(|p| *p == other),
        }
        .map(|to| json!({"do": name, "to": to})),
        "find" | "open" | "explain" | "define" | "say" => {
            let text = rest.trim_matches(['"', '“', '”']);
            (!text.is_empty() && !PLACEHOLDERS.contains(&text))
                .then(|| json!({"do": name, "text": text}))
        }
        "remove" | "note" => {
            let text = Some(rest.trim_matches(['"', '“', '”']));
            let said = |t: &&str| !t.is_empty() && !PLACEHOLDERS.contains(t);
            Some(json!({"do": name, "text": text.filter(said)}))
        }
        plain => PLAIN.contains(&plain).then(|| json!({"do": name})),
    }
}

/// The colours the pages can have by day.
const PAPERS: [&str; 5] = ["white", "warm", "old", "green", "book"];

/// The model sometimes repeats how the screen already is, so such steps are dropped.
fn changes(step: &Value, now: &Now) -> bool {
    let to = |value: f64| step["to"].as_f64() == Some(value);
    match step["do"].as_str().unwrap_or_default() {
        "page" => !to(now.page.into()),
        "speed" => !to(now.speed),
        "volume" => !to(now.volume),
        "letters" => !to(now.letters),
        "lights" => step["to"] != now.lights,
        "night" => step["to"] != now.night,
        "paper" => now.night || step["to"] != now.paper.as_str(),
        "language" => step["to"] != now.language.as_str(),
        "open" => step["text"] != now.title.as_str(),
        "myself" => !now.held,
        _ => true,
    }
}

/// How the screen will be after a step, so that the next one is compared with that.
fn after(step: &Value, now: &mut Now) {
    let name = step["do"].as_str().unwrap_or_default();
    let within_book = ["chapter", "story"].contains(&name);
    if moves(step) || within_book {
        (now.page, now.of) = (0, 0);
        if !within_book {
            now.title.clear();
        }
        return;
    }
    let on = step["to"] == true;
    match name {
        "lights" => now.lights = on,
        "night" => now.night = on,
        "paper" => {
            now.night = false;
            now.paper = step["to"].as_str().unwrap_or_default().to_owned();
        }
        "language" => now.language = step["to"].as_str().unwrap_or_default().to_owned(),
        "original" => now.language.clear(),
        "page" if now.page == 0 && step["to"].is_null() => {}
        "page" | "speed" | "volume" | "letters" => {
            let (old, of) = match name {
                "page" => (f64::from(now.page), f64::from(now.of)),
                "speed" => (now.speed, 0.0),
                "volume" => (now.volume, 0.0),
                _ => (now.letters, 0.0),
            };
            let new = within(name, step, old, of).1;
            match name {
                "page" => now.page = new as u32,
                "speed" => now.speed = new,
                "volume" => now.volume = new,
                _ => now.letters = new,
            }
        }
        _ => {}
    }
}

fn read(reply: &str, screen: &Screen) -> Plan {
    let mut steps = Vec::new();
    let mut say = None;
    let mut asked: Vec<(Value, &str)> = reply
        .lines()
        .filter_map(|line| Some((step(line)?, line.trim())))
        .collect();
    let repeats = repeated(&asked, screen);
    asked.drain(..repeats);
    let mut now = screen.now.clone();
    for (mut step, _) in asked {
        if step["do"] == "paper" && step["to"] == "next" {
            let at = PAPERS.iter().position(|p| *p == now.paper);
            step["to"] = PAPERS[at.map_or(0, |at| at + 1) % PAPERS.len()].into();
        }
        if !changes(&step, &now) {
            continue;
        }
        // With no book open there is nothing to explain, so a question is a wish to read about it.
        if (step["do"] == "explain" || step["do"] == "define") && screen.open.is_none() {
            step["do"] = "find".into();
        }
        if step["do"] == "say" {
            say = step["text"].as_str().map(str::to_owned);
            continue;
        }
        let mut since = steps.iter().rev().take_while(|d| !moves(d));
        if steps.len() < MOST_STEPS && !since.any(|d| *d == step) {
            after(&step, &mut now);
            steps.push(step);
        }
    }
    // A search replaces the screen, so opening a book is pointless and the rest has to come before it.
    if steps.iter().any(|s| s["do"] == "find") {
        steps.retain(|s| s["do"] != "open" && s["do"] != "pick");
    }
    if steps.iter().any(|s| s["do"] == "language") {
        steps.retain(|s| s["do"] != "original");
    }
    steps.sort_by_key(|s| s["do"] == "find");
    Plan {
        say: say.filter(|_| steps.is_empty()),
        wrote: written(&steps),
        steps,
    }
}

/// How many leading steps only replay the last two or more requests, which the model does at times.
fn repeated(done: &[(Value, &str)], screen: &Screen) -> usize {
    let earlier: Vec<Vec<&str>> = screen
        .recent
        .iter()
        .filter_map(|r| r.split_once("Steps: "))
        .map(|(_, steps)| steps.trim_end_matches('.').split("; ").collect())
        .collect();
    (0..earlier.len().saturating_sub(1))
        .map(|from| earlier[from..].concat())
        .find(|old| old.len() < done.len() && old.iter().zip(done).all(|(o, d)| *o == d.1))
        .map_or(0, |old| old.len())
}

/// Short, sure and simple words, such as "stop", are carried out at once without asking the model.
fn at_once(intent: &Intent, said: &str, screen: &Screen) -> Option<Plan> {
    let words = said.split_whitespace().count();
    let (most, sure) = match intent.kind.as_str() {
        "stop" => (3, 0.6),
        "sleep" => (4, 0.6),
        "help" => (8, 0.3),
        "undo" => (3, 0.85),
        "goback" if screen.open.is_none() => (4, 0.6),
        "next" | "back" if intent.single => (2, 0.8),
        _ => return None,
    };
    if words > most || intent.sure < sure {
        return None;
    }
    simple(&intent.kind, screen)
}

fn simple(kind: &str, screen: &Screen) -> Option<Plan> {
    let read_on = if screen.aloud { "" } else { "\nread" };
    let line = match kind {
        "next" => "page +1".to_owned(),
        "back" => "page -1".to_owned(),
        "slower" => format!("speed -0.1{read_on}"),
        "faster" => format!("speed +0.1{read_on}"),
        "louder" => "volume +25".to_owned(),
        "softer" => "volume -25".to_owned(),
        "bigger" => "letters +1".to_owned(),
        "smaller" => "letters -1".to_owned(),
        "end" => "page =last".to_owned(),
        "start" => "chapter =1".to_owned(),
        plain if PLAIN.contains(&plain) => plain.to_owned(),
        _ => return None,
    };
    Some(read(&line, screen))
}

fn describe(screen: &Screen) -> String {
    let now = &screen.now;
    let place = match (&screen.open, screen.aloud) {
        (Some(_), aloud) => format!(
            "The book \"{}\" {}, at page {} of {}, shown in {}.",
            now.title,
            if aloud {
                "is being read aloud"
            } else {
                "is open, silent"
            },
            now.page,
            now.of,
            language_name(&now.language).unwrap_or("English"),
        ),
        (None, _) => "No book is open.".to_owned(),
    };
    let found: String = screen
        .cards
        .iter()
        .enumerate()
        .map(|(n, card)| format!(" {}: {card}.", n + 1))
        .collect();
    let found = if found.is_empty() {
        found
    } else {
        format!(" Found pages to pick from:{found}")
    };
    let behind = screen.back.as_ref().map_or(String::new(), |b| {
        format!(" The screen before this one: {b}.")
    });
    let asked = screen.confirming.as_ref().map_or(String::new(), |q| {
        format!(" Kitabolo is waiting for an answer to: {q}")
    });
    let earlier: Vec<&str> = screen
        .past
        .iter()
        .chain(&screen.own)
        .map(|b| b.split(": ").next().unwrap_or(b))
        .filter(|b| *b != now.title)
        .collect();
    format!(
        "{place} Its pace is {}, loudness {}, letter size {}, side lights {}, {} colours. Earlier books: {}.{behind}{found}{asked}",
        now.speed,
        now.volume,
        now.letters,
        if now.lights { "lit" } else { "dark" },
        if now.night { "night" } else { "day" },
        if earlier.is_empty() {
            "none".to_owned()
        } else {
            format!("\"{}\"", earlier.join("\", \""))
        },
    )
}

fn plainly(intent: &Intent) -> bool {
    intent.sure >= PLAIN_ENOUGH
        && !["close", "home", "mute", "done"].contains(&intent.kind.as_str())
}

impl Plan {
    /// The planner tends to shorten a question, and a condition such as "no spoilers" would be lost.
    pub fn ask_in_full(&mut self, said: &str) {
        if let [step] = self.steps.as_mut_slice()
            && step["do"] == "explain"
        {
            step["text"] = said.trim().into();
        }
    }
}

/// Uses the plan the model is already making, unless the words are plain enough to act on at once.
pub async fn respond(
    intent: &Intent,
    agreed: bool,
    said: &str,
    screen: &Screen,
    planned: impl Future<Output = Result<Plan>>,
) -> Result<Plan> {
    if !agreed && let Some(plan) = at_once(intent, said, screen) {
        return Ok(plan);
    }
    // A wish without a value can be carried out as it is, and any other only if no number was heard.
    let whole = intent.single || PLAIN.contains(&intent.kind.as_str());
    let known = || simple(&intent.kind, screen).filter(|_| whole);
    let planned = planned.await.map(|plan| {
        if agreed {
            return plan;
        }
        // A language that was clearly heard is changed even if the planner only answers in it.
        let wished = intent
            .language
            .as_deref()
            .filter(|_| intent.sure >= SURE_MEANT);
        if let Some(code) = wished.filter(|_| !plan.has("language")) {
            let changed = read(
                &format!("{}\nlanguage {code}", plan.wrote.replace("; ", "\n")),
                screen,
            );
            if changed.has("language") {
                return changed;
            }
        }
        // One screen is easily planned instead of another, so a screen that was clearly heard wins.
        let elsewhere = plan.steps.len() == 1
            && !plan.only(&intent.kind)
            && SCREENS.iter().any(|s| plan.only(s));
        let heard = SCREENS.contains(&intent.kind.as_str()) || intent.kind == "more";
        if elsewhere && intent.sure >= SURE_MEANT && heard {
            return simple(&intent.kind, screen).unwrap_or(plan);
        }
        if intent.kind == "goback" || !plan.has("goback") {
            return plan;
        }
        // Leaving the screen is easily mistaken for other moves, so it is done only if it was heard.
        let rest: Vec<&str> = plan.wrote.split("; ").filter(|s| *s != "goback").collect();
        if rest.is_empty() {
            let line = match intent.kind.as_str() {
                "back" => format!("page -{}", intent.count.max(1)),
                "next" => format!("page +{}", intent.count.max(1)),
                kind => return simple(kind, screen).unwrap_or(read("", screen)),
            };
            return read(&line, screen);
        }
        read(&rest.join("\n"), screen)
    });
    if intent.kind == "story" && !agreed {
        let mut plan = planned.unwrap_or_else(|_| read("story", screen));
        plan.go_to_story();
        return Ok(plan);
    }
    match planned {
        // The planner is quick to go to the story, and whether that was asked is judged apart from it.
        Ok(mut plan) if plan.has("story") && !agreed => {
            if plan.only("story")
                && let Some(heard) = known()
            {
                return Ok(heard);
            }
            plan.begin_instead();
            Ok(plan)
        }
        // The reader has said yes to this, so it is done even if the words alone were not clear.
        Ok(plan) if agreed && plan.steps.is_empty() => Ok(known().unwrap_or(plan)),
        // Asking a silent book for another pace means it should start reading.
        Ok(plan) if !screen.aloud && plan.only("speed") && screen.open.is_some() => {
            Ok(read(&format!("{}\nread", plan.wrote), screen))
        }
        // The reader asked for something new, so what was done before stays.
        Ok(plan) if plan.takes_back() && intent.controls() && intent.sure >= SURE_MEANT => {
            let rest = plan.wrote.split_once("; ").map_or("", |(_, rest)| rest);
            Ok(read(&rest.replace("; ", "\n"), screen))
        }
        // Told to show the last page, the model at times goes back to where the reader was.
        Ok(plan)
            if intent.kind == "end"
                && intent.sure >= SURE_MEANT
                && plan.steps.iter().all(|s| s["do"] == "page") =>
        {
            Ok(read("page =last", screen))
        }
        // Talking instead of doing is wrong when the wish was plain, such as "read" while reading.
        Ok(plan) if plan.say.is_some() && plainly(intent) => Ok(known().unwrap_or(plan)),
        Ok(plan) => Ok(plan),
        Err(error) => {
            let short = said.split_whitespace().count() <= VAGUE_WORDS;
            let instant = short && INSTANT.contains(&intent.kind.as_str());
            known().filter(|_| agreed || instant).ok_or(error)
        }
    }
}

/// Turns anything the reader says into steps for the page, or into something to say back.
pub async fn plan(sarvam: &Sarvam, said: &str, screen: &Screen, language: &str) -> Result<Plan> {
    // A long request says everything itself, and earlier ones only tempt the model to repeat them.
    let vague = said.split_whitespace().count() <= VAGUE_WORDS;
    let before = if vague && !screen.recent.is_empty() {
        screen.recent.join(" ")
    } else {
        screen.talk.clone().unwrap_or("nothing".to_owned())
    };
    let user = format!(
        "{}\nAlready done: {before}\nReader: {said}",
        describe(screen)
    );
    let system = SYSTEM.replace("{language}", language);
    let reply = sarvam.follow(&system, &SHOTS, &user, 160).await?;
    let mut plan = read(&reply, screen);
    plan.open_latest(screen);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::Now;

    fn screen() -> Screen {
        Screen {
            open: Some("Alice".into()),
            now: Now {
                title: "Alice".into(),
                page: 26,
                of: 55,
                language: "hi-IN".into(),
                speed: 1.0,
                volume: 75.0,
                lights: true,
                ..Now::default()
            },
            ..Screen::default()
        }
    }

    #[test]
    fn a_question_keeps_its_conditions() {
        let screen = Screen {
            open: Some("Alice".into()),
            ..Screen::default()
        };
        let mut plan = read("explain Why is she bored?", &screen);
        plan.ask_in_full("Why is she bored? No spoilers, please. ");
        assert_eq!(
            plan.steps[0]["text"],
            "Why is she bored? No spoilers, please."
        );
        let mut plan = read("page +1\nexplain Who is she?", &screen);
        plan.ask_in_full("next page, and who is she?");
        assert_eq!(plan.steps[1]["text"], "Who is she?");
    }

    #[test]
    fn records_the_step_after_a_question_becomes_a_search() {
        assert_eq!(read("define river", &Screen::default()).wrote, "find river");
    }

    #[test]
    fn a_filtered_plan_keeps_the_other_values() {
        let mut plan = read(
            "page =last\npick 1\npage =20%\nspeed +0.1\nletters =-1\nlights off",
            &screen(),
        );
        plan.stay_on_results();
        assert_eq!(
            plan.wrote,
            "page =last; page =20%; speed +0.1; letters =-1; lights off"
        );
    }

    #[test]
    fn opens_the_known_result_by_row_and_keeps_the_other_steps() {
        let screen = Screen {
            cards: vec!["Emma".into(), "Kim".into()],
            ..Screen::default()
        };
        let intent = Intent {
            kind: "pick".into(),
            item: 2,
            ..Intent::default()
        };
        let mut plan = read("language ta-IN\nopen किम\nread\nopen Emma", &screen);
        plan.pick_instead(&intent, &screen);
        assert_eq!(
            plan.steps,
            read("language ta-IN\npick 2\nread", &screen).steps
        );
        assert_eq!(plan.wrote, "language ta-IN; pick 2; read");
        let mut plan = read("pick 2\nopen Kim", &screen);
        plan.pick_instead(&intent, &screen);
        assert_eq!(plan.wrote, "pick 2");
    }

    #[test]
    fn the_known_row_wins_even_when_the_plan_searches_or_reads_first() {
        let screen = Screen {
            cards: vec!["Emma".into(), "Kim".into()],
            ..Screen::default()
        };
        let intent = Intent {
            kind: "pick".into(),
            item: 2,
            ..Intent::default()
        };
        for lines in [
            "pick 1\nread",
            "find Kim\nread",
            "read\nopen Emma\npick 1",
            "read",
        ] {
            let mut plan = read(lines, &screen);
            plan.pick_instead(&intent, &screen);
            assert_eq!(plan.wrote, "pick 2; read", "{lines}");
            assert_eq!(plan.steps, read("pick 2\nread", &screen).steps);
        }
        let mut plan = read("language ta-IN\nfind Kim\nread", &screen);
        plan.pick_instead(&intent, &screen);
        assert_eq!(plan.wrote, "language ta-IN; pick 2; read");
    }

    #[test]
    fn leaves_an_open_alone_without_a_known_row() {
        for (kind, item, cards) in [
            ("pick", 0, vec!["Emma".into()]),
            ("pick", 1, vec![]),
            ("book", 1, vec!["Emma".into()]),
        ] {
            let screen = Screen {
                cards,
                ..Screen::default()
            };
            let intent = Intent {
                kind: kind.into(),
                item,
                ..Intent::default()
            };
            let mut plan = read("open Emma\nread", &screen);
            plan.pick_instead(&intent, &screen);
            assert_eq!(plan.wrote, "open Emma; read");
        }
    }

    #[test]
    fn notes_only_what_stays_on_the_results() {
        let mut plan = read(
            "pick 2\nlanguage ta-IN\nread\nopen Kim\ngoback\nnight on",
            &screen(),
        );
        plan.stay_on_results();
        assert_eq!(plan.wrote, "language ta-IN; night on");
        assert_eq!(
            plan.steps,
            read("language ta-IN\nnight on", &screen()).steps
        );
        let mut plan = read("open Kim\npick 1", &screen());
        plan.stay_on_results();
        assert!(plan.steps.is_empty() && plan.wrote.is_empty());
    }

    #[test]
    fn notes_the_final_search_and_title() {
        let mut plan = read("language ta-IN\nfind poems; songs", &screen());
        plan.without_language("ta-IN", true);
        assert_eq!(plan.wrote, "find poems; songs");
        let mut plan = read("open Kim\nread", &screen());
        plan.open_instead("Emma");
        assert_eq!(plan.wrote, "open Emma; read");
    }

    #[test]
    fn opens_the_earlier_book_even_when_the_plan_is_empty() {
        let mut plan = Plan {
            steps: Vec::new(),
            wrote: String::new(),
            say: None,
        };
        plan.open_instead("Emma");
        assert_eq!(plan.steps, [json!({"do": "open", "text": "Emma"})]);
        plan.open_instead("Dracula");
        assert_eq!(plan.steps, [json!({"do": "open", "text": "Dracula"})]);
    }

    #[test]
    fn reads_steps_with_any_number() {
        let plan = read(
            "page -5\nspeed =1.2\nchapter =3\npage =50%\npage =last\nlanguage ta-IN",
            &screen(),
        );
        assert_eq!(
            Value::from(plan.steps),
            json!([
                {"do": "page", "by": -5.0}, {"do": "speed", "to": 1.2}, {"do": "chapter", "to": 3.0},
                {"do": "page", "part": 50.0}, {"do": "page", "last": 0}, {"do": "language", "to": "ta-IN"}
            ])
        );
    }

    #[test]
    fn drops_what_is_already_so_and_what_is_unknown() {
        let plan = read(
            "open Alice\npage =26\nspeed =1\nlights on\nlanguage hi-IN\nlanguage xx\ndelete all\nnight on",
            &screen(),
        );
        assert_eq!(
            Value::from(plan.steps),
            json!([{"do": "night", "to": true}])
        );
    }

    #[test]
    fn reading_with_no_book_open_goes_on_in_the_latest_one() {
        let mut home = Screen {
            past: vec!["Kim: a boy".into(), "Emma".into()],
            ..Screen::default()
        };
        let wrote = |line: &str, screen: &Screen| {
            let mut plan = read(line, screen);
            plan.open_latest(screen);
            plan.wrote
        };
        assert_eq!(wrote("read", &home), "open Kim; read");
        assert_eq!(wrote("open Emma\nread", &home), "open Emma; read");
        assert_eq!(
            wrote("lights off", &home),
            wrote("lights off", &Screen::default())
        );
        assert_eq!(wrote("read", &screen()), read("read", &screen()).wrote);
        home.past.clear();
        assert_eq!(wrote("read", &home), "read");
    }

    #[tokio::test]
    async fn goes_back_a_screen_only_when_that_was_heard() {
        let heard = |kind: &str| Intent {
            kind: kind.into(),
            sure: 0.95,
            count: 2,
            ..Intent::default()
        };
        let steps = async |kind: &str, wrote: &str| {
            let screen = screen();
            let plan = async { Ok(read(wrote, &screen)) };
            let intent = heard(kind);
            let plan = respond(&intent, false, "a few more words here", &screen, plan);
            plan.await.unwrap().wrote
        };
        assert_eq!(steps("back", "goback\npage -5").await, "page -5");
        assert_eq!(steps("back", "goback").await, "page -2");
        assert_eq!(steps("library", "goback").await, "library");
        assert_eq!(steps("library", "home").await, "library");
        assert_eq!(
            steps("library", "library\nnight on").await,
            "library; night on"
        );
        assert_eq!(steps("goback", "goback").await, "goback");
        assert_eq!(steps("pick", "goback").await, "");
    }

    #[test]
    fn knows_a_search_that_asks_for_more() {
        assert!(read("find भूत वाली कहानी", &screen()).only_searches(&screen(), ""));
        assert_eq!(
            read("find x\nlanguage ta-IN", &screen()).wrote,
            "language ta-IN; find x"
        );
        assert!(
            !read("language ta-IN\nfind भूत वाली कहानी", &screen()).only_searches(&screen(), "")
        );
        let had = Screen {
            past: vec!["Kim: a boy".into()],
            ..Screen::default()
        };
        assert!(!read("open Kim\nread", &had).only_searches(&had, "past"));
        assert!(read("open Kim\nread", &had).only_searches(&had, "scene"));
        assert!(read("open Emma", &had).only_searches(&had, "past"));
        let guess = read("open Kim\npage =last", &had);
        assert!(guess.only_searches(&had, "scene") && !guess.only_searches(&had, "past"));
        assert_eq!(
            read("pick 2", &screen()).steps,
            [json!({"do": "pick", "to": 2.0})]
        );
    }

    #[test]
    fn never_replays_earlier_requests() {
        let recent = [
            "Reader: a Steps: explain कौन.",
            "Reader: b Steps: letters +1.",
        ];
        let screen = Screen {
            recent: recent.map(String::from).to_vec(),
            ..screen()
        };
        assert_eq!(
            read("explain कौन\nletters +1\nchapter +1", &screen).wrote,
            "chapter +1"
        );
        assert_eq!(
            read("letters +1\nchapter +1", &screen).wrote,
            "letters +1; chapter +1"
        );
    }

    #[tokio::test]
    async fn a_question_is_skipped_only_when_the_wish_is_harmless() {
        let sure = |kind: &str| Intent {
            kind: kind.into(),
            sure: 0.95,
            single: true,
            ..Intent::default()
        };
        let asked = || async { Ok(read("say क्या?", &screen())) };
        let said = "a long wish in many words";
        let reads = respond(&sure("read"), false, said, &screen(), asked())
            .await
            .unwrap();
        let closes = respond(&sure("close"), false, said, &screen(), asked())
            .await
            .unwrap();
        assert_eq!(reads.wrote, "read");
        assert!(closes.say.is_some() && closes.steps.is_empty());
    }

    #[test]
    fn a_search_never_opens_another_book() {
        let plan = read("open Kim\nread\nfind a count on a wall", &screen());
        assert_eq!(plan.wrote, "read; find a count on a wall");
        assert_eq!(read("open TITLE\nread", &screen()).wrote, "read");
        assert_eq!(read("open Kim\nread", &screen()).wrote, "open Kim; read");
    }

    #[test]
    fn refuses_numbers_that_lead_nowhere() {
        for bad in [
            "page +0",
            "page -0.001",
            "page =nan",
            "page =nan%",
            "speed =inf",
            "pick nan",
        ] {
            assert!(read(bad, &screen()).steps.is_empty(), "{bad}");
        }
    }

    #[test]
    fn asks_before_steps_nobody_was_heard_to_want() {
        let heard = |kind: &str, meant: f32| Intent {
            kind: kind.into(),
            sure: 0.9,
            meant,
            ..Intent::default()
        };
        let asks = |steps: &str, kind: &str, meant: f32| {
            read(steps, &screen())
                .unasked(&heard(kind, meant))
                .map(str::to_owned)
        };
        assert_eq!(asks("mute", "softer", 1.0).as_deref(), Some("mute"));
        assert_eq!(
            asks("page +1\nclose\nmute", "next", 1.0).as_deref(),
            Some("close")
        );
        assert_eq!(
            asks("language ta-IN", "none", 0.7).as_deref(),
            Some("language")
        );
        assert_eq!(asks("pick 2\nlanguage mr-IN", "pick", 0.79), None);
        assert_eq!(asks("mute", "mute", 0.7), None);
        assert_eq!(asks("close\nhome", "home", 0.7), None);
        assert_eq!(asks("page +1\nlanguage ta-IN", "next", 0.9), None);
        assert_eq!(asks("page +1\nletters +1", "none", 0.7), None);
    }

    #[test]
    fn speaks_only_when_there_is_nothing_to_do() {
        assert_eq!(
            read("say कितने पन्ने?", &screen()).say.as_deref(),
            Some("कितने पन्ने?")
        );
        assert!(read("page +2\nsay हो गया", &screen()).say.is_none());
    }

    #[test]
    fn compares_each_step_with_the_screen_the_earlier_ones_leave() {
        let wrote = |reply: &str| read(reply, &screen()).wrote;
        assert_eq!(wrote("open Kim\npage =26"), "open Kim; page =26");
        assert_eq!(wrote("open Kim\nopen Alice"), "open Kim; open Alice");
        assert_eq!(wrote("page +4\npage =26"), "page +4; page =26");
        assert_eq!(wrote("page +4\npage =30"), "page +4");
        assert_eq!(wrote("speed +0.1\nspeed =1.1"), "speed +0.1");
        assert_eq!(
            wrote("language ta-IN\nlanguage hi-IN"),
            "language ta-IN; language hi-IN"
        );
        assert_eq!(
            wrote("page =3\nopen Kim\npage =3"),
            "page =3; open Kim; page =3"
        );
    }

    #[tokio::test]
    async fn never_does_less_than_was_said() {
        let heard = |kind: &str, single| Intent {
            kind: kind.into(),
            sure: 0.95,
            single,
            ..Intent::default()
        };
        let fails = || async { anyhow::bail!("no answer") };
        let plans = |reply: &'static str| async move { Ok(read(reply, &screen())) };
        let (one, five) = (heard("next", true), heard("back", false));
        let lost = respond(&five, false, "पाँच पीछे", &screen(), fails()).await;
        assert!(lost.is_err());
        let moved = respond(&five, false, "पाँच पीछे", &screen(), plans("page -5")).await;
        assert_eq!(moved.unwrap().wrote, "page -5");
        let turned = respond(&one, false, "अगला पन्ना", &screen(), fails()).await;
        assert_eq!(turned.unwrap().wrote, "page +1");
        let loud = heard("louder", false);
        let full = respond(&loud, false, "volume full", &screen(), plans("volume =100")).await;
        assert_eq!(full.unwrap().wrote, "volume =100");
        assert!(
            respond(&loud, false, "volume full", &screen(), fails())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn leaving_the_front_pages_goes_to_the_story_of_the_open_book() {
        let intent = Intent {
            kind: "story".into(),
            sure: 0.9,
            meant: 1.0,
            ..Intent::default()
        };
        let said = "skip the index page and go to the main story";
        let does = |reply: &'static str| {
            let intent = intent.clone();
            async move {
                let planned = async move { Ok(read(reply, &screen())) };
                let plan = respond(&intent, false, said, &screen(), planned).await;
                let plan = plan.unwrap();
                (plan.wrote, plan.say)
            }
        };
        for (reply, wanted) in [
            ("story", "story"),
            ("find the main story", "story"),
            ("page +1", "story"),
            ("page =last\npage -1", "story"),
            ("chapter =1\nread", "story; read"),
            ("language ta-IN\nstory", "language ta-IN; story"),
            ("say I cannot skip the index.", "story"),
            ("done", "story"),
            ("", "story"),
        ] {
            assert_eq!(does(reply).await, (wanted.to_owned(), None), "{reply}");
        }
        let next = Intent {
            kind: "next".into(),
            single: true,
            ..intent.clone()
        };
        let planned = async { Ok(read("story", &screen())) };
        let turned = respond(&next, false, "skip this page", &screen(), planned).await;
        assert_eq!(turned.unwrap().wrote, "page +1");
        let far = Intent {
            single: false,
            ..next
        };
        let planned = async { Ok(read("page +4\nstory", &screen())) };
        let turned = respond(&far, false, "skip four pages", &screen(), planned).await;
        assert_eq!(turned.unwrap().wrote, "page +4");
        let aloud = Intent {
            kind: "read".into(),
            ..intent.clone()
        };
        let planned = async { Ok(read("story\nread", &screen())) };
        let begun = respond(&aloud, false, "read from the start", &screen(), planned).await;
        assert_eq!(begun.unwrap().wrote, "chapter =1; read");
        let fails = async { anyhow::bail!("no answer") };
        let alone = respond(&intent, false, said, &screen(), fails).await;
        assert_eq!(alone.unwrap().wrote, "story");
    }

    #[test]
    fn pages_take_the_colour_that_was_named() {
        let wrote = |reply: &str, screen: &Screen| read(reply, screen).wrote;
        let mut screen = screen();
        assert_eq!(wrote("paper yellow", &screen), "paper warm");
        assert_eq!(wrote("paper next", &screen), "paper warm");
        assert_eq!(wrote("paper dark", &screen), "night on");
        assert_eq!(wrote("paper white\npaper purple", &screen), "");
        screen.now.night = true;
        assert_eq!(wrote("paper white", &screen), "paper white");
        screen.now.paper = "green".to_owned();
        assert_eq!(wrote("paper next", &screen), "paper book");
        assert_eq!(wrote("paper book", &screen), "paper book");
    }

    #[tokio::test]
    async fn a_yes_keeps_the_whole_request() {
        let agreed = Intent {
            kind: "close".into(),
            single: true,
            ..Intent::default()
        };
        let plans = |reply: &'static str| async move { Ok(read(reply, &screen())) };
        let said = "close it and make it dark";
        let both = respond(&agreed, true, said, &screen(), plans("close\nnight on")).await;
        assert_eq!(both.unwrap().wrote, "close; night on");
        let unclear = respond(&agreed, true, said, &screen(), plans("say what?")).await;
        assert_eq!(unclear.unwrap().wrote, "close");
    }

    #[test]
    fn a_book_about_a_language_changes_nothing() {
        let left = |spoken: &str, changes| {
            let mut plan = read("language ta-IN\nfind poems", &screen());
            plan.without_language(spoken, changes);
            plan.has("language")
        };
        assert!(left("en-IN", true));
        assert!(!left("ta-IN", true));
        assert!(!left("en-IN", false));
    }

    #[tokio::test]
    async fn changes_to_a_language_that_was_clearly_heard() {
        let wish = |sure| Intent {
            kind: "language".into(),
            language: Some("ta-IN".into()),
            sure,
            meant: 1.0,
            ..Intent::default()
        };
        let said = "talk to me in Tamil";
        for (sure, planned, does) in [
            (0.95, "say நான் தமிழில் பேசுகிறேன்.", "language ta-IN"),
            (0.95, "page +1", "page +1; language ta-IN"),
            (0.95, "language ta-IN", "language ta-IN"),
            (0.5, "page +1", "page +1"),
        ] {
            let plan = async { Ok(read(planned, &screen())) };
            let plan = respond(&wish(sure), false, said, &screen(), plan).await;
            assert_eq!(plan.unwrap().wrote, does);
        }
    }
}
