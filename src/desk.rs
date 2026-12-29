use crate::{
    catalogue::free_pictures,
    finder::{Finder, Pick},
    library::{VERSE, is_sign},
    limits::{Kind, Limits, Visitor},
    lock::Mutex,
    looks::LOOKS,
    meaning::Meaning,
    pictures,
    plates::Plates,
    sarvam::{Need, Sarvam},
    scan::Scans,
    shelf::{No, Page, Shelf},
    sources::Sources,
    store::Store,
    told::Refused,
};
use anyhow::{Context, Result, bail, ensure};
use axum::http::HeaderName;
use futures::future::try_join_all;
use include_dir::{Dir, include_dir};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Weak},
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
    ("ml-IN", "Malayalam", "anagha_ml_companion"),
    ("or-IN", "Odia", "barsha_or_stories"),
    ("en-IN", "English", "chandrika_en_stories"),
];

pub static WEB: Dir = include_dir!("$CARGO_MANIFEST_DIR/web");
static TERMS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("terms.json")).expect("terms.json is valid")
});
static LABELS: LazyLock<HashMap<String, Map<String, Value>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../web/labels.json")).expect("web/labels.json is valid")
});

/// Translations and voices, which can be made again.
const MOST_SAVED: u64 = 1 << 30;
const MOST_TEXTS: usize = 2000;
const MOST_REPLIES: usize = 20_000;
const MOST_OWN_REPLIES: usize = 200;
const LONGEST_TITLE: usize = 80;
const SHORTEST_NAME: usize = 2;
const WORDS_BEFORE: usize = 3;
const WORDS_AFTER: usize = 12;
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

/// The drawings in `web/sketch` that a chapter can begin with.
pub const SKETCHES: [(&str, &str); 14] = [
    (
        "sea",
        "the sea, a ship, a boat, a river, sailing or an island",
    ),
    ("forest", "a forest, a wood, a jungle or many trees"),
    ("night", "night, the moon, stars, sleep or a dream"),
    (
        "house",
        "a house in the country, coming home or a family at home",
    ),
    ("town", "a town, a city, streets, shops or a school"),
    (
        "road",
        "a journey, travelling, walking a road, a ride or setting out",
    ),
    ("storm", "a storm, rain, wind or bad weather"),
    ("garden", "a garden, flowers, a field or spring"),
    (
        "lamp",
        "reading, studying, a room in the evening, a talk indoors or a mystery to be solved",
    ),
    ("table", "a meal, tea, cooking, guests or a party"),
    (
        "letter",
        "a letter, a message, writing or news that arrives",
    ),
    ("mountain", "mountains, hills, snow or climbing"),
    (
        "castle",
        "a castle, a palace, a king, a queen, knights or a fairy tale",
    ),
    ("none", "none of these clearly fits"),
];
const DRAWN_FIRST: usize = 2;
const PLATES_LIMIT: Duration = Duration::from_millis(1500);
const PAGES_TO_FIRST: usize = 40;
const SURELY_DRAWN: f64 = 0.45;
const LOOKED_AT: u32 = 3;
const LEAST_TOLD: usize = 200;
const PAGES_WITHOUT_REPEAT: u32 = 10;
const MOST_TOLD: usize = 1500;

/// Stands between the lines of a poem while it is translated.
const SLASH: &str = " / ";

type Shared<T> = Mutex<HashMap<PathBuf, Arc<OnceCell<T>>>>;

pub struct App {
    pub shelf: Shelf,
    /// The header in which a proxy writes who is asking.
    pub address_header: Option<HeaderName>,
    pub arrivals: Semaphore,
    pub imports: Arc<Semaphore>,
    pub sources: Sources,
    pub meaning: Meaning,
    pub scans: Scans,
    pub pages: Option<PathBuf>,
    sarvam: Sarvam,
    limits: Arc<Limits>,
    saved: Arc<Store>,
    pub plates: Arc<Plates>,
    texts: Shared<Vec<String>>,
    replies: Mutex<Replies>,
}

