use crate::{desk::LANGUAGES, sarvam::Sarvam};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

const ASK: &str = "A reader talks to a voice reading app in any Indian language or English. The microphone is always on, so some speech is not meant for the app. What does the reader want?";

const ALWAYS: &[(&str, &str)] = &[
    (
        "scene",
        "describes something that happens in a story: a person, animal or thing doing something, however short, even family scenes such as a mother telling a story. Also: find or open the story in which something happens",
    ),
    (
        "book",
        "wants books or stories by a title, a writer, a type such as a detective story, someone they are for, or any subject, person or place to read about, such as history or space, without telling any event from it",
    ),
    (
        "material",
        "says that they want an article, Wikipedia, news or a website, or asks a question about the world that a few facts answer, such as why or when something happens, who did it, how it is done or which places to visit",
    ),
    (
        "mood",
        "only shares their own feeling, such as lonely, sad or bored",
    ),
    (
        "unsure",
        "wants to read or hear something, a book or a story, without saying which kind or what about, even if they call it good, new or interesting, or does not know what to read",
    ),
    ("home", "go to the first screen"),
    (
        "library",
        "open the shelf of the reader's books, also called the library",
    ),
    ("finished", "see the list of scenes the reader has finished"),
    (
        "searches",
        "see the list of everything they searched or asked for before",
    ),
    ("add", "add a book or a file of their own to the app"),
    (
        "remove",
        "asks to take a book off their shelf, or to delete it from the app. Never when they only say that they finished it or did not like it",
    ),
    (
        "language",
        "change the language the app and the book are shown or read in",
    ),
    (
        "sleep",
        "tells the app itself to go to sleep, rest, be off or stop listening for now, in any language and usually by name, such as: Kitabolo stop, Kitabolo bandh ho jao, so jao, go to sleep. Never when they ask for a book or a story about sleep, for bedtime, or for putting a child to sleep",
    ),
    (
        "mute",
        "turn the microphone itself off, with a word such as mic or microphone",
    ),
    (
        "awake",
        "only calls the app or asks it to listen, such as: Kitabolo, Kitabolo suno, wake up, utho",
    ),
    (
        "help",
        "asks what the app can do, how to use it, or what they can say to it, such as: what can I say",
    ),
    (
        "chat",
        "talks with the app as with a person and asks for nothing else in this list: a greeting, thanks, a question or an opinion about books, writers, reading or life, an answer to what the app just said, a question about the app itself or about the found pages, such as what one is about or which it would choose, a half-said command, or a wish the app cannot carry out",
    ),
    (
        "none",
        "not meant for the app: people talking to each other about home, food, work, study or phone calls, a television, or only a filler such as hmm, okay or achha",
    ),
];
const READING: &[(&str, &str)] = &[
    (
        "question",
        "asks what something on the open page means, who someone is, or wants it explained",
    ),
    (
        "next",
        "turn to the next page, or move forward by some pages, in any language",
    ),
    (
        "back",
        "turn to the previous page, or go back by some pages, in any language",
    ),
    (
        "goto",
        "go to one exact page by its number, never a number of pages forward or back",
    ),
    ("end", "go to the last page of this book"),
    (
        "chapter",
        "go to the next chapter, or some chapters forward",
    ),
    (
        "chapter_back",
        "go to the previous chapter, or some chapters back",
    ),
    ("goto_chapter", "go to one exact chapter by its number"),
    ("start", "go to the beginning of this book"),
    ("read", "start reading aloud, or keep on reading"),
    (
        "myself",
        "wants to read the book by themselves, as pages, instead of listening",
    ),
    (
        "bookmark",
        "put a bookmark here, remember this place, or take the bookmark off",
    ),
    (
        "note",
        "write down a note for them: a thought, a question or something to remember about this book, in their own words",
    ),
    (
        "notes",
        "see, find or hear the notes they wrote in this book before",
    ),
    ("close", "close the open book or tab"),
    ("done", "says they have finished reading this page or scene"),
    (
        "original",
        "show the book in the language it was written in",
    ),
    ("slower", "read slower, slower speed"),
    ("faster", "read faster"),
    ("bigger", "make the letters bigger"),
    ("smaller", "make the letters smaller"),
    ("lights", "turn the side lights on or off"),
    (
        "night",
        "change the colour of the pages: dark or black, white and light again, yellow, green, like old paper, or to the look or theme that suits the book",
    ),
];
const ALOUD: &[(&str, &str)] = &[
    ("again", "read the same part aloud again"),
    (
        "stop",
        "stop reading aloud, wait, or be quiet, also a bare: stop it, band karo, bas. Never when they say to stop listening",
    ),
    ("louder", "louder, raise the volume"),
    ("softer", "quieter, lower the volume"),
];
const FOUND: &[(&str, &str)] = &[
    (
        "pick",
        "tells the app to open one of the found pages on the screen, by its place or its title. Never when they ask what it is about, whether it is good or which one the app would choose",
    ),
    (
        "other",
        "refuses or doubts all the found pages on the screen and says nothing about what they want instead",
    ),
];
const FURTHER: (&str, &str) = (
    "more",
    "asks to see more results, or others like the found pages",
);
const BEHIND: (&str, &str) = (
    "goback",
    "return to the screen before this one, such as the results, the shelf or the last screen, never a page of the book",
);
/// With no book open there is no page to go back to, so a bare "go back" means the screen.
const BEHIND_ONLY: (&str, &str) = (
    "goback",
    "go back, or return to the screen before this one, such as the results or the first screen",
);
const BEFORE: (&str, &str) = (
    "past",
    "go back to a book that is already open, was read before or was found earlier, such as the last book, yesterday's book, or one of the listed books, also when they only say what it was about. Never only to go back",
);
const OWN: (&str, &str) = (
    "own",
    "open one of the books the reader added, listed as own books",
);
const UNDO: (&str, &str) = (
    "undo",
    "says the app did the wrong thing or should take back its last action, in any language",
);
const NAMES: [&str; 11] = [
    "kitabolo",
    "kitaabolo",
    "किताबोलो",
    "கிதாபோலோ",
    "কিতাবোলো",
    "కితాబోలో",
    "ಕಿತಾಬೋಲೋ",
    "કિતાબોલો",
    "ਕਿਤਾਬੋਲੋ",
    "കിതാബോലോ",
    "କିତାବୋଲୋ",
];
const NAME: &str = "ktbl";
const BOOK: &str = "ktb";
const COUNTS: [u32; 17] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 15, 20, 25, 30, 50, 100];
const FAINTLY_MEANT: f32 = 0.15;
/// Of 2, because two questions about it are added up. In tests a mere topic had up to 1.0 and a real
/// wish for an article 1.36 or more.
const ASKS_FOR_ARTICLE: f32 = 1.2;
const SURELY_ONE: f32 = 0.9;
const SURELY_TASTE: f32 = 0.6;
/// In tests a book about a language or from its writers had up to 0.28, and a wish to hear or see a language 0.92 or more.
const SURELY_TONGUE: f32 = 0.6;
/// How surely the words must change the last search, for each thing they were heard as. In tests whole
/// new wishes scored up to 0.23 and most changes 0.43 or more. Words that are vague by themselves, such as
/// "something shorter", scored 0.24 or more, and "I want something to read" 0.16.
const WHOLE_WISH: f32 = 0.35;
const VAGUE_WISH: f32 = 0.2;
const REFUSAL: f32 = 0.15;
const MORE_LIKE_IT: f32 = 0.5;
const UNKNOWN: f64 = 0.5;
/// In tests a wish to leave the front pages had 0.97 or more, and one for the first chapter 0.57.
const SURELY_FRONT: f32 = 0.8;
/// In tests a named result had 0.95 or more, and one that nobody named up to 0.8.
const SURELY_NAMED: f32 = 0.9;
/// In tests words to the family had 0.65 or more, and a worry told to the app 0.46.
const SURELY_THE_ROOM: f32 = 0.55;
const MEANT: &str = "Could these words be meant for the reading app? Answer no when they are said to a person in the room, such as a child or a family member, or are about the home, food, sleep, a television, a fan, a light, a door or a phone. Answer yes for a command about the book, the page, the reading voice or the app, even a very short one, for anything a person would say to a friendly librarian who talks with them, such as a question to the librarian about themselves, a question or an opinion about books, writers, characters, words or reading, how the reader feels or what fills their day, an answer to what the app just said, for a question about the story, for a question about nature, science, history or the world that an article answers, when they ask for a story, a scene or a book to be found, opened or shown, and when they name the app's own side lights, its microphone or its first screen.";
const STORY: &str = "Do the words describe an event, a character or an image from a story, a fable, a novel or a poem that the reader half remembers? Answer yes when a person, an animal or a thing does something or something happens to them, even in a few words. Answer no when they name a topic, a real person or a place to learn about, ask for facts, advice or news, or only give a title, a writer or a type of book.";
const ARTICLE: &str = "Does the reader ask for an article, an essay, Wikipedia, a website, news, today's facts or practical instructions, or ask a question about the real world that a few facts answer? Answer no when they only name a subject, a person or a place they want to read about, because a book can cover it, and when they want a book, a story or a poem.";
const VAGUE: &str = "Would a librarian have to ask what kind of thing the reader wants before looking for it? Answer yes when they only want something, anything, a book or a story, even a good, new or interesting one. Answer no when anything they said, first or last, even a single word, names or hints at a title, a writer, a subject, a kind of story, a person it is for, a feeling, a purpose or an event.";
const PART: &str = "Besides naming one certain book, does the reader say which scene or event in that book they want?";
const FRONT: &str = "Does the reader want to leave, skip or be done with the pages that come before the story in the open book, such as its index, contents, preface or introduction, or to be taken to where its main story itself begins? Answer no when they ask what such a page says or want it read, when they want to start the book again from its beginning, when they only want the next page, the next chapter, a page by its number or the very first page, when they want another book or story, and when they name something that happens in a story.";
/// Stands between a wish and what the reader changed about it.
pub const CHANGES: &str = "\nThe reader then changed that wish. Each change counts more than the wish, the newest first: ";
const TASTE: &str = "Does the reader say something lasting about themselves as a reader: what they always, usually or never like to read, a favourite kind of book or writer, or who they read with? Answer no for a wish for one book or story now, for a feeling, and for a command.";
const ONLY_CHANGES: &str = "Do these words only change or narrow that same wish, and make no full wish by themselves, such as shorter, funnier, easier, for children, by an Indian writer, not so sad, older, or only about one place, time or part of it? Answer no when they choose a result, ask for more of the same, refuse everything, give a command, or name a new subject, title, story or event.";
const TONGUE: &str = "Does the reader ask the app itself to speak, answer, read aloud or show its words in a language they name? Answer yes also when they want a story or a book told, read or shown in that language. Answer no when the language is only what a book teaches, is about, comes from or belongs to, such as Tamil poems, Punjabi folk tales or a book for learning Hindi, and when no language is named.";
const TIMED: &str = "Does the reader say how much time they have for reading or how long it may take, such as ten minutes, half an hour or one bus ride?";
const MISTAKE: &str = "Does the reader say that the app did the wrong thing, or ask to undo or take back what it just did?";

