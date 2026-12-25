use crate::index::letter;
use anyhow::Result;
use serde::Serialize;
use std::{collections::HashMap, path::Path};

const LAST_FREE_YEAR: u32 = 1965;

/// Editions checked by hand. 164: Mercier, died 1875. 1184 and 16865: published in the 1840s and
/// 1916 with no translator named. 804, 1079, 23245: written in English.
const CHECKED: &[u32] = &[164, 804, 1079, 1184, 16865, 23245];
/// 2518 names only one of its several translators.
const REFUSED: &[u32] = &[2518];

#[derive(Default)]
struct Editions {
    english: usize,
    translated: usize,
    foreign: usize,
}

#[derive(Clone, Serialize)]
pub struct Entry {
    pub id: u32,
    pub title: String,
    pub author: String,
    pub free: bool,
    #[serde(skip)]
    pub people: String,
}

pub struct Catalogue(Vec<(Vec<String>, Entry)>);

pub fn title_words(title: &str) -> Vec<String> {
    let low = title.to_lowercase().replace(['\'', '’'], "");
    let main = low.split([';', ':', '\n']).next().unwrap_or_default();
    let mut words: Vec<String> = main
        .split(|c: char| !c.is_numeric() && !letter(c))
        .filter(|w| {
            !w.is_empty() && !["the", "a", "an", "of", "and", "in", "adventures"].contains(w)
        })
        .map(str::to_owned)
        .collect();
    words.sort_unstable();
    words.dedup();
    words
}

pub fn same_writer(asked: &str, author: &str) -> Option<bool> {
    let unknown = |s: &str| {
        s.is_empty()
            || ["anonymous", "various", "unknown", "traditional"]
                .iter()
                .any(|w| s.contains(w))
    };
    let (asked, author) = (asked.to_lowercase(), author.to_lowercase());
    if unknown(&asked) || unknown(&author) {
        return None;
    }
    let surname: String = asked.split_whitespace().last()?.chars().take(4).collect();
    Some(
        author
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(&surname)),
    )
}

pub fn likeness(asked: &[String], asked_author: &str, title: &[String], author: &str) -> f32 {
    if asked.is_empty() || title.is_empty() {
        return 0.0;
    }
    let shared = asked.iter().filter(|w| title.contains(w)).count() as f32;
    let distinct = asked.iter().any(|w| w.chars().count() >= 6);
    let base = if shared as usize == asked.len() && distinct {
        0.7 + 0.3 * shared / title.len() as f32
    } else {
        shared / (asked.len() + title.len()) as f32 * 2.0
            - 0.1 * (shared < title.len() as f32) as u8 as f32
    };
    match same_writer(asked_author, author) {
        Some(true) => base + 0.1,
        Some(false) => base - 0.5,
        None => base,
    }
}

fn died(name: &str) -> Option<u32> {
    let years = name.split('[').next()?.trim();
    if years.ends_with("BCE") || ["Valmiki", "Vyasa", "Kalidasa"].contains(&years) {
        return Some(0);
    }
    if years.contains("active ") {
        return None;
    }
    years
        .trim_end_matches('?')
        .rsplit_once('-')?
        .1
        .trim()
        .parse()
        .ok()
}

fn out_of_copyright(people: &str) -> bool {
    let mut writers = people
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.contains("[Illustrator]"))
        .peekable();
    writers.peek().is_some() && writers.all(|p| died(p).is_some_and(|year| year <= LAST_FREE_YEAR))
}

fn plain_authors(people: &str) -> impl Iterator<Item = &str> {
    people
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.contains('['))
}

fn hidden_translator(people: &str, editions: &HashMap<String, Editions>) -> bool {
    !people.contains("[Translator]")
        && plain_authors(people)
            .filter_map(|p| editions.get(p))
            .any(|e| e.foreign > e.english || (e.translated > 0 && e.translated * 3 >= e.english))
}

pub fn unnamed_translator(people: &str, text: &str) -> bool {
    let top = text[..text.floor_char_boundary(4000)].to_lowercase();
    let credits = |line: &str| {
        ["translated by", "translated from", "translator"]
            .iter()
            .any(|w| line.contains(w))
    };
    !people.contains("[Translator]")
        && top
            .lines()
            .any(|line| credits(line) && !line.contains("by the author"))
}

pub fn spoken_name(name: &str) -> String {
    let name = name.split(['[', '(', ';']).next().unwrap_or_default();
    let parts: Vec<&str> = name
        .split(',')
        .map(str::trim)
        .filter(|p| !p.starts_with(|c: char| c.is_ascii_digit()))
        .collect();
    match parts.as_slice() {
        [last, first, ..] => format!("{first} {last}"),
        [only] => (*only).to_owned(),
        [] => String::new(),
    }
}

impl Catalogue {
    pub fn open(path: &Path) -> Result<Self> {
        let mut rows = csv::Reader::from_path(path)?
            .into_records()
            .collect::<Result<Vec<_>, _>>()?;
        rows.retain(|row| &row[1] == "Text");
        let mut editions: HashMap<String, Editions> = HashMap::new();
        for row in &rows {
            let translated = row[5].contains("[Translator]");
            for author in plain_authors(&row[5]) {
                let seen = editions.entry(author.to_owned()).or_default();
                seen.english += (&row[4] == "en") as usize;
                seen.translated += (&row[4] == "en" && translated) as usize;
                seen.foreign += (&row[4] != "en" && !translated) as usize;
            }
        }
        let mut out = Vec::new();
        for row in rows.iter().filter(|row| &row[4] == "en") {
            let id: u32 = row[0].parse()?;
            let people: Vec<&str> = row[5]
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            let free = out_of_copyright(&row[5])
                && !REFUSED.contains(&id)
                && (CHECKED.contains(&id) || !hidden_translator(&row[5], &editions));
            let title = row[3].replace('\n', ": ");
            out.push((
                title_words(&title),
                Entry {
                    id,
                    title,
                    author: people.first().map(|p| spoken_name(p)).unwrap_or_default(),
                    free,
                    people: row[5].to_owned(),
                },
            ));
        }
        Ok(Self(out))
    }

