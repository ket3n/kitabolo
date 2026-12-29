use std::collections::HashMap;

const FIRST: usize = 5;
const LATEST: usize = 7;
const NEWEST: usize = 3;
const LONGEST: usize = 420;
const PASSAGES: usize = 8;
const MOST_ASKED: usize = 12;
/// Words that ask, and say nothing about what is asked.
const ASKING: &[&str] = &[
    "what", "who", "whom", "whose", "why", "how", "where", "when", "which", "did", "does", "was",
    "were", "are", "has", "have", "had", "the", "and", "for", "with", "from", "that", "this",
    "there", "they", "his", "her", "him", "she", "you", "your", "can", "could", "would", "tell",
    "about",
];
/// A word that often stands without a capital letter inside sentences is no name.
const MOSTLY: usize = 4;

fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut from = 0;
    text.split(|c: char| !c.is_alphanumeric() && !crate::library::is_sign(c))
        .map(move |word| {
            let at = from + text[from..].find(word).unwrap_or(0);
            from = at + word.len();
            (at, word)
        })
        .filter(|(_, word)| !word.is_empty())
}

/// The place of a name in a paragraph, as whole words.
fn place(line: &str, name: &str) -> Option<usize> {
    line.match_indices(name).map(|(at, _)| at).find(|&at| {
        let joins =
            |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || crate::library::is_sign(c));
        !joins(line[..at].chars().next_back()) && !joins(line[at + name.len()..].chars().next())
    })
}

/// So much of a paragraph around a name that it can be understood.
fn around(line: &str, at: usize) -> String {
    let before = line[..at].chars().count();
    let skipped = before.saturating_sub(LONGEST / 2);
    let part: String = line.chars().skip(skipped).take(LONGEST).collect();
    part.replace(crate::library::VERSE, " ")
}

/// A book and a page may write the same apostrophe in two ways.
fn straight(text: &str) -> String {
    text.replace(['’', '‘'], "'")
}

/// The name itself in a word as it was tapped, without quotes around it or an owner's ending.
pub fn bare(tapped: &str) -> String {
    let word = straight(tapped);
    let outer = |c: char| !c.is_alphanumeric() && !crate::library::is_sign(c);
    let word = word.trim_matches(outer);
    let name = word.strip_suffix("'s").or_else(|| word.strip_suffix("'S"));
    name.unwrap_or(word).to_owned()
}

/// Where a name was met: the first times, when a story says who somebody is, and the latest.
pub fn met(pages: &[String], name: &str) -> Vec<String> {
    let name = straight(name.trim());
    if name.chars().count() < 2 {
        return Vec::new();
    }
    let lines = pages.iter().flat_map(|page| page.lines());
    let mut all: Vec<String> = lines
        .map(straight)
        .filter_map(|line| Some(around(&line, place(&line, &name)?)))
        .collect();
    if all.len() > FIRST + LATEST {
        all.drain(FIRST..all.len() - LATEST);
    }
    all
}

/// The same places as a text that tells the first ones from the latest.
pub fn in_order(met: &[String]) -> String {
    let (first, latest) = met.split_at(met.len() - NEWEST.min(met.len() / 2));
    if latest.is_empty() {
        return first.join("\n");
    }
    let (first, latest) = (first.join("\n"), latest.join("\n"));
    format!("From the beginning on:\n{first}\n\nMost recently:\n{latest}")
}

/// The words that the book itself writes as names, the most frequent first.
pub fn names(pages: &[String]) -> Vec<String> {
    let mut plain: HashMap<&str, usize> = HashMap::new();
    let mut named: HashMap<&str, usize> = HashMap::new();
    for line in pages.iter().flat_map(|page| page.lines()) {
        for (at, word) in words(line) {
            let inside = |c: char| c.is_alphabetic() || c == ',';
            if !word.starts_with(char::is_uppercase) {
                *plain.entry(word).or_default() += 1;
            } else if word.chars().count() > 2 && line[..at].trim_end().ends_with(inside) {
                *named.entry(word).or_default() += 1;
            }
        }
    }
    let mut names: Vec<(&str, usize)> = named
        .into_iter()
        .filter(|(word, times)| {
            let plain = plain.get(word.to_lowercase().as_str()).unwrap_or(&0);
            *times >= plain * MOSTLY
        })
        .collect();
    names.sort_by_key(|&(word, times)| (std::cmp::Reverse(times), word));
    names.into_iter().map(|(word, _)| word.to_owned()).collect()
}

