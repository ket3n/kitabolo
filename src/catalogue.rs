use crate::{
    index::{self, letter},
    looks::look_of,
};
use anyhow::Result;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

const LAST_FREE_YEAR: u32 = 1965;

/// Editions checked by hand. 164: Mercier, died 1875. 1184 and 16865: published in the 1840s and
/// 1916 with no translator named. 804, 1079, 23245: written in English.
const CHECKED: &[u32] = &[164, 804, 1079, 1184, 16865, 23245];
/// 2518 names only one of its several translators.
const REFUSED: &[u32] = &[2518];

/// Nationalism and nationalist are the same subject.
const STEM: usize = 7;
const COMPLETE: &str = "complete";
/// A few titles are a whole page long.
const LONGEST_TITLE: usize = 300;

fn shorter(title: String) -> String {
    match title.char_indices().nth(LONGEST_TITLE) {
        Some((end, _)) => {
            let end = title[..end].rfind(' ').unwrap_or(end);
            format!("{}…", &title[..end])
        }
        None => title,
    }
}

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
    #[serde(skip)]
    pub look: Option<&'static str>,
}

#[derive(Default)]
pub struct Catalogue {
    entries: Vec<(Vec<String>, Entry)>,
    ids: HashMap<u32, u32>,
    titles: HashMap<String, Vec<u32>>,
    subjects: HashMap<String, Vec<u32>>,
}

fn subjects(text: &str, mut each: impl FnMut(String)) {
    index::words_of(text, |word, stem| {
        let root = stem.filter(|s| s.chars().count() >= 3).unwrap_or(word);
        if root.chars().count() >= 3 {
            each(root.chars().take(STEM).collect());
        }
    });
}

/// The title before its volume, and the volume.
fn parts(title: &str) -> (&str, Option<&str>) {
    let mut words = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let mark = |w: &&str| w.eq_ignore_ascii_case("vol") || w.eq_ignore_ascii_case("volume");
    match (words.find(mark), words.next()) {
        (Some(mark), Some(number)) => {
            let end = mark.as_ptr() as usize - title.as_ptr() as usize;
            (&title[..end], Some(number.trim_start_matches('0')))
        }
        _ => (title, None),
    }
}

pub fn volume(title: &str) -> Option<&str> {
    parts(title).1
}

/// The words of a book's title, without its volume or "Complete" when neither was asked for.
pub fn words_beside(asked: &str, title: &str) -> Vec<String> {
    if volume(asked).is_some() {
        return title_words(title);
    }
    let mut words = title_words(parts(title).0);
    if is_complete(title) && !is_complete(asked) {
        words.retain(|w| w != COMPLETE);
    }
    words
}

/// Whether the title ends in "Complete", leaving out what stands in brackets.
fn is_complete(title: &str) -> bool {
    let outside: String = title
        .split('(')
        .enumerate()
        .map(|(n, part)| {
            if n == 0 {
                part
            } else {
                part.split_once(')').map_or("", |p| p.1)
            }
        })
        .collect();
    let main = outside.split([';', ':']).next().unwrap_or_default();
    let mut words = main.split_whitespace();
    let last = words.next_back().unwrap_or_default();
    words.next().is_some() && last.eq_ignore_ascii_case(COMPLETE)
}

/// Whether a book may be the one asked for. Without a volume in what was asked, any volume may be.
pub fn fits_volume(asked: &str, title: &str) -> bool {
    match (volume(asked), volume(title)) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        (asked, _) => asked.is_none(),
    }
}

/// Books in one volume go first, then the first volume.
pub fn volume_order(title: &str) -> u32 {
    volume(title).map_or(0, |v| v.parse().unwrap_or(u32::MAX))
}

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

