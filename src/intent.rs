use crate::{desk::LANGUAGES, sarvam::Sarvam};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const ASK: &str = "A reader talks to a voice reading app in any Indian language or English. The microphone is always on, so some speech is not meant for the app. What does the reader want?";

const ALWAYS: &[(&str, &str)] = &[
    (
        "scene",
        "describes something that happens in a story: a person, animal or thing doing something, however short, even family scenes such as a mother telling a story. Also: find or open the story in which something happens",
    ),
    (
        "book",
        "asks for a book only by its title, its writer or its type, such as a detective story, without telling any event from it",
    ),
    (
        "mood",
        "only shares their own feeling, such as lonely, sad or bored",
    ),
    (
        "unsure",
        "wants a new book or any story without saying which, or does not know what to read",
    ),
    ("home", "go to the first screen"),
    (
        "library",
        "open the library, the shelf of the reader's books",
    ),
    ("finished", "see the list of scenes the reader has finished"),
    (
        "language",
        "change the language the app and the book are shown or read in, such as: Tamil mein padho, Hindi mein karo",
    ),
    ("mute", "turn the microphone off or stop listening"),
    ("help", "asks what the app can do or how to use it"),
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
        "turn to the next page, such as: page palto, panna palto, aage",
    ),
    ("back", "turn to the previous page"),
    ("goto", "go to a page by its number"),
    ("chapter", "go to the next chapter"),
    ("chapter_back", "go to the previous chapter"),
    ("start", "go to the beginning of this book"),
    (
        "read",
        "start reading aloud, or keep on reading, such as: padho, sunao, aage padhte raho",
    ),
    (
        "close",
        "close the open book or tab, such as: kitaab band karo",
    ),
    ("done", "says they have finished reading this page or scene"),
    (
        "original",
        "show the book in the language it was written in",
    ),
    ("slower", "read slower, slower speed, such as: dheere, halu"),
    ("faster", "read faster"),
    ("bigger", "make the letters bigger"),
    ("smaller", "make the letters smaller"),
    ("lights", "turn the side lights on or off"),
];
const ALOUD: &[(&str, &str)] = &[
    ("again", "read the same part aloud again"),
    (
        "stop",
        "stop reading aloud, wait, or be quiet, also a bare: stop it, band karo, bas",
    ),
    (
        "louder",
        "louder, raise the volume, such as: zor se, mothyane, unchi awaaz",
    ),
    (
        "softer",
        "quieter, lower the volume, such as: dheemi awaaz, halki awaaz",
    ),
];
const FOUND: &[(&str, &str)] = &[
    (
        "pick",
        "chooses one of the found pages on the screen, by its place or its title, such as: pehla wala kholo, the second one, haan yahi",
    ),
    (
        "other",
        "refuses all the found pages on the screen and says nothing about what they want instead",
    ),
];
const BEFORE: (&str, &str) = (
    "past",
    "go back to a book that is already open or was read before, such as the last book, yesterday's book, or one of the listed books",
);
const OWN: (&str, &str) = (
    "own",
    "open one of the books the reader added, listed as own books",
);
const UNDO: (&str, &str) = (
    "undo",
    "says the app did the wrong thing or should take back its last action, such as: undo, no not this, wrong one, take it back, nahi ye nahi, galat, wapas karo",
);
const MEANT: &str = "Could these words be meant for the reading app? Answer no when they are said to a person in the room, such as a child or a family member, or are about the home, food, sleep, a television, a fan, a light, a door or a phone. Answer yes for a command about the book, the page, the reading voice or the app, even a very short one, for a question about the story, and when they name the app's own side lights, its microphone or its first screen.";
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
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Intent {
    pub kind: String,
    pub sure: f32,
    pub item: usize,
    pub number: Option<u32>,
    pub language: Option<String>,
    pub meant: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Act {
    Do,
    Check,
    Ignore,
}

impl Intent {
    pub fn searches(&self) -> bool {
        ["scene", "book", "mood", "unsure"].contains(&self.kind.as_str())
    }

    pub fn act(&self, reading: bool) -> Act {
        let (sure, fair) = match self.kind.as_str() {
            "none" => return Act::Ignore,
            _ if self.searches() && reading => (0.75, 0.4),
            _ if self.searches() => (0.35, 0.0),
            "close" | "mute" | "home" | "language" | "done" => (0.65, 0.4),
            _ => (0.4, 0.4),
        };
        let about_the_room = match self.kind.as_str() {
            "question" | "mute" => false,
            "yes" | "no" => self.meant < 0.5,
            _ => self.meant < 0.15 && !self.searches(),
        };
        match self.sure {
            _ if about_the_room => Act::Ignore,
            s if s >= sure => Act::Do,
            s if s >= fair => Act::Check,
            _ => Act::Ignore,
        }
    }
}

fn describe(screen: &Screen) -> Value {
    json!({
        "open_book": screen.open, "found_pages": screen.cards, "read_before": screen.past,
        "own_books": screen.own, "app_just_asked": screen.confirming,
        "reading_aloud_now": screen.aloud, "app_just_did": screen.last,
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
            "Which book read before does the reader mean? They are listed newest first, and number 1 is the one read last.",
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
    if screen.last.is_some() {
        out.insert(
            "mistake".to_owned(),
            json!({"type": "noul", "instructions": MISTAKE}),
        );
    }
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

fn numbers_in(text: &str) -> Vec<u32> {
    let plain: String = text.chars().map(crate::desk::ascii_digit).collect();
    plain
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

pub async fn understand(sarvam: &Sarvam, said: &str, screen: &Screen) -> Result<Intent> {
    let said = said.trim_end_matches(['।', '.', ' ', '\n']);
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
    let mistake = reply["mistake"]["noul"].as_f64().unwrap_or(0.0) as f32;
    let answer = choice("answer");
    let mut kind = choice("want");
    let mut sure = sureness("want", &kind);
    if kind == "book" && sureness("want", "scene") > 0.15 {
        kind = "scene".to_owned();
        sure += sureness("want", "scene");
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
    let mut number = None;
    if kind == "goto" {
        number = match numbers_in(said).as_slice() {
            [only] => Some(*only),
            _ => {
                let system = "The reader asks to go to a page of the open book. Output only the number of that page in digits, or 0 if there is none.";
                numbers_in(&sarvam.chat(system, said, 8).await?)
                    .first()
                    .copied()
                    .filter(|&n| n > 0)
            }
        };
    }
    Ok(Intent {
        item: choice(&kind).parse().unwrap_or(0),
        language: (kind == "language")
            .then(|| choice("language"))
            .filter(|l| l != "none"),
        number,
        meant: reply["meant"]["noul"].as_f64().unwrap_or(1.0) as f32,
        kind,
        sure,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            item: 0,
            number: None,
            language: None,
            meant: 1.0,
        };
        assert_eq!(heard("scene", 0.6).act(true), Act::Check);
        assert_eq!(heard("scene", 0.3).act(true), Act::Ignore);
        assert_eq!(heard("scene", 0.6).act(false), Act::Do);
        assert_eq!(heard("close", 0.5).act(true), Act::Check);
        assert_eq!(heard("next", 0.5).act(true), Act::Do);
        assert_eq!(heard("next", 0.2).act(true), Act::Ignore);
        assert_eq!(heard("none", 0.9).act(false), Act::Ignore);
        let to_a_child = |kind: &str| Intent {
            meant: 0.05,
            ..heard(kind, 0.95)
        };
        assert_eq!(to_a_child("undo").act(true), Act::Ignore);
        assert_eq!(to_a_child("stop").act(true), Act::Ignore);
        assert_eq!(to_a_child("question").act(true), Act::Do);
        assert_eq!(to_a_child("yes").act(true), Act::Ignore);
        assert_eq!(to_a_child("pick").act(false), Act::Ignore);
        assert_eq!(heard("yes", 0.9).act(true), Act::Do);
    }

    #[test]
    fn reads_numbers_in_any_digits() {
        assert_eq!(numbers_in("chapter 3 ka page 40"), [3, 40]);
        assert_eq!(numbers_in("पेज ४० पर जाओ"), [40]);
        assert!(numbers_in("agla panna").is_empty());
    }
}
