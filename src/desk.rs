use crate::{
    finder::{Finder, Pick},
    library::{front_matter, is_heading, is_sign},
    limits::{Kind, Limits},
    meaning::Meaning,
    sarvam::Sarvam,
    scan::Scans,
    shelf::{No, Page, Shelf},
    sources::Sources,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use futures::future::try_join_all;
use include_dir::{Dir, include_dir};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::sync::{OnceCell, Semaphore};

pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("hi-IN", "Hindi", "shilpa_hi_narration"),
    ("mr-IN", "Marathi", "rupali_mr_stories"),
    ("ta-IN", "Tamil", "gokul_ta_narration"),
    ("bn-IN", "Bengali", "roopa_bn_conversational"),
    ("te-IN", "Telugu", "kavitha_te_narration"),
    ("kn-IN", "Kannada", "suchitra_kn_narration"),
    ("gu-IN", "Gujarati", "pooja_gu_conversational"),
    ("pa-IN", "Punjabi", "harpreet_pa_narration"),
    ("en-IN", "English", "chandrika_en_stories"),
];

pub static WEB: Dir = include_dir!("$CARGO_MANIFEST_DIR/web");
static TERMS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("terms.json")).expect("terms.json is valid")
});
static LABELS: LazyLock<HashMap<String, Map<String, Value>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../web/labels.json")).expect("web/labels.json is valid")
});

/// Scenes that open without Sarvam: the name of the label, the book and words from the page.
const EXAMPLES: &[(&str, u32, &str)] = &[
    ("first", 11, "vanished quite slowly"),
    ("second", 236, "How little! How naked, and"),
    ("third", 84, "dull yellow eye of the creature open"),
];

const MOST_REPLIES: usize = 2000;
const LONGEST_TITLE: usize = 80;
const WORDS_A_MINUTE: u64 = 200;

/// A page of a scan without words, and its state.
#[derive(Debug)]
pub struct Unread(pub &'static str);

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self.0 {
            "blank" => "This page is empty.",
            "failed" => "The words on this page could not be read.",
            _ => "This page has not been read yet.",
        })
    }
}

impl std::error::Error for Unread {}

type Shared<T> = Mutex<HashMap<PathBuf, Arc<OnceCell<T>>>>;

pub struct App {
    pub shelf: Shelf,
    pub imports: Arc<Semaphore>,
    pub sources: Sources,
    pub meaning: Meaning,
    pub scans: Scans,
    pub pages: Option<PathBuf>,
    sarvam: Sarvam,
    limits: Arc<Limits>,
    saved: PathBuf,
    texts: Shared<Vec<String>>,
    replies: Mutex<VecDeque<(String, Option<u32>)>>,
}

/// One visitor's view of the app: their own books, their share of the limits.
#[derive(Clone)]
pub struct Desk {
    pub app: Arc<App>,
    pub reader: String,
    pub sarvam: Sarvam,
}

/// A name for a file that is the same only for the same bytes.
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn key(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part);
    }
    hash.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn labels(code: &str) -> Result<&'static Map<String, Value>> {
    LABELS.get(code).context("Unknown language")
}

fn shipped(name: &str) -> Option<&'static [u8]> {
    Some(WEB.get_file(format!("saved/{name}"))?.contents())
}

pub struct Sound {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    voice: (f32, f32),
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn language(code: &str) -> Result<&'static (&'static str, &'static str, &'static str)> {
    LANGUAGES
        .iter()
        .find(|l| l.0 == code)
        .ok_or_else(|| anyhow!("Unknown language"))
}

/// Command words that speech to text should expect, as the JSON list Sarvam wants.
pub fn terms(code: &str) -> Option<String> {
    TERMS.get(code).map(Value::to_string)
}

pub fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.0 == code).map(|l| l.1)
}

