use crate::{desk::LANGUAGES, intent::Screen, sarvam::Sarvam};
use anyhow::Result;
use serde::Deserialize;

const SYSTEM: &str = include_str!("talk.txt");
const PRESENT: &str = include_str!("present.txt");
const CHOOSE: &str = "Name the one or two that fit the wish best, each with its place in the list, its title and a short reason, then ask which one to open.";
const ONLY: &str = "Give its place in the list and its title, say in a few words why it fits, then ask whether to open it.";
const OPENS: &str =
    "Say that you are opening it now, with its title but without its number. Ask nothing.";
const NEAR: &str =
    "You could not find exactly what they described, and these only come close. Say that first.";
const BRIEFLY: &str = "one sentence of at most 12 words";
const FULLY: &str = "two or three short sentences and at most 45 words";
const SOLD: &str = "They asked for {title}. It cannot be opened here, and shops that sell it are on the screen. Say that first.";
const MOST_WORDS: usize = 60;
/// Longer replies are not read aloud.
const LONGEST_REPLY: usize = 500;
const LONGEST_WISH: usize = 280;
const MOST_CHOICES: usize = 3;
const LONGEST_CHOICE: usize = 40;
/// The first sentences, up to about as many words as can be listened to comfortably.
fn brief(text: &str) -> String {
    let mut out = String::new();
    for sentence in text.split_inclusive(['.', '?', '!', '।']) {
        let words = |t: &str| t.split_whitespace().count();
        if !out.is_empty() && words(&out) + words(sentence) > MOST_WORDS {
            break;
        }
        out.push_str(sentence);
    }
    let out = out.trim();
    let end = out.char_indices().nth(LONGEST_REPLY).map(|(at, _)| at);
    match end.and_then(|at| out[..at].rfind(' ')) {
        Some(at) => format!("{}…", &out[..at]),
        None => out.to_owned(),
    }
}

#[derive(Debug, PartialEq)]
pub enum Turn {
    Say(String, Vec<String>),
    /// The whole wish, gathered from the conversation. Empty when the last words say it all.
    Look(String),
}

fn read(reply: &str) -> Option<Turn> {
    let line = |name: &str| {
        let found = reply.lines().find_map(|l| l.trim().strip_prefix(name));
        found
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.eq_ignore_ascii_case("none"))
    };
    if line("DO:") == Some("LOOK") {
        let wish = line("WISH:").unwrap_or_default();
        return Some(Turn::Look(wish.chars().take(LONGEST_WISH).collect()));
    }
    let labelled = ["DO:", "SAY:", "CHOICES:", "WISH:"];
    let plain = || {
        let mut lines = reply.lines().map(str::trim);
        lines.find(|l| !l.is_empty() && !labelled.iter().any(|name| l.starts_with(name)))
    };
    let text = brief(line("SAY:").or_else(plain)?);
    let mut choices: Vec<String> = line("CHOICES:")
        .into_iter()
        .flat_map(|c| c.split('|'))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty() && c.chars().count() <= LONGEST_CHOICE)
        .take(MOST_CHOICES)
        .collect();
    // Choices without a question are the model filling in the line.
    if choices.len() < 2 || !text.contains('?') {
        choices.clear();
    }
    Some(Turn::Say(text, choices))
}

fn situation(screen: &Screen, known: Option<&str>) -> String {
    let mut out = match &screen.open {
        Some(book) => format!(
            "The reader has this open: {book}. Words such as \"this book\", \"this writer\" or \"he\" mean the open one, and a question about it is TALK."
        ),
        None => "No book is open.".to_owned(),
    };
    if !screen.cards.is_empty() {
        let search = screen.search.as_deref().unwrap_or("their wish");
        out += &format!(" On the screen you show what you found for \"{search}\":");
        for (n, card) in screen.cards.iter().enumerate() {
            out += &format!(" {}: {card}.", n + 1);
        }
    }
    let shelf: Vec<&str> = screen.past.iter().take(6).map(String::as_str).collect();
    if !shelf.is_empty() {
        out += &format!(" On their shelf: {}.", shelf.join("; "));
    }
    if let Some(known) = known {
        out += &format!(" What you know about their taste: {known}");
    }
    out
}

