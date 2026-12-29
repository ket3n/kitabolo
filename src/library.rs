use crate::{
    catalogue::{Catalogue, spoken_name, unnamed_translator},
    index::{self, Index},
};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use memmap2::{Advice, Mmap};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Write,
    ops::Range,
    path::Path,
};

const LONGEST_PARAGRAPH: usize = 1400;
/// Stands before each heading that a file marks as one, until its pages are cut.
pub const HEADING: char = '\u{E000}';
const DOTS: &str = ". . .";
/// Parts the lines of a poem inside one paragraph. It takes one byte, as a space does.
pub const VERSE: char = '\u{b}';
const WIDEST_LINES: usize = 100;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PageAt {
    at: u64,
    len: u32,
    book: u32,
}

#[derive(Deserialize)]
struct Source {
    #[serde(default)]
    id: u32,
    #[serde(default)]
    people: String,
    title: String,
    author: String,
    words: usize,
    text: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Book {
    #[serde(default)]
    pub id: u32,
    pub title: String,
    pub author: String,
    pub first: u32,
    pub pages: u32,
}

impl Book {
    pub fn range(&self) -> Range<u32> {
        self.first..self.first + self.pages
    }
}

pub struct Library {
    text: Mmap,
    pages: Mmap,
    pub books: Vec<Book>,
    full: Index,
}

/// How long the lines of a text are before they are broken, if they are broken at all.
fn width(text: &str) -> Option<usize> {
    let lines = text.lines().map(|l| l.trim().chars().count());
    let mut long: Vec<usize> = lines.filter(|&n| n > 0).collect();
    long.sort_unstable();
    long.get(long.len() * 9 / 10)
        .copied()
        .filter(|&n| n <= WIDEST_LINES)
}

/// Whether the lines of a paragraph end where the writer wanted, and not where the next word had no room.
fn is_verse(block: &str, width: Option<usize>) -> bool {
    let lines: Vec<&str> = block.lines().map(str::trim).collect();
    let Some(width) = width.filter(|_| lines.len() > 1) else {
        return false;
    };
    let size = |text: &str| text.chars().count();
    let begins = |line: &&str| !line.starts_with(char::is_lowercase);
    let fresh = lines[1..].iter().filter(|l| begins(l)).count();
    // Two or three lines of prose can end early by chance, so there only clearly short ones count.
    let short = |line: &&str| 3 * size(line) <= 2 * width;
    let clear = if lines.len() < 4 {
        fresh == lines.len() - 1 && lines[..lines.len() - 1].iter().all(short)
    } else {
        fresh * 10 >= (lines.len() - 1) * 6
    };
    if !clear {
        return false;
    }
    let early = lines.windows(2).filter(|pair| {
        let next = pair[1].split_whitespace().next().map_or(0, size);
        size(pair[0]) + 1 + next + 6 <= width
    });
    early.count() * 10 >= (lines.len() - 1) * 9 && !is_heading(&lines.join(" "))
}

fn pieces(block: &str, width: Option<usize>) -> Vec<String> {
    let mut out = vec![String::new()];
    let long = block.len() > LONGEST_PARAGRAPH;
    let verse = is_verse(block, width);
    let words = block.lines().flat_map(|line| {
        let words = line.split_whitespace().enumerate();
        words.map(|(n, word)| (if verse && n == 0 { VERSE } else { ' ' }, word))
    });
    for (space, word) in words {
        let last = out.last_mut().unwrap();
        let ended = last
            .trim_end_matches(['"', '”', '’', '\'', ')'])
            .ends_with(['.', '!', '?']);
        if long && ((ended && last.len() > 700) || last.len() > 2 * LONGEST_PARAGRAPH) {
            out.push(word.to_owned());
            continue;
        }
        if !last.is_empty() {
            last.push(space);
        }
        last.push_str(word);
    }
    out
}

fn paragraphs(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let (mut single, mut double, mut wide, mut gap) = (0, 0, 0, 0);
    for line in &lines {
        if line.trim().is_empty() {
            gap += 1;
            continue;
        }
        match gap {
            0 => single += 1,
            1 => double += 1,
            _ => wide += 1,
        }
        gap = 0;
    }
    let doubled = double > 3 * single && wide > 0;
    let unbroken = single > 20 * (double + wide + 1);
    let mut out = vec![String::new()];
    let mut gap = 0;
    let mut last = "";
    for line in lines {
        if line.trim().is_empty() {
            gap += 1;
            continue;
        }
        let ended = last.ends_with(['.', '!', '?', '"', '”', '’', ':']);
        let fresh = if unbroken {
            gap > 0 || (ended && (last.chars().count() < 50 || line.starts_with(['“', '"', '‘'])))
        } else {
            gap > doubled as usize || [line, last].iter().any(|l| l.starts_with(HEADING))
        };
        if fresh {
            out.push(String::new());
        }
        let block = out.last_mut().unwrap();
        block.push_str(line);
        block.push('\n');
        gap = 0;
        last = line;
    }
    out
}

/// Drops the underscores that mark italics, and keeps those inside a word.
fn without_marks(text: &str) -> String {
    let (mut before, mut marked) = (' ', false);
    let mut rest = text.chars().peekable();
    let mut out = String::with_capacity(text.len());
    while let Some(c) = rest.next() {
        let inside = before.is_alphanumeric() && rest.peek().is_some_and(|n| n.is_alphanumeric());
        if c != '_' || inside && !marked {
            out.push(c);
        } else {
            marked = !marked;
        }
        before = c;
    }
    out
}

pub fn split_pages(text: &str, words: usize) -> Vec<String> {
    split_all(text, words, |block| block.contains("PROJECT GUTENBERG"))
}

/// Pages of a reader's own file, in which every word is theirs.
pub fn split_own(text: &str, words: usize) -> Vec<String> {
    split_all(text, words, |_| false)
}

fn split_all(text: &str, words: usize, skip: impl Fn(&str) -> bool) -> Vec<String> {
    let text = text.replace('\r', "");
    let width = width(&text);
    let mut out = Vec::new();
    let (mut page, mut count) = (String::new(), 0);
    for block in paragraphs(&text) {
        let block = block.trim();
        if block.is_empty() || block.starts_with("[Illustration") || skip(block) {
            continue;
        }
        for mut piece in pieces(block, width) {
            piece = without_marks(&piece);
            if piece.is_empty() {
                continue;
            }
            if !page.is_empty() {
                page.push('\n');
            }
            count += piece.split([' ', VERSE]).count();
            page.push_str(&piece);
            if count >= words {
                out.push(std::mem::take(&mut page));
                count = 0;
            }
        }
    }
    if !page.is_empty() {
        out.push(page);
    }
    out
}

/// A page with this much running text is kept even if a contents list shares it.
const STORY_WORDS: usize = 150;

pub fn front_matter(page: &str) -> bool {
    let low = page.to_lowercase();
    let count = |word: &str| low.matches(word).count();
    let story = low
        .lines()
        .filter(|l| {
            let chapters = CHAPTERS.iter().map(|w| l.matches(w).count());
            l.len() > 120 && l.matches("chapter").count() + chapters.sum::<usize>() < 3
        })
        .map(|l| l.split([' ', VERSE]).count());
    if story.sum::<usize>() >= STORY_WORDS {
        return false;
    }
    let chapters: usize = CHAPTERS.iter().map(|w| count(w)).sum();
    count("chapter") + count("illustration") + chapters > 5
        || (low.contains("contents") && page.lines().filter(|l| l.len() < 60).count() > 8)
        || ["transcriber", "all rights reserved", "printed in", "ebook"]
            .iter()
            .any(|w| low.contains(w))
}

/// The word for a chapter in the Indian languages of the app.
const CHAPTERS: [&str; 18] = [
    "अध्याय",
    "परिच्छेद",
    "प्रकरण",
    "அத்தியாயம்",
    "அதிகாரம்",
    "অধ্যায়",
    "অধ্যা\u{9df}",
    "পরিচ্ছেদ",
    "అధ్యాయం",
    "అధ్యాయము",
    "ప్రకరణం",
    "ಅಧ್ಯಾಯ",
    "પ્રકરણ",
    "અધ્યાય",
    "ਅਧਿਆਇ",
    "അധ്യായം",
    "അദ്ധ്യായം",
    "ଅଧ୍ୟାୟ",
];
const LONGEST_HEADING: usize = 80;
const LONGEST_NAMED: usize = 10;
const LONGEST_NAME_BELOW: usize = 60;
const QUOTES: [char; 6] = ['“', '”', '"', '‘', '’', '\''];

const LISTS: [&str; 4] = [
    "contents",
    "the contents",
    "table of contents",
    "list of contents",
];
const PAGES_TO_LIST: usize = 8;
const LONGEST_LIST: usize = 400;
const LINES_TOLD: usize = 5;
const SHORTEST_NAME: usize = 5;
/// A book with this many numbered chapters needs no other names.
pub const FEW: usize = 3;
/// How often a name may stand alone in a book before it is a speaker in a play.
const MOST_NAMED: usize = 2;

fn plain_words(line: &str) -> String {
    let words = line.split(|c: char| !c.is_alphanumeric() && !is_sign(c) && !"’'".contains(c));
    let words = words.map(|w| w.to_lowercase().replace(['’', '\''], ""));
    let words: Vec<String> = words.filter(|w| !w.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

/// Whether these words of a contents list name something to read, and not only a preface or a number.
fn skips(words: &str) -> bool {
    let mut rest = words.to_owned();
    for front in BEFORE_THE_STORY {
        rest = rest.replace(plain_words(front).trim_end(), "");
    }
    let is_name = |w: &str| {
        w.chars().count() > 2
            && !["chapter", "page"].contains(&w)
            && !w.chars().all(|c| "ivxlc".contains(c) || c.is_numeric())
    };
    rest.split_whitespace().any(is_name)
}

/// A page and a line of it, both counted from the first.
pub type Spot = (usize, usize);

/// The names of the chapters by page and line, in a book that hardly numbers them, taken from its own
/// list of contents: a name from the list that stands alone again later, in the same order. Also tells
/// where the first name stands that follows one which was not found.
pub fn listed_headings(pages: &[&str]) -> (Vec<Spot>, Option<Spot>) {
    let lines: Vec<(usize, usize, &str)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, text)| text.lines().enumerate().map(move |(n, l)| (page, n, l)))
        .collect();
    let is_list = |l: &&(usize, usize, &str)| LISTS.contains(&plain_words(l.2).trim());
    let front = lines.partition_point(|l| l.0 < PAGES_TO_LIST);
    let Some(top) = lines[..front].iter().position(|l| is_list(&l)) else {
        return (Vec::new(), None);
    };
    let told_after = |at: usize| {
        let below = lines[at + 1..].iter().take(LINES_TOLD);
        below.map(|l| l.2.len()).sum::<usize>() >= TOLD
    };
    // Where each line of the list ends in all of its words, so that a name is never its own chapter.
    let (mut list, mut ends) = (String::new(), Vec::new());
    for (at, (_, _, line)) in lines.iter().enumerate().skip(top + 1).take(LONGEST_LIST) {
        let sentences = line.split(". ").filter(|s| s.contains(char::is_lowercase));
        let prose = line.chars().count() > 300 && !line.contains(VERSE) && sentences.count() > 3;
        let words = plain_words(line);
        // The first name that comes again, with a story under it, is the first chapter.
        if prose || words.len() > SHORTEST_NAME && list.contains(&words) && told_after(at) {
            break;
        }
        list.push_str(&words);
        ends.push(list.len());
    }
    let mut alone: HashMap<String, usize> = HashMap::new();
    for line in &lines {
        if line.2.chars().count() < LONGEST_HEADING {
            *alone.entry(plain_words(line.2)).or_default() += 1;
        }
    }
    let (mut found, mut from, mut named, mut gap) = (Vec::new(), 0, 0, None);
    for (at, &(page, line, text)) in lines.iter().enumerate().skip(top + 2) {
        let length = text.chars().count();
        if !(3..LONGEST_HEADING).contains(&length)
            || !text.starts_with(|c: char| c.is_uppercase() || QUOTES.contains(&c))
            || text.ends_with([',', ';', ':'])
            || text.chars().filter(|c| c.is_alphabetic()).count() < 3
        {
            continue;
        }
        let name = plain_words(text);
        let Some(place) = list[from..].find(&name).map(|n| n + from) else {
            continue;
        };
        let own = top + 1 + ends.partition_point(|&end| end <= place);
        if at <= own || !told_after(at) || alone.get(&name) > Some(&(MOST_NAMED + 1)) {
            continue;
        }
        if skips(&list[from..place + 1]) {
            gap.get_or_insert((page, line));
        }
        from = place + name.len() - 1;
        named += name.len();
        found.push((page, line));
    }
    if found.len() < FEW || named * 5 < list.len() * 2 {
        return (Vec::new(), None);
    }
    (found, gap)
}

/// Whether an Indian language names a chapter here, as in "अध्याय 3" and "तीसरा अध्याय", and does not
/// only speak of one in a sentence.
fn names_chapter(line: &str) -> bool {
    let line = line.trim();
    let words = line.split_whitespace().count();
    let ends = line.ends_with(['।', '.', '?', '!', ',']);
    CHAPTERS.iter().any(|name| {
        let Some((before, after)) = line.split_once(name) else {
            return false;
        };
        let whole = |c: Option<char>| c.is_none_or(|c| !c.is_alphabetic() && !is_sign(c));
        if !whole(before.chars().next_back()) || !whole(after.chars().next()) {
            return false;
        }
        let rest = after.trim_start();
        let closes =
            rest.is_empty() || rest.starts_with(|c: char| c.is_numeric() || ".:-–—".contains(c));
        match before.split_whitespace().count() {
            0 => closes || words <= 6 && !ends,
            1 => closes && words <= LONGEST_NAMED,
            _ => false,
        }
    })
}

/// Vowel signs and the like, which belong to the letter before them.
pub fn is_sign(c: char) -> bool {
    matches!(c as u32, 0x900..=0xD7F) && !c.is_alphanumeric() && !matches!(c, '।' | '॥')
}

/// A number with the chapter's name on the next line. A verse of a numbered poem looks the same, but
/// is longer or stops within a sentence, and a page number left in a text may stand above spoken words.
fn is_two_line_heading(line: &str) -> bool {
    let Some((number, name)) = line.split_once(VERSE) else {
        return false;
    };
    let number = number.trim_end_matches('.');
    let roman = number.chars().all(|c| "IVXLC".contains(c));
    let digits = number.len() < 3 && number.chars().all(|c| c.is_ascii_digit());
    let bare = name.trim_matches(QUOTES);
    let capitals = bare.chars().count() > 2 && !bare.contains(char::is_lowercase);
    let quoted = name.starts_with(QUOTES);
    let stops = bare.ends_with(['.', ',', ';', ':']) || bare.ends_with('!') && !capitals;
    !number.is_empty()
        && !name.contains(VERSE)
        && name.chars().count() <= LONGEST_NAME_BELOW
        && bare.starts_with(char::is_uppercase)
        && !bare.chars().all(|c| "IVXLC. ".contains(c))
        && !stops
        && (roman || digits && (capitals || !quoted))
}

pub fn is_heading(line: &str) -> bool {
    if is_two_line_heading(line) {
        return true;
    }
    let low = line.to_lowercase();
    let first = low.split([' ', '.', ':']).next().unwrap_or_default();
    let roman = !first.is_empty() && first.chars().all(|c| "ivxlc".contains(c));
    line.chars().count() < LONGEST_HEADING
        && (low.starts_with("chapter")
            || low.starts_with("stave")
            || names_chapter(line)
            || (roman && (low.len() == first.len() || low[first.len()..].starts_with('.'))))
}

fn is_first_chapter(line: &str) -> bool {
    let low = line.to_lowercase();
    let mut words = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty());
    let named = ["chapter", "stave", "letter"]
        .iter()
        .any(|w| low.starts_with(w))
        && words.next().is_some();
    // A sentence can begin with "letter" too, as in "letter. I have been here twice".
    let sentence = low.strip_prefix("letter").is_some_and(|rest| {
        let rest = rest.trim_start();
        rest.starts_with('.') || rest.starts_with("i ") && !line.contains(" I. ")
    });
    line.len() < 80
        && !sentence
        && words
            .next()
            .is_some_and(|w| ["i", "1", "one", "first"].contains(&w))
        && (named || words.next().is_none() && !line.trim_end().ends_with(['”', '"']))
}

