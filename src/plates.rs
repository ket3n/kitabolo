use crate::{
    desk::{digest, heads},
    library::front_matter,
    scan::Turns,
    setup::MIRROR,
    shelf::{Page, Shelf},
    store::{Store, bounded, write_whole},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const LARGEST_BOOK: usize = 16 << 20;
const LARGEST_PICTURE: usize = 4 << 20;
const MOST_KEPT: u64 = 300 << 20;
const TRY_AGAIN: Duration = Duration::from_secs(600);
/// So many letters and digits at the start of a paragraph tell it from the others.
const KEY: usize = 40;
const LEAST_KEY: usize = 20;
/// Captions and page numbers can stand between a picture and its words.
const TEXTS_AFTER: usize = 12;
/// A picture inside longer words is an ornament or a drawn first letter.
const LONGEST_WITH_PICTURE: usize = 60;
const SMALLEST: u32 = 150;
/// Fewer characters than this between two pictures would leave hardly any words on a page.
const APART: usize = 900;
const AHEAD: u32 = 8;
const NOT_SCENES: [&str; 6] = ["cover", "logo", "title", "colophon", "enlarge", "ornament"];
const KINDS: [&str; 4] = ["jpg", "jpeg", "png", "gif"];

/// Where a book's own illustrations stand, by page counted from the first and by paragraph.
#[derive(Default, Serialize, Deserialize)]
pub struct Places {
    /// Tells whether the pages still hold the text that the pictures were placed in.
    text: String,
    files: BTreeMap<String, String>,
    at: BTreeMap<u32, BTreeMap<usize, String>>,
}

pub struct Plates {
    folder: PathBuf,
    kept: Store,
    known: Mutex<HashMap<u32, Arc<Places>>>,
    failed: Mutex<HashMap<String, Instant>>,
    turns: Turns,
    lists: Semaphore,
    line: Semaphore,
    http: reqwest::Client,
}

impl Plates {
    pub fn open(folder: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(folder.join("places"))?;
        Ok(Self {
            kept: Store::open(folder.join("kept"), MOST_KEPT)?,
            folder,
            known: Mutex::default(),
            failed: Mutex::default(),
            turns: Turns::default(),
            lists: Semaphore::new(2),
            line: Semaphore::new(6),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(40))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
        })
    }

    /// The illustrations of a book, read once from its illustrated edition and then kept.
    pub async fn places(&self, shelf: &Shelf, book: u32, pages: Range<u32>) -> Result<Arc<Places>> {
        if let Some(places) = self.known.lock().unwrap().get(&book) {
            return Ok(places.clone());
        }
        let _turn = self.turns.take(book.to_string()).await;
        if let Some(places) = self.known.lock().unwrap().get(&book) {
            return Ok(places.clone());
        }
        let file = self.folder.join(format!("places/{book}.json"));
        let pages: Vec<Page> = pages.filter_map(|id| shelf.page(id)).collect();
        let text: String = pages.iter().map(|page| page.text.as_str()).collect();
        let text = mark(&text);
        let kept = std::fs::read(&file).ok();
        let kept: Option<Places> = kept.and_then(|raw| serde_json::from_slice(&raw).ok());
        let places = match kept.filter(|places| places.text == text) {
            Some(places) => places,
            None => {
                let url = format!("{MIRROR}/{book}/pg{book}-images.html");
                let raw = self.fetch(&url, LARGEST_BOOK, &self.lists).await?;
                let mut places =
                    tokio::task::block_in_place(|| place(&String::from_utf8_lossy(&raw), &pages));
                places.text = text;
                write_whole(&file, &serde_json::to_vec(&places)?)?;
                places
            }
        };
        let places = Arc::new(places);
        self.known.lock().unwrap().insert(book, places.clone());
        Ok(places)
    }

    /// Whether a book that was opened before has pictures of its own.
    pub fn any(&self, book: u32) -> bool {
        let known = self.known.lock().unwrap();
        known.get(&book).is_some_and(|places| !places.at.is_empty())
    }

    /// Whether a book that was opened before has a picture at this paragraph.
    pub fn stands_at(&self, book: u32, page: u32, line: usize) -> bool {
        let known = self.known.lock().unwrap();
        let page = known.get(&book).and_then(|places| places.at.get(&page));
        page.is_some_and(|page| page.contains_key(&line))
    }

    /// One illustration and its kind. Only files that a known book names can be asked for.
    pub async fn picture(&self, book: u32, mark: &str) -> Result<(Vec<u8>, &'static str)> {
        let places = self.known.lock().unwrap().get(&book).cloned();
        let places = places.context("The book is not open")?;
        let name = places.files.get(mark).context("There is no such picture")?;
        let kind = match ending(name) {
            Some("png") => "image/png",
            Some("gif") => "image/gif",
            _ => "image/jpeg",
        };
        let file = self.kept.folder().join(format!("{book}/{mark}"));
        if let Some(bytes) = self.kept.read(&file) {
            return Ok((bytes, kind));
        }
        let _turn = self.turns.take(format!("{book}/{mark}")).await;
        if let Some(bytes) = self.kept.read(&file) {
            return Ok((bytes, kind));
        }
        let url = format!("{MIRROR}/{book}/{name}");
        let bytes = self.fetch(&url, LARGEST_PICTURE, &self.line).await?;
        if !is_picture(&bytes) {
            self.failed
                .lock()
                .unwrap()
                .insert(url.clone(), Instant::now());
            bail!("{url} is not a picture");
        }
        self.kept.write(&file, &bytes)?;
        self.kept.tidy()?;
        Ok((bytes, kind))
    }

    /// Fetches the pictures of the next pages before the reader gets there.
    pub fn ahead(self: &Arc<Self>, book: u32, places: &Places, from: u32) {
        for mark in places
            .at
            .range(from..from + AHEAD)
            .flat_map(|(_, p)| p.values())
        {
            if self.kept.folder().join(format!("{book}/{mark}")).exists() {
                continue;
            }
            let (plates, mark) = (self.clone(), mark.clone());
            tokio::spawn(async move { plates.picture(book, &mark).await.map(drop) });
        }
    }

    async fn fetch(&self, url: &str, most: usize, line: &Semaphore) -> Result<Vec<u8>> {
        let lately = |at: &Instant| at.elapsed() < TRY_AGAIN;
        {
            let mut failed = self.failed.lock().unwrap();
            failed.retain(|_, at| lately(at));
            ensure!(!failed.contains_key(url), "{url} failed a moment ago");
        }
        let work = async {
            let _place = line.acquire().await?;
            let reply = self.http.get(url).send().await?.error_for_status()?;
            bounded(reply, most).await
        };
        let done = work.await;
        if let Err(error) = &done {
            eprintln!("{url} could not be fetched: {error:#}");
            self.failed
                .lock()
                .unwrap()
                .insert(url.to_owned(), Instant::now());
        }
        done
    }
}