/// What the librarian does next. `before` holds what the reader said and what was answered, oldest
/// first, and an empty answer stands for a search.
pub async fn turn(
    sarvam: &Sarvam,
    before: &[(String, String)],
    said: &str,
    screen: &Screen,
    known: Option<&str>,
    language: &str,
) -> Result<Option<Turn>> {
    let languages: Vec<&str> = LANGUAGES.iter().map(|l| l.1).collect();
    let system = SYSTEM
        .replace("{languages}", &languages.join(", "))
        .replace("{language}", language)
        .replace("{situation}", &situation(screen, known));
    let before: Vec<(&str, String)> = before
        .iter()
        .map(|(reader, answer)| {
            let kind = if answer.contains('?') { "ASK" } else { "TALK" };
            let reply = if answer.is_empty() {
                format!("DO: LOOK\nSAY: NONE\nCHOICES: NONE\nWISH: {reader}")
            } else {
                format!("DO: {kind}\nSAY: {answer}\nCHOICES: NONE\nWISH: NONE")
            };
            (reader.as_str(), reply)
        })
        .collect();
    let before: Vec<(&str, &str)> = before.iter().map(|(r, a)| (*r, a.as_str())).collect();
    Ok(read(&sarvam.follow(&system, &before, said, 300).await?))
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Way {
    #[default]
    Here,
    Bring,
    Shop,
    Site,
}

/// A result as the reader sees it.
#[derive(Deserialize)]
pub struct Shown {
    pub title: String,
    pub by: String,
    pub why: String,
    #[serde(default)]
    way: Way,
}

fn introduction(
    results: &[Shown],
    near: bool,
    opens: bool,
    sold: Option<&str>,
    language: &str,
) -> Option<String> {
    let listed: Vec<String> = results
        .iter()
        .enumerate()
        .filter(|(_, r)| matches!(r.way, Way::Here | Way::Bring))
        .map(|(n, r)| {
            let note = if r.why.is_empty() { "no note" } else { &r.why };
            format!("{}. {} by {}. Note: {note}", n + 1, r.title, r.by)
        })
        .collect();
    let task = match listed.len() {
        0 => return None,
        1 if opens && results.len() == 1 => OPENS,
        1 => ONLY,
        _ => CHOOSE,
    };
    let first = match sold {
        Some(title) => SOLD.replace("{title}", title),
        None if near => NEAR.to_owned(),
        None => String::new(),
    };
    Some(
        PRESENT
            .replace("{task}", task)
            .replace("{length}", if task == OPENS { BRIEFLY } else { FULLY })
            .replace("{near}", &first)
            .replace("{language}", language)
            .replace("{results}", &listed.join("\n")),
    )
}

/// What the librarian says about the results, or nothing if none of them can be opened. With `opens` the only one is opened right after it.
pub async fn present(
    sarvam: &Sarvam,
    wish: &str,
    results: &[Shown],
    near: bool,
    opens: bool,
    sold: Option<&str>,
    language: &str,
) -> Result<Option<String>> {
    let Some(system) = introduction(results, near, opens, sold, language) else {
        return Ok(None);
    };
    let said = sarvam.follow(&system, &[], wish, 200).await?;
    Ok(Some(brief(&said)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refuses_an_unknown_way() {
        let result = json!({"title": "Kim", "by": "", "why": "", "way": "other"});
        assert!(serde_json::from_value::<Shown>(result).is_err());
    }

    fn shown(title: &str, way: &str) -> Shown {
        let mut result = json!({"title": title, "by": "", "why": ""});
        if !way.is_empty() {
            result["way"] = way.into();
        }
        serde_json::from_value(result).unwrap()
    }

    #[test]
    fn names_only_readable_results_at_their_screen_numbers() {
        let results = [
            shown("Sold", "shop"),
            shown("Kim", "bring"),
            shown("External", "site"),
            shown("Emma", "here"),
        ];
        let prompt = introduction(&results, true, false, None, "English").unwrap();
        assert!(prompt.contains("2. Kim") && prompt.contains("4. Emma"));
        assert!(!prompt.contains("Sold") && !prompt.contains("External"));
        assert!(prompt.contains(CHOOSE) && prompt.contains(NEAR));
        let one = introduction(&results[..2], false, false, None, "English").unwrap();
        assert!(one.contains(ONLY) && one.contains("2. Kim") && !one.contains("Sold"));
    }

    #[test]
    fn has_no_words_of_its_own_when_nothing_can_be_opened() {
        let results = [shown("Sold", "shop"), shown("External", "site")];
        for (opens, sold) in [(false, None), (true, None), (false, Some("Sold"))] {
            assert!(introduction(&results, true, opens, sold, "English").is_none());
        }
    }

    #[test]
    fn says_first_that_the_book_asked_for_is_only_for_sale() {
        let results = [shown("Atomic Habits", "shop"), shown("Walden", "here")];
        let prompt = introduction(&results, true, false, Some("Atomic Habits"), "English").unwrap();
        assert!(prompt.contains("They asked for Atomic Habits.") && !prompt.contains(NEAR));
        assert!(prompt.contains("2. Walden") && !prompt.contains("1. Atomic Habits"));
    }

    #[test]
    fn announces_opening_only_a_single_readable_result() {
        for way in ["here", "bring", ""] {
            let prompt = introduction(&[shown("Emma", way)], false, true, None, "English").unwrap();
            assert!(prompt.contains(OPENS) && prompt.contains("1. Emma"));
        }
        let results = [shown("Kim", "bring"), shown("Emma", "here")];
        assert!(
            introduction(&results, false, true, None, "English")
                .unwrap()
                .contains(CHOOSE)
        );
    }

    #[test]
    fn reads_what_the_librarian_does() {
        let says = |text: &str, choices: &[&str]| {
            let choices = choices.iter().map(|c| (*c).to_owned()).collect();
            Some(Turn::Say(text.to_owned(), choices))
        };
        assert_eq!(
            read("DO: TALK\nSAY: नमस्ते!\nCHOICES: NONE\nWISH: NONE"),
            says("नमस्ते!", &[])
        );
        assert_eq!(
            read("DO: ASK\nSAY: Which?\nCHOICES: a | b |\nWISH: NONE"),
            says("Which?", &["a", "b"])
        );
        assert_eq!(read("SAY: Which?\nCHOICES: a"), says("Which?", &[]));
        assert_eq!(read("SAY: Good.\nCHOICES: a | b"), says("Good.", &[]));
        assert_eq!(read("\nHello"), says("Hello", &[]));
        assert_eq!(
            read("DO: LOOK\nSAY: NONE\nCHOICES: NONE\nWISH: sad sea stories"),
            Some(Turn::Look("sad sea stories".to_owned()))
        );
        assert_eq!(
            read("DO: LOOK\nWISH: NONE"),
            Some(Turn::Look(String::new()))
        );
        assert_eq!(read("DO: TALK\nSAY: Hm.\nWISH: x"), says("Hm.", &[]));
        assert_eq!(read("DO: TALK\nSAY: NONE\nCHOICES: NONE\nWISH: NONE"), None);
        assert_eq!(read(""), None);
        let long = "One two three. ".repeat(30);
        assert_eq!(brief(&long).split_whitespace().count(), 60);
        assert!(brief(&"word ".repeat(300)).chars().count() <= LONGEST_REPLY + 1);
    }
}