pub fn groups(text: &str) -> Vec<Vec<&str>> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut size = 0;
    for para in text.lines() {
        let limit = if out.len() <= 1 { 450 } else { 1100 };
        if out.is_empty() || size + para.len() > limit {
            out.push(Vec::new());
            size = 0;
        }
        size += para.len();
        out.last_mut().unwrap().push(para);
    }
    out
}

impl App {
    pub fn open(dir: &Path, limits: Limits) -> Result<Self> {
        let saved = dir.join("saved");
        std::fs::create_dir_all(&saved)?;
        let shelf = Shelf::open(dir)?;
        let pages = std::env::var_os("KITABOLO_PAGES")
            .map(|p| {
                std::fs::canonicalize(&p).with_context(|| format!("No folder {}", p.display()))
            })
            .transpose()?;
        Ok(Self {
            pages,
            meaning: Meaning::open(dir.join("meaning"), &shelf)?,
            shelf,
            imports: Arc::new(Semaphore::new(2)),
            scans: Scans::default(),
            sources: Sources::new()?,
            sarvam: Sarvam::new()?,
            limits: Arc::new(limits),
            saved,
            texts: Shared::default(),
            replies: Mutex::default(),
        })
    }

    pub fn note(&self, step: &str, took: Duration, ok: bool) {
        self.limits.usage.note(step, took, 0.0, ok);
    }

    pub fn desk(self: &Arc<Self>, reader: &str) -> Desk {
        Desk {
            app: self.clone(),
            reader: reader.to_owned(),
            sarvam: self.sarvam.paid_by(&self.limits, reader),
        }
    }

    fn folder(&self, own_book: Option<u32>) -> PathBuf {
        own_book.map_or(self.saved.clone(), |book| {
            self.saved.join(format!("own-{book}"))
        })
    }

    /// Saves something made from a book in one step, unless the reader has removed that book.
    fn save(&self, own_book: Option<u32>, file: &Path, bytes: &[u8]) -> Result<()> {
        self.shelf.while_kept(own_book, || {
            std::fs::create_dir_all(self.folder(own_book))?;
            let new = file.with_extension("new");
            std::fs::write(&new, bytes)?;
            Ok(std::fs::rename(new, file)?)
        })
    }

    pub fn forget(&self, own_book: u32) -> Result<()> {
        self.scans.forget(own_book);
        self.meaning.forget(Shelf::first_of_own(own_book))?;
        let folder = self.folder(Some(own_book));
        self.texts
            .lock()
            .unwrap()
            .retain(|file, _| !file.starts_with(&folder));
        let mut replies = self.replies.lock().unwrap();
        replies.retain(|r| r.1 != Some(own_book));
        if folder.exists() {
            std::fs::remove_dir_all(folder)?;
        }
        Ok(())
    }
}

impl Desk {
    pub fn pace(&self, kind: Kind) -> Result<()> {
        self.app.limits.pace(&self.reader, kind)
    }

    pub fn page(&self, id: u32) -> Result<Page> {
        self.app
            .shelf
            .page_for(&self.reader, id)
            .context(No::Missing)
    }

    pub fn owns(&self, book: u32) -> Result<()> {
        let own = self.app.shelf.own_books(&self.reader);
        ensure!(own.iter().any(|b| b.0 == book), No::Missing);
        Ok(())
    }

    /// A page whose words are here, which a page of a scan may not be yet.
    pub fn read_page(&self, id: u32) -> Result<Page> {
        let page = self.page(id)?;
        ensure!(page.state == "ready", Unread(page.state));
        Ok(page)
    }

    pub fn said(&self, reply: &str, own_book: Option<u32>) {
        let mut replies = self.app.replies.lock().unwrap();
        if replies.len() >= MOST_REPLIES {
            replies.pop_front();
        }
        replies.push_back((one_line(reply), own_book));
    }

    /// None if the app never said this. Some holds the reader's own book it was about, if any.
    pub fn may_say(&self, text: &str, code: &str) -> Option<Option<u32>> {
        let text = one_line(text);
        let label = LABELS.get(code)?.values().any(|l| l == &text);
        let replies = self.app.replies.lock().unwrap();
        let reply = replies.iter().rev().find(|r| r.0 == text).map(|r| r.1);
        reply.or(label.then_some(None))
    }