    pub fn get(&self, id: u32) -> Option<&Entry> {
        self.0.iter().map(|e| &e.1).find(|e| e.id == id)
    }

    pub fn find(&self, title: &str, author: &str) -> Option<&Entry> {
        let asked = title_words(title);
        self.0
            .iter()
            .map(|(words, e)| {
                (
                    likeness(&asked, author, words, &e.author) + 0.05 * e.free as u8 as f32,
                    e,
                )
            })
            .filter(|(score, _)| *score >= 0.75)
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.id.cmp(&a.1.id)))
            .map(|(_, e)| e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn like(asked: &str, by: &str, title: &str, author: &str) -> f32 {
        likeness(&title_words(asked), by, &title_words(title), author)
    }

    #[test]
    fn same_title_by_another_writer_is_another_book() {
        assert!(
            like(
                "The Alchemist",
                "Paulo Coelho",
                "The Alchemist",
                "Ben Jonson"
            ) < 0.6
        );
        assert!(like("The Alchemist", "Ben Jonson", "The Alchemist", "Ben Jonson") > 0.9);
        assert!(
            like(
                "Crime and Punishment",
                "Fyodor Dostoevsky",
                "Crime and Punishment",
                "Dostoyevsky, Fyodor"
            ) > 0.9
        );
        assert!(
            like(
                "Arabian Nights",
                "Anonymous",
                "The Arabian Nights Entertainments",
                ""
            ) >= 0.6
        );
    }

    #[test]
    fn only_long_dead_writers_and_translators_are_free() {
        assert!(out_of_copyright("Tagore, Rabindranath, 1861-1941"));
        assert!(out_of_copyright(
            "Verne, Jules, 1828-1905; Towle, George M., 1841-1893 [Translator]"
        ));
        assert!(out_of_copyright(
            "Barrie, J. M., 1860-1937; Someone Modern [Illustrator]"
        ));
        assert!(!out_of_copyright(
            "Verne, Jules, 1828-1905; Walter, F. P., 1943-2024 [Translator]"
        ));
        assert!(!out_of_copyright(
            "Kafka, Franz, 1883-1924; Wyllie, David [Translator]"
        ));
        assert!(out_of_copyright(
            "Valmiki; Griffith, Ralph T. H., 1826-1906 [Translator]"
        ));
        assert!(!out_of_copyright(""));
        assert!(unnamed_translator(
            "Kafka, Franz, 1883-1924",
            "Metamorphosis\nTranslated by David Wyllie"
        ));
        assert!(!unnamed_translator(
            "Tagore, Rabindranath, 1861-1941",
            "[Translated from Bengali to English by the author]"
        ));
        assert!(!unnamed_translator("Barrie, J. M., 1860-1937", "Peter Pan"));
    }

    #[test]
    fn copyright_ends_sixty_years_after_death() {
        assert!(out_of_copyright("Writer, A., 1880-1965"));
        assert!(!out_of_copyright("Writer, A., 1880-1966"));
        assert!(!out_of_copyright("Green, Edwin, active 1880-1932"));
    }

    #[test]
    fn foreign_writers_need_a_named_translator() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("list.csv");
        let hesse = "\"Hesse, Hermann, 1877-1962\"";
        let verne = "\"Verne, Jules, 1828-1905\"";
        let rows = [
            "Text#,Type,Issued,Title,Language,Authors,Subjects".to_owned(),
            format!("1,Text,,Siddhartha,en,{hesse},"),
            format!("2,Text,,Siddhartha,de,{hesse},"),
            format!("3,Text,,Demian,de,{hesse},"),
            format!("164,Text,,Twenty Thousand Leagues,en,{verne},"),
            format!("5,Text,,Vingt mille lieues,fr,{verne},"),
            format!("6,Text,,Off on a Comet,en,{verne},"),
            "7,Text,,Round the World,en,\"Verne, Jules, 1828-1905; Towle, George, 1841-1893 [Translator]\",".to_owned(),
            "8,Text,,Emma,en,\"Austen, Jane, 1775-1817\",".to_owned(),
            "9,Text,,Emma,fr,\"Austen, Jane, 1775-1817; Someone [Translator]\",".to_owned(),
            "2518,Text,,Hungry Stones,en,\"Tagore, Rabindranath, 1861-1941\",".to_owned(),
        ];
        std::fs::write(&file, rows.join("\n")).unwrap();
        let list = Catalogue::open(&file).unwrap();
        let free: Vec<u32> = [1, 164, 6, 7, 8, 2518]
            .into_iter()
            .filter(|&id| list.get(id).unwrap().free)
            .collect();
        assert_eq!(free, [164, 7, 8]);
    }

    #[test]
    fn reads_years_and_names() {
        assert_eq!(died("Tagore, Rabindranath, 1861-1941"), Some(1941));
        assert_eq!(died("Phelan, T."), None);
        assert_eq!(died("Aesop, 621? BCE-565? BCE"), Some(0));
        assert_eq!(
            spoken_name("Barrie, J. M. (James Matthew), 1860-1937"),
            "J. M. Barrie"
        );
    }
}