struct Reply {
    reader: String,
    text: String,
    own_book: Option<u32>,
}

/// What the app said lately and to whom, because nobody else may have it read aloud.
#[derive(Default)]
struct Replies(VecDeque<Reply>);

impl Replies {
    fn add(&mut self, reply: Reply) {
        let theirs = |r: &Reply| r.reader == reply.reader;
        if self.0.iter().filter(|r| theirs(r)).count() >= MOST_OWN_REPLIES {
            let oldest = self.0.iter().position(theirs);
            oldest.and_then(|n| self.0.remove(n));
        } else if self.0.len() >= MOST_REPLIES {
            self.0.pop_front();
        }
        self.0.push_back(reply);
    }

    fn find(&self, reader: &str, text: &str) -> Option<&Reply> {
        let mut newest_first = self.0.iter().rev();
        newest_first.find(|r| r.reader == reader && r.text == text)
    }
}

/// One visitor's view of the app: their own books, their share of the limits.
#[derive(Clone)]
pub struct Desk {
    pub app: Arc<App>,
    pub reader: String,
    pub address: String,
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
        .ok_or_else(|| Refused("Unknown language".to_owned()).into())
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
        let limit = if out.len() <= 1 { 700 } else { 1300 };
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
    pub fn open(dir: &Path, limits: Limits, address_header: Option<HeaderName>) -> Result<Self> {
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
            address_header,
            arrivals: Semaphore::new(24),
            imports: Arc::new(Semaphore::new(2)),
            scans: Scans::default(),
            sources: Sources::new()?,
            sarvam: Sarvam::new()?,
            limits: Arc::new(limits),
            saved: Arc::new(Store::open(dir.join("saved"), MOST_SAVED)?),
            plates: Arc::new(Plates::open(dir.join("plates"))?),
            texts: Shared::default(),
            replies: Mutex::default(),
        })
    }

    pub fn note(&self, step: &str, took: Duration, ok: bool) {
        self.limits.usage.note(step, took, 0.0, ok);
    }

    pub fn desk(self: &Arc<Self>, visitor: Visitor) -> Desk {
        Desk {
            app: self.clone(),
            sarvam: self.sarvam.paid_by(&self.limits, &visitor),
            reader: visitor.reader,
            address: visitor.address,
        }
    }

    fn folder(&self, own_book: Option<u32>) -> PathBuf {
        let saved = self.saved.folder();
        own_book.map_or(saved.to_owned(), |book| saved.join(format!("own-{book}")))
    }

    /// Saves something made from a book in one step, unless the reader has removed that book.
    fn save(&self, own_book: Option<u32>, file: &Path, bytes: &[u8]) -> Result<()> {
        self.shelf
            .while_kept(own_book, || self.saved.write(file, bytes))?;
        if self.saved.full() {
            let saved = self.saved.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(error) = saved.tidy() {
                    eprintln!("Old saved files were not removed: {error:#}");
                }
            });
        }
        Ok(())
    }

    pub fn forget(&self, own_book: u32) -> Result<()> {
        self.scans.forget(own_book);
        self.meaning.forget(Shelf::first_of_own(own_book))?;
        let folder = self.folder(Some(own_book));
        self.texts
            .lock()
            .retain(|file, _| !file.starts_with(&folder));
        let mut replies = self.replies.lock();
        replies.0.retain(|r| r.own_book != Some(own_book));
        self.saved.remove_folder(&folder)
    }
}

impl Desk {
    fn visitor(&self) -> Visitor {
        Visitor {
            reader: self.reader.clone(),
            address: self.address.clone(),
        }
    }

    pub fn pace(&self, kind: Kind) -> Result<()> {
        self.app.limits.pace(&self.visitor(), kind)
    }

    /// The credits this reader has used today, and the most they may use.
    pub fn session(&self) -> (f64, Option<f64>) {
        self.app.limits.session(&self.visitor())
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
        let mut replies = self.app.replies.lock();
        replies.add(Reply {
            reader: self.reader.clone(),
            text: one_line(reply),
            own_book,
        });
    }

