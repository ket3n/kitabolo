use crate::{
    finder::{Finder, Pick, Plan, books_for, english, recall},
    import,
    intent::{Act, Intent, Screen, understand},
    sarvam::Sarvam,
    shelf::{Page, Shelf},
};
use anyhow::{Context, Result, anyhow, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path as Param, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use futures::{StreamExt, future::try_join_all, stream::FuturesUnordered};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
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
    ("speak", "I am listening. Speak now."),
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
    ("unheard", "I did not hear anything. Please speak again."),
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

const LONGEST_SAID: usize = 600;

type Shared<T> = Mutex<HashMap<u64, Arc<OnceCell<T>>>>;

struct App {
    shelf: Shelf,
    sarvam: Sarvam,
    saved: PathBuf,
    texts: Shared<Vec<String>>,
    imports: Semaphore,
}

type AppState = State<Arc<App>>;

struct Fail(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Fail {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        eprintln!("{:#}", self.0);
        (
            StatusCode::BAD_GATEWAY,
            Json(json!({"error": self.0.to_string()})),
        )
            .into_response()
    }
}

fn key(parts: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

fn language(code: &str) -> Result<&'static (&'static str, &'static str, &'static str)> {
    LANGUAGES
        .iter()
        .find(|l| l.0 == code)
        .ok_or_else(|| anyhow!("Unknown language"))
}

pub fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|l| l.0 == code).map(|l| l.1)
}

fn ms(from: Instant) -> f64 {
    (from.elapsed().as_secs_f64() * 1e4).round() / 10.0
}

