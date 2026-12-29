use std::collections::HashMap;

const FIRST: usize = 5;
const LATEST: usize = 7;
const NEWEST: usize = 3;
const LONGEST: usize = 420;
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

/// Where a name was met: the first times, when a story says who somebody is, and the latest.
pub fn met(pages: &[String], name: &str) -> Vec<String> {
    let name = name.trim();
    if name.chars().count() < 2 {
        return Vec::new();
    }
    let lines = pages.iter().flat_map(|page| page.lines());
    let mut all: Vec<String> = lines
        .filter_map(|line| Some(around(line, place(line, name)?)))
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
    fn tells_the_latest_times_from_the_first() {
        let met = |n: usize| (0..n).map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(in_order(&met(1)), "0");
        assert!(in_order(&met(3)).ends_with("0\n1\n\nMost recently:\n2"));
        assert!(in_order(&met(12)).ends_with("8\n\nMost recently:\n9\n10\n11"));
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