impl Places {
    /// The pictures of one page, by paragraph, as the addresses the browser asks for.
    pub fn on_page(&self, book: u32, page: u32) -> impl Iterator<Item = (usize, String)> {
        let here = self.at.get(&page).into_iter().flatten();
        here.map(move |(at, mark)| (*at, format!("/picture/{book}/{mark}")))
    }
}

/// A short name for a picture, which stays the same when others are added or left out.
fn mark(name: &str) -> String {
    digest(name.as_bytes())[..16].to_owned()
}

fn is_picture(bytes: &[u8]) -> bool {
    let starts: [&[u8]; 3] = [b"\xff\xd8\xff", b"\x89PNG", b"GIF8"];
    starts.iter().any(|start| bytes.starts_with(start))
}

fn ending(name: &str) -> Option<&str> {
    let end = Path::new(name).extension()?.to_str()?;
    KINDS
        .into_iter()
        .find(|kind| end.eq_ignore_ascii_case(kind))
}

#[derive(Debug, PartialEq)]
enum Piece {
    Picture(String),
    Words(String),
}

fn key(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).take(KEY).collect()
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}="))? + name.len() + 2;
    let quote = tag[at..].chars().next().filter(|c| "\"'".contains(*c))?;
    tag[at + 1..].split(quote).next()
}