/// Where the story itself begins: the page, its first paragraph and the heading above it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Story {
    pub page: usize,
    pub line: usize,
    pub heading: Option<usize>,
}

/// A story is told only where so many letters follow without another heading, unlike a contents list.
pub const TOLD: usize = 400;
pub const OPENING_PAGES: usize = 40;
const BEFORE_THE_STORY: [&str; 20] = [
    "preface",
    "introduction",
    "introductory",
    "foreword",
    "to the reader",
    "author's note",
    "author’s note",
    "प्रस्तावना",
    "भूमिका",
    "முன்னுரை",
    "ভূমিকা",
    "ముందుమాట",
    "ಮುನ್ನುಡಿ",
    "પ્રસ્તાવના",
    "ਭੂਮਿਕਾ",
    "ആമുഖം",
    "അവതാരിക",
    "മുഖവുര",
    "ମୁଖବନ୍ଧ",
    "ଭୂମିକା",
];
pub fn starts_front_part(line: &str) -> bool {
    let low = line.to_lowercase();
    line.chars().count() < LONGEST_HEADING && BEFORE_THE_STORY.iter().any(|w| low.contains(w))
}

fn is_first_named(line: &str) -> bool {
    let first = |w: &str| {
        [
            "1",
            "पहला",
            "पहिला",
            "प्रथम",
            "প্রথম",
            "முதல்",
            "మొదటి",
            "ಮೊದಲ",
            "પ્રથમ",
            "પહેલું",
            "ਪਹਿਲਾ",
            "ഒന്നാം",
            "ପ୍ରଥମ",
        ]
        .contains(&w)
    };
    let plain: String = line.chars().map(crate::desk::ascii_digit).collect();
    names_chapter(line) && plain.split([' ', '.', ':', '-', '–', '—', '।']).any(first)
}