    pub async fn may_read(&self, page: &Page, text: &str, code: &str) -> Result<bool> {
        let text = one_line(text);
        for part in 0..groups(&page.text).len() {
            let lines = self.translated(page, part, code).await?;
            if one_line(&lines.join(" ")).contains(&text) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn voice_of(&self, page: &Page, text: &str, code: &str) -> Result<Sound> {
        self.voice(Shelf::own_book(page.id), text, code).await
    }

    pub async fn voice_reply(
        &self,
        own_book: Option<u32>,
        text: &str,
        code: &str,
    ) -> Result<Sound> {
        self.voice(own_book, text, code).await
    }

    async fn in_language(
        &self,
        own_book: Option<u32>,
        paras: &[&str],
        title: &str,
        from: &str,
        code: &str,
    ) -> Result<Vec<String>> {
        let (_, name, _) = *language(code)?;
        if code == from {
            return Ok(paras.iter().map(|p| p.to_string()).collect());
        }
        let about = format!("this part of the book \"{title}\"");
        let mut parts = vec!["text-2", &about, code];
        parts.extend(paras);
        let file = self
            .app
            .folder(own_book)
            .join(format!("{}.json", key(&parts)));
        let cell = self
            .app
            .texts
            .lock()
            .unwrap()
            .entry(file.clone())
            .or_default()
            .clone();
        let lines = cell
            .get_or_try_init(|| async {
                if let Some(lines) = saved_lines(&file, paras).await {
                    return anyhow::Ok(lines);
                }
                let system = format!(
                    "Translate this part of a book into natural, flowing {name}, written fully in the {name} script. Keep every detail. Use the right verb gender for each person. The title of the book comes first, only to tell you what the part is from. The paragraphs are numbered. Return the same numbers, each paragraph on one line. Output only the numbered lines."
                );
                let system = &system;
                let lines = match self.numbered_lines(system, title, paras).await? {
                    Some(lines) => lines,
                    None => {
                        try_join_all(paras.iter().map(|p| async move {
                            for _ in 0..3 {
                                if let Some(mut line) = self.numbered_lines(system, title, &[p]).await? {
                                    return Ok(line.remove(0));
                                }
                            }
                            bail!("This paragraph could not be translated")
                        }))
                        .await?
                    }
                };
                self.app
                    .save(own_book, &file, &serde_json::to_vec(&lines)?)?;
                anyhow::Ok(lines)
            })
            .await?;
        Ok(lines.clone())
    }

    async fn numbered_lines(
        &self,
        system: &str,
        title: &str,
        paras: &[&str],
    ) -> Result<Option<Vec<String>>> {
        let numbered_parts = paras.iter().enumerate();
        let list: String = numbered_parts
            .map(|(n, p)| format!("{}. {p}\n", n + 1))
            .collect();
        let user = format!("Title: {}\n\n{list}", one_line(title));
        let reply = self.sarvam.chat(system, &user, 3500).await?;
        Ok(numbered(&reply, paras.len()).filter(|lines| faithful(paras, lines)))
    }

    pub async fn translated(&self, page: &Page, part: usize, code: &str) -> Result<Vec<String>> {
        let groups = groups(&page.text);
        let paras = groups.get(part).context("No such part")?;
        self.in_language(
            Shelf::own_book(page.id),
            paras,
            &page.title,
            &page.language,
            code,
        )
        .await
    }

    async fn voice(&self, own_book: Option<u32>, text: &str, code: &str) -> Result<Sound> {
        let (_, _, speaker) = *language(code)?;
        let name = key(&["voice-1", text, speaker]);
        if let Some(bytes) = shipped(&format!("{name}.mp3")) {
            let times = shipped(&format!("{name}.json")).context("The sound has no times")?;
            return Ok(Sound {
                bytes: bytes.to_vec(),
                mime: "audio/mpeg",
                voice: serde_json::from_slice(times)?,
            });
        }
        let file = self.app.folder(own_book).join(format!("{name}.wav"));
        let bytes = if let Ok(raw) = tokio::fs::read(&file).await {
            raw
        } else {
            let audio = self.sarvam.speak(text, code, speaker).await?;
            ensure!(audio.len() > 44, "The voice did not arrive. Try again.");
            self.app.save(own_book, &file, &audio)?;
            audio
        };
        Ok(Sound {
            voice: spoken_part(&bytes),
            bytes,
            mime: "audio/wav",
        })
    }

    pub fn examples(&self) -> Vec<Value> {
        let library = &self.app.shelf.library;
        EXAMPLES
            .iter()
            .filter_map(|(label, id, words)| {
                let book = library.books.iter().find(|b| b.id == *id)?;
                let (page, scene) = book.range().find_map(|page| {
                    let text = library.page(page)?.0;
                    Some((page, text.lines().position(|l| l.contains(words))?))
                })?;
                let mut card = self.card(&Pick {
                    id: page,
                    scene,
                    why: String::new(),
                })?;
                card["label"] = (*label).into();
                Some(card)
            })
            .collect()
    }

    /// A page, and with the first page of an article also its length and its headings.
    pub fn opened(&self, page: &Page) -> Value {
        let mut told = page_json(page);
        if page.url.is_none() || page.id != page.first {
            return told;
        }
        let pages = (page.first..page.first + page.of).filter_map(|id| self.app.shelf.page(id));
        let (mut words, mut all) = (0, Vec::new());
        for page in pages {
            words += page.text.split_whitespace().count() as u64;
            let lines: Vec<&str> = page.text.lines().collect();
            all.extend(
                heads(&page)
                    .into_iter()
                    .map(|i| json!({"id": page.id, "i": i, "text": lines[i]})),
            );
        }
        told["minutes"] = minutes(words).into();
        told["contents"] = all.into();
        told
    }

    /// The names of an article's parts, in the order of `contents`.
    pub async fn parts_named(&self, page: &Page, code: &str) -> Result<Vec<String>> {
        let told = self.opened(page);
        let names: Vec<&str> = told["contents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["text"].as_str())
            .collect();
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let own_book = Shelf::own_book(page.id);
        self.in_language(own_book, &names, &page.title, &page.language, code)
            .await
    }

    pub fn card(&self, pick: &Pick) -> Option<Value> {
        let page = self.page(pick.id).ok()?;
        let mut card = page_json(&page);
        let mut before = 0;
        let part = groups(&page.text).iter().position(|g| {
            before += g.len();
            before > pick.scene
        });
        card["scene"] = pick.scene.into();
        card["part"] = part.unwrap_or(0).into();
        card["why"] = pick.why.as_str().into();
        Some(card)
    }

    /// Gets books ready for finding pages by meaning, without making the reader wait.
    pub fn prepare(&self, books: Vec<Range<u32>>) {
        let desk = self.clone();
        tokio::spawn(async move {
            let App { meaning, shelf, .. } = &*desk.app;
            for book in books {
                if let Err(error) = meaning.prepare(&desk.sarvam, shelf, &book).await {
                    eprintln!("A book was not prepared: {error:#}");
                }
            }
        });
    }

    pub fn finder<'a>(&'a self, code: &str) -> Result<Finder<'a>> {
        Ok(Finder {
            sarvam: &self.sarvam,
            shelf: &self.app.shelf,
            meaning: &self.app.meaning,
            language: language(code)?.1,
            reader: &self.reader,
        })
    }
}

async fn saved_lines(file: &Path, paras: &[&str]) -> Option<Vec<String>> {
    let raw = match shipped(file.file_name()?.to_str()?) {
        Some(raw) => raw.to_vec(),
        None => tokio::fs::read(file).await.ok()?,
    };
    let lines: Vec<String> = serde_json::from_slice(&raw).ok()?;
    faithful(paras, &lines).then_some(lines)
}

/// The model sometimes goes on with a story of its own, which shows as a line far longer than the original.
fn faithful(paras: &[&str], lines: &[String]) -> bool {
    let size = |text: &str| text.chars().count();
    paras.len() == lines.len()
        && paras
            .iter()
            .zip(lines)
            .all(|(p, l)| size(l) <= 2 * size(p) + 40 && 3 * size(l) + 40 >= size(p))
}

fn numbered(reply: &str, count: usize) -> Option<Vec<String>> {
    let mut out = vec![String::new(); count];
    let mut at: Option<usize> = None;
    for line in reply.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let next = line.split_once(['.', ')']).and_then(|(number, rest)| {
            let n: usize = number
                .trim()
                .chars()
                .map(ascii_digit)
                .collect::<String>()
                .parse()
                .ok()?;
            Some((n, rest.trim().to_owned()))
        });
        match (next, at) {
            (Some((n, rest)), _) if (1..=count).contains(&n) && out[n - 1].is_empty() => {
                out[n - 1] = rest;
                at = Some(n - 1);
            }
            (Some((n, _)), _) if n == count + 1 => return None,
            (_, Some(n)) => {
                out[n].push(' ');
                out[n].push_str(line);
            }
            (_, None) => {}
        }
    }
    out.iter().all(|l| !l.is_empty()).then_some(out)
}