/// The name of a picture that may show a scene.
fn scene(tag: &str) -> Option<String> {
    let name = html_escape::decode_html_entities(attribute(tag, "src")?).into_owned();
    let low = name.to_lowercase();
    let small = |side| {
        attribute(tag, side)
            .and_then(|s| s.parse().ok())
            .is_some_and(|s: u32| s < SMALLEST)
    };
    let inside =
        low.starts_with("images/") && !name.contains("..") && !name.contains(['\\', '?', '#', '%']);
    let fits = inside && ending(&name).is_some() && !NOT_SCENES.iter().any(|w| low.contains(w));
    (fits && !small("width") && !small("height")).then_some(name)
}

/// Reads a web page as pictures and paragraphs in their order.
fn pieces(html: &str) -> Vec<Piece> {
    const BLOCKS: [&str; 16] = [
        "p",
        "div",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "table",
        "tr",
        "td",
        "li",
        "figure",
        "figcaption",
        "blockquote",
        "hr",
    ];
    let mut out = Vec::new();
    let (mut words, mut pictures) = (String::new(), Vec::new());
    let mut close = |words: &mut String, pictures: &mut Vec<String>| {
        let text = html_escape::decode_html_entities(words.trim()).into_owned();
        if text.chars().count() <= LONGEST_WITH_PICTURE {
            out.extend(pictures.drain(..).map(Piece::Picture));
        }
        pictures.clear();
        if !text.is_empty() {
            out.push(Piece::Words(text));
        }
        words.clear();
    };
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        words.push_str(&rest[..start]);
        rest = &rest[start..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        let name = tag
            .trim_start_matches('/')
            .split([' ', '/', '\n', '\r', '\t'])
            .next();
        let name = name.unwrap_or_default().to_ascii_lowercase();
        match name.as_str() {
            "style" | "script" | "head" if !tag.starts_with('/') => {
                let close = format!("</{name}");
                rest = rest.find(&close).map_or("", |at| &rest[at..]);
            }
            "img" => pictures.extend(scene(&tag.replace(['\n', '\r', '\t'], " "))),
            "br" => words.push(' '),
            name if BLOCKS.contains(&name) => close(&mut words, &mut pictures),
            _ => {}
        }
    }
    close(&mut words, &mut pictures);
    out
}