/// A title with its number, as in "I The Old Sea-dog", which looks like a sentence about oneself.
fn is_first_title(line: &str) -> bool {
    let title = line.strip_prefix(['I', '1']).unwrap_or_default();
    let title = title.trim_start_matches('.').strip_prefix([' ', VERSE]);
    title.is_some_and(|t| t.trim_start().starts_with(char::is_uppercase))
        && line.chars().count() < LONGEST_HEADING
        && !line
            .trim_end()
            .ends_with(['.', ',', ';', ':', '”', '"', '!', '?'])
}

/// Unlike `opening`, this says when the place is not known, so that nobody is taken to a guess.
pub fn story(pages: &[&str]) -> Option<Story> {
    let pages = &pages[..pages.len().min(OPENING_PAGES)];
    let lines: Vec<(usize, usize, &str)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, text)| text.lines().enumerate().map(move |(n, l)| (page, n, l)))
        .filter(|l| !l.2.trim().is_empty())
        .collect();
    let told_from = |at: usize| {
        let body = lines[at..].iter().take_while(|l| !is_heading(l.2));
        let letters = body.filter(|l| !l.2.contains(DOTS));
        letters.map(|l| l.2.chars().count()).sum::<usize>() >= TOLD
    };
    let mut in_front = false;
    for (at, &(page, line, text)) in lines.iter().enumerate() {
        in_front |= starts_front_part(text);
        let named = text.split_whitespace().count() > 1;
        let next = lines.get(at + 1).map_or("", |l| l.2);
        let first = is_first_chapter(text)
            || is_first_named(text)
            || is_first_title(text) && next.chars().count() > 120;
        // The large first letter of a chapter may stand on a line of its own.
        let letter = named && next.trim().chars().count() == 1;
        // A preface has numbered parts of its own.
        if !first
            || text.contains(DOTS)
            || in_front && !named
            || !told_from(at + 1 + usize::from(letter))
        {
            continue;
        }
        let speaks = |l: &str| l.trim_end().ends_with(['”', '"', '?', '!', '।']);
        let (on, from, _) = lines[at + 1..]
            .iter()
            .find(|l| l.2.chars().count() > 60 || speaks(l.2))?;
        return Some(Story {
            page: *on,
            line: *from,
            heading: (*on == page).then_some(line),
        });
    }
    None
}

