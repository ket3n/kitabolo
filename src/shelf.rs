use crate::{
    catalogue::{
        Catalogue, Entry, fits_volume, likeness, title_words, unnamed_translator, volume_order,
        words_beside,
    },
    import::{Imported, Leaf, language_of, one_page},
    index,
    library::{
        Book, FEW, Library, OPENING_PAGES, Spot, Story, TOLD, front_matter, is_heading,
        listed_headings, opening, split_pages, starts_front_part, story,
    },
    scan::Turns,
    setup::MIRROR,
    sources::Article,
    store::{bounded, size_of, write_whole},
};
use anyhow::{Context, Result, ensure};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const ADDED: u32 = 1 << 30;
const MINE: u32 = 1 << 31;
pub const ROOM: u32 = 4096;
const MOST_OWN: usize = 30;
const MOST_OWN_BYTES: u64 = 60 << 20;
const MOST_BYTES: u64 = 2 << 30;
const MOST_ADDED: usize = 40;
/// All fetched books and articles together.
const MOST_FETCHED: u64 = 1 << 30;
const LARGEST_BOOK: usize = 20 << 20;
const PAGES_APART: u32 = 4;
const FURTHEST: u32 = 200;
const LONG_ENOUGH: usize = 150;
/// Articles share the numbers of fetched books, above every Gutenberg number.
const ARTICLES: u32 = 150_000;
const MOST_ARTICLES: usize = 20_000;
const IN_COPYRIGHT: &str = "This book may still be under copyright, so it cannot be added";

#[derive(Debug, PartialEq)]
pub enum No {
    Full,
    Long,
    Room,
    Missing,
}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            No::Full => "Your shelf is full. Remove a book first.",
            No::Long => "This book is too long",
            No::Room => "Kitabolo has no room for more books right now.",
            No::Missing => "There is no such page or book here",
        })
    }
}

impl std::error::Error for No {}

/// Goes up when files are read in a new way, so that the same file can be added again.
const MADE: u32 = 1;
/// What the heading of a part without a story begins with.
const NO_STORY: [&str; 11] = [
    "contents",
    "table of contents",
    "list of",
    "illustrations",
    "dedication",
    "acknowledg",
    "copyright",
    "transcriber",
    "about the author",
    "also by",
    "etymology",
];

struct Added {
    title: String,
    author: String,
    language: String,
    url: Option<String>,
    pages: Vec<String>,
    names: Option<Names>,
}

/// The headings of a book, and the first one that follows a heading which was not found.
type Names = Arc<(Vec<Spot>, Option<Spot>)>;

/// Headings that only the book's own list of contents tells, together with the few numbered ones.
fn names_in(pages: &[&str]) -> Option<Names> {
    let numbered = pages.iter().enumerate().filter(|(_, p)| !front_matter(p));
    let mut all: Vec<Spot> = numbered
        .flat_map(|(page, text)| {
            let lines = text.lines().enumerate().filter(|(_, l)| is_heading(l));
            lines.map(move |(line, _)| (page, line))
        })
        .collect();
    if all.len() >= FEW {
        return None;
    }
    let (listed, gap) = listed_headings(pages);
    if listed.is_empty() {
        return None;
    }
    all.extend(listed);
    all.sort_unstable();
    all.dedup();
    Some(Arc::new((all, gap)))
}

fn lines_on(names: &Option<Names>, page: u32) -> Option<Vec<usize>> {
    let names = names.as_ref()?.0.iter();
    Some(
        names
            .filter(|n| n.0 == page as usize)
            .map(|n| n.1)
            .collect(),
    )
}

/// One page of a scanned PDF. `Sent` holds the job at Sarvam, which is already paid for. A page that
/// is still `Sending` when Kitabolo starts was cut off, and nobody knows whether Sarvam has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Sheet {
    Unread,
    Sending,
    Sent(String),
    Ready { text: String, language: String },
    Blank,
    Failed,
}

impl Sheet {
    pub fn with(words: &str) -> Self {
        one_page(words).map_or(Self::Blank, |text| Self::Ready {
            language: language_of(&text).to_owned(),
            text,
        })
    }

    fn text(&self) -> &str {
        match self {
            Self::Ready { text, .. } => text,
            _ => "",
        }
    }

    fn state(&self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::Sending | Self::Sent(_) => "reading",
            Self::Ready { .. } => "ready",
            Self::Blank => "blank",
            Self::Failed => "failed",
        }
    }
}

/// A reader's own book. The text stays on disk and page n ends at byte `ends[n]`, except in a scan,
/// which has `sheets` instead and keeps its PDF.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Mine {
    pub owner: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub ends: Vec<u64>,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pdf: u64,
    #[serde(default)]
    pub sheets: Vec<Sheet>,
    /// The page and the line of each heading, if the file said which lines are headings.
    #[serde(default)]
    headings: Vec<(u32, u32)>,
    /// Which way of reading files made this book.
    #[serde(default)]
    made: u32,
}

impl Mine {
    fn size(&self) -> u64 {
        let words: usize = self.sheets.iter().map(|s| s.text().len()).sum();
        let headings = size_of_val(&self.headings[..]);
        self.ends.last().copied().unwrap_or(0) + self.pdf + (words + headings) as u64
    }

    pub fn pages(&self) -> usize {
        self.ends.len().max(self.sheets.len())
    }

    pub fn is_scan(&self) -> bool {
        !self.sheets.is_empty()
    }

    pub fn count(&self, wanted: impl Fn(&Sheet) -> bool) -> usize {
        self.sheets.iter().filter(|s| wanted(s)).count()
    }

    fn main_language(&self) -> Option<String> {
        let mut sizes: HashMap<&str, usize> = HashMap::new();
        for sheet in &self.sheets {
            if let Sheet::Ready { text, language } = sheet {
                *sizes.entry(language).or_default() += text.chars().count();
            }
        }
        Some(sizes.into_iter().max_by_key(|s| s.1)?.0.to_owned())
    }

    fn headings_on(&self, page: u32) -> Vec<usize> {
        let from = self.headings.partition_point(|h| h.0 < page);
        let here = self.headings[from..].iter().take_while(|h| h.0 == page);
        here.map(|h| h.1 as usize).collect()
    }

    fn span(&self, n: usize) -> Option<Range<u64>> {
        let end = *self.ends.get(n)?;
        Some(n.checked_sub(1).map_or(0, |before| self.ends[before])..end)
    }
}