pub fn ascii_digit(c: char) -> char {
    const ZEROS: &[u32] = &[
        0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66,
    ];
    ZEROS
        .iter()
        .find_map(|zero| char::from_digit((c as u32).checked_sub(*zero)?, 10))
        .unwrap_or(c)
}

fn spoken_part(wav: &[u8]) -> (f32, f32) {
    let rate = wav
        .get(24..28)
        .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap())) as f32;
    if rate == 0.0 {
        return (0.0, 0.0);
    }
    let loud = |b: &[u8; 2]| i16::from_le_bytes(*b).unsigned_abs() > 500;
    let samples = || wav.get(44..).unwrap_or_default().as_chunks::<2>().0.iter();
    let first = samples().position(loud).unwrap_or(0) as f32;
    let last = samples().rposition(loud).unwrap_or(0) as f32;
    (first / rate, last / rate)
}

pub fn word_times(text: &str, sound: &Sound) -> Vec<f32> {
    let (start, end) = sound.voice;
    let weights: Vec<f32> = text
        .split_whitespace()
        .map(|w| {
            let letters = w.chars().filter(|c| c.is_alphanumeric()).count() as f32;
            let pause = if w.ends_with(['।', '.', '?', '!', '…']) {
                4.0
            } else if w.ends_with([',', ';', ':', '-', '—']) {
                2.0
            } else {
                0.0
            };
            letters + 1.0 + pause
        })
        .collect();
    let total: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut at = 0.0;
    weights
        .iter()
        .map(|w| {
            let time = start + (end - start) * at / total;
            at += w;
            time
        })
        .collect()
}