pub fn opening(pages: &[&str]) -> (usize, usize) {
    if let Some(story) = story(pages) {
        return (story.page, story.line);
    }
    let long = |l: &str| l.len() > 120;
    let told = |p: &&str| {
        let prose: usize = p.lines().filter(|l| long(l)).map(str::len).sum();
        let low = p.to_lowercase();
        !front_matter(p)
            && !p.contains(DOTS)
            && prose * 3 > p.len() * 2
            && !["preface", "introduction", "edition"]
                .iter()
                .any(|w| low.contains(w))
    };
    for (n, page) in pages.iter().take(40).enumerate() {
        let lines: Vec<&str> = page.lines().collect();
        for at in (0..lines.len()).filter(|&at| is_first_chapter(lines[at])) {
            let near = (at + 1..lines.len().min(at + 5)).take_while(|&i| !is_heading(lines[i]));
            let near: Vec<usize> = near.filter(|&i| !lines[i].contains(DOTS)).collect();
            if near.iter().any(|&i| long(lines[i])) {
                return (
                    n,
                    near.into_iter()
                        .find(|&i| lines[i].len() > 60)
                        .unwrap_or(at),
                );
            }
        }
    }
    let page = pages.iter().take(40).position(told).unwrap_or(0);
    let lines: Vec<&str> = pages
        .get(page)
        .map(|p| p.lines().collect())
        .unwrap_or_default();
    let heading = lines.iter().position(|l| {
        let low = l.to_lowercase();
        l.len() < 80 && (low.starts_with("chapter") || low.starts_with("i.") || low == "i")
    });
    let line = (heading.unwrap_or(0)..lines.len())
        .find(|&i| long(lines[i]))
        .unwrap_or(0);
    (page, line)
}