/// Whether every illustrator is named and died long enough ago. Nobody named means that nobody knows.
pub fn free_pictures(people: &str) -> bool {
    let drew = |p: &&str| {
        ["[Illustrator]", "[Engraver]", "[Artist]"]
            .iter()
            .any(|r| p.contains(r))
    };
    let mut artists = people.split(';').map(str::trim).filter(drew).peekable();
    artists.peek().is_some() && artists.all(|p| died(p).is_some_and(|year| year <= LAST_FREE_YEAR))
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
        let mut out = Self::default();
        for row in rows.into_iter().filter(|row| &row[4] == "en") {
            let id: u32 = row[0].parse()?;
            let people: Vec<&str> = row[5]
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            let free = out_of_copyright(&row[5])
                && !REFUSED.contains(&id)
                && (CHECKED.contains(&id) || !hidden_translator(&row[5], &editions));
            let title = row[3].lines().collect::<Vec<_>>().join(": ");
            let n = out.entries.len() as u32;
            out.ids.insert(id, n);
            let words = title_words(&title);
            for word in &words {
                out.titles.entry(word.clone()).or_default().push(n);
            }
            if free {
                subjects(&format!("{title} {}", &row[6]), |word| {
                    let list = out.subjects.entry(word).or_default();
                    if list.last() != Some(&n) {
                        list.push(n);
                    }
                });
            }
            out.entries.push((
                words,
                Entry {
                    id,
                    title: shorter(title),
                    author: people.first().map(|p| spoken_name(p)).unwrap_or_default(),
                    free,
                    people: row[5].to_owned(),
                    look: look_of(&row[6], row.get(8).unwrap_or_default()),
                },
            ));
        }
        Ok(out)
    }

    /// Free books whose title or subjects have the most of these words, the rarest words first.
    pub fn about(&self, words: &str, most: usize) -> Vec<&Entry> {
        let mut stems = Vec::new();
        subjects(words, |word| stems.push(word));
        stems.sort_unstable();
        stems.dedup();
        let mut scores = rustc_hash::FxHashMap::default();
        for list in stems.iter().filter_map(|s| self.subjects.get(s)) {
            let weight = (self.entries.len() as f32 / (1 + list.len()) as f32).ln();
            for &n in list {
                *scores.entry(n).or_insert(0.0_f32) += weight;
            }
        }
        let mut scored: Vec<_> = scores
            .into_iter()
            .map(|(n, score)| (score, &self.entries[n as usize].1))
            .collect();
        scored.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.id.cmp(&b.1.id)));
        let mut seen = HashSet::new();
        scored
            .into_iter()
            .map(|(_, e)| e)
            .filter(|e| seen.insert((&e.title, &e.author)))
            .take(most)
            .collect()
    }

    /// A free book with exactly this title, by this writer if one is given.
    pub fn titled(&self, title: &str, author: Option<&String>) -> Option<&Entry> {
        let found = self.best(title, |asked, words, e| {
            let by = author.is_none_or(|a| same_writer(a, &e.author) == Some(true));
            (asked == words && e.free && by).then_some(1.0)
        });
        found.filter(|(_, ambiguous)| !ambiguous).map(|(e, _)| e)
    }

    pub fn get(&self, id: u32) -> Option<&Entry> {
        Some(&self.entries[*self.ids.get(&id)? as usize].1)
    }

    pub fn find(&self, title: &str, author: &str) -> Option<&Entry> {
        let found = self.best(title, |asked, words, e| {
            let score = likeness(asked, author, words, &e.author) + 0.05 * e.free as u8 as f32;
            (score >= 0.75).then_some(score)
        });
        found.map(|(e, _)| e)
    }

    /// The best match, a book in one volume and the oldest edition first, and whether another writer has one as good.
    fn best(
        &self,
        title: &str,
        score: impl Fn(&[String], &[String], &Entry) -> Option<f32>,
    ) -> Option<(&Entry, bool)> {
        let asked = title_words(title);
        let mut candidates: Vec<u32> = asked
            .iter()
            .filter_map(|w| self.titles.get(w))
            .flatten()
            .copied()
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        let mut best: Option<&Entry> = None;
        let mut highest = 0.0;
        let mut ambiguous = false;
        for n in candidates {
            let (words, entry) = &self.entries[n as usize];
            if !fits_volume(title, &entry.title) {
                continue;
            }
            let edition = volume(&entry.title).is_some() || is_complete(&entry.title);
            let beside = edition.then(|| words_beside(title, &entry.title));
            let words = beside.as_ref().unwrap_or(words);
            let Some(mut rank) = score(&asked, words, entry) else {
                continue;
            };
            if title.eq_ignore_ascii_case(&entry.title) {
                rank += 1.0;
            }
            if rank > highest {
                highest = rank;
                best = Some(entry);
                ambiguous = false;
            } else if rank == highest
                && let Some(old) = best
            {
                ambiguous |= old.author != entry.author;
                let order = |e: &Entry| (volume_order(&e.title), e.id);
                if order(entry) < order(old) {
                    best = Some(entry);
                }
            }
        }
        best.map(|e| (e, ambiguous))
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
    fn a_page_long_title_is_cut_between_words() {
        let cut = shorter("word ".repeat(200));
        assert!(cut.ends_with("word…") && cut.chars().count() <= LONGEST_TITLE);
        assert_eq!(shorter("Kim".to_owned()), "Kim");
    }

    fn volumes() -> Catalogue {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("list.csv");
        let rows = [
            "Text#,Type,Issued,Title,Language,Authors,Subjects",
            "7587,Text,,The Caxtons: A Family Picture — Volume 01,en,\"Lytton, Edward, 1803-1873\",Kings",
            "7586,Text,,The Caxtons: A Family Picture — Volume 02,en,\"Lytton, Edward, 1803-1873\",Kings",
            "41,Text,,\"Old Lives, Volume 2 (of 2)\",en,\"Lytton, Edward, 1803-1873\",Lives",
            "42,Text,,\"Old Lives, Volume 1 (of 2)\",en,\"Lytton, Edward, 1803-1873\",Lives",
            "51,Text,,Rob Roy — Volume 01,en,\"Scott, Walter, 1771-1832\",Clans",
            "52,Text,,Rob Roy — Complete,en,\"Scott, Walter, 1771-1832\",Clans",
            "21,Text,,Historic Tales: American,en,\"Morris, Charles, 1833-1922\",History",
            "22,Text,,Historic Tales: German,en,\"Morris, Charles, 1833-1922\",History",
            "31,Text,,A Sea of Songs,en,\"One, A., 1833-1922\",Verse",
            "32,Text,,A Sea of Songs,en,\"Two, B., 1833-1922\",Verse",
        ];
        std::fs::write(&file, rows.join("\n")).unwrap();
        Catalogue::open(&file).unwrap()
    }

    #[test]
    fn a_volume_is_a_different_book() {
        let list = volumes();
        let second = &list.get(7586).unwrap().title;
        assert_eq!(list.titled(second, None).map(|e| e.id), Some(7586));
        assert_eq!(list.find(second, "Edward Lytton").map(|e| e.id), Some(7586));
        assert!(list.titled("A Sea of Songs", None).is_none());
        let two = list.titled("A Sea of Songs", Some(&"B. Two".to_owned()));
        assert_eq!(two.map(|e| e.id), Some(32));
        let first = list.find("The Caxtons", "Edward Lytton");
        assert_eq!(first.map(|e| e.id), Some(7587));
        assert_eq!(list.titled("The Caxtons", None).map(|e| e.id), Some(7587));
        assert_eq!(
            list.find("Old Lives", "Edward Lytton").map(|e| e.id),
            Some(42)
        );
        for (title, id) in [
            ("Rob Roy", 52),
            ("Rob Roy — Complete", 52),
            ("Rob Roy, Volume 1", 51),
        ] {
            assert_eq!(
                list.find(title, "Walter Scott").map(|e| e.id),
                Some(id),
                "{title}"
            );
        }
        assert!(
            list.find("The Caxtons: A Family Picture — Volume 03", "Edward Lytton")
                .is_none()
        );
        for title in [
            "The Ink-Stain (Tache d'encre) — Complete",
            "Rob Roy, Complete",
        ] {
            assert!(is_complete(title), "{title}");
        }
        for title in ["Complete", "The Complete Angler", "Letters: Complete"] {
            assert!(!is_complete(title), "{title}");
        }
        assert_eq!(list.about("kings", 5).len(), 2);
    }

    #[test]
    fn a_full_title_goes_before_the_main_title_alone() {
        let list = volumes();
        let first = list.find("Historic Tales", "Charles Morris");
        assert_eq!(first.map(|e| e.id), Some(21));
        assert_eq!(
            list.titled("Historic Tales: German", None).map(|e| e.id),
            Some(22)
        );
        assert_eq!(
            list.find("Historic Tales: American", "Charles Morris")
                .map(|e| e.id),
            Some(21)
        );
    }

    #[test]
    fn short_subjects_keep_their_root() {
        let list = volumes();
        assert!(!list.about("king", 5).is_empty());
        assert_eq!(list.about("king", 5).len(), list.about("kings", 5).len());
    }

    #[test]
    fn finds_free_books_by_subject() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("list.csv");
        let rows = [
            "Text#,Type,Issued,Title,Language,Authors,Subjects",
            "1,Text,,Indian Home Rule,en,\"Gandhi, Mahatma, 1869-1948\",Politics -- 1919-1947; Nationalism -- India",
            "2,Text,,Indian Home Rule,en,\"Gandhi, Mahatma, 1869-1948\",Nationalism -- India",
            "3,Text,,India and Its Nationalists,en,\"Writer, New, 1950-2020\",Nationalism -- India",
            "4,Text,,Curry in India,en,\"Cook, A., 1850-1900\",Cooking",
            "6,Text,,Hiawatha,en,\"Cook, A., 1850-1900\",Indians of North America; Nationalism",
            "5,Text,,Roses,en,\"Cook, A., 1850-1900\",Gardening",
        ];
        std::fs::write(&file, rows.join("\n")).unwrap();
        let list = Catalogue::open(&file).unwrap();
        let ids = |words: &str, most| {
            let found = list.about(words, most);
            found.iter().map(|e| e.id).collect::<Vec<_>>()
        };
        assert_eq!(ids("India, nationalist movement", 9), [1, 4, 6]);
        assert_eq!(ids("India, nationalist movement", 1), [1]);
        let titled = |title: &str, by: &str| list.titled(title, Some(&by.to_owned())).map(|e| e.id);
        assert_eq!(titled("indian home rule", "M. K. Gandhi"), Some(1));
        assert_eq!(titled("Indian Home Rule", "Paulo Coelho"), None);
        assert_eq!(list.titled("Indian Home Rule", None).map(|e| e.id), Some(1));
        assert_eq!(titled("India and Its Nationalists", "New Writer"), None);
        assert!(ids("astronomy", 9).is_empty() && ids("", 9).is_empty());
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
        assert!(free_pictures(
            "Twain, Mark, 1835-1910; Kemble, E. W., 1861-1933 [Illustrator]"
        ));
        assert!(!free_pictures(
            "Collodi, Carlo, 1826-1890; Carsey, Alice [Illustrator]"
        ));
        assert!(!free_pictures("Kipling, Rudyard, 1865-1936"));
        assert_eq!(died("Tagore, Rabindranath, 1861-1941"), Some(1941));
        assert_eq!(died("Phelan, T."), None);
        assert_eq!(died("Aesop, 621? BCE-565? BCE"), Some(0));
        assert_eq!(
            spoken_name("Barrie, J. M. (James Matthew), 1860-1937"),
            "J. M. Barrie"
        );
    }
}
