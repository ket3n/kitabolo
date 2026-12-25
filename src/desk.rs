use crate::{
    finder::{Finder, Pick},
    limits::{Kind, Limits},
    sarvam::Sarvam,
    shelf::{Page, Shelf},
};
use anyhow::{Context, Result, anyhow, ensure};
use futures::future::try_join_all;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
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

const LABELS: &[(&str, &str)] = &[
    ("greet", "What do you want to read?"),
    ("hint", "Tell me a scene, a book, or how you feel"),
    ("think", "I am looking for your page."),
    ("found", "I found these for you. Which one shall I open?"),
    (
        "near",
        "I could not find the exact page, but this is the book.",
    ),
    (
        "none",
        "I could not find this scene. Tell me who is in it and what happens.",
    ),
    (
        "getting",
        "This book is not on my shelf. I am bringing it now.",
    ),
    (
        "elsewhere",
        "This book is not on my shelf. You can find it here.",
    ),
    ("open", "Read this"),
    ("listen", "Read to me"),
    ("pause", "Stop"),
    ("more", "Continue reading to me"),
    ("next", "Next page"),
    ("back", "Previous page"),
    ("done", "I finished this scene"),
    ("mine", "My book"),
    ("resume", "Continue where you stopped"),
    ("other", "None of these"),
    (
        "first",
        "A cat that slowly disappears until only its smile is left",
    ),
    (
        "second",
        "A girl follows a rabbit and falls down a deep hole",
    ),
    ("third", "I don't know what to read, help me choose"),
    ("ask", "Ask, or say what to open next"),
    ("goal", "Today's scene is done"),
    ("togo", "Finish one scene today"),
    ("library", "My library"),
    (
        "bare",
        "Bring your own books and read them here in your language.",
    ),
    ("upload", "Add a book"),
    ("kinds", "EPUB, PDF or text file, up to 30 MB"),
    ("adding", "Adding your book"),
    ("remove", "Remove"),
    ("sure", "Tap again to remove"),
    ("hearing", "I am listening. Just speak."),
    ("muted", "Microphone is off"),
    ("wake", "Tap anywhere once, then just speak."),
    (
        "empty",
        "The scenes you finish are kept here, in your own words.",
    ),
];

type Shared<T> = Mutex<HashMap<PathBuf, Arc<OnceCell<T>>>>;

pub struct App {
    pub shelf: Shelf,
    pub imports: Semaphore,
    sarvam: Sarvam,
    limits: Arc<Limits>,
    saved: PathBuf,
    texts: Shared<Vec<String>>,
}