fn groups(text: &str) -> Vec<Vec<&str>> {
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
    async fn in_language(
        &self,
        paras: &[&str],
        about: &str,
        from: &str,
        code: &str,
    ) -> Result<Vec<String>> {
        let (_, name, _) = *language(code)?;
        if code == from {
            return Ok(paras.iter().map(|p| p.to_string()).collect());
        }
        let id = key(("text-2", paras, about, code));
        let cell = self.texts.lock().unwrap().entry(id).or_default().clone();
        let lines = cell
            .get_or_try_init(|| async {
                let file = self.saved.join(format!("{id:016x}.json"));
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
                tokio::fs::write(&file, serde_json::to_vec(&lines)?).await?;
                anyhow::Ok(lines)
            })
            .await?;
        Ok(lines.clone())
    }

    async fn translated(&self, page: &Page, part: usize, code: &str) -> Result<Vec<String>> {
        let groups = groups(&page.text);
        let paras = groups.get(part).context("No such part")?;
        self.in_language(
            paras,
            &format!("this part of the book \"{}\"", page.title),
            &page.language,
            code,
        )
        .await
    }

    async fn voice(&self, text: &str, code: &str) -> Result<Vec<u8>> {
        let (_, _, speaker) = *language(code)?;
        let file = self
            .saved
            .join(format!("{:016x}.wav", key(("voice-1", text, speaker))));
        if let Ok(raw) = tokio::fs::read(&file).await {
            return Ok(raw);
        }
        let audio = self.sarvam.speak(text, code, speaker).await?;
        ensure!(audio.len() > 44, "The voice did not arrive. Try again.");
        tokio::fs::write(&file, &audio).await?;
        Ok(audio)
    }

    fn card(&self, pick: &Pick) -> Option<Value> {
        let page = self.shelf.page(pick.id)?;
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

    fn finder<'a>(&'a self, code: &str) -> Result<Finder<'a>> {
        Ok(Finder {
            sarvam: &self.sarvam,
            shelf: &self.shelf,
            language: language(code)?.1,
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

fn word_times(text: &str, wav: &[u8]) -> Vec<f32> {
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

fn page_json(page: &Page) -> Value {
    json!({
        "id": page.id, "title": page.title, "author": page.author,
        "number": page.id - page.first + 1, "of": page.of, "parts": groups(&page.text), "language": page.language,
    })
}

async fn info(State(app): AppState) -> Json<Value> {
    let languages: Vec<_> = LANGUAGES.iter().map(|l| [l.0, l.1]).collect();
    let library = &app.shelf.library;
    Json(
        json!({"books": library.books.len(), "pages": library.page_count(), "languages": languages}),
    )
}

#[derive(Deserialize)]
struct In {
    language: String,
}

async fn labels(State(app): AppState, Query(q): Query<In>) -> Result<Json<Value>, Fail> {
    let english: Vec<&str> = LABELS.iter().map(|l| l.1).collect();
    let about = "these short phrases, said by a friendly librarian in a reading app or written on its buttons,";
    let lines = app
        .in_language(&english, about, "en-IN", &q.language)
        .await?;
    Ok(Json(
        LABELS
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
            .collect::<serde_json::Map<_, _>>()
            .into(),
    ))
}

async fn hear(State(app): AppState, headers: HeaderMap, audio: Bytes) -> Result<Json<Value>, Fail> {
    let clock = Instant::now();
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/webm");
    let heard = app.sarvam.listen(audio.to_vec(), mime, "unknown").await?;
    Ok(Json(
        json!({"text": heard.text, "language": heard.language, "ms": ms(clock)}),
    ))
}

#[derive(Deserialize)]
struct Ask {
    text: String,
    language: String,
    #[serde(default)]
    chat: Vec<(String, String)>,
    #[serde(default)]
    screen: Screen,
    #[serde(default)]
    voice: bool,
    #[serde(default)]
    agreed: Option<String>,
}

fn short<'a>(texts: impl IntoIterator<Item = &'a String>) -> Result<()> {
    ensure!(
        texts.into_iter().all(|t| t.chars().count() <= LONGEST_SAID),
        "That is too long. Say it in a few sentences."
    );
    Ok(())
}

impl Ask {
    fn check(&self) -> Result<()> {
        let Screen {
            open,
            cards,
            past,
            confirming,
            last,
            ..
        } = &self.screen;
        ensure!(
            self.chat.len() <= 4 && cards.len() <= 12 && past.len() <= 12,
            "That is too much at once."
        );
        short(
            [&self.text]
                .into_iter()
                .chain(self.chat.iter().flat_map(|(q, a)| [q, a])),
        )?;
        short(
            open.iter()
                .chain(cards)
                .chain(past)
                .chain(confirming)
                .chain(last)
                .chain(&self.agreed),
        )
    }
}

async fn ask(State(app): AppState, Json(ask): Json<Ask>) -> Result<Json<Value>, Fail> {
    ask.check()?;
    let clock = Instant::now();
    let finder = app.finder(&ask.language)?;
    let talk: String = ask
        .chat
        .iter()
        .map(|(q, a)| format!("Librarian: {q}\nReader: {a}\n"))
        .collect();
    let request = format!("{}\n{talk}", ask.text);
    let own = app.shelf.own_books();
    let screen = Screen {
        own: own
            .iter()
            .map(|b| format!("{} {}", b.2.title, b.2.author))
            .collect(),
        ..ask.screen
    };
    let reading = screen.open.is_some();

    let sorted = async {
        match &ask.agreed {
            Some(kind) => Ok(Intent {
                kind: kind.clone(),
                sure: 1.0,
                item: 0,
                number: None,
                language: None,
                meant: 1.0,
            }),
            None => understand(&app.sarvam, &request, &screen).await,
        }
    };
    let (sorted, early) = tokio::join!(sorted, async {
        if reading {
            None
        } else {
            Some(english(&app.sarvam, &request).await)
        }
    });
    let mut intent = sorted?;
    let understood = ms(clock);
    if !ask.voice && intent.kind == "none" {
        intent.kind = "scene".to_owned();
    }
    let act = if ask.voice {
        intent.act(reading)
    } else {
        Act::Do
    };
    if act != Act::Do || !intent.searches() {
        let book = own
            .get(intent.item.wrapping_sub(1))
            .filter(|_| intent.kind == "own");
        return Ok(Json(json!({
            "act": act, "intent": intent, "book": book.and_then(|b| own_json(&app, b.0)), "ms": {"understand": understood},
        })));
    }
    if intent.kind == "mood" || intent.kind == "unsure" {
        let limit = if intent.kind == "mood" { 1 } else { 2 };
        if ask.chat.len() < limit
            && let Some((question, answers)) = finder.guide(&request).await?
        {
            return Ok(Json(json!({
                "act": act, "intent": intent, "question": question, "answers": answers, "ms": {"understand": understood},
            })));
        }
        intent.kind = "book".to_owned();
    }

    let looking = Instant::now();
    let (plan, answer) = if intent.kind == "book" {
        let plan = books_for(&app.sarvam, &request).await?;
        let answer = finder.suggest(&request, &plan).await?;
        (plan, answer)
    } else {
        let plainly = match early {
            Some(text) => text?,
            None => english(&app.sarvam, &request).await?,
        };
        let (recalled, native) =
            tokio::join!(recall(&app.sarvam, &plainly), finder.native(&plainly));
        let mut plan = recalled?;
        plan.words = format!("{} {native}", plan.words);
        let answer = finder.scene(&request, &plan).await?;
        (plan, answer)
    };
    let cards: Vec<Value> = answer.picks.iter().filter_map(|p| app.card(p)).collect();
    Ok(Json(json!({
        "act": act, "intent": intent, "cards": cards, "missing": answer.missing, "exact": answer.exact,
        "plan": plan, "ms": {"understand": understood, "find": ms(looking)},
    })))
}

#[derive(Deserialize)]
struct Bring {
    id: u32,
    text: String,
    language: String,
    wanted: String,
    plan: Plan,
}

impl Bring {
    fn check(&self) -> Result<()> {
        let Plan {
            scene,
            books,
            words,
        } = &self.plan;
        ensure!(
            books.len() <= 10 && words.chars().count() <= 4 * LONGEST_SAID,
            "That is too much at once."
        );
        short(
            [&self.text, &self.wanted, scene]
                .into_iter()
                .chain(books.iter().flat_map(|(t, a)| [t, a])),
        )
    }
}

async fn bring(State(app): AppState, Json(bring): Json<Bring>) -> Result<Json<Value>, Fail> {
    bring.check()?;
    let clock = Instant::now();
    let book = app.shelf.add(bring.id).await?;
    let fetched = ms(clock);
    let finder = app.finder(&bring.language)?;
    let mut picks = Vec::new();
    if bring.wanted == "scene" {
        picks = finder.inside(&bring.text, &bring.plan, &book).await?;
    }
    let exact = bring.wanted != "scene" || !picks.is_empty();
    if picks.is_empty() {
        picks = if exact {
            finder.starts(&bring.text, &[book]).await?
        } else {
            finder.near(&bring.text, &bring.plan, &book).await?
        };
    }
    let cards: Vec<Value> = picks.iter().filter_map(|p| app.card(p)).collect();
    Ok(Json(
        json!({"kind": "cards", "cards": cards, "exact": exact, "ms": {"fetch": fetched, "all": ms(clock)}}),
    ))
}

#[derive(Deserialize)]
struct Question {
    page: u32,
    text: String,
    language: String,
    sentence: Option<String>,
}

async fn answer(State(app): AppState, Json(q): Json<Question>) -> Result<Json<Value>, Fail> {
    let (_, name, _) = *language(&q.language)?;
    let page = app.shelf.page(q.page).context("No such page")?;
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let reply = match &q.sentence {
        Some(sentence) => {
            let system = format!(
                "Explain what the given word means in the given sentence, in very simple {name}, under 15 words. Do not repeat the sentence. Output only the meaning."
            );
            app.sarvam
                .chat(
                    &system,
                    &format!(
                        "Word: {}\nSentence: {}",
                        cut(&q.text, 60),
                        cut(sentence, 600)
                    ),
                    120,
                )
                .await?
        }
        None => {
            let system = format!(
                "A reader asks about the page they are reading from \"{}\". Answer in simple spoken {name}, in at most 3 short sentences, using only what this page says. If the page does not answer it, say so. Do not use lists or symbols.",
                page.title
            );
            app.sarvam
                .chat(
                    &system,
                    &format!("Page:\n{}\n\nReader: {}", page.text, cut(&q.text, 600)),
                    300,
                )
                .await?
        }
    };
    Ok(Json(json!({"text": reply})))
}

fn own_json(app: &App, id: u32) -> Option<Value> {
    let (_, found, book) = app.shelf.own_books().into_iter().find(|b| b.0 == id)?;
    let (page, scene) = app.shelf.start(&found);
    Some(json!({
        "book": id, "title": book.title, "author": book.author, "language": language_name(&book.language),
        "pages": book.pages.len(), "first": found.range.start, "id": page, "scene": scene,
    }))
}

async fn own_books(State(app): AppState) -> Json<Value> {
    Json(
        app.shelf
            .own_books()
            .iter()
            .filter_map(|b| own_json(&app, b.0))
            .collect(),
    )
}

#[derive(Deserialize)]
struct Upload {
    name: String,
}

async fn upload(
    State(app): AppState,
    Query(file): Query<Upload>,
    bytes: Bytes,
) -> Result<Json<Value>, Fail> {
    let _slot = app.imports.acquire().await?;
    let id = tokio::task::spawn_blocking({
        let app = app.clone();
        move || {
            let book = import::read_apart(&std::env::current_exe()?, &file.name, bytes.to_vec())?;
            let language = import::language_of(&book.text);
            app.shelf.keep(book, language)
        }
    })
    .await??;
    Ok(Json(own_json(&app, id).context("The book was not kept")?))
}

async fn remove(State(app): AppState, Param(id): Param<u32>) -> Result<Json<Value>, Fail> {
    app.shelf.remove(id)?;
    Ok(Json(json!({})))
}

async fn page(State(app): AppState, Param(id): Param<u32>) -> Response {
    match app.shelf.page(id) {
        Some(page) => Json(page_json(&page)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn part(
    State(app): AppState,
    Param((id, part)): Param<(u32, usize)>,
    Query(q): Query<In>,
) -> Result<Json<Value>, Fail> {
    let page = app.shelf.page(id).context("No such page")?;
    Ok(Json(json!(app.translated(&page, part, &q.language).await?)))
}

async fn translate(
    State(app): AppState,
    Param(id): Param<u32>,
    Query(q): Query<In>,
) -> Result<Response, Fail> {
    language(&q.language)?;
    let page = Arc::new(app.shelf.page(id).context("No such page")?);
    let clock = Instant::now();
    let work: FuturesUnordered<_> = (0..groups(&page.text).len())
        .map(|part| {
            let (app, page, code) = (app.clone(), page.clone(), q.language.clone());
            async move {
                let line = match app.translated(&page, part, &code).await {
                    Ok(lines) => json!({"part": part, "lines": lines, "ms": ms(clock)}),
                    Err(e) => json!({"part": part, "error": e.to_string()}),
                };
                Ok::<_, std::convert::Infallible>(format!("{line}\n"))
            }
        })
        .collect();
    Ok((
        [(header::CONTENT_TYPE, "application/x-ndjson")],
        Body::from_stream(work.boxed()),
    )
        .into_response())
}

#[derive(Deserialize)]
struct Say {
    text: String,
    language: String,
}

async fn speak(State(app): AppState, Json(say): Json<Say>) -> Result<Json<Value>, Fail> {
    if say.text.chars().count() > 600 {
        return Err(anyhow!("That line is too long to read at once").into());
    }
    let audio = app.voice(&say.text, &say.language).await?;
    Ok(Json(
        json!({"audio": BASE64_STANDARD.encode(&audio), "words": word_times(&say.text, &audio)}),
    ))
}

pub fn run(dir: &Path) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(serve(dir))
}

async fn serve(dir: &Path) -> Result<()> {
    let saved = dir.join("saved");
    std::fs::create_dir_all(&saved)?;
    let app = Arc::new(App {
        shelf: Shelf::open(dir)?,
        sarvam: Sarvam::new()?,
        saved,
        texts: Shared::default(),
        imports: Semaphore::new(2),
    });
    let routes = Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/api/library",
            get(own_books)
                .post(upload)
                .layer(DefaultBodyLimit::max(30 << 20)),
        )
        .route("/api/library/{id}", delete(remove))
        .route("/api/info", get(info))
        .route("/api/labels", get(labels))
        .route("/api/hear", post(hear))
        .route("/api/ask", post(ask))
        .route("/api/bring", post(bring))
        .route("/api/answer", post(answer))
        .route("/api/page/{id}", get(page))
        .route("/api/page/{id}/part/{part}", get(part))
        .route("/api/page/{id}/translate", get(translate))
        .route("/api/speak", post(speak))
        .layer(DefaultBodyLimit::max(5 << 20))
        .with_state(app);
    let port = std::env::var("PORT").unwrap_or_else(|_| "4100".to_owned());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    println!("http://localhost:{port}");
    axum::serve(listener, routes).await?;
    Ok(())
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
    fn refuses_long_requests() {
        let ask = |text: usize, card: usize, cards: usize| {
            let body = json!({"text": "अ".repeat(text), "language": "hi-IN", "screen": {"cards": vec!["x".repeat(card); cards]}});
            serde_json::from_value::<Ask>(body).unwrap().check().is_ok()
        };
        assert!(ask(600, 600, 12));
        assert!(!ask(601, 1, 1) && !ask(1, 601, 1) && !ask(1, 1, 13));
    }

    #[test]
    fn refuses_a_long_plan() {
        let bring = |scene: usize, words: usize, books: usize| {
            let plan = json!({"scene": "x".repeat(scene), "words": "x".repeat(words), "books": vec![("a", "b"); books]});
            let body =
                json!({"id": 1, "text": "x", "language": "hi-IN", "wanted": "scene", "plan": plan});
            serde_json::from_value::<Bring>(body)
                .unwrap()
                .check()
                .is_ok()
        };
        assert!(bring(600, 2400, 10));
        assert!(!bring(601, 1, 1) && !bring(1, 2401, 1) && !bring(1, 1, 11));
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
}
