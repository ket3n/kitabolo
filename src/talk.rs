use crate::sarvam::Sarvam;
use anyhow::Result;

const SYSTEM: &str = include_str!("talk.txt");
const MOST_WORDS: usize = 32;
/// Longer replies are not read aloud.
const LONGEST_REPLY: usize = 400;
const MOST_CHOICES: usize = 3;
const LONGEST_CHOICE: usize = 40;
/// What a good librarian does in each kind of conversation. Only the one that fits is given to the
/// model, because with all of them it works through the whole list in every reply.
fn task(occasion: &str) -> &'static str {
    match occasion {
        "greeting" => {
            "They greet you. Greet them back and ask which book or article they are looking for."
        }
        "thanks" => {
            "They thank you or are pleased. Answer kindly, and say you are there when they want something else to read."
        }
        "self" => {
            "They ask about you. Answer truthfully: you find books, stories, scenes and articles, keep their shelf, and read aloud in Hindi, Marathi, Tamil, Bengali, Telugu, Kannada, Gujarati, Punjabi and English."
        }
        "outside" => {
            "They ask for something that you cannot do, because it has nothing to do with books or reading. Say sorry, that you cannot help with that, and offer a book or a story close to what they spoke about."
        }
        "mood" => {
            "They share a feeling. Show in a few words that you understood it, and ask what kind of book would suit them now."
        }
        "unsure" => {
            "They want something to read but have not said enough to choose it. Ask the one question that helps most, such as the kind of story, the subject or who it is for. Build on what they told you, and never ask what was already asked or answered."
        }
        _ => {
            "You did not understand them. Say so, and ask them to say once more which book, story or article they want."
        }
    }
}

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

fn read(reply: &str) -> Option<(String, Vec<String>)> {
    let line = |name: &str| reply.lines().find_map(|l| l.trim().strip_prefix(name));
    let text = line("REPLY:").or_else(|| reply.lines().find(|l| !l.trim().is_empty()))?;
    let choices = line("CHOICES:").filter(|c| c.trim() != "NONE");
    let choices = choices.into_iter().flat_map(|c| c.split('|'));
    let mut choices: Vec<String> = choices
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty() && c.chars().count() <= LONGEST_CHOICE)
        .take(MOST_CHOICES)
        .collect();
    if choices.len() < 2 {
        choices.clear();
    }
    let text = brief(text.split('|').next()?);
    // Choices without a question are the model filling in the line.
    if !text.contains('?') {
        choices.clear();
    }
    (!text.is_empty()).then_some((text, choices))
}

/// What a librarian says next, and what the reader may choose from. `before` holds what the reader said
/// and what was answered. There are no examples, because the model repeats their subjects.
pub async fn reply(
    sarvam: &Sarvam,
    before: &[(String, String)],
    said: &str,
    known: Option<&str>,
    occasion: &str,
    language: &str,
) -> Result<Option<(String, Vec<String>)>> {
    let system = SYSTEM
        .replace("{task}", task(occasion))
        .replace("{language}", language);
    let before: Vec<(&str, String)> = before
        .iter()
        .map(|(reader, answer)| (reader.as_str(), format!("REPLY: {answer}\nCHOICES: NONE")))
        .collect();
    let before: Vec<(&str, &str)> = before.iter().map(|(r, a)| (*r, a.as_str())).collect();
    let said = match known {
        Some(known) => format!("(What you know about them: {known})\n{said}"),
        None => said.to_owned(),
    };
    Ok(read(&sarvam.follow(&system, &before, &said, 200).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_reply_and_its_choices() {
        let is = |text: &str, choices: &[&str]| {
            let choices = choices.iter().map(|c| (*c).to_owned()).collect();
            Some((text.to_owned(), choices))
        };
        assert_eq!(read("REPLY: नमस्ते!\nCHOICES: NONE"), is("नमस्ते!", &[]));
        assert_eq!(
            read("REPLY: Which?\nCHOICES: a | b |"),
            is("Which?", &["a", "b"])
        );
        assert_eq!(read("REPLY: Which?\nCHOICES: a"), is("Which?", &[]));
        assert_eq!(read("\nHello"), is("Hello", &[]));
        let long = "One two three. ".repeat(20);
        assert_eq!(brief(&long).split_whitespace().count(), 30);
        assert!(brief(&"word ".repeat(300)).chars().count() <= LONGEST_REPLY + 1);
        assert_eq!(read("REPLY: "), None);
        assert_eq!(read(""), None);
    }
}