#[derive(Default, Clone, Deserialize)]
#[serde(default)]
pub struct Screen {
    pub open: Option<String>,
    pub cards: Vec<String>,
    pub past: Vec<String>,
    #[serde(skip)]
    pub own: Vec<String>,
    pub confirming: Option<String>,
    pub aloud: bool,
    pub last: Option<String>,
    pub talk: Option<String>,
    pub recent: Vec<String>,
    /// The screen that going back leads to.
    pub back: Option<String>,
    /// The words that brought the found pages on the screen.
    pub search: Option<String>,
    /// What those words were understood as, such as `material` for articles.
    pub search_kind: Option<String>,
    pub now: Now,
}

#[derive(Clone, Deserialize)]
#[serde(default)]
pub struct Now {
    pub title: String,
    pub page: u32,
    pub of: u32,
    pub language: String,
    pub speed: f64,
    pub volume: f64,
    pub letters: f64,
    pub lights: bool,
    pub night: bool,
    /// The colour of the pages by day, such as `warm`.
    pub paper: String,
    /// Whether the book is shown as pages to read by oneself.
    pub held: bool,
}

impl Default for Now {
    fn default() -> Self {
        Self {
            title: String::new(),
            page: 0,
            of: 0,
            language: String::new(),
            speed: 1.0,
            volume: 75.0,
            letters: 0.0,
            lights: true,
            night: false,
            paper: "white".to_owned(),
            held: false,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Intent {
    pub kind: String,
    pub sure: f32,
    pub item: usize,
    /// Whether one of the found pages was meant, whatever the reader wants done.
    #[serde(skip)]
    pub names_a_result: bool,
    pub count: u32,
    pub language: Option<String>,
    /// The app itself should use another language, which is more than naming one for a book.
    #[serde(skip)]
    pub changes_tongue: bool,
    pub meant: f32,
    /// Whether the reader told something about their taste that is worth remembering.
    pub taste: bool,
    /// Whether the reader said how much time they have to read.
    pub timed: bool,
    /// How surely the words only change the last search, so that they mean nothing without it.
    pub changes: f32,
    /// Whether no other number of pages was heard, so that one page is really what was asked.
    #[serde(skip)]
    pub single: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    Do,
    Check,
    Reply,
    Ignore,
}

impl Intent {
    pub fn controls(&self) -> bool {
        !self.searches()
            && !["question", "pick", "other", "own", "yes", "no"].contains(&self.kind.as_str())
    }

    pub fn searches(&self) -> bool {
        ["scene", "book", "material", "mood", "unsure"].contains(&self.kind.as_str())
    }

    /// Whether this is the last wish with a change, such as a shorter book. What makes little sense by
    /// itself is more likely a change than a whole wish.
    pub fn changes_search(&self) -> bool {
        let needed = match self.kind.as_str() {
            "other" => REFUSAL,
            "unsure" | "chat" | "none" => VAGUE_WISH,
            "book" | "scene" | "material" | "mood" => WHOLE_WISH,
            "more" => MORE_LIKE_IT,
            _ => return false,
        };
        self.changes >= needed
    }

    /// What to do when no command is clear: answer if the words were for the app, else stay silent.
    /// With no book open the reader came to talk, and soon after an answer they are likely to go on.
    fn unclear(&self, reading: bool, aloud: bool, talking: bool) -> Act {
        let (meant, chat) = match (reading, aloud) {
            (_, true) => (0.7, 0.85),
            (true, _) => (0.5, 0.5),
            _ if talking => (0.1, 0.0),
            _ => (0.3, 0.0),
        };
        let doubtful = !reading && self.kind == "none" && self.sure < SURELY_THE_ROOM;
        if self.meant >= meant || self.kind == "chat" && self.sure >= chat || doubtful {
            Act::Reply
        } else {
            Act::Ignore
        }
    }

    pub fn act(&self, reading: bool, aloud: bool, talking: bool) -> Act {
        let (sure, fair) = match self.kind.as_str() {
            "none" | "chat" => return self.unclear(reading, aloud, talking),
            _ if self.searches() && reading => (0.75, 0.4),
            _ if self.searches() => (0.0, 0.0),
            "close" | "mute" | "sleep" | "home" | "language" | "done" | "remove" => (0.65, 0.4),
            // Showing the help does no harm.
            "help" => (0.3, 0.3),
            _ => (0.4, 0.4),
        };
        let about_the_room = match self.kind.as_str() {
            "question" | "mute" | "searches" | "add" | "help" => false,
            // Both can be taken back, and the words name the shelf.
            "remove" | "library" if self.sure >= 0.9 => false,
            "yes" | "no" => self.meant < 0.5,
            "undo" => self.meant < 0.3,
            "bigger" | "smaller" | "original" | "goto" | "goto_chapter" | "end" => false,
            // The end of a news programme sounds like a wish for news.
            "material" if self.meant < FAINTLY_MEANT => true,
            // On the first screen a wish is acted on even when it was barely understood.
            _ if self.searches() => !reading && self.meant < FAINTLY_MEANT && self.sure < 0.35,
            _ => self.meant < FAINTLY_MEANT,
        };
        match self.sure {
            _ if about_the_room => Act::Ignore,
            // Many real wishes for a story score this low, so only one that would close a page is questioned.
            _ if self.searches() && reading && self.meant < FAINTLY_MEANT => Act::Check,
            s if s >= sure => Act::Do,
            _ if self.meant >= 0.8 && self.kind != "mute" => {
                if self.controls() {
                    Act::Do
                } else {
                    Act::Reply
                }
            }
            s if s >= fair => Act::Check,
            _ => self.unclear(reading, aloud, talking),
        }
    }
}

fn describe(screen: &Screen) -> Value {
    json!({
        "open_book": screen.open, "found_pages": screen.cards, "read_before": screen.past,
        "own_books": screen.own, "app_just_asked": screen.confirming,
        "reading_aloud_now": screen.aloud, "app_just_did": screen.last, "just_said_before": screen.talk,
    })
}

fn kinds(screen: &Screen) -> Map<String, Value> {
    let mut list: Vec<(&str, &str)> = ALWAYS.to_vec();
    if screen.open.is_some() {
        list.extend(READING);
        if screen.aloud {
            list.extend(ALOUD);
        }
    }
    if !screen.cards.is_empty() {
        list.extend(FOUND);
        list.push(FURTHER);
    }
    if screen.back.is_some() {
        list.push(if screen.open.is_some() {
            BEHIND
        } else {
            BEHIND_ONLY
        });
    }
    if screen.last.is_some() {
        list.push(UNDO);
    }
    if !screen.past.is_empty() {
        list.push(BEFORE);
    }
    if !screen.own.is_empty() {
        list.push(OWN);
    }
    list.into_iter()
        .map(|(name, about)| (name.to_owned(), about.into()))
        .collect()
}

fn which(items: &[String], about: &str) -> Value {
    let mut choices: Map<String, Value> = items
        .iter()
        .enumerate()
        .map(|(n, item)| {
            (
                (n + 1).to_string(),
                format!("number {}: {item}", n + 1).into(),
            )
        })
        .collect();
    choices.insert("0".to_owned(), "none of these, or not said".into());
    json!({"type": "choice", "instructions": about, "criteria": choices})
}

fn questions(screen: &Screen) -> Value {
    let mut out = Map::new();
    out.insert(
        "want".to_owned(),
        json!({"type": "choice", "instructions": ASK, "criteria": kinds(screen)}),
    );
    let lists = [
        (
            "pick",
            &screen.cards,
            "Which found page does the reader choose, by its place in the list or by its title?",
        ),
        (
            "past",
            &screen.past,
            "Which book read or found before does the reader mean? They are listed newest first, and number 1 is the one read last, so 'the last book' is number 1. Those marked as never opened were only found.",
        ),
        (
            "own",
            &screen.own,
            "Which of their own books does the reader mean?",
        ),
    ];
    for (name, items, about) in lists {
        if !items.is_empty() {
            out.insert(name.to_owned(), which(items, about));
        }
    }
    if let Some(asked) = &screen.confirming {
        let about = format!("The app just asked: {asked} How does the reader answer?");
        let answers = json!({"yes": "yes, agrees, do it", "no": "no, refuses, leave it", "neither": "says something else"});
        out.insert(
            "answer".to_owned(),
            json!({"type": "choice", "instructions": about, "criteria": answers}),
        );
    }
    if screen.open.is_some() {
        out.insert(
            "front".to_owned(),
            json!({"type": "noul", "instructions": FRONT}),
        );
        let mut counts: Map<String, Value> = COUNTS
            .iter()
            .map(|n| (n.to_string(), format!("{n}").into()))
            .collect();
        counts.insert(
            "0".to_owned(),
            "no number of pages or chapters is said".into(),
        );
        out.insert(
            "count".to_owned(),
            json!({"type": "choice", "instructions": "How many pages or chapters does the reader want to move?", "criteria": counts}),
        );
    }
    if screen.last.is_some() {
        out.insert(
            "mistake".to_owned(),
            json!({"type": "noul", "instructions": MISTAKE}),
        );
    }
    out.insert(
        "story".to_owned(),
        json!({"type": "noul", "instructions": STORY}),
    );
    out.insert(
        "part".to_owned(),
        json!({"type": "noul", "instructions": PART}),
    );
    out.insert(
        "article".to_owned(),
        json!({"type": "noul", "instructions": ARTICLE}),
    );
    out.insert(
        "vague".to_owned(),
        json!({"type": "noul", "instructions": VAGUE}),
    );
    if let Some(search) = &screen.search {
        let search = search.replace(CHANGES, ", but ");
        let about = format!(
            "The reader searched for: {search} The results are on the screen. {ONLY_CHANGES}"
        );
        out.insert(
            "changes".to_owned(),
            json!({"type": "noul", "instructions": about}),
        );
    }
    out.insert(
        "tongue".to_owned(),
        json!({"type": "noul", "instructions": TONGUE}),
    );
    out.insert(
        "timed".to_owned(),
        json!({"type": "noul", "instructions": TIMED}),
    );
    out.insert(
        "taste".to_owned(),
        json!({"type": "noul", "instructions": TASTE}),
    );
    out.insert(
        "meant".to_owned(),
        json!({"type": "noul", "instructions": MEANT}),
    );
    let mut languages: Map<String, Value> = LANGUAGES
        .iter()
        .map(|l| (l.0.to_owned(), l.1.into()))
        .collect();
    languages.insert("none".to_owned(), "no language is named".into());
    out.insert(
        "language".to_owned(),
        json!({"type": "choice", "instructions": "Which language does the reader ask to change to?", "criteria": languages}),
    );
    out.into()
}

/// The app's name in every script, and "kitab bolo", which speech to text often writes for it.
fn calls_the_app(said: &str) -> bool {
    let said = said.to_lowercase();
    let split = ["किताब बोलो", "kitab bolo", "kitaab bolo"];
    NAMES.iter().any(|n| said.contains(n))
        || split.iter().any(|n| {
            said.strip_prefix(n)
                .is_some_and(|rest| rest.trim().len() > 3)
        })
}

/// The app's name as speech to text should expect it, as the JSON list Sarvam wants. With it, the name
/// is heard in any language, and "Gita bolo" is not written instead.
pub fn names() -> String {
    json!(NAMES).to_string()
}

fn is_book(word: &str) -> bool {
    sounds(word) == BOOK && !word.ends_with(is_o)
}

/// How many of the first words make up the app's name. Bengali "ekta bhalo" has the same consonants,
/// so the first sound must be the K and not a vowel.
fn name_at_start(words: &[&str]) -> Option<usize> {
    let first = words.first()?.chars().find(|c| c.is_alphabetic())?;
    if sounds(&first.to_string()) != "k" {
        return None;
    }
    // "Bring a book" and "take the book" have the same consonants as the name, but after the whole word
    // for a book only "bolo" or "olo" can finish it.
    let book = words.iter().take(3).position(|w| is_book(w));
    if let Some(next) = book.and_then(|at| words.get(at + 1)) {
        let next = next.to_lowercase();
        // Punjabi speech to text writes the name as "books lo", which nobody says for taking books.
        let written_so = words.contains(&"ਕਿਤਾਬਾਂ") && next == "ਲੋ";
        if !next.starts_with(is_o) && !sounds(&next).starts_with('b') && !written_so {
            return None;
        }
    }
    (1..=words.len().min(3)).find(|&n| sounds(&words[..n].concat()) == NAME)
}

/// The letter O, which Indian scripts keep at the same places of their blocks.
fn is_o(c: char) -> bool {
    c == 'o'
        || matches!(c as u32, code @ 0x900..=0xD7F if matches!(code % 0x80, 0x11..=0x14 | 0x49..=0x4C))
}

/// The words with the app's name at their start written properly, however speech to text spelled it.
fn addressed(said: &str) -> Option<String> {
    let words: Vec<&str> = said.split_whitespace().collect();
    let name = name_at_start(&words)?;
    let rest = words[name..].join(" ");
    (!rest.is_empty()).then(|| format!("Kitabolo, {rest}"))
}

/// The consonants of the words in any Indian script or Latin letters, so that "किताब बोलो" and "Kita bolo" agree.
fn sounds(said: &str) -> String {
    let mut out = String::new();
    for c in said.to_lowercase().chars() {
        // Indian scripts keep the same letters at the same places of their own block of 128.
        let sound = match c as u32 {
            code @ 0x900..=0xD7F => match code % 0x80 {
                0x15 | 0x16 => 'k',
                0x1F | 0x20 | 0x24 | 0x25 => 't',
                0x2A..=0x2D => 'b',
                0x32..=0x34 => 'l',
                0x15..=0x39 => '?',
                _ => continue,
            },
            _ if "aeiouy".contains(c) => continue,
            _ => match c {
                'k' | 'q' | 'c' => 'k',
                't' => 't',
                'b' | 'p' => 'b',
                'l' => 'l',
                _ if c.is_alphabetic() => '?',
                _ => continue,
            },
        };
        if !out.ends_with(sound) {
            out.push(sound);
        }
    }
    out
}

#[derive(Deserialize)]
struct Calls {
    sleep: Vec<String>,
    wake: Vec<String>,
    filler: Vec<String>,
}

static CALLS: LazyLock<Calls> = LazyLock::new(|| {
    serde_json::from_str(include_str!("calls.json")).expect("calls.json is valid")
});

/// "sleep" or "wake" when the words are only the app's name and such a call. Anything more is a request.
pub fn call(said: &str) -> Option<&'static str> {
    let said = said.to_lowercase();
    let words: Vec<&str> = said
        .split(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || c == '।')
        .filter(|w| !w.is_empty())
        .collect();
    let name = name_at_start(&words)?;
    let rest = &words[name..];
    let has = |list: &[String], word: &str| list.iter().any(|w| w == word);
    let known = |w: &&str| has(&CALLS.sleep, w) || has(&CALLS.wake, w) || has(&CALLS.filler, w);
    if !rest.iter().all(known) {
        return None;
    }
    if rest.iter().any(|w| has(&CALLS.sleep, w)) {
        return Some("sleep");
    }
    (rest.is_empty() || rest.iter().any(|w| has(&CALLS.wake, w))).then_some("wake")
}

/// Whether a sleeping app was called. A wrong wake-up does less harm than not hearing its name.
pub fn wakes(said: &str) -> bool {
    let words: Vec<&str> = said.split_whitespace().collect();
    calls_the_app(said) || (0..words.len()).any(|n| name_at_start(&words[n..]).is_some())
}

fn count_in(said: &str, chosen: &str) -> u32 {
    match numbers_in(said).as_slice() {
        [only] => *only,
        _ => chosen.parse().unwrap_or(0),
    }
    .clamp(1, 1000)
}

fn numbers_in(text: &str) -> Vec<u32> {
    let plain: String = text.chars().map(crate::desk::ascii_digit).collect();
    plain
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

/// Which shelf a wish goes to. Books come first, and articles only when the words ask for one. A wish
/// that says nothing about what to read needs a question, not a search.
fn sorted(kind: &str, article: f32, vague: f32) -> &str {
    match kind {
        "mood" => "mood",
        _ if article >= ASKS_FOR_ARTICLE => "material",
        "unsure" if vague >= 0.3 => "unsure",
        _ if vague >= 0.6 => "unsure",
        _ => "book",
    }
}

pub async fn understand(sarvam: &Sarvam, said: &str, screen: &Screen) -> Result<Intent> {
    let said = said.trim_end_matches(['।', '.', ' ', '\n']);
    let called = addressed(said);
    let named = called.is_some() || calls_the_app(said);
    let said = &called.unwrap_or_else(|| said.replace("किताब बोलो", "किताबोलो"));
    let state = json!({"screen": describe(screen), "reader_said": said});
    let reply = sarvam.decide(&state, &questions(screen)).await?;
    let choice = |name: &str| {
        reply[name]["choice"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let sureness =
        |name: &str, kind: &str| reply[name]["probabilities"][kind].as_f64().unwrap_or(0.0) as f32;
    let noul = |name: &str| reply[name]["noul"].as_f64().unwrap_or(0.0) as f32;
    let mistake = noul("mistake");
    let result = choice("pick");
    let answer = choice("answer");
    let mut kind = choice("want");
    let mut sure = sureness("want", &kind);
    if kind == "book" && sureness("want", "scene") > 0.15 {
        kind = "scene".to_owned();
        sure += sureness("want", "scene");
    }
    // Going back to a book is easily heard in a bare "go back", which then has some weight of its own.
    if kind == "past" && screen.open.is_none() && sureness("want", "goback") > 0.1 {
        sure += sureness("want", "goback");
        kind = "goback".to_owned();
    }
    // "Bring a book" sounds like a call to the app, and without the name it is a wish for a book.
    if kind == "awake" && !named && said.split_whitespace().any(is_book) {
        kind = "unsure".to_owned();
    }
    let story = noul("story");
    let (search, vague) = (
        ["material", "book", "unsure", "mood"].contains(&kind.as_str()),
        ["none", "chat", "language"].contains(&kind.as_str()) && sure < 0.7,
    );
    if search && kind != "book" && story > 0.25 || vague && story > 0.4 && screen.open.is_none() {
        (kind, sure) = ("scene".to_owned(), sure.max(story));
    } else if search || kind == "scene" && story < 0.1 {
        kind = sorted(
            &kind,
            noul("article") + sureness("want", "material"),
            noul("vague"),
        )
        .to_owned();
    }
    // A book that is named together with something that happens in it is opened at that scene.
    let part = noul("part");
    if part > 0.5 && ["book", "past", "unsure"].contains(&kind.as_str()) {
        (kind, sure) = ("scene".to_owned(), sure.max(part));
    }
    let front = noul("front");
    if front >= SURELY_FRONT {
        (kind, sure) = ("story".to_owned(), front);
    }
    if answer == "yes" || answer == "no" {
        sure = sureness("answer", &answer);
        kind = answer;
    } else if mistake > 0.5
        && sure < 0.8
        && !["scene", "book", "other", "none"].contains(&kind.as_str())
    {
        (kind, sure) = ("undo".to_owned(), mistake);
    }
    Ok(Intent {
        taste: noul("taste") >= SURELY_TASTE,
        timed: noul("timed") > 0.5,
        changes_tongue: noul("tongue") >= SURELY_TONGUE,
        changes: noul("changes"),
        item: choice(&kind).parse().unwrap_or(0),
        names_a_result: result != "0" && sureness("pick", &result) >= SURELY_NAMED,
        language: (kind == "language")
            .then(|| choice("language"))
            .filter(|l| l != "none"),
        count: count_in(said, &choice("count")),
        single: numbers_in(said).iter().all(|&n| n == 1)
            && (reply["count"].is_null()
                || sureness("count", "0") + sureness("count", "1") >= SURELY_ONE),
        meant: if named {
            1.0
        } else {
            reply["meant"]["noul"].as_f64().unwrap_or(UNKNOWN) as f32
        },
        kind,
        sure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bringing_a_book_is_not_the_name() {
        for said in [
            "किताब लाओ",
            "किताब ला दो",
            "Kitab lao",
            "किताब ले लो",
            "কিতাব লও",
            "कोई किताब लाओ",
        ] {
            assert_eq!(
                (call(said), addressed(said), wakes(said)),
                (None, None, false),
                "{said}"
            );
        }
        for said in [
            "किताब बोलो",
            "Kitab olo",
            "Kita bolo",
            "किताबोलो",
            "கிதாபோலோ",
            "కితాబ్ బోలో",
            "કિતાબ ઓલો",
        ] {
            assert_eq!(call(said), Some("wake"), "{said}");
        }
    }

    #[test]
    fn offers_only_what_the_screen_allows() {
        let first = kinds(&Screen::default());
        assert!(
            first.contains_key("scene")
                && !first.contains_key("next")
                && !first.contains_key("yes")
        );
        let reading = Screen {
            open: Some("Alice".into()),
            confirming: Some("Close?".into()),
            ..Screen::default()
        };
        assert!(
            kinds(&reading).contains_key("next") && questions(&reading).get("answer").is_some()
        );
        assert!(!kinds(&reading).contains_key("pick"));
        assert!(!kinds(&reading).contains_key("undo") && !kinds(&reading).contains_key("stop"));
        let aloud = Screen {
            aloud: true,
            last: Some("turned the page".into()),
            ..reading
        };
        assert!(kinds(&aloud).contains_key("undo") && kinds(&aloud).contains_key("stop"));
    }

    #[test]
    fn overheard_talk_never_replaces_the_open_page() {
        let heard = |kind: &str, sure| Intent {
            kind: kind.into(),
            sure,
            meant: 1.0,
            ..Intent::default()
        };
        let maybe = |kind: &str, sure| Intent {
            meant: 0.6,
            ..heard(kind, sure)
        };
        assert_eq!(maybe("scene", 0.6).act(true, false, false), Act::Check);
        assert_eq!(heard("scene", 0.3).act(true, false, false), Act::Reply);
        assert_eq!(heard("scene", 0.6).act(false, false, false), Act::Do);
        assert_eq!(maybe("close", 0.5).act(true, false, false), Act::Check);
        assert_eq!(heard("close", 0.5).act(true, false, false), Act::Do);
        assert_eq!(heard("next", 0.5).act(true, false, false), Act::Do);
        assert_eq!(heard("next", 0.2).act(true, false, false), Act::Do);
        assert_eq!(heard("chat", 0.9).act(false, false, false), Act::Reply);
        let to_a_child = |kind: &str| Intent {
            meant: 0.05,
            ..heard(kind, 0.95)
        };
        assert_eq!(to_a_child("none").act(false, false, false), Act::Ignore);
        let doubtful = Intent {
            sure: 0.4,
            ..to_a_child("none")
        };
        assert_eq!(doubtful.act(false, false, false), Act::Reply);
        assert_eq!(doubtful.act(true, false, false), Act::Ignore);
        assert_eq!(to_a_child("undo").act(true, false, false), Act::Ignore);
        assert_eq!(to_a_child("stop").act(true, false, false), Act::Ignore);
        assert_eq!(to_a_child("scene").act(true, true, false), Act::Check);
        assert_eq!(to_a_child("scene").act(false, false, false), Act::Do);
        assert_eq!(to_a_child("question").act(true, false, false), Act::Do);
        assert_eq!(to_a_child("yes").act(true, false, false), Act::Ignore);
        assert_eq!(to_a_child("pick").act(false, false, false), Act::Ignore);
        assert_eq!(heard("yes", 0.9).act(true, false, false), Act::Do);
    }

    #[test]
    fn books_come_before_articles() {
        assert_eq!(sorted("material", 0.9, 0.1), "book");
        assert_eq!(sorted("material", 1.4, 0.7), "material");
        assert_eq!(sorted("scene", 0.1, 0.1), "book");
        assert_eq!(sorted("book", 0.1, 0.9), "unsure");
        assert_eq!(sorted("unsure", 0.8, 0.9), "unsure");
        assert_eq!(sorted("unsure", 0.1, 0.1), "book");
        assert_eq!(sorted("mood", 1.4, 0.9), "mood");
    }

    #[test]
    fn knows_its_own_name() {
        assert!(calls_the_app("किताब बोलो, क्या तुम सुन रहे हो") && calls_the_app("Kitabolo stop"));
        assert!(!calls_the_app("किताब बोलो") && !calls_the_app("यह किताब बंद करो"));
    }

    #[test]
    fn writes_its_name_properly() {
        for said in [
            "કિતા બોલો, સુઈ જા",
            "కితా బోలో, నిద్ర పో",
            "Kitab bolo, ghumiye poro",
        ] {
            assert!(
                addressed(said).is_some_and(|s| s.starts_with("Kitabolo, ")),
                "{said}"
            );
        }
        for said in ["किताब लो और जाओ", "किताब बंद करो", "Kitabolo", "खाना खा लो"]
        {
            assert_eq!(addressed(said), None, "{said}");
        }
    }

    #[test]
    fn hears_its_name_in_any_spelling() {
        for called in [
            "किताबोलो, सुनो",
            "किताब बोलो उठो",
            "ਕਿਤਾਬਾਂ ਲੋ ਉੱਠੋ",
            "ಕಿತಾಪೋಲು ಕೇಳು",
            "কিতা বলো, শোনো",
            "किता बोलो विनु",
            "Kitabo lo stop.",
            "கிதாபோலோ",
        ] {
            assert!(wakes(called), "{called}");
        }
        for other in [
            "खाना खा लो",
            "कितने बजे हैं",
            "what about tomorrow",
            "किताब लो और पढ़ने बैठो",
            "একটা ভালো বই দাও",
            "अगला पन्ना",
        ] {
            assert!(!wakes(other), "{other}");
        }
    }

    #[test]
    fn matches_calls_without_a_model() {
        for said in [
            "किताबोलो, बंद हो जाओ।",
            "Kitabo lo stop.",
            "Kita bolo, go to sleep.",
            "किताब बोलो सो जाओ",
        ] {
            assert_eq!(call(said), Some("sleep"), "{said}");
        }
        for said in [
            "किताब बोलो, सुनो।",
            "KitaboLo, wake up.",
            "किताबोलो",
            "কিতা বলো, শোনো।",
            "ಕಿತಾಪೋಲು ಕೇಳು.",
        ] {
            assert_eq!(call(said), Some("wake"), "{said}");
        }
        for said in [
            "किताबोलो, पढ़ना बंद करो",
            "किताब बंद करो",
            "बंद करो",
            "किताबोलो उठो, अगला पन्ना दिखाओ",
        ] {
            assert_eq!(call(said), None, "{said}");
        }
    }

    #[test]
    fn reads_numbers_in_any_digits() {
        assert_eq!(numbers_in("chapter 3 ka page 40"), [3, 40]);
        assert_eq!(numbers_in("पेज ४० पर जाओ"), [40]);
        assert!(numbers_in("agla panna").is_empty());
        assert_eq!(count_in("5 पन्ने पीछे", "0"), 5);
        assert_eq!(
            (count_in("पाँच पन्ने", "5"), count_in("agla panna", "0")),
            (5, 1)
        );
    }
}