/// Those of the names that stand in a question.
pub fn asked_for(question: &str, names: &[String]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (_, word) in words(question) {
        let same = |name: &&String| name.to_lowercase() == word.to_lowercase();
        if let Some(name) = names.iter().find(same).filter(|n| !found.contains(n)) {
            found.push(name.clone());
        }
    }
    found.truncate(3);
    found
}

/// A text without any sentence marks still has to be cut somewhere.
fn parts(sentence: &str) -> impl Iterator<Item = &str> {
    let mut left = sentence;
    std::iter::from_fn(move || {
        let end = left.char_indices().nth(LONGEST).map_or(left.len(), |c| c.0);
        let (part, rest) = left.split_at(end);
        left = rest;
        (!part.is_empty()).then_some(part)
    })
}

/// Whole sentences of a paragraph, joined to pieces of about LONGEST letters.
fn pieces(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let sentences = line.split_inclusive(['.', '!', '?', '।']);
    for sentence in sentences.flat_map(parts) {
        let last = out.last_mut().unwrap();
        if !last.is_empty() && last.chars().count() + sentence.chars().count() > LONGEST {
            out.push(sentence.to_owned());
        } else {
            last.push_str(sentence);
        }
    }
    out
}

/// The same word with another ending, such as "find" and "finding".
fn alike(asked: &str, word: &str) -> bool {
    let length = asked.chars().count();
    let kept = if length > 5 { length - 2 } else { length };
    let end = asked.char_indices().nth(kept).map_or(asked.len(), |c| c.0);
    word.starts_with(&asked[..end]) && word.chars().count() <= length + 3
}

/// The words of a question that say what it is about, the longest first.
fn telling(question: &str) -> Vec<&str> {
    let mut asked: Vec<&str> = words(question).map(|(_, word)| word).collect();
    asked.retain(|word| word.chars().count() > 2 && !ASKING.contains(word));
    asked.sort_unstable_by_key(|word| (std::cmp::Reverse(word.chars().count()), *word));
    asked.dedup();
    asked.truncate(MOST_ASKED);
    asked
}