    /// None if the app never said this to this reader. Some holds the reader's own book it was about, if any.
    pub fn may_say(&self, text: &str, code: &str) -> Option<Option<u32>> {
        let text = one_line(text);
        let label = LABELS.get(code)?.values().any(|l| l == &text);
        let replies = self.app.replies.lock();
        let reply = replies.find(&self.reader, &text).map(|r| r.own_book);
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
        let mut parts = vec!["text-3", &about, code];
        parts.extend(paras);
        let file = self
            .app
            .folder(own_book)
            .join(format!("{}.json", key(&parts)));
        let cell = {
            let mut texts = self.app.texts.lock();
            if texts.len() >= MOST_TEXTS {
                texts.retain(|_, text| Arc::strong_count(text) > 1);
            }
            texts.entry(file.clone()).or_default().clone()
        };
        let lines = cell
            .get_or_try_init(|| async {
                if let Some(lines) = saved_lines(&self.app.saved, &file, paras) {
                    return anyhow::Ok(lines);
                }
                let system = format!(
                    "Translate this part of a book into natural, flowing {name}, written fully in the {name} script. Keep every detail. Use the right verb gender for each person. The line in square brackets names the book, only so that you know it: it is not a part of the text. The paragraphs are numbered. Return the same numbers, each paragraph on one line. A paragraph can be only a chapter's name: then return only that name. Add nothing that is not in the paragraph, not even the name of the book. Output only the numbered lines."
                );
                let system = &system;
                let second = &self.sarvam.second_opinion();
                let mut lines = self.numbered_lines(&self.sarvam, system, title, paras).await?;
                if lines.is_none() {
                    lines = self.numbered_lines(second, system, title, paras).await?;
                }
                let lines = match lines {
                    Some(lines) => lines,
                    None => {
                        try_join_all(paras.iter().map(|p| async move {
                            for sarvam in [&self.sarvam, second, &self.sarvam] {
                                if let Some(mut line) =
                                    self.numbered_lines(sarvam, system, title, &[p]).await?
                                {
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
        sarvam: &Sarvam,
        system: &str,
        title: &str,
        paras: &[&str],
    ) -> Result<Option<Vec<String>>> {
        let numbered_parts = paras.iter().enumerate();
        let list: String = numbered_parts
            .map(|(n, p)| format!("{}. {}\n", n + 1, p.replace(VERSE, SLASH)))
            .collect();
        let user = format!(
            "[The book is \"{}\". This line is only for you: leave it out.]\n\n{list}",
            one_line(title)
        );
        let reply = sarvam.chat(system, &user, 3500).await?;
        let lines = numbered(&reply, paras).filter(|lines| faithful(paras, lines));
        Ok(lines.map(|lines| {
            let both = lines.into_iter().zip(paras);
            let kept = both.map(|(line, para)| {
                if para.contains(VERSE) {
                    line.replace(SLASH, &VERSE.to_string())
                } else {
                    line
                }
            });
            kept.collect()
        }))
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

    /// The same visitor, for work that stops waiting for its turn once `waiting` is gone.
    pub fn needed_for(&self, need: Need, waiting: Weak<()>) -> Self {
        Self {
            sarvam: self.sarvam.needed_for(need, waiting),
            ..self.clone()
        }
    }

    async fn voice(&self, own_book: Option<u32>, text: &str, code: &str) -> Result<Sound> {
        let (_, _, speaker) = *language(code)?;
        let name = key(&["voice-1", text, speaker]);
        let file = self.app.folder(own_book).join(format!("{name}.wav"));
        // Two readers who ask for the same line at once pay for it once.
        let _turn = self.app.scans.turns.take(format!("voice {name}")).await;
        let bytes = if let Some(raw) = self.app.saved.read(&file) {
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

    /// Adds the book's own illustrations to a page, if they are free to use and known in time.
    pub async fn illustrate(&self, page: &Page, told: &mut Value) {
        let shelf = &self.app.shelf;
        let Some(book) = shelf.gutenberg(page.id) else {
            return;
        };
        let free = shelf
            .catalogue
            .get(book)
            .is_some_and(|b| free_pictures(&b.people));
        if !free
            || !told["pictures"].as_object().is_some_and(|p| p.is_empty())
            || pictures::has(page)
        {
            return;
        }
        let (app, pages) = (self.app.clone(), page.first..page.first + page.of);
        let work = tokio::spawn(async move { app.plates.places(&app.shelf, book, pages).await });
        let Ok(Ok(Ok(places))) = tokio::time::timeout(PLATES_LIMIT, work).await else {
            return;
        };
        let at = page.id - page.first;
        self.app.plates.ahead(book, &places, at);
        for (line, address) in places.on_page(book, at) {
            told["pictures"][line.to_string()] = address.into();
        }
    }

    /// Where a page far from any heading can have a small drawing, in a book without pictures of its own.
    pub fn scene_at(&self, page: &Page) -> Option<usize> {
        let shelf = &self.app.shelf;
        let pictured = shelf
            .gutenberg(page.id)
            .is_some_and(|b| self.app.plates.any(b));
        if pictured || pictures::has(page) || title_at(page).is_some() {
            return None;
        }
        shelf.scene_at(page)
    }

    /// The drawing that suits what begins in paragraph `at`, chosen once and then kept.
    pub async fn sketch(&self, page: &Page, at: usize) -> Result<Option<String>> {
        let scene = self.scene_at(page) == Some(at);
        if !(heads(page).contains(&at) || title_at(page) == Some(at) || scene) || page.url.is_some()
        {
            return Ok(None);
        }
        let own = self.app.shelf.gutenberg(page.id).is_some_and(|book| {
            let here = page.id - page.first;
            self.app.plates.stands_at(book, here, at)
        });
        if own || pictures::on_page(page).iter().any(|(i, _)| *i == at) {
            return Ok(None);
        }
        let Some(told) = self.told_from(page, at) else {
            return Ok(None);
        };
        let file = self.sketch_file(page, &told);
        if let Some(kept) = self.app.saved.read(&file) {
            let kept = String::from_utf8_lossy(&kept).into_owned();
            return Ok(Some(kept).filter(|k| k != "none"));
        }
        let near = if scene {
            self.drawn_before(page)
        } else {
            Vec::new()
        };
        let options: serde_json::Map<String, Value> = SKETCHES
            .iter()
            .filter(|(name, _)| !near.iter().any(|n| n == name))
            .map(|(name, about)| (name.to_string(), (*about).into()))
            .collect();
        let part = if scene {
            "part of the story"
        } else {
            "chapter"
        };
        let ask = format!(
            "Which small drawing suits the beginning of this {part} best, going by where it takes place and what happens in it?"
        );
        let questions =
            json!({"sketch": {"type": "choice", "instructions": ask, "criteria": options}});
        let state = json!({"chapter": told});
        let reply = self.sarvam.decide(&state, &questions).await?;
        let best = reply["sketch"]["choice"].as_str().unwrap_or("none");
        let sure = reply["sketch"]["probabilities"][best].as_f64() >= Some(SURELY_DRAWN);
        let known = SKETCHES.iter().any(|(name, _)| *name == best);
        let best = if sure && known { best } else { "none" };
        self.app
            .save(Shelf::own_book(page.id), &file, best.as_bytes())?;
        Ok(Some(best.to_owned()).filter(|b| b != "none"))
    }

    fn told_from(&self, page: &Page, at: usize) -> Option<String> {
        let mut told: String = page.text.lines().skip(at).collect::<Vec<_>>().join("\n");
        if title_at(page) == Some(at) {
            // The first page is mostly names and contents, so the story itself is read from the next.
            told = format!("{} by {}", page.title, page.author);
        }
        if told.len() < MOST_TOLD && page.id + 1 < page.first + page.of {
            let next = self.app.shelf.page(page.id + 1);
            told.extend(["\n", &next.map(|p| p.text).unwrap_or_default()]);
        }
        let told = one_line(&told[..told.floor_char_boundary(MOST_TOLD)]);
        Some(told).filter(|t| t.len() >= LEAST_TOLD)
    }

    fn sketch_file(&self, page: &Page, told: &str) -> PathBuf {
        let name = format!("{}.txt", key(&["sketch-1", told]));
        self.app.folder(Shelf::own_book(page.id)).join(name)
    }

    /// The drawings that were chosen for the last pages, so that the next one is another.
    fn drawn_before(&self, page: &Page) -> Vec<String> {
        let pages = page.first.max(page.id.saturating_sub(PAGES_WITHOUT_REPEAT))..page.id;
        let pages = pages.filter_map(|id| self.app.shelf.page(id));
        let kept = pages.flat_map(|page| {
            let mut at = heads(&page);
            at.extend(self.scene_at(&page));
            let files = at.into_iter().filter_map(|at| {
                let told = self.told_from(&page, at)?;
                self.app.saved.read(&self.sketch_file(&page, &told))
            });
            files.collect::<Vec<_>>()
        });
        let kept = kept.map(|name| String::from_utf8_lossy(&name).into_owned());
        kept.filter(|name| name != "none").collect()
    }

    /// The look that suits a book. The catalogue knows it for most, and others are asked about once.
    pub async fn look(&self, page: &Page) -> Result<Option<String>> {
        if page.url.is_some() {
            return Ok(None);
        }
        let shelf = &self.app.shelf;
        let listed = shelf
            .gutenberg(page.id)
            .and_then(|b| shelf.catalogue.get(b));
        if let Some(entry) = listed {
            return Ok(entry.look.map(str::to_owned));
        }
        // The first pages of a book are often only names and contents.
        let pages =
            (page.first..page.first + page.of.min(LOOKED_AT)).filter_map(|id| shelf.page(id));
        let words = pages.map(|p| p.text).collect::<Vec<_>>().join("\n");
        let told = one_line(&words[..words.floor_char_boundary(MOST_TOLD * 2)]);
        let own_book = Shelf::own_book(page.id);
        let name = format!("{}.txt", key(&["look-1", &page.title, &page.author, &told]));
        let file = self.app.folder(own_book).join(name);
        let named = |look: String| Some(look).filter(|l| l != "none");
        if let Some(kept) = self.app.saved.read(&file) {
            return Ok(named(String::from_utf8_lossy(&kept).into_owned()));
        }
        let mut options: serde_json::Map<String, Value> = LOOKS
            .iter()
            .map(|(name, about)| (name.to_string(), (*about).into()))
            .collect();
        options.insert("none".to_owned(), "anything else, such as a textbook, history, science, business, religion, letters, plays or a novel of another kind".into());
        let ask = "What kind of book is this, going by its title, its writer and its first words?";
        let questions =
            json!({"look": {"type": "choice", "instructions": ask, "criteria": options}});
        let state = json!({"title": page.title, "writer": page.author, "beginning": told});
        let reply = self.sarvam.decide(&state, &questions).await?;
        let best = reply["look"]["choice"].as_str().unwrap_or("none");
        let sure = reply["look"]["probabilities"][best].as_f64() >= Some(SURELY_DRAWN);
        let known = LOOKS.iter().any(|(name, _)| *name == best);
        let best = if sure && known { best } else { "none" };
        self.app.save(own_book, &file, best.as_bytes())?;
        Ok(named(best.to_owned()))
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

    /// Chooses the drawings of the first chapters while the reader is still being told about a new book.
    pub fn draw_first(&self, book: Range<u32>) {
        let desk = self.clone();
        tokio::spawn(async move {
            let mut left = DRAWN_FIRST;
            for id in book.take(PAGES_TO_FIRST) {
                let Some(page) = desk.app.shelf.page(id) else {
                    return;
                };
                let mut heads = heads(&page);
                heads.extend(title_at(&page));
                for &at in heads.iter().filter(|&at| !heads.contains(&(at + 1))) {
                    if let Err(error) = desk.sketch(&page, at).await {
                        return eprintln!("A drawing was not chosen: {error:#}");
                    }
                    left -= 1;
                    if left == 0 {
                        return;
                    }
                }
            }
        });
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

fn saved_lines(saved: &Store, file: &Path, paras: &[&str]) -> Option<Vec<String>> {
    let raw = saved.read(file)?;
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

/// A line too many after a short paragraph is a remark of the model's own, and is left out.
fn numbered(reply: &str, paras: &[&str]) -> Option<Vec<String>> {
    let count = paras.len();
    let mut said = reply.lines().map(str::trim).filter(|l| !l.is_empty());
    if let ([_], Some(only), None) = (paras, said.next(), said.next())
        && !only.starts_with(|c| ascii_digit(c).is_ascii_digit())
    {
        return Some(vec![only.to_owned()]);
    }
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
                let verses = paras[n].matches(VERSE).count();
                if paras[n].chars().count() < LONGEST_TITLE
                    && out[n].matches(SLASH).count() >= verses
                {
                    continue;
                }
                if verses > 0 {
                    let (said, next) = (
                        out[n].trim_end_matches([' ', '/']),
                        line.trim_start_matches(['/', ' ']),
                    );
                    out[n] = format!("{said}{SLASH}{next}");
                } else {
                    out[n].push(' ');
                    out[n].push_str(line);
                }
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
pub fn heads(page: &Page) -> Vec<usize> {
    let article = |line: &str| {
        line.chars().count() < LONGEST_TITLE
            && line.ends_with(|c: char| c.is_alphanumeric() || ")”’'\"".contains(c) || is_sign(c))
    };
    if page.url.is_none() {
        return page.headings();
    }
    let lines: Vec<&str> = page.text.lines().collect();
    (0..lines.len().saturating_sub(1))
        .filter(|&n| article(lines[n]))
        .collect()
}

/// Where the first page of a book names the book, if it has no chapter of its own.
fn title_at(page: &Page) -> Option<usize> {
    if page.id != page.first || page.url.is_some() || page.scan || !heads(page).is_empty() {
        return None;
    }
    let title = page.title.split([':', ';', ',']).next()?;
    page.text.lines().position(|line| names_book(line, title))
}

/// Whether a line is a book's title, perhaps with a few words around it, and not a sentence that mentions it.
fn names_book(line: &str, title: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let parts = text.split(|c: char| !c.is_alphanumeric() && !"’'".contains(c));
        let plain = parts.map(|word| word.to_lowercase().replace(['’', '\''], ""));
        plain.filter(|word| !word.is_empty()).collect()
    };
    let (line, title) = (words(line), words(title));
    if title.is_empty() || line.first().is_some_and(|word| word == "transcribed") {
        return false;
    }
    let short = line.len() >= SHORTEST_NAME && title.starts_with(&line);
    let place = line.windows(title.len()).position(|part| part == title);
    let whole = place.is_some_and(|before| {
        before <= WORDS_BEFORE && line.len() - before - title.len() <= WORDS_AFTER
    });
    short || whole
}

pub fn minutes(words: u64) -> u64 {
    words.div_ceil(WORDS_A_MINUTE).max(1)
}

pub fn page_json(page: &Page) -> Value {
    let heads = heads(page);
    let found = pictures::on_page(page).into_iter();
    let pictures: serde_json::Map<String, Value> = found
        .map(|(at, file)| (at.to_string(), file.into()))
        .collect();
    json!({
        "heads": heads, "listed": page.named.is_some(), "pictures": pictures, "title_at": title_at(page),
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
            named: None,
            gap: None,
        };
        let article = "A dream is a story of the night.\nWhy we dream\nNobody knows.\nसपनों का अर्थ\nलोग सोचते हैं।\nSee also";
        assert_eq!(heads(&page(article, Some("https://x"))), [1, 3]);
        assert_eq!(heads(&page("CHAPTER I\nShe ran\nAnd ran.", None)), [0]);
        assert_eq!((minutes(1), minutes(401)), (1, 3));
    }

    #[test]
    fn reads_numbered_paragraphs() {
        let long = "One of many words. ".repeat(6);
        let two = [long.as_str(), "Two"];
        let want = |lines: [&str; 2]| Some(lines.map(str::to_owned).to_vec());
        assert_eq!(numbered("१. एक\n२. दोन", &two), want(["एक", "दोन"]));
        assert_eq!(numbered("1. एक\n2) दोन", &two), want(["एक", "दोन"]));
        assert_eq!(numbered("1. एक", &two), None);
        assert_eq!(numbered("1. एक\nऔर\n2. दो", &two), want(["एक और", "दो"]));
    }

    #[test]
    fn a_broken_voice_file_has_no_times() {
        for size in [0, 10, 28, 43, 44] {
            assert_eq!(word_times("एक दो", &sound(vec![1; size])), [0.0, 0.0]);
        }
    }

    #[test]
    fn refuses_what_the_model_adds() {
        assert_eq!(
            numbered("1. एक\n2. दो\n3. फिर वह चला गया", &["One", "Two"]),
            None
        );
        let heading = ["XI\u{b}In the Barrel"];
        let named = Some(vec!["XI / पीपे में".to_owned()]);
        for reply in [
            "1. XI / पीपे में",
            "1. XI\nपीपे में",
            "1. XI /\nपीपे में",
            "नाम\n1. XI / पीपे में",
            "1. XI / पीपे में\nअनुवाद: द्वीप / पीपे में",
            "XI / पीपे में",
        ] {
            assert_eq!(numbered(reply, &heading), named);
        }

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
    fn a_reply_belongs_to_the_reader_who_got_it() {
        let mut replies = Replies::default();
        let reply = |reader: &str, text: &str, own_book| Reply {
            reader: reader.to_owned(),
            text: text.to_owned(),
            own_book,
        };
        replies.add(reply("a", "The letter is in the box.", Some(7)));
        let found = replies.find("a", "The letter is in the box.");
        assert_eq!(found.unwrap().own_book, Some(7));
        assert!(replies.find("b", "The letter is in the box.").is_none());
        for n in 0..2 * MOST_OWN_REPLIES {
            replies.add(reply("b", &n.to_string(), None));
        }
        assert_eq!(replies.0.len(), MOST_OWN_REPLIES + 1);
        assert!(replies.find("a", "The letter is in the box.").is_some());
        assert!(replies.find("b", "0").is_none());
    }

    #[test]
    fn saved_names_never_change() {
        assert_eq!(key(&["a", "b"]), "cf6ab613e3942391f88ed698557e1680");
        assert_ne!(key(&["ab", ""]), key(&["a", "b"]));
    }

    #[test]
    fn a_title_page_is_not_a_sentence_about_the_book() {
        for (line, title) in [
            ("TREASURE ISLAND", "Treasure Island"),
            (
                "THE DAWN OF\u{b}A TO-MORROW\u{b}By\u{b}FRANCES HODGSON",
                "The Dawn of a To-morrow",
            ),
            (
                "A Little Princess",
                "A Little Princess Being the whole story of Sara Crewe",
            ),
            ("THE TRAGEDY OF ROMEO AND JULIET", "Romeo and Juliet"),
            ("Alice’s Adventures", "Alice's Adventures"),
        ] {
            assert!(names_book(line, title), "{line}");
        }
        for (line, title) in [
            ("Section 1 Of the Nature of Flatland", "Flatland"),
            (
                "picture of English life and character as he had seen it in the Holy War",
                "The Holy War",
            ),
            ("Published in London", "She"),
            ("Transcribed from the 1913 edition of Lavengro", "Lavengro"),
            ("A", "A Little Princess"),
        ] {
            assert!(!names_book(line, title), "{line}");
        }
    }

    #[test]
    fn every_drawing_that_can_be_chosen_exists() {
        let names = SKETCHES.iter().map(|s| s.0).filter(|&name| name != "none");
        for name in names.chain(["book"]) {
            let file = format!("{}/web/sketch/{name}.svg", env!("CARGO_MANIFEST_DIR"));
            assert!(Path::new(&file).exists(), "{file}");
        }
    }
}