/// Puts each picture before the paragraph that follows it in the illustrated edition.
fn place(html: &str, pages: &[Page]) -> Places {
    let mut paragraphs = Vec::new();
    let mut starts: HashMap<String, Vec<usize>> = HashMap::new();
    let mut letters = 0;
    for (n, page) in pages.iter().enumerate() {
        let contents = |line: &str| line.eq_ignore_ascii_case("contents");
        let front = front_matter(&page.text) || page.text.lines().any(contents);
        let heads = heads(page);
        for (at, line) in page.text.lines().enumerate() {
            starts.entry(key(line)).or_default().push(paragraphs.len());
            paragraphs.push((n as u32, at, letters, heads.contains(&at), front));
            letters += line.len();
        }
    }
    let pieces = pieces(html);
    let mut places = Places::default();
    let mut last: Option<(usize, usize)> = None;
    for (n, piece) in pieces.iter().enumerate() {
        let Piece::Picture(name) = piece else {
            continue;
        };
        let texts = pieces[n + 1..].iter().filter_map(|piece| match piece {
            Piece::Words(text) => Some(key(text)),
            Piece::Picture(_) => None,
        });
        let after = last.map_or(0, |(at, _)| at);
        let found = texts.take(TEXTS_AFTER).filter(|key| key.len() >= LEAST_KEY);
        let found =
            found.filter_map(|key| starts.get(&key)?.iter().find(|&&at| at >= after).copied());
        let Some(mut at) = found.into_iter().next() else {
            continue;
        };
        // A chapter's name and its first words share one picture.
        while at > 0 && paragraphs[at - 1].3 && paragraphs[at - 1].0 == paragraphs[at].0 {
            at -= 1;
        }
        while paragraphs[at].3
            && paragraphs
                .get(at + 1)
                .is_some_and(|p| p.3 && p.0 == paragraphs[at].0)
        {
            at += 1;
        }
        let (page, line, letters, head, front) = paragraphs[at];
        // Pictures of a list of contents or a title page show no scene.
        if front {
            continue;
        }
        if last.is_some_and(|(before, from)| at <= before || !head && letters - from < APART) {
            continue;
        }
        last = Some((at, letters));
        places.at.entry(page).or_default().insert(line, mark(name));
        places.files.insert(mark(name), name.clone());
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: u32, text: &str) -> Page {
        Page {
            id,
            text: text.to_owned(),
            title: "A Book".into(),
            author: "Someone".into(),
            first: 0,
            of: 2,
            language: "en-IN".into(),
            url: None,
            state: "ready",
            scan: false,
            named: None,
            gap: None,
        }
    }

    #[test]
    fn a_picture_stands_before_the_words_that_follow_it() {
        let long = "and so it went on for a good while longer. ".repeat(30);
        let first =
            format!("CHAPTER I. The Island\nThe captain came to the old inn one evening {long}");
        let second = format!(
            "He sang the same old sea song every night {long}\nNobody dared to speak a word to him then."
        );
        let html = "<head><title>x</title></head><h2>CHAPTER I. The Island</h2>\
            <div><img alt=\"\" src=\"images/a.jpg\"/></div><p>The captain came to the <i>old</i> inn one evening and so it went on</p>\
            <p><img src='images/letter.jpg'>He sang, and there are more than sixty letters in this paragraph.</p>\
            <p><img src=\"images/b.png\" width=\"400\"></p><p class=\"caption\">The song</p><p>He sang the same old sea&nbsp;song every night and so it went on</p>\
            <img src=\"images/tiny.png\" width=\"40\"><img src=\"https://else.where/c.jpg\"><img src=\"images/../d.jpg\">\
            <p>Nobody dared to speak a word to him then.</p>";
        let places = place(html, &[page(0, &first), page(1, &second)]);
        assert!(
            places.files.values().eq(["images/a.jpg", "images/b.png"])
                || places.files.values().eq(["images/b.png", "images/a.jpg"])
        );
        let on = |n| places.on_page(120, n).collect::<Vec<_>>();
        assert_eq!(
            on(0),
            [(0, format!("/picture/120/{}", mark("images/a.jpg")))]
        );
        assert_eq!(
            on(1),
            [(0, format!("/picture/120/{}", mark("images/b.png")))]
        );
    }

    #[test]
    fn pictures_too_close_to_the_last_one_are_left_out() {
        let text = "One short paragraph with its own words here.\nAnother short paragraph with other words.";
        let html = "<img src=\"images/a.jpg\"><p>One short paragraph with its own words here.</p>\
            <img src=\"images/b.jpg\"><p>Another short paragraph with other words.</p>";
        assert!(
            place(html, &[page(0, text)])
                .files
                .values()
                .eq(["images/a.jpg"])
        );
    }

    #[test]
    fn a_list_of_contents_has_no_picture() {
        let text = "CONTENTS\nThe captain came to the old inn one evening";
        let html = "<img src=\"images/a.jpg\"><p>The captain came to the old inn one evening</p>";
        assert!(place(html, &[page(0, text)]).files.is_empty());
    }

    #[test]
    fn only_real_pictures_are_kept() {
        assert!(is_picture(b"\xff\xd8\xff\xe0"));
        assert!(!is_picture(b"<html>"));
    }
}