pub struct Shelf {
    pub library: Library,
    pub catalogue: Arc<Catalogue>,
    added: Mutex<HashMap<u32, Arc<Added>>>,
    articles: Mutex<HashMap<String, u32>>,
    mine: Mutex<BTreeMap<u32, Arc<Mine>>>,
    names: Mutex<HashMap<u32, Option<Names>>>,
    fetched: Mutex<u64>,
    fetching: Turns,
    folder: PathBuf,
    own: PathBuf,
    http: reqwest::Client,
}

pub struct Page {
    pub id: u32,
    pub text: String,
    pub title: String,
    pub author: String,
    pub first: u32,
    pub of: u32,
    pub language: String,
    pub url: Option<String>,
    pub state: &'static str,
    pub scan: bool,
    /// The lines that are headings, if the book itself says so.
    pub named: Option<Vec<usize>>,
    /// The first heading of the book that follows one which is not known. Nothing from there on can tell
    /// where the story begins.
    pub gap: Option<Spot>,
}

impl Page {
    /// Which lines are headings. A book that does not say so is judged by its words.
    pub fn headings(&self) -> Vec<usize> {
        if let Some(named) = &self.named {
            return named.clone();
        }
        if front_matter(&self.text) {
            return Vec::new();
        }
        let lines = self.text.lines().enumerate();
        lines
            .filter(|(_, l)| is_heading(l))
            .map(|(n, _)| n)
            .collect()
    }

    /// The first words under the next heading at this line or later. Lines of one heading belong together.
    fn under_heading(&self, from: usize) -> Option<usize> {
        let all = self.headings();
        if self.named.is_none() {
            let below = all.into_iter().find(|&at| at >= from)? + 1;
            // A heading at the foot of a page has its words on the next.
            return Some(below.min(self.text.lines().count() - 1));
        }
        let begins = |at: usize| at == 0 || !all.contains(&(at - 1));
        let mut at = all.iter().copied().find(|&at| at >= from && begins(at))?;
        while all.contains(&at) {
            at += 1;
        }
        Some(at.min(self.text.lines().count() - 1))
    }

    /// Where each chapter of this page begins, and the first of its words.
    fn chapters(&self) -> Vec<(usize, usize)> {
        let all = self.headings();
        let begins = all
            .iter()
            .filter(|&&at| at == 0 || !all.contains(&(at - 1)));
        begins
            .filter_map(|&at| Some((at, self.under_heading(at)?)))
            .collect()
    }

    /// The first words of the chapter before the one that a place stands in, when both begin on this page.
    fn chapter_before(&self, at: usize) -> Option<usize> {
        let mut before = self.chapters();
        before.retain(|chapter| chapter.0 <= at);
        before.pop()?;
        Some(before.pop()?.1)
    }

    fn last_chapter(&self) -> Option<usize> {
        Some(self.chapters().pop()?.1)
    }
}

#[derive(Clone)]
pub struct Found {
    pub title: String,
    pub range: Range<u32>,
}

/// Where the story begins in a book that names its headings: under the first one with a text of its own
/// that is no preface, contents list or title. Also says whether an introduction stands before it.
fn first_named(pages: &[Page]) -> Option<(Story, bool)> {
    let lines: Vec<(usize, usize, &str, bool)> = pages
        .iter()
        .enumerate()
        .flat_map(|(n, page)| {
            let named = page.named.clone().unwrap_or_default();
            let lines = page.text.lines().enumerate();
            lines.map(move |(at, line)| (n, at, line, named.contains(&at)))
        })
        .collect();
    (0..lines.len()).find_map(|n| {
        let (page, line, name, is_named) = lines[n];
        let low = name.to_lowercase();
        if !is_named
            || starts_front_part(name)
            || NO_STORY.iter().any(|w| low.starts_with(w))
            || ["notes", "extracts", "epigraph"].contains(&low.trim_end_matches('.'))
        {
            return None;
        }
        let body = || lines[n + 1..].iter().take_while(|l| !l.3);
        let told: usize = body().map(|l| l.2.chars().count()).sum();
        let (on, from, ..) = *body().next().filter(|_| told >= TOLD || opens_book(name))?;
        let story = Story {
            page: on,
            line: from,
            heading: (on == page).then_some(line),
        };
        let introduced =
            !opens_book(name) && lines[..n].iter().any(|l| l.3 && is_introduction(l.2));
        Some((story, introduced))
    })
}

fn opens_book(name: &str) -> bool {
    name.to_lowercase().starts_with("prologue")
}

fn is_introduction(name: &str) -> bool {
    let low = name.to_lowercase();
    ["introduct", "preface", "foreword"]
        .iter()
        .any(|w| low.contains(w))
}

pub fn readable(raw: &str) -> &str {
    let start = raw
        .find("*** START")
        .and_then(|at| Some(at + raw[at..].find('\n')?))
        .unwrap_or(0);
    let end = raw
        .rfind("*** END OF")
        .filter(|&e| e > start)
        .unwrap_or(raw.len());
    &raw[start..end]
}

fn notice(raw: &str) -> bool {
    let top = raw[..raw.floor_char_boundary(5000)].to_lowercase();
    top.contains("copyrighted project gutenberg") || top.contains("this is a copyrighted")
}

fn may_add(entry: &Entry, raw: &str) -> Result<()> {
    ensure!(entry.free, IN_COPYRIGHT);
    ensure!(
        !notice(raw),
        "This edition is copyrighted, so it cannot be added"
    );
    ensure!(
        !unnamed_translator(&entry.people, readable(raw)),
        "This book has a translator whose rights are unclear, so it cannot be added"
    );
    ensure!(
        readable(raw).len() > 2000,
        "The book arrived without its text"
    );
    Ok(())
}