pub fn build(sources: &[&Path], dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut all: Vec<Source> = Vec::new();
    for path in sources {
        let raw = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
        all.extend(
            raw.par_lines()
                .map(serde_json::from_str::<Source>)
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let found = all.len();
    let catalogue = Catalogue::open(&dir.join("pg_catalog.csv"))
        .context("The catalogue pg_catalog.csv is missing from this folder")?;
    all.retain(|b| {
        catalogue.get(b.id).is_some_and(|e| e.free)
            && !unnamed_translator(&b.people, &b.text)
            && !b.text[..b.text.floor_char_boundary(6000)].contains("Copyright (C)")
    });
    println!("{} of {found} books are clear to share", all.len());
    let mut seen = HashSet::new();
    all.retain(|b| {
        let kept: String = b
            .title
            .to_lowercase()
            .replace("html edition", "")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        seen.insert(kept)
    });
    let split: Vec<Vec<String>> = all
        .par_iter()
        .map(|b| split_pages(&b.text, b.words))
        .collect();

    let mut text = std::io::BufWriter::with_capacity(1 << 20, File::create(dir.join("text"))?);
    let mut table = std::io::BufWriter::new(File::create(dir.join("pages"))?);
    let mut books = Vec::new();
    let (mut at, mut first) = (0u64, 0u32);
    for (n, (source, pages)) in all.iter().zip(&split).enumerate() {
        for page in pages {
            table.write_all(bytemuck::bytes_of(&PageAt {
                at,
                len: page.len() as u32,
                book: n as u32,
            }))?;
            text.write_all(page.as_bytes())?;
            at += page.len() as u64;
        }
        books.push(Book {
            id: source.id,
            title: source
                .title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            author: if source.author.contains(',') {
                spoken_name(&source.author)
            } else {
                source.author.clone()
            },
            first,
            pages: pages.len() as u32,
        });
        first += pages.len() as u32;
    }
    text.flush()?;
    table.flush()?;
    std::fs::write(dir.join("books.json"), serde_json::to_vec(&books)?)?;

    let flat: Vec<&str> = split.iter().flatten().map(String::as_str).collect();
    index::build(dir, "full", &flat)?;
    let longest = flat.iter().map(|p| p.len()).max().unwrap_or(0);
    println!(
        "{} books, {} pages, longest page {longest} bytes, {} MB of text",
        books.len(),
        flat.len(),
        at / 1_000_000
    );
    Ok(())
}

impl Library {
    pub fn open(dir: &Path) -> Result<Self> {
        let map = |name: &str| -> Result<Mmap> {
            Ok(unsafe { Mmap::map(&File::open(dir.join(name))?)? })
        };
        let (text, pages) = (map("text")?, map("pages")?);
        text.advise(Advice::Random)?;
        Ok(Self {
            books: serde_json::from_slice(&std::fs::read(dir.join("books.json"))?)?,
            full: Index::open(dir, "full", pages.len() / size_of::<PageAt>())?,
            text,
            pages,
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len() / size_of::<PageAt>()
    }

    pub fn bytes(&self) -> usize {
        self.text.len()
    }

    pub fn stats(&self) -> (usize, usize) {
        self.full.stats()
    }

    pub fn page(&self, id: u32) -> Option<(&str, &Book)> {
        let table: &[PageAt] = bytemuck::cast_slice(&self.pages);
        let page = table.get(id as usize)?;
        let bytes = self
            .text
            .get(page.at as usize..page.at as usize + page.len as usize)?;
        Some((
            std::str::from_utf8(bytes).ok()?,
            self.books.get(page.book as usize)?,
        ))
    }

    pub fn search(&self, query: &str, k: usize, within: Range<u32>) -> Vec<u32> {
        self.full
            .search(query, k, within)
            .into_iter()
            .map(|h| h.0)
            .collect()
    }

    pub fn everywhere(&self) -> Range<u32> {
        0..self.page_count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_story_that_shares_a_page_with_the_contents_is_not_hidden() {
        let contents = "CONTENTS\n".to_owned() + &"CHAPTER I. Down the Hole\n".repeat(12);
        let story = "Alice was beginning to get very tired of sitting by her sister. ".repeat(20);
        assert!(front_matter(&contents));
        assert!(!front_matter(&format!("{contents}{story}")));
        assert!(front_matter(&format!(
            "{contents}{}",
            "CHAPTER II. The Pool ".repeat(60)
        )));
    }

    #[test]
    fn opens_at_the_first_chapter_not_the_preface() {
        let preface =
            "The editor says that this book was written early and changed often. ".repeat(4);
        let contents = "CHAPTER I. The Ball . . . . 1\nCHAPTER II. The Letter . . . . 9";
        let chapter = format!(
            "CHAPTER I.\nThe Ball\nIt is a truth universally acknowledged that everyone likes a ball.\n{preface}\nCHAPTER II"
        );
        assert_eq!(opening(&[&preface, contents, &chapter]), (2, 2));
    }

    #[test]
    fn knows_chapter_headings() {
        for line in [
            "CHAPTER II",
            "Chapter 3. The Sea",
            "IV",
            "XII. THE STORM",
            "STAVE ONE",
            "अध्याय २",
            "तीसरा अध्याय: समुद्र के उस पार",
            "प्रकरण ४",
            "அத்தியாயம் 5",
            "முதல் அத்தியாயம்",
            "তৃতীয় অধ্যায়",
            "అధ్యాయం 2",
            "ಅಧ್ಯಾಯ 7",
            "પ્રકરણ ૩",
            "ਅਧਿਆਇ 1",
            "अध्याय३",
            "अध्याय\u{a0}४",
            "प्रकरण\tपाच",
        ] {
            assert!(is_heading(line), "{line}");
        }
        for line in [
            "I went home",
            "Civil war came.",
            "Mix the two.",
            "",
            "The chapter ended",
            "यह अध्याय बहुत लंबा था।",
            "उस प्रकरण के बाद वह चुप रहा",
            "இந்த அத்தியாயம் மிகவும் நீளமானது",
            "इस अध्याय में राजा अपने पुराने मित्र से मिलने के लिए निकल पड़ता है",
        ] {
            assert!(!is_heading(line), "{line}");
        }
    }

    #[test]
    fn builds_only_from_free_books() {
        let folder = tempfile::tempdir().unwrap();
        let rows = [
            "Text#,Type,Issued,Title,Language,Authors,Subjects",
            "1,Text,,Old,en,\"Writer, Old, 1800-1870\",",
            "2,Text,,New,en,\"Writer, New, 1900-1990\",",
            "3,Text,,Hidden,en,\"Writer, Old, 1800-1870\",",
        ];
        std::fs::write(folder.path().join("pg_catalog.csv"), rows.join("\n")).unwrap();
        let story = "The captain walked slowly along the shore and looked at the sea. ".repeat(60);
        let book = |id: u32, title: &str, top: &str| {
            serde_json::json!({"id": id, "title": title, "author": "W", "words": 450, "text": format!("{top}\n\n{story}")}).to_string()
        };
        let list = folder.path().join("books.jsonl");
        std::fs::write(
            &list,
            [
                book(1, "Old", ""),
                book(2, "New", ""),
                book(3, "Hidden", "Translated by B"),
                book(4, "Unlisted", ""),
            ]
            .join("\n"),
        )
        .unwrap();
        build(&[&list], folder.path()).unwrap();
        let library = Library::open(folder.path()).unwrap();
        assert_eq!(library.books.iter().map(|b| b.id).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn long_paragraphs_become_readable_pages() {
        let block = "The sea was calm that night. ".repeat(2000);
        let pages = split_pages(&block, 450);
        assert!(pages.iter().all(|p| p.len() < 6000));
        assert_eq!(pages.join(" ").split_whitespace().count(), 12000);
    }

    #[test]
    fn joins_lines_that_were_spaced_apart() {
        let doubled =
            "He said that\n\nit was late.\n\n\nShe agreed\n\nand went home.\n\n\n".repeat(5);
        assert_eq!(
            split_pages(&doubled, 450)[0].lines().nth(1),
            Some("She agreed and went home.")
        );
        let normal = "He said that\nit was late.\n\nShe agreed\nand went home.\n\n";
        assert_eq!(
            split_pages(normal, 450)[0],
            "He said that it was late.\nShe agreed and went home."
        );
        let unbroken = format!(
            "{}It was over.\n“Come in,” he said.",
            "a long line of the story goes on and on\n".repeat(60)
        );
        assert_eq!(
            split_pages(&unbroken, 900)[0].lines().last(),
            Some("“Come in,” he said.")
        );
    }

    #[test]
    fn keeps_underscores_inside_words() {
        assert_eq!(
            without_marks("_Never_ open red_fox, _he said._"),
            "Never open red_fox, he said."
        );
    }

    #[test]
    fn opening_skips_the_contents_page() {
        let contents = "CONTENTS\n".to_owned() + &"CHAPTER I. A start\n".repeat(9);
        let story = format!(
            "CHAPTER I\n{}",
            "It was a dark night and the wind was loud. ".repeat(12)
        );
        assert_eq!(opening(&[&contents, &story]), (1, 1));
    }

    const PROSE: &str = "It was a dark night and the wind was loud over the old house by the sea, and nobody in the village slept until the morning came at last. ";

    fn begins(page: usize, line: usize, heading: Option<usize>) -> Option<Story> {
        Some(Story {
            page,
            line,
            heading,
        })
    }

    #[test]
    fn a_story_begins_after_the_contents_on_the_same_page() {
        let contents = "Contents\nCHAPTER I. Down the Hole\nCHAPTER II. The Pool";
        let page = format!("{contents}\nCHAPTER I. Down the Hole\n{}", PROSE.repeat(6));
        assert_eq!(story(&[&page]), begins(0, 4, Some(3)));
    }

    #[test]
    fn a_story_begins_after_the_preface() {
        let preface = format!("PREFACE\n{}\nI\n{}", PROSE.repeat(6), PROSE.repeat(6));
        let chapter = format!("CHAPTER ONE\nThe Ball\n{}", PROSE.repeat(6));
        assert_eq!(story(&[&preface, &chapter]), begins(1, 2, Some(0)));
        assert_eq!(story(&[&preface]), None);
    }

    #[test]
    fn a_story_may_begin_with_a_few_words() {
        let page = format!(
            "CHAPTER I\n“Tom!”\nNo answer.\n“Tom!”\nNo answer.\n“Where is that boy?”\n{}",
            PROSE.repeat(6)
        );
        assert_eq!(story(&[&page]), begins(0, 1, Some(0)));
    }

    #[test]
    fn a_chapter_may_go_on_over_the_page() {
        let first = format!("The Lamp\nCHAPTER I\n{PROSE}");
        let second = PROSE.repeat(6);
        assert_eq!(story(&[&first, &second]), begins(0, 2, Some(1)));
        let alone = "The Lamp\nCHAPTER I";
        assert_eq!(story(&[alone, &second]), begins(1, 0, None));
    }

    #[test]
    fn a_story_begins_under_a_numbered_title_or_a_large_letter() {
        let part = "PART ONE\nI. THE OLD SEA-DOG\nII. BLACK DOG";
        let titled = format!("{part}\nI The Old Sea-dog\n{}", PROSE.repeat(6));
        assert_eq!(story(&[&titled]), begins(0, 4, Some(3)));
        assert_eq!(opening(&[&titled, &PROSE.repeat(9)]), (0, 4));
        let spoken = format!("Notes\nI thought so\nToo\n{}", PROSE.repeat(6));
        assert_eq!(story(&[&spoken]), None);
        let letter = format!("CHAPTER 1\nI\nntroduces the Rest\n{}", PROSE.repeat(6));
        assert_eq!(story(&[&letter]), begins(0, 3, Some(0)));
    }

    #[test]
    fn a_number_may_stand_above_the_name_of_its_chapter() {
        for line in [
            "I\u{b}The Old Sea-dog at the Admiral Benbow",
            "XXIV\u{b}THE CRUISE OF THE CORACLE",
            "2.\u{b}The Princess Loses Herself",
            "1\u{b}THE RIFT",
            "6\u{b}TO KILL!",
            "XII\u{b}“Is There Anybody There?”",
        ] {
            assert!(is_heading(line), "{line}");
        }
        for line in [
            "I\u{b}II\u{b}III\u{b}IV",
            "I\u{b}II",
            "II\u{b}Sweet July, warm July!",
            "III\u{b}The beggar-king, November, frets:",
            "II\u{b}As he went down the narrow staircase, covered with its dingy and",
            "1886\u{b}All rights reserved",
            "I\u{b}wandered lonely as a cloud",
            "98\u{b}“My lan’, what de reason ’tain’t enough?”",
            "5\u{b}\"You've guessed it, I reckon.\"",
            "130\u{b}In",
            "31\u{b}OF MONARCHY AND HEREDITARY SUCCESSION.",
            "VI\u{b}‘She trusted him to understand,’",
            "\u{b}The Lamp",
        ] {
            assert!(!is_heading(line), "{line}");
        }
        let contents = "PART ONE\nI. THE OLD SEA-DOG . . . . 11\u{b}II. BLACK DOG . . . . 17";
        let told = PROSE.repeat(6);
        let page =
            format!("{contents}\nPART ONE--The Old Buccaneer\nI\u{b}The Old Sea-dog\n{told}");
        assert_eq!(story(&[&page]), begins(0, 4, Some(3)));
    }

    #[test]
    fn chapters_without_numbers_are_known_from_the_contents() {
        let told = "She looked at the sea and thought of home. ".repeat(12);
        let front = "FABLES\nCONTENTS\nThe Fox THE CROW’S NEST The Old Lion";
        let one = format!("{front}\nTHE FOX\n{told}\n“Yes,” said he.\nThe Crow's Nest\n{told}");
        let two = format!("The Old\u{b}Lion\n{told}\nThe Fox\n{told}");
        assert_eq!(
            listed_headings(&[&one, &two]),
            (vec![(0, 3), (0, 6), (1, 0)], None)
        );
        let none = (Vec::new(), None);
        assert_eq!(listed_headings(&[&two]), none);
        let kept = one.replace("The Fox", "Preface\u{b}The Fox");
        assert_eq!(listed_headings(&[&kept, &two]).1, None);
        for (lost, gap) in [("The Fox", (0, 3)), ("THE CROW", (0, 6))] {
            let lost = one.replace(lost, &format!("The First Tale {lost}"));
            let (found, first) = listed_headings(&[&lost, &two]);
            assert_eq!((found.len(), first), (3, Some(gap)));
        }
        let accents =
            "Ode à l’été, où l’âme rêvée s’élève — là-bas, là-bas, près des forêts dorées";
        assert!(accents.len() > LONGEST_HEADING && accents.chars().count() < LONGEST_HEADING);
        let long = format!("{one}\n{accents}\n{told}");
        let long = long.replace("NEST", &format!("NEST {accents}"));
        assert_eq!(listed_headings(&[&long, &two]).0.len(), 4);
        let play = format!(
            "CONTENTS\nJohn Mary Anne\n{}",
            format!("JOHN\n{told}\nMARY\n{told}\nANNE\n{told}\n").repeat(4)
        );
        assert_eq!(listed_headings(&[&play]), none);
        let chance = format!(
            "CONTENTS\n{}\nWho Knows? Well? Why Not?\nWho knows?\n{told}\nWell?\n{told}\nWhy not?\n{told}",
            "Chapter of the Great Sea ".repeat(9)
        );
        assert_eq!(listed_headings(&[&chance]), none);
    }

    #[test]
    fn an_opening_that_is_not_known_is_not_guessed() {
        let contents = "CONTENTS\n".to_owned() + &"CHAPTER I. A start\n".repeat(9);
        let preface = format!("Introduction\n{}", PROSE.repeat(6));
        let poems = "I wandered\nLonely as a cloud\nThat floats on high".repeat(9);
        assert_eq!(story(&[&contents]), None);
        assert_eq!(story(&[&preface, &PROSE.repeat(6)]), None);
        assert_eq!(story(&[&poems]), None);
        assert_eq!(story(&[&format!("The Lamp\n{}", PROSE.repeat(6))]), None);
        assert_eq!(story(&[]), None);
        for line in [
            "letter. I have been here only twice",
            "letter I wrote",
            "I—”",
        ] {
            let page = format!("The Lamp\n{line}\n{}", PROSE.repeat(6));
            assert_eq!(story(&[&page]), None, "{line}");
        }
        for line in ["LETTER I", "CHAPTER 1—“Uncle Sam”"] {
            let page = format!("{line}\n{}", PROSE.repeat(6));
            assert_eq!(story(&[&page]), begins(0, 1, Some(0)), "{line}");
        }
    }

    #[test]
    fn a_story_in_an_indian_language_begins_at_its_first_chapter() {
        let prose = "रात अँधेरी थी और हवा पुराने घर के ऊपर ज़ोर से चल रही थी। ".repeat(12);
        for heading in ["अध्याय १", "अध्याय 1", "पहला अध्याय"]
        {
            let page = format!("अनुक्रम\n{heading}\nअध्याय 2\n{heading}\n{prose}");
            assert_eq!(story(&[&page]), begins(0, 4, Some(3)), "{heading}");
        }
        for (preface, heading) in [
            ("ആമുഖം", "അധ്യായം 1"),
            ("അവതാരിക", "ഒന്നാം അധ്യായം"),
            ("ମୁଖବନ୍ଧ", "ଅଧ୍ୟାୟ ୧"),
            ("ଭୂମିକା", "ପ୍ରଥମ ଅଧ୍ୟାୟ"),
        ] {
            let page = format!("{preface}\n1\n{prose}\n{heading}\n{prose}");
            assert_eq!(story(&[&page]), begins(0, 4, Some(3)), "{heading}");
        }
    }

    #[test]
    fn the_lines_of_a_poem_stay_apart() {
        let prose = "It was a long way down and Alice had plenty of time to look about her as\nshe went, and to wonder what was going to happen next to her and her cat,\nand so on.\n\n";
        let poem = "How doth the little crocodile\nImprove his shining tail,\nAnd pour the waters of the Nile\nOn every golden scale!\n\n";
        let near =
            "“Then it was, it was on account of me, after all these years,” said\nBilly.\n\n";
        let page = split_pages(&[prose, poem, near, prose].concat(), 450).remove(0);
        let lines: Vec<&str> = page.lines().collect();
        assert_eq!(lines[1].split(VERSE).count(), 4);
        assert!(!lines[0].contains(VERSE) && !lines[2].contains(VERSE));
        let plain = page.replace(VERSE, " ");
        assert_eq!(page.len(), plain.len());
        assert!(plain.contains("crocodile Improve"));
    }

    #[test]
    fn the_name_of_a_chapter_stays_on_one_line() {
        let text = format!(
            "CHAPTER II.\nThe Pool of Tears\n\n{}",
            "and so it went on and on, until nobody was left in the whole long room\n".repeat(4)
        );
        assert_eq!(
            split_pages(&text, 450)[0].lines().next(),
            Some("CHAPTER II. The Pool of Tears")
        );
    }

    #[test]
    fn marks_go_even_when_only_part_of_a_word_is_marked() {
        assert_eq!(
            without_marks("“_Un_important, of _course_”"),
            "“Unimportant, of course”"
        );
        assert_eq!(without_marks("the file_name stays"), "the file_name stays");
    }
}