/// Passages of the pages read so far that hold the rarer words of a question, in the order of the book.
pub fn told(pages: &[String], question: &str) -> Vec<String> {
    let all: Vec<String> = pages
        .iter()
        .flat_map(|page| page.lines())
        .flat_map(pieces)
        .collect();
    let low = straight(question).to_lowercase();
    let asked = telling(&low);
    let mut places = vec![Vec::new(); asked.len()];
    for (n, piece) in all.iter().enumerate() {
        let low = piece.to_lowercase();
        let mut held = [false; MOST_ASKED];
        for (_, word) in words(&low) {
            for (at, wanted) in asked.iter().enumerate() {
                held[at] = held[at] || alike(wanted, word);
            }
        }
        for (at, places) in places.iter_mut().enumerate() {
            if held[at] {
                places.push(n);
            }
        }
    }
    let mut marks = vec![0.0; all.len()];
    for places in places {
        let rare = (all.len() as f64 / places.len().max(1) as f64).ln();
        for n in places {
            marks[n] += rare;
        }
    }
    let best = marks.iter().copied().fold(0.0, f64::max);
    let mut good: Vec<usize> = (0..all.len())
        .filter(|&n| marks[n] > 0.0 && marks[n] >= best / 2.0)
        .collect();
    good.sort_by(|&a, &b| marks[b].total_cmp(&marks[a]));
    good.truncate(PASSAGES);
    good.sort_unstable();
    good.into_iter()
        .map(|n| all[n].replace(crate::library::VERSE, " "))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Vec<String> {
        let first =
            "Long ago the good lady Hippolita, wife of Manfred, prayed. The castle was cold.";
        let mut pages = vec![first.to_owned()];
        pages.extend((0..30).map(|n| format!("Then came Manfred again, for the {n}th time.")));
        pages.push("At last Manfred wept.\nManfredson laughed.".to_owned());
        pages
    }

    #[test]
    fn remembers_the_first_and_the_latest_times() {
        let met = met(&book(), "Manfred");
        assert_eq!(met.len(), FIRST + LATEST);
        assert!(met[0].contains("wife of Manfred") && met.last().unwrap().contains("wept"));
        assert!(super::met(&book(), "Conrad").is_empty() && super::met(&book(), "a").is_empty());
    }

    #[test]
    fn finds_a_name_however_it_was_tapped() {
        for tapped in [
            "Silver’s",
            "Silver's",
            "Silver’",
            "“Silver",
            "Silver",
            "SILVER’S",
        ] {
            assert_eq!(bare(tapped).to_lowercase(), "silver", "{tapped}");
        }
        assert_eq!(bare("O’Brien’s"), "O'Brien");
        assert_eq!(bare("सिल्वर"), "सिल्वर");
        let pages = ["Then O'Brien came.\nO’Brien’s hat was Silver's.".to_owned()];
        assert_eq!(met(&pages, &bare("O’Brien’s")).len(), 2);
        assert_eq!(met(&pages, &bare("Silver’s")).len(), 1);
    }

    #[test]
    fn tells_the_latest_times_from_the_first() {
        let met = |n: usize| (0..n).map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(in_order(&met(1)), "0");
        assert!(in_order(&met(3)).ends_with("0\n1\n\nMost recently:\n2"));
        assert!(in_order(&met(12)).ends_with("8\n\nMost recently:\n9\n10\n11"));
    }

    #[test]
    fn finds_what_was_told_long_ago() {
        let mut pages = vec!["My father kept the Admiral Benbow inn. He was often ill.".to_owned()];
        pages.extend(
            (0..40).map(|n| format!("On day {n} the ship sailed on. What a wind there was!")),
        );
        assert!(told(&pages, "What is the name of the inn?")[0].contains("Admiral Benbow"));
        assert!(told(&pages, "Was the father ill?")[0].contains("ill"));
        assert!(
            told(&pages, "What did they do?").is_empty() && told(&pages, "जहाज कहाँ है?").is_empty()
        );
        let many: String = (100..250).map(|n| format!("w{n} ")).collect();
        assert_eq!(telling(&many).len(), MOST_ASKED);
        assert_eq!(telling("what was the inn inn called"), ["called", "inn"]);
        let long = "One short sentence. ".repeat(60);
        assert!(
            pieces(&long)
                .iter()
                .all(|piece| piece.chars().count() <= LONGEST)
        );
        assert_eq!(pieces(&long).concat(), long);
        let unmarked = "शब्द ".repeat(400);
        assert!(
            pieces(&unmarked)
                .iter()
                .all(|piece| piece.chars().count() <= LONGEST)
        );
        assert_eq!(pieces(&unmarked).concat(), unmarked);
    }

    #[test]
    fn a_name_is_what_the_book_writes_as_one() {
        let found = |q: &str| asked_for(q, &names(&book()));
        assert_eq!(found("who is manfred?"), ["Manfred"]);
        assert_eq!(
            found("Is Hippolita the wife of Manfred"),
            ["Hippolita", "Manfred"]
        );
        assert!(found("Why was the castle cold? Then what?").is_empty());
    }

    #[test]
    fn cuts_long_paragraphs_in_any_script() {
        let line = format!(
            "{}मैनफ्रेड आया। {}",
            "बहुत दिन हुए। ".repeat(60),
            "फिर रात हुई। ".repeat(60)
        );
        let met = met(&[line], "मैनफ्रेड");
        assert!(met[0].contains("मैनफ्रेड") && met[0].chars().count() <= LONGEST);
    }
}