/// Which paragraphs are headings. In an article that is any short line that does not end like a sentence.
fn heads(page: &Page) -> Vec<usize> {
    let article = |line: &str| {
        line.chars().count() < LONGEST_TITLE
            && line.ends_with(|c: char| c.is_alphanumeric() || ")”’'\"".contains(c) || is_sign(c))
    };
    let lines: Vec<&str> = page.text.lines().collect();
    (0..lines.len())
        .filter(|&n| match page.url {
            Some(_) => n + 1 < lines.len() && article(lines[n]),
            None => is_heading(lines[n]) && !front_matter(&page.text),
        })
        .collect()
}

pub fn minutes(words: u64) -> u64 {
    words.div_ceil(WORDS_A_MINUTE).max(1)
}

pub fn page_json(page: &Page) -> Value {
    json!({
        "heads": heads(page),
        "id": page.id, "title": page.title, "author": page.author,
        "number": page.id - page.first + 1, "of": page.of, "parts": groups(&page.text), "language": page.language, "url": page.url, "state": page.state, "scan": page.scan,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(bytes: Vec<u8>) -> Sound {
        Sound {
            voice: spoken_part(&bytes),
            bytes,
            mime: "audio/wav",
        }
    }

    #[test]
    fn every_language_has_every_label() {
        let english = labels("en-IN").unwrap();
        for (code, ..) in LANGUAGES {
            let own = labels(code).unwrap();
            assert!(own.keys().eq(english.keys()), "{code}");
            assert!(
                own.values().all(|l| l
                    .as_str()
                    .is_some_and(|l| !l.is_empty() && one_line(l) == l)),
                "{code}"
            );
        }
    }

    #[test]
    fn finds_headings_in_articles_and_books() {
        let page = |text: &str, url: Option<&str>| Page {
            id: 1,
            text: text.into(),
            title: "Dream".into(),
            author: "Wikipedia".into(),
            first: 1,
            of: 1,
            language: "en-IN".into(),
            url: url.map(str::to_owned),
            state: "ready",
            scan: false,
        };
        let article = "A dream is a story of the night.\nWhy we dream\nNobody knows.\nसपनों का अर्थ\nलोग सोचते हैं।\nSee also";
        assert_eq!(heads(&page(article, Some("https://x"))), [1, 3]);
        assert_eq!(heads(&page("CHAPTER I\nShe ran\nAnd ran.", None)), [0]);
        assert_eq!((minutes(1), minutes(401)), (1, 3));
    }

    #[test]
    fn reads_numbered_paragraphs() {
        let want = Some(vec!["एक".to_owned(), "दोन".to_owned()]);
        assert_eq!(numbered("१. एक\n२. दोन", 2), want);
        assert_eq!(numbered("1. एक\n2) दोन", 2), want);
        assert_eq!(numbered("1. एक", 2), None);
        assert_eq!(
            numbered("1. एक\nऔर\n2. दो", 2),
            Some(vec!["एक और".to_owned(), "दो".to_owned()])
        );
    }

    #[test]
    fn a_broken_voice_file_has_no_times() {
        for size in [0, 10, 28, 43, 44] {
            assert_eq!(word_times("एक दो", &sound(vec![1; size])), [0.0, 0.0]);
        }
    }

    #[test]
    fn refuses_what_the_model_adds() {
        assert_eq!(numbered("1. एक\n2. दो\n3. फिर वह चला गया", 2), None);
        let page = ["It was on a dreary night of November."];
        let line = |times: usize| ["नवंबर की एक उदास रात थी। ".repeat(times)];
        assert!(faithful(&page, &line(1)) && faithful(&page, &line(3)));
        assert!(!faithful(&page, &line(12)));
        assert!(!faithful(
            &["word ".repeat(80).as_str()],
            &["एक".to_owned()]
        ));
        assert!(!faithful(&page, &[]));
    }

    #[test]
    fn keeps_every_paragraph_in_a_group() {
        let text = vec!["x".repeat(400); 7].join("\n");
        assert_eq!(groups(&text).concat().len(), 7);
    }

    #[test]
    fn word_times_follow_the_voice() {
        let mut wav = vec![0u8; 44];
        wav[24..28].copy_from_slice(&1000u32.to_le_bytes());
        let voice =
            (0..1000).flat_map(|i| if (100..900).contains(&i) { 9000i16 } else { 0 }.to_le_bytes());
        wav.extend(voice);
        let times = word_times("वह धीरे गिर गई।", &sound(wav));
        assert_eq!(times.len(), 4);
        assert!(
            (times[0] - 0.1).abs() < 0.01
                && times.windows(2).all(|w| w[0] < w[1])
                && times[3] < 0.9
        );
    }

    #[test]
    fn saved_names_never_change() {
        assert_eq!(key(&["a", "b"]), "cf6ab613e3942391f88ed698557e1680");
        assert_ne!(key(&["ab", ""]), key(&["a", "b"]));
    }
}