/// One visitor's view of the app: their own books, their share of the limits.
#[derive(Clone)]
pub struct Desk {
    pub app: Arc<App>,
    pub reader: String,
    pub sarvam: Sarvam,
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

pub fn language(code: &str) -> Result<&'static (&'static str, &'static str, &'static str)> {
    LANGUAGES
        .iter()
        .find(|l| l.0 == code)
        .ok_or_else(|| anyhow!("Unknown language"))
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
        Ok(Self {
            shelf: Shelf::open(dir)?,
            imports: Semaphore::new(2),
            sarvam: Sarvam::new()?,
            limits: Arc::new(limits),
            saved,
            texts: Shared::default(),
        })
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

    pub fn forget(&self, own_book: u32) -> Result<()> {
        let folder = self.folder(Some(own_book));
        self.texts
            .lock()
            .unwrap()
            .retain(|file, _| !file.starts_with(&folder));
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
            .context("No such page")
    }

    pub async fn labels(&self, code: &str) -> Result<Map<String, Value>> {
        let english: Vec<&str> = LABELS.iter().map(|l| l.1).collect();
        let about = "these short phrases, said by a friendly librarian in a reading app or written on its buttons,";
        let lines = self
            .in_language(&self.app.saved, &english, about, "en-IN", code)
            .await?;
        Ok(LABELS
            .iter()
            .zip(lines)
            .map(|(l, line)| {
                let line = if l.1.ends_with('.') {
                    &line
                } else {
                    line.trim_end_matches(['.', '।', ' '])
                };
                (l.0.to_owned(), Value::from(line))
            })
            .collect())
    }

    async fn in_language(
        &self,
        folder: &Path,
        paras: &[&str],
        about: &str,
        from: &str,
        code: &str,
    ) -> Result<Vec<String>> {
        let (_, name, _) = *language(code)?;
        if code == from {
            return Ok(paras.iter().map(|p| p.to_string()).collect());
        }
        let mut parts = vec!["text-2", about, code];
        parts.extend(paras);
        let file = folder.join(format!("{}.json", key(&parts)));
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
                if let Ok(raw) = tokio::fs::read(&file).await {
                    return anyhow::Ok(serde_json::from_slice(&raw)?);
                }
                let system = format!(
                    "Translate {about} into natural, flowing {name}, written fully in the {name} script. Keep every detail. Use the right verb gender for each person. The paragraphs are numbered. Return the same numbers, each paragraph on one line. Output only the numbered lines."
                );
                let user: String = paras.iter().enumerate().map(|(n, p)| format!("{}. {p}\n", n + 1)).collect();
                let reply = self.sarvam.chat(&system, &user, 3500).await?;
                let lines = match numbered(&reply, paras.len()) {
                    Some(lines) => lines,
                    None => {
                        let system = &system;
                        try_join_all(paras.iter().map(|p| async move {
                            let one = self.sarvam.chat(system, &format!("1. {p}"), 3500).await?;
                            anyhow::Ok(numbered(&one, 1).map_or(one.replace('\n', " "), |mut l| l.remove(0)))
                        }))
                        .await?
                    }
                };
                tokio::fs::create_dir_all(folder).await?;
                tokio::fs::write(&file, serde_json::to_vec(&lines)?).await?;
                anyhow::Ok(lines)
            })
            .await?;
        Ok(lines.clone())
    }

    pub async fn translated(&self, page: &Page, part: usize, code: &str) -> Result<Vec<String>> {
        let groups = groups(&page.text);
        let paras = groups.get(part).context("No such part")?;
        self.in_language(
            &self.app.folder(Shelf::own_book(page.id)),
            paras,
            &format!("this part of the book \"{}\"", page.title),
            &page.language,
            code,
        )
        .await
    }

    pub async fn voice(&self, text: &str, code: &str) -> Result<Vec<u8>> {
        let (_, _, speaker) = *language(code)?;
        let name = key(&["voice-1", text, speaker]);
        let file = self.app.saved.join(format!("{name}.wav"));
        if let Ok(raw) = tokio::fs::read(&file).await {
            return Ok(raw);
        }
        let audio = self.sarvam.speak(text, code, speaker).await?;
        ensure!(audio.len() > 44, "The voice did not arrive. Try again.");
        tokio::fs::write(&file, &audio).await?;
        Ok(audio)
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

    pub fn finder<'a>(&'a self, code: &str) -> Result<Finder<'a>> {
        Ok(Finder {
            sarvam: &self.sarvam,
            shelf: &self.app.shelf,
            language: language(code)?.1,
            reader: &self.reader,
        })
    }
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
            ((1..=count).contains(&n) && out[n - 1].is_empty())
                .then(|| (n - 1, rest.trim().to_owned()))
        });
        match (next, at) {
            (Some((n, rest)), _) => {
                out[n] = rest;
                at = Some(n);
            }
            (None, Some(n)) => {
                out[n].push(' ');
                out[n].push_str(line);
            }
            (None, None) => {}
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

pub fn word_times(text: &str, wav: &[u8]) -> Vec<f32> {
    let (start, end) = spoken_part(wav);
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

pub fn page_json(page: &Page) -> Value {
    json!({
        "id": page.id, "title": page.title, "author": page.author,
        "number": page.id - page.first + 1, "of": page.of, "parts": groups(&page.text), "language": page.language,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(word_times("एक दो", &vec![1; size]), [0.0, 0.0]);
        }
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
        let times = word_times("वह धीरे गिर गई।", &wav);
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