fn rank(pages: &[impl AsRef<str>], query: &str, k: usize) -> Vec<usize> {
    let wanted = index::unique_terms(query);
    let counts: Vec<FxHashMap<usize, f32>> = pages
        .iter()
        .map(|p| {
            let mut seen = FxHashMap::default();
            index::terms_of(p.as_ref(), |w| {
                if let Some(i) = wanted.iter().position(|x| x == w) {
                    *seen.entry(i).or_insert(0.0) += 1.0;
                }
            });
            seen
        })
        .collect();
    let rare: Vec<f32> = (0..wanted.len())
        .map(|i| {
            (1.0 + pages.len() as f32
                / (1.0 + counts.iter().filter(|c| c.contains_key(&i)).count() as f32))
                .ln()
        })
        .collect();
    let mut order: Vec<(usize, f32)> = counts
        .iter()
        .enumerate()
        .map(|(n, c)| {
            (
                n,
                c.iter()
                    .map(|(&i, tf)| rare[i] * tf * 2.2 / (tf + 1.2))
                    .sum(),
            )
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    order.into_iter().take(k).map(|o| o.0).collect()
}

impl Shelf {
    pub fn open(dir: &Path) -> Result<Self> {
        ensure!(
            dir.join("books.json").exists() && dir.join("pg_catalog.csv").exists(),
            "There are no books in {} yet. Run `kitabolo setup` first.",
            dir.display()
        );
        let folder = dir.join("added");
        let own = dir.join("mine");
        std::fs::create_dir_all(&folder)?;
        std::fs::create_dir_all(&own)?;
        let mut mine = BTreeMap::new();
        for file in std::fs::read_dir(&own)? {
            let path = file?.path();
            let name = path.file_name().and_then(|n| n.to_str());
            if let Some(id) = name.and_then(|n| n.strip_suffix(".json")?.parse::<u32>().ok()) {
                match serde_json::from_slice::<Mine>(&std::fs::read(&path)?) {
                    Ok(mut book) => {
                        for sheet in &mut book.sheets {
                            if *sheet == Sheet::Sending {
                                *sheet = Sheet::Failed;
                            }
                        }
                        mine.insert(id, Arc::new(book));
                    }
                    Err(e) => eprintln!("{} was skipped: {e}", path.display()),
                }
            }
        }
        let mut articles = HashMap::new();
        for file in std::fs::read_dir(&folder)? {
            let path = file?.path();
            let id = path
                .extension()
                .is_some_and(|e| e == "json")
                .then(|| path.file_stem()?.to_str()?.parse::<u32>().ok())
                .flatten();
            if let Some(id) = id
                && let Ok(article) = serde_json::from_slice::<Article>(&std::fs::read(&path)?)
            {
                articles.insert(article.url, id);
            }
        }
        Ok(Self {
            library: Library::open(dir)?,
            catalogue: Arc::new(Catalogue::open(&dir.join("pg_catalog.csv"))?),
            added: Mutex::default(),
            names: Mutex::default(),
            articles: Mutex::new(articles),
            mine: Mutex::new(mine),
            fetched: Mutex::new(size_of(&folder)?),
            fetching: Turns::default(),
            folder,
            own,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(25))
                .build()?,
        })
    }

    pub fn page(&self, id: u32) -> Option<Page> {
        if id < ADDED {
            let (text, book) = self.library.page(id)?;
            let names = self.names(book);
            return Some(Page {
                id,
                text: text.to_owned(),
                title: book.title.clone(),
                author: book.author.clone(),
                first: book.first,
                of: book.pages,
                language: "en-IN".to_owned(),
                url: None,
                state: "ready",
                scan: false,
                named: lines_on(&names, id - book.first),
                gap: names.and_then(|names| names.1),
            });
        }
        if id >= MINE {
            let (book, n) = ((id - MINE) / ROOM, (id - MINE) % ROOM);
            let own = self.mine.lock().unwrap().get(&book)?.clone();
            let sheet = own.sheets.get(n as usize);
            let (text, language) = match sheet {
                Some(Sheet::Ready { text, language }) => (text.clone(), language),
                Some(_) => (String::new(), &own.language),
                None => (
                    self.own_text(book, own.span(n as usize)?).ok()?,
                    &own.language,
                ),
            };
            return Some(Page {
                id,
                text,
                title: own.title.clone(),
                author: own.author.clone(),
                first: MINE + book * ROOM,
                of: own.pages() as u32,
                language: language.clone(),
                url: None,
                state: sheet.map_or("ready", Sheet::state),
                scan: sheet.is_some(),
                named: (!own.headings.is_empty()).then(|| own.headings_on(n)),
                gap: None,
            });
        }
        let (book, n) = ((id - ADDED) / ROOM, (id - ADDED) % ROOM);
        let added = self.on_disk(book)?;
        Some(Page {
            id,
            text: added.pages.get(n as usize)?.clone(),
            title: added.title.clone(),
            author: added.author.clone(),
            first: Self::first_added(book),
            of: added.pages.len() as u32,
            language: added.language.clone(),
            url: added.url.clone(),
            state: "ready",
            scan: false,
            named: lines_on(&added.names, n),
            gap: added.names.as_ref().and_then(|names| names.1),
        })
    }

    fn names(&self, book: &Book) -> Option<Names> {
        if let Some(names) = self.names.lock().unwrap().get(&book.first) {
            return names.clone();
        }
        let pages = book.range().filter_map(|id| Some(self.library.page(id)?.0));
        let names = names_in(&pages.collect::<Vec<_>>());
        self.names.lock().unwrap().insert(book.first, names.clone());
        names
    }

    fn own_file(&self, book: u32) -> PathBuf {
        self.own.join(format!("{book}.txt"))
    }

    fn own_text(&self, book: u32, span: Range<u64>) -> Result<String> {
        let mut file = File::open(self.own_file(book))?;
        file.seek(SeekFrom::Start(span.start))?;
        let mut text = String::new();
        file.take(span.end - span.start).read_to_string(&mut text)?;
        Ok(text)
    }

    fn on_disk(&self, id: u32) -> Option<Arc<Added>> {
        if let Some(book) = self.added.lock().unwrap().get(&id) {
            return Some(book.clone());
        }
        let mut book = if id >= ARTICLES {
            let raw = std::fs::read(self.folder.join(format!("{id}.json"))).ok()?;
            let article: Article = serde_json::from_slice(&raw).ok()?;
            Added {
                pages: split_pages(&article.text, 450),
                title: article.title,
                author: article.from,
                language: article.language,
                url: Some(article.url),
                names: None,
            }
        } else {
            let raw = std::fs::read_to_string(self.folder.join(format!("{id}.txt"))).ok()?;
            let entry = self.catalogue.get(id)?;
            Added {
                pages: split_pages(readable(&raw), 450),
                title: entry.title.clone(),
                author: entry.author.clone(),
                language: "en-IN".to_owned(),
                url: None,
                names: None,
            }
        };
        book.pages.retain(|p| p.chars().any(index::letter));
        book.pages.truncate(ROOM as usize);
        if book.url.is_none() {
            book.names = names_in(&book.pages.iter().map(String::as_str).collect::<Vec<_>>());
        }
        let book = Arc::new(book);
        let mut added = self.added.lock().unwrap();
        if added.len() >= MOST_ADDED {
            added.clear();
        }
        added.insert(id, book.clone());
        Some(book)
    }

    pub fn own_books(&self, reader: &str) -> Vec<(u32, Found, Arc<Mine>)> {
        let found = |id: u32, m: &Arc<Mine>| {
            let first = Self::first_of_own(id);
            (
                id,
                Found {
                    title: m.title.clone(),
                    range: first..first + m.pages() as u32,
                },
                m.clone(),
            )
        };
        self.mine
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, m)| m.owner == reader)
            .map(|(&id, m)| found(id, m))
            .collect()
    }

    /// The book made from the same file before, if the reader still has it, and whether files are still
    /// read that way.
    pub fn known(&self, reader: &str, file: &str) -> Option<(u32, bool)> {
        let all = self.mine.lock().unwrap();
        let books = all.iter();
        let same = books.filter(|(_, m)| m.owner == reader && m.file == file);
        let newest = same.max_by_key(|(_, m)| m.made)?;
        Some((*newest.0, newest.1.made == MADE || newest.1.is_scan()))
    }

    /// Refuses a new book of this many bytes when the reader or the server has no room for it.
    pub fn admit(&self, reader: &str, bytes: u64) -> Result<()> {
        Self::room_for(&self.mine.lock().unwrap(), reader, bytes)
    }

    fn room_for(all: &BTreeMap<u32, Arc<Mine>>, reader: &str, bytes: u64) -> Result<()> {
        let theirs = || all.values().filter(|m| m.owner == reader);
        ensure!(
            theirs().count() < MOST_OWN
                && theirs().map(|m| m.size()).sum::<u64>() + bytes <= MOST_OWN_BYTES,
            No::Full
        );
        ensure!(
            all.values().map(|m| m.size()).sum::<u64>() + bytes <= MOST_BYTES,
            No::Room
        );
        Ok(())
    }

    pub fn keep_scan(
        &self,
        reader: &str,
        file: &str,
        title: String,
        leaves: Vec<Leaf>,
        pdf: &[u8],
    ) -> Result<u32> {
        let sheets = leaves.into_iter().map(|leaf| match leaf {
            Leaf::Words(words) => Sheet::with(&words),
            Leaf::Picture => Sheet::Unread,
            Leaf::Blank => Sheet::Blank,
        });
        let mut own = Mine {
            owner: reader.to_owned(),
            title,
            language: "en-IN".to_owned(),
            file: file.to_owned(),
            pdf: pdf.len() as u64,
            sheets: sheets.collect(),
            ..Mine::default()
        };
        own.language = own.main_language().unwrap_or(own.language);
        self.store(own, pdf)
    }

    pub fn keep(&self, reader: &str, file: &str, book: Imported) -> Result<u32> {
        ensure!(!book.pages.is_empty(), "No readable text was found");
        let own = Mine {
            owner: reader.to_owned(),
            title: book.title,
            author: book.author,
            language: book.language,
            ends: book
                .pages
                .iter()
                .scan(0, |end, page| {
                    *end += page.len() as u64;
                    Some(*end)
                })
                .collect(),
            file: file.to_owned(),
            headings: book.headings,
            made: MADE,
            ..Mine::default()
        };
        self.store(own, book.pages.concat().as_bytes())
    }

    /// Keeps a book with its text, or with its PDF if it is a scan.
    fn store(&self, own: Mine, content: &[u8]) -> Result<u32> {
        let mut all = self.mine.lock().unwrap();
        let same = |id: u32| std::fs::read(self.own_file(id)).is_ok_and(|t| t == content);
        let mut theirs = all.iter().filter(|(_, m)| m.owner == own.owner);
        if let Some((&id, old)) = theirs.find(|(id, m)| {
            m.title == own.title
                && m.ends == own.ends
                && m.headings == own.headings
                && m.is_scan() == own.is_scan()
                && same(**id)
        }) {
            if old.made < own.made {
                let mut same = (**old).clone();
                (same.made, same.file) = (own.made, own.file);
                self.note(id, &same)?;
                all.insert(id, Arc::new(same));
            }
            return Ok(id);
        }
        Self::room_for(&all, &own.owner, own.size())?;
        // A number is never used twice, so nothing kept about a removed book can reach a new one.
        let counter = self.own.join("last");
        let last = std::fs::read_to_string(&counter).ok();
        let last = last.and_then(|n| n.trim().parse().ok()).unwrap_or(0);
        let id = all.keys().next_back().map_or(0, |&id| id).max(last) + 1;
        std::fs::write(&counter, id.to_string())?;
        std::fs::write(self.own_file(id), content)?;
        self.note(id, &own)?;
        all.insert(id, Arc::new(own));
        Ok(id)
    }

    fn note(&self, id: u32, own: &Mine) -> Result<()> {
        let file = self.own.join(format!("{id}.json"));
        Ok(write_whole(&file, &serde_json::to_vec(own)?)?)
    }

    pub fn own(&self, book: u32) -> Option<Arc<Mine>> {
        self.mine.lock().unwrap().get(&book).cloned()
    }

    /// The sheet behind a page, or none if the page is not part of a scan.
    pub fn sheet(&self, id: u32) -> Option<Sheet> {
        let own = self.own(Self::own_book(id)?)?;
        own.sheets.get(((id - MINE) % ROOM) as usize).cloned()
    }

    /// Notes what became of a sheet. Fails if the book was removed meanwhile.
    pub fn set_sheet(&self, id: u32, sheet: Sheet) -> Result<()> {
        let book = Self::own_book(id).context(No::Missing)?;
        let mut all = self.mine.lock().unwrap();
        let mut own = (**all.get(&book).context(No::Missing)?).clone();
        let place = own.sheets.get_mut(((id - MINE) % ROOM) as usize);
        *place.context(No::Missing)? = sheet;
        own.language = own.main_language().unwrap_or(own.language);
        self.note(book, &own)?;
        all.insert(book, Arc::new(own));
        Ok(())
    }

    pub fn pdf(&self, book: u32) -> Result<Vec<u8>> {
        Ok(std::fs::read(self.own_file(book))?)
    }

    /// Whether every page that can be read has been read.
    pub fn whole(&self, first: u32) -> bool {
        let own = Self::own_book(first).and_then(|book| self.own(book));
        own.is_none_or(|m| m.count(|s| !matches!(s, Sheet::Ready { .. } | Sheet::Blank)) == 0)
    }

    /// Writes something made from a book, unless the reader has removed that book.
    pub fn while_kept<T>(
        &self,
        own_book: Option<u32>,
        write: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let all = self.mine.lock().unwrap();
        ensure!(
            own_book.is_none_or(|book| all.contains_key(&book)),
            No::Missing
        );
        write()
    }

    pub fn remove(&self, reader: &str, id: u32) -> Result<()> {
        let mut all = self.mine.lock().unwrap();
        ensure!(all.get(&id).is_some_and(|m| m.owner == reader), No::Missing);
        all.remove(&id);
        std::fs::remove_file(self.own.join(format!("{id}.json")))?;
        Ok(std::fs::remove_file(self.own_file(id))?)
    }

    pub fn is_own(id: u32) -> bool {
        id >= MINE
    }

    /// The number of a page's book at Project Gutenberg.
    pub fn gutenberg(&self, page: u32) -> Option<u32> {
        let book = match page {
            ..ADDED => self.library.page(page)?.1.id,
            ADDED..MINE => (page - ADDED) / ROOM,
            _ => return None,
        };
        (book > 0 && book < ARTICLES).then_some(book)
    }

    pub fn first_added(book: u32) -> u32 {
        ADDED + book * ROOM
    }

    pub fn first_of_own(book: u32) -> u32 {
        MINE + book * ROOM
    }

    pub fn own_book(page: u32) -> Option<u32> {
        page.checked_sub(MINE).map(|n| n / ROOM)
    }

    pub fn page_for(&self, reader: &str, id: u32) -> Option<Page> {
        if let Some(book) = Self::own_book(id) {
            self.mine
                .lock()
                .unwrap()
                .get(&book)
                .filter(|m| m.owner == reader)?;
        }
        self.page(id)
    }

    pub async fn add(&self, id: u32) -> Result<Found> {
        let entry = self
            .catalogue
            .get(id)
            .context("This book is not in the catalogue")?;
        ensure!(entry.free, IN_COPYRIGHT);
        let _turn = self.fetching.take(id.to_string()).await;
        if self.on_disk(id).is_none() {
            self.room_to_fetch()?;
            let url = format!("{MIRROR}/{id}/pg{id}.txt");
            let sent = self.http.get(url).send().await?.error_for_status()?;
            let raw = bounded(sent, LARGEST_BOOK).await?;
            let text = String::from_utf8_lossy(&raw);
            may_add(entry, &text)?;
            self.keep_fetched(&format!("{id}.txt"), text.as_bytes())?;
        }
        let book = tokio::task::block_in_place(|| self.on_disk(id))
            .context("The book could not be opened")?;
        let first = Self::first_added(id);
        Ok(Found {
            title: book.title.clone(),
            range: first..first + book.pages.len() as u32,
        })
    }

    fn room_to_fetch(&self) -> Result<()> {
        ensure!(*self.fetched.lock().unwrap() < MOST_FETCHED, No::Room);
        Ok(())
    }

    fn keep_fetched(&self, name: &str, bytes: &[u8]) -> Result<()> {
        write_whole(&self.folder.join(name), bytes)?;
        *self.fetched.lock().unwrap() += bytes.len() as u64;
        Ok(())
    }

    pub fn article(&self, url: &str) -> Option<u32> {
        let id = *self.articles.lock().unwrap().get(url)?;
        Some(Self::first_added(id))
    }

    /// Keeps an article and returns its first page.
    pub fn keep_article(&self, article: &Article) -> Result<u32> {
        let mut all = self.articles.lock().unwrap();
        if let Some(id) = all.get(&article.url) {
            return Ok(Self::first_added(*id));
        }
        ensure!(all.len() < MOST_ARTICLES, No::Room);
        self.room_to_fetch()?;
        let id = all.values().max().map_or(ARTICLES, |last| last + 1);
        self.keep_fetched(&format!("{id}.json"), &serde_json::to_vec(article)?)?;
        all.insert(article.url.clone(), id);
        Ok(Self::first_added(id))
    }

    pub fn book(&self, reader: &str, title: &str, author: &str) -> Option<Found> {
        let asked = title_words(title);
        let own = self
            .own_books(reader)
            .into_iter()
            .filter(|(_, _, m)| fits_volume(title, &m.title))
            .filter(|(_, _, m)| {
                likeness(&asked, author, &words_beside(title, &m.title), &m.author) >= 0.75
            })
            // Of two copies the newer one was read better.
            .reduce(|a, b| if b.2.title == a.2.title { b } else { a });
        if let Some((_, found, _)) = own {
            return Some(found);
        }
        self.library
            .books
            .iter()
            .filter(|b| fits_volume(title, &b.title))
            .map(|b| {
                (
                    likeness(&asked, author, &words_beside(title, &b.title), &b.author),
                    b,
                )
            })
            .filter(|(score, _)| *score >= 0.6)
            .max_by(|a, b| {
                let order = |b: &crate::library::Book| (volume_order(&b.title), b.first);
                a.0.total_cmp(&b.0).then(order(b.1).cmp(&order(a.1)))
            })
            .map(|(_, b)| Found {
                title: b.title.clone(),
                range: b.range(),
            })
    }

    /// The title and author of a book here whose full title was said.
    pub fn titled(&self, reader: &str, said: &str) -> Option<(String, String)> {
        let spoken = |s: &str| {
            let low = s.to_lowercase().replace(['\'', '’'], "");
            let words = low.split(|c: char| !c.is_alphanumeric() && !index::letter(c));
            let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
            format!(" {} ", words.join(" "))
        };
        let heard = spoken(said);
        let own = self.own_books(reader);
        let own = own.iter().map(|b| (&b.2.title, &b.2.author));
        let all = self.library.books.iter().map(|b| (&b.title, &b.author));
        own.chain(all)
            .filter(|(title, author)| {
                let main = title.split([';', ':', '\n']).next().unwrap_or(title);
                let whole = title_words(main).len();
                let writer = || {
                    let names = spoken(author);
                    names
                        .split_whitespace()
                        .any(|w| w.chars().count() > 3 && heard.contains(&format!(" {w} ")))
                };
                whole > 0
                    && fits_volume(&heard, title)
                    && heard.contains(&spoken(main))
                    && (whole > 1 || writer())
            })
            .max_by_key(|(title, _)| title.len())
            .map(|(title, author)| (title.clone(), author.clone()))
    }

    pub fn search(&self, query: &str, k: usize, within: Range<u32>) -> Vec<u32> {
        let hits = if within.start < ADDED {
            self.library.search(query, k + 4, within)
        } else if within.start >= MINE {
            let id = (within.start - MINE) / ROOM;
            let Some(book) = self.mine.lock().unwrap().get(&id).cloned() else {
                return Vec::new();
            };
            let end = book.ends.last().copied().unwrap_or(0);
            let text = self.own_text(id, 0..end).unwrap_or_default();
            let pages: Vec<&str> = if book.is_scan() {
                book.sheets.iter().map(Sheet::text).collect()
            } else {
                (0..book.ends.len())
                    .filter_map(|n| book.span(n))
                    .filter_map(|s| text.get(s.start as usize..s.end as usize))
                    .collect()
            };
            rank(&pages, query, k + 4)
                .into_iter()
                .map(|n| within.start + n as u32)
                .collect()
        } else {
            let Some(book) = self.on_disk((within.start - ADDED) / ROOM) else {
                return Vec::new();
            };
            rank(&book.pages, query, k + 4)
                .into_iter()
                .map(|n| within.start + n as u32)
                .collect()
        };
        hits.into_iter()
            .filter(|&id| self.page(id).is_some_and(|p| !front_matter(&p.text)))
            .take(k)
            .collect()
    }

    /// The start of a chapter. None also when a page on the way has not been read yet.
    pub fn go(&self, page: &Page, to: &str, scene: Option<usize>) -> Option<(u32, usize)> {
        let all = page.first..page.first + page.of;
        let first_after = || {
            (page.id + 1..all.end).find_map(|id| {
                let page = self.page(id)?;
                match page.state {
                    "ready" | "blank" => page.under_heading(0).map(|line| Some((id, line))),
                    _ => Some(None),
                }
            })?
        };
        match to {
            "start" => Some(self.start(&Found {
                title: page.title.clone(),
                range: all,
            })),
            "next" => scene
                .and_then(|at| page.under_heading(at + 1))
                .map(|line| (page.id, line))
                .or_else(first_after),
            "back" => scene
                .and_then(|at| page.chapter_before(at))
                .map(|line| (page.id, line))
                .or_else(|| {
                    (all.start..page.id).rev().find_map(|id| {
                        let page = self.page(id)?;
                        match page.state {
                            "ready" | "blank" => page.last_chapter().map(|line| Some((id, line))),
                            _ => Some(None),
                        }
                    })?
                }),
            _ => None,
        }
    }

    /// Where the story itself begins, or none when that is not known. A page that has not been read
    /// yet ends the search, because reading it costs money.
    pub fn story(&self, page: &Page) -> Option<(u32, Story)> {
        let pages: Vec<Page> = (page.first..page.first + page.of)
            .take(OPENING_PAGES)
            .map_while(|id| self.page(id))
            .take_while(|p| ["ready", "blank"].contains(&p.state))
            .collect();
        let numbered = story(&pages.iter().map(|p| p.text.as_str()).collect::<Vec<_>>());
        let named = first_named(&pages)
            .filter(|(story, _)| page.gap.is_none_or(|gap| (story.page, story.line) < gap));
        let story = match (numbered, named) {
            // An introduction may have headings of its own, which come before the first chapter.
            (Some(numbered), Some((_, true))) => numbered,
            (Some(numbered), Some((named, _))) if numbered.page < named.page => numbered,
            (numbered, named) => named.map(|(story, _)| story).or(numbered)?,
        };
        Some((page.first + story.page as u32, story))
    }

    /// The heading a place stands under, and the page where the next chapter begins.
    pub fn chapter(&self, page: &Page, at: usize) -> (Option<String>, Option<u32>) {
        let last = |page: &Page, most: usize| {
            let all = page.headings();
            let end = *all.iter().rfind(|at| **at < most)?;
            let lines: Vec<&str> = page.text.lines().collect();
            // Of "Part One, Chapter II, The Storm" the chapter is the name, and otherwise the last line.
            let together = (0..=end).rev().take_while(|n| all.contains(n));
            let numbered = || together.into_iter().find(|&n| is_heading(lines[n]));
            let at = page.named.as_ref().and_then(|_| numbered()).unwrap_or(end);
            lines.get(at).map(|l| (*l).to_owned())
        };
        let before = || {
            let mut pages = (page.first..page.id).rev();
            pages.find_map(|id| last(&self.page(id)?, usize::MAX))
        };
        let title = last(page, at + 1).or_else(before);
        (title, self.go(page, "next", Some(at)).map(|next| next.0))
    }

    /// The heading that stands at the foot of the page before, if these are the first words of a page.
    pub fn heading_before(&self, id: u32, line: usize) -> Option<(u32, usize)> {
        let before = self.page(id.checked_sub(1).filter(|_| line == 0)?)?;
        let first = self.page(id)?.first;
        let (last, all) = (before.text.lines().count(), before.headings());
        let top = (0..last).rev().take_while(|n| all.contains(n)).last()?;
        (before.first == first).then_some((id - 1, top))
    }

    /// A paragraph that can have a drawing on a page far from any heading: the first words of a story
    /// without chapters, and then one in every few pages.
    pub fn scene_at(&self, page: &Page) -> Option<usize> {
        if page.url.is_some() || page.scan || page.state != "ready" || !page.headings().is_empty() {
            return None;
        }
        let headed = |id: &u32| self.page(*id).is_some_and(|p| !p.headings().is_empty());
        let begins = |from: usize| {
            let mut lines = page.text.lines().enumerate().skip(from);
            lines.find(|(_, l)| {
                let first = l.trim_start_matches(['“', '"', '‘', '\'']);
                l.chars().count() > LONG_ENOUGH && first.starts_with(char::is_uppercase)
            })
        };
        let far = page.first.max(page.id.saturating_sub(FURTHEST))..page.id;
        if let Some(chapter) = far.rev().find(headed) {
            let apart = (page.id - chapter).is_multiple_of(PAGES_APART);
            return begins(0).filter(|_| apart).map(|l| l.0);
        }
        let (start, line) = self.start(&Found {
            title: page.title.clone(),
            range: page.first..page.first + page.of,
        });
        let apart = page.id >= start && (page.id - start).is_multiple_of(PAGES_APART);
        let from = if page.id == start { line } else { 0 };
        begins(from).filter(|_| apart).map(|l| l.0)
    }

    pub fn start(&self, book: &Found) -> (u32, usize) {
        let own = Self::own_book(book.range.start).and_then(|id| self.own(id));
        if let Some(scan) = own.filter(|m| m.is_scan()) {
            let first = scan.sheets.iter().position(|s| *s != Sheet::Blank);
            return (book.range.start + first.unwrap_or(0) as u32, 0);
        }
        let first = self.page(book.range.start).filter(|p| p.named.is_some());
        if let Some((id, story)) = first.and_then(|page| self.story(&page)) {
            return self
                .heading_before(id, story.line)
                .unwrap_or((id, story.line));
        }
        let texts: Vec<String> = book
            .range
            .clone()
            .take(40)
            .filter_map(|id| Some(self.page(id)?.text))
            .collect();
        let (page, line) = opening(&texts.iter().map(String::as_str).collect::<Vec<_>>());
        let id = book.range.start + page as u32;
        self.heading_before(id, line).unwrap_or((id, line))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_shelf(dir: &Path) -> Shelf {
        let row = "Text#,Type,Issued,Title,Language,Authors,Subjects\n1,Text,,Sea,en,\"Writer, Old, 1800-1870\",\n";
        std::fs::write(dir.join("pg_catalog.csv"), row).unwrap();
        let book = serde_json::json!({"id": 1, "title": "Sea", "author": "W", "words": 450, "text": "The sea was calm that day. ".repeat(100)});
        std::fs::write(dir.join("books.jsonl"), book.to_string()).unwrap();
        crate::library::build(&[&dir.join("books.jsonl")], dir).unwrap();
        Shelf::open(dir).unwrap()
    }

    #[test]
    fn knows_the_chapter_of_a_place() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let book = Imported {
            title: "River".into(),
            author: "Me".into(),
            language: "en-IN".into(),
            pages: vec!["CHAPTER I\nIt was calm.\nCHAPTER II\nIt rose.\nIt fell.".into()],
            ..Imported::default()
        };
        let id = shelf.keep("reader", "file", book).unwrap();
        let page = shelf.page(Shelf::first_of_own(id)).unwrap();
        let (title, next) = shelf.chapter(&page, 1);
        assert_eq!((title.as_deref(), next), (Some("CHAPTER I"), Some(page.id)));
        let (title, next) = shelf.chapter(&page, 3);
        assert_eq!((title.as_deref(), next), (Some("CHAPTER II"), None));
    }

    #[test]
    fn own_books_are_seen_only_by_their_owner() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let diary = || Imported {
            title: "Blue lamp".into(),
            author: "Me".into(),
            language: "en-IN".into(),
            pages: vec!["The blue lamp was lit. ".repeat(40), "दीया बुझ गया।".into()],
            ..Imported::default()
        };
        let id = shelf.keep("asha", "", diary()).unwrap();
        let page = shelf.own_books("asha")[0].1.range.start;
        assert_eq!(Shelf::own_book(page), Some(id));
        assert!(shelf.page_for("asha", page).is_some() && shelf.page_for("ravi", page).is_none());
        assert!(
            shelf.own_books("ravi").is_empty() && shelf.book("ravi", "Blue lamp", "").is_none()
        );
        assert!(
            shelf.book("asha", "Blue lamp", "").is_some() && shelf.page_for("ravi", 0).is_some()
        );
        assert!(shelf.titled("asha", "find the blue lamp for me").is_some());
        assert!(shelf.titled("asha", "a lamp that is blue").is_none());
        assert!(shelf.titled("ravi", "find the blue lamp").is_none());
        assert_eq!(shelf.page(page + 1).unwrap().text, "दीया बुझ गया।");
        let range = shelf.own_books("asha")[0].1.range.clone();
        assert_eq!(shelf.search("बुझ", 1, range), [page + 1]);
        assert_eq!(shelf.keep("asha", "", diary()).unwrap(), id);
        assert!(shelf.remove("ravi", id).is_err());
        assert_ne!(shelf.keep("ravi", "", diary()).unwrap(), id);
        shelf.remove("asha", id).unwrap();
        assert!(shelf.page_for("asha", page).is_none());
        assert_eq!(empty_shelf(dir.path()).own_books("ravi").len(), 1);
        let theirs = shelf.own_books("ravi")[0].0;
        shelf.remove("ravi", theirs).unwrap();
        assert!(empty_shelf(dir.path()).keep("ravi", "", diary()).unwrap() > theirs);
    }

    #[test]
    fn the_story_of_a_scan_is_known_only_from_pages_that_were_read() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let chapter = format!("Chapter 1\n\n{}", "The lamp was lit. ".repeat(40));
        let leaves = |first| vec![first, Leaf::Words(chapter.clone()), Leaf::Picture];
        let opening = |file: &str, first| {
            let id = shelf.keep_scan("asha", file, file.into(), leaves(first), file.as_bytes());
            let first = Shelf::first_of_own(id.unwrap());
            let page = shelf.page(first + 2).unwrap();
            shelf
                .story(&page)
                .map(|(id, s)| (id - first, s.line, s.heading))
        };
        assert_eq!(opening("read", Leaf::Blank), Some((1, 1, Some(0))));
        assert_eq!(opening("unread", Leaf::Picture), None);
    }

    #[test]
    fn a_book_that_names_its_headings_is_read_by_them() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let tale = "The wolf came to the house at night and nobody was awake. ".repeat(9);
        let first = format!(
            "BEASTS\nBy Saki\nAUTHOR’S NOTE\n{tale}\nTHE SHE-WOLF\n{tale}\nCHAPTER is a word here."
        );
        let second = format!("{tale}\nPART TWO\nLAURA\n{tale}");
        let book = |headings| Imported {
            title: "Beasts".into(),
            language: "en-IN".into(),
            pages: vec![first.clone(), second.clone(), format!("CHAPTER I\n{tale}")],
            headings,
            ..Imported::default()
        };
        let named = vec![(0, 0), (0, 2), (0, 4), (1, 1), (1, 2)];
        let id = shelf.keep("asha", "f1", book(named)).unwrap();
        let from = Shelf::first_of_own(id);
        let page = |n| shelf.page(from + n).unwrap();
        assert_eq!(page(0).headings(), [0, 2, 4]);
        assert_eq!(page(2).headings(), [] as [usize; 0]);
        let found = shelf.own_books("asha")[0].1.clone();
        assert_eq!(shelf.start(&found), (from, 5));
        assert_eq!(shelf.go(&page(0), "next", Some(5)), Some((from + 1, 3)));
        assert_eq!(shelf.go(&page(1), "next", Some(3)), None);
        assert_eq!(shelf.chapter(&page(1), 0).0.unwrap(), "THE SHE-WOLF");
        assert_eq!(shelf.chapter(&page(1), 4).0.unwrap(), "LAURA");
        assert_eq!(shelf.go(&page(0), "back", Some(5)), Some((from, 3)));
        assert_eq!(shelf.go(&page(0), "back", Some(4)), Some((from, 3)));
        assert_eq!(shelf.go(&page(1), "back", Some(3)), Some((from, 5)));

        let plain = shelf.keep("ravi", "f1", book(Vec::new())).unwrap();
        let page = shelf.page(Shelf::first_of_own(plain) + 2).unwrap();
        assert_eq!((page.named.clone(), page.headings()), (None, vec![0]));
        assert!(empty_shelf(dir.path()).page(from).unwrap().named.is_some());
    }

    #[test]
    fn a_story_opens_at_a_heading_left_on_the_page_before() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let entry = |text: String| {
            std::fs::write(dir.path().join("added/1.txt"), text).unwrap();
            shelf.added.lock().unwrap().clear();
            let first = Shelf::first_added(1);
            (first, shelf.page(first).unwrap())
        };
        let told = "The sea was calm that day and nobody spoke of the storm to come. ";
        let preface = told.repeat(32);
        let (first, page) = entry(format!(
            "{preface}\n\nCHAPTER I\n\n{}",
            format!("{}\n\n", told.repeat(10)).repeat(40)
        ));
        let top = page.text.lines().count() - 1;
        assert_eq!(shelf.heading_before(first + 1, 0), Some((first, top)));
        assert_eq!(shelf.heading_before(first + 1, 1), None);
        let found = Found {
            title: page.title.clone(),
            range: first..first + page.of,
        };
        assert_eq!(shelf.start(&found), (first, top));
        let drawn = |n: u32| shelf.scene_at(&shelf.page(first + n).unwrap());
        assert_eq!(
            (0..9).map(drawn).collect::<Vec<_>>(),
            [None, None, None, None, Some(0), None, None, None, Some(0)]
        );
    }

    #[test]
    fn a_book_read_the_old_way_can_be_added_again() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let book = |text: &str| Imported {
            title: "Lamp".into(),
            pages: vec![text.to_owned()],
            ..Imported::default()
        };
        let old = shelf.keep("asha", "f1", book("Notice. The lamp.")).unwrap();
        let mut mine = (*shelf.own(old).unwrap()).clone();
        mine.made = 0;
        shelf.mine.lock().unwrap().insert(old, Arc::new(mine));
        assert_eq!(shelf.known("asha", "f1"), Some((old, false)));
        let new = shelf.keep("asha", "f1", book("The lamp.")).unwrap();
        assert_ne!(new, old);
        assert_eq!(shelf.known("asha", "f1"), Some((new, true)));
        assert!(shelf.own(old).is_some());

        let same = shelf.keep("asha", "f2", book("Unchanged.")).unwrap();
        let mut mine = (*shelf.own(same).unwrap()).clone();
        mine.made = 0;
        shelf.mine.lock().unwrap().insert(same, Arc::new(mine));
        assert_eq!(shelf.keep("asha", "f2", book("Unchanged.")).unwrap(), same);
        assert_eq!(shelf.known("asha", "f2"), Some((same, true)));
        assert_eq!(
            empty_shelf(dir.path()).known("asha", "f2"),
            Some((same, true))
        );
    }

    #[test]
    fn a_scan_keeps_the_numbers_of_its_pages() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let leaves = vec![
            Leaf::Blank,
            Leaf::Picture,
            Leaf::Words("Chapter 1\n\nThe lamp was lit.".into()),
            Leaf::Picture,
            Leaf::Words("Chapter 2\n\nThe boat went on.\n\nChapter 3\n\nIt rained.".into()),
        ];
        let add = |reader| shelf.keep_scan(reader, "f1", "Lamp".into(), leaves.clone(), b"pdf");
        let id = add("asha").unwrap();
        assert_eq!(add("asha").unwrap(), id);
        assert_eq!(shelf.known("asha", "f1"), Some((id, true)));
        assert_eq!(shelf.known("ravi", "f1"), None);

        let first = Shelf::first_of_own(id);
        let found = shelf.own_books("asha")[0].1.clone();
        assert_eq!(found.range, first..first + 5);
        assert_eq!(shelf.start(&found), (first + 1, 0));
        assert_eq!(shelf.search("boat", 3, found.range.clone()), [first + 4]);
        assert!(!shelf.whole(first));

        let page = |n| shelf.page(first + n).unwrap();
        assert_eq!((page(1).state, page(0).state), ("unread", "blank"));
        assert_eq!(shelf.go(&page(2), "next", None), None);
        let words = Sheet::with("यह दीये की लंबी कहानी है और वह बहुत दूर तक जाती है जहाँ नदी बहती है।");
        shelf.set_sheet(first + 1, Sheet::Failed).unwrap();
        shelf.set_sheet(first + 3, words.clone()).unwrap();
        assert_eq!(page(3).language, "hi-IN");
        assert_eq!(shelf.go(&page(2), "next", None), Some((first + 4, 1)));
        assert_eq!(shelf.go(&page(4), "next", Some(1)), Some((first + 4, 3)));
        assert_eq!(shelf.go(&page(4), "next", Some(3)), None);
        assert!(!shelf.whole(first));
        shelf.set_sheet(first + 1, Sheet::Sending).unwrap();
        let cut_off = empty_shelf(dir.path()).sheet(first + 1);
        assert_eq!(cut_off, Some(Sheet::Failed));
        shelf
            .set_sheet(first + 1, Sheet::Sent("job".into()))
            .unwrap();

        let again = empty_shelf(dir.path());
        assert_eq!(again.sheet(first + 1), Some(Sheet::Sent("job".into())));
        assert_eq!(again.sheet(first + 3), Some(words));
        assert!(shelf.set_sheet(first + 9, Sheet::Blank).is_err());
        shelf.set_sheet(first + 1, Sheet::Blank).unwrap();
        assert!(shelf.whole(first));

        shelf.remove("asha", id).unwrap();
        assert!(shelf.set_sheet(first, Sheet::Blank).is_err());
        assert!(shelf.while_kept(Some(id), || Ok(())).is_err());
        assert!(shelf.while_kept(None, || Ok(())).is_ok());
        assert!(shelf.pdf(id).is_err());
    }

    #[test]
    fn one_reader_cannot_fill_the_shelf() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = empty_shelf(dir.path());
        let large = |title: &str| Imported {
            title: title.into(),
            author: String::new(),
            language: "en-IN".into(),
            pages: vec!["a".repeat(MOST_OWN_BYTES as usize / 2 + 1)],
            ..Imported::default()
        };
        shelf.keep("asha", "", large("one")).unwrap();
        assert!(shelf.keep("asha", "", large("two")).is_err());
        assert!(shelf.keep("ravi", "", large("two")).is_ok());
    }

    #[test]
    fn adds_only_books_that_are_free() {
        let story = "A calm sea. ".repeat(1000);
        let entry = |free| Entry {
            id: 1,
            title: "Sea".into(),
            author: "A".into(),
            free,
            people: "A, 1800-1870".into(),
            look: None,
        };
        assert!(may_add(&entry(true), &story).is_ok());
        assert!(may_add(&entry(false), &story).is_err());
        assert!(may_add(&entry(true), "short").is_err());
        assert!(may_add(&entry(true), &format!("Translated by B\n{story}")).is_err());
        assert!(
            may_add(
                &entry(true),
                &format!("This is a COPYRIGHTED Project Gutenberg eBook\n{story}")
            )
            .is_err()
        );
    }

    #[test]
    fn licence_at_the_end_is_not_a_copyright_notice() {
        let story = "A calm sea. ".repeat(1000);
        assert!(!notice(&format!(
            "{story} a copyrighted Project Gutenberg work"
        )));
        assert!(notice(&format!(
            "** This is a COPYRIGHTED Project Gutenberg eBook **\n{story}"
        )));
    }
}
