use crate::{
    import::html_text,
    limits::{Hold, Limits, Visitor},
    lock::Mutex,
    sources::LARGEST_REPLY,
    store::bounded,
    told::Refused,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Client, RequestBuilder, Response, StatusCode, multipart, redirect::Policy};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    fmt::Write,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};
use tokio::{sync::Semaphore, time::sleep};

const BASE: &str = "https://api.sarvam.ai";
const PATIENCE: u64 = 12;
const LONGEST_WAIT: Duration = Duration::from_secs(45);
const MINUTE: Duration = Duration::from_secs(60);
const DECIDE_LIMIT: Duration = Duration::from_millis(2500);
const LONGEST_LOOK: Duration = Duration::from_secs(150);
const GONE: &[StatusCode] = &[
    StatusCode::BAD_REQUEST,
    StatusCode::NOT_FOUND,
    StatusCode::GONE,
    StatusCode::UNPROCESSABLE_ENTITY,
];
const LOOK_AGAIN: Duration = Duration::from_millis(400);
/// Saaras takes no longer clips.
const LONGEST_CLIP: f64 = 30.0;
const NO_ANSWER: &str = "The reading service did not answer. Try again in a moment.";

const NOTE: &str = "A reader tells a reading app to write a note about the open book. Leave out the request itself, such as 'make a note', 'write down that' or the name of the app, and keep only what should be remembered. Keep the speaker's own words and language. Do not answer, explain or add anything.";

/// Rupees for reading one page or photo.
pub const SEE_PRICE: f64 = 0.5;

/// Rupees per token, character and second, from the Sarvam price list of December 2026.
mod price {
    pub const CHAT: (f64, f64) = (10.0 / 1e6, 25.0 / 1e6);
    pub const SECOND_CHAT: (f64, f64) = (35.0 / 1e6, 90.0 / 1e6);
    pub const EMBED: f64 = 2.0 / 1e6;
    pub const DECIDE_IN: f64 = 4.0 / 1e6;
    pub const SPEAK: f64 = 2.0 / 1e3;
    pub const LISTEN: f64 = 0.49 / 60.0;
    pub const DICTATE: f64 = 0.5 / 60.0;
}

#[derive(Debug)]
pub struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("I could not finish that just now. Try again in a moment.")
    }
}

impl std::error::Error for Busy {}

/// This model has no room for a request, but another one may.
#[derive(Debug)]
struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        Busy.fmt(f)
    }
}

impl std::error::Error for Full {}

/// What an answer is for. When requests run short, talking goes before the open page, and the open
/// page before one that the reader has not reached.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Need {
    #[default]
    Talk,
    Page,
    Ahead,
}

impl Need {
    fn share(self, most: usize) -> usize {
        match self {
            Self::Talk => most,
            Self::Page => most * 4 / 5,
            Self::Ahead => most * 2 / 5,
        }
    }

    fn patience(self) -> Duration {
        match self {
            Self::Talk => Duration::from_secs(PATIENCE),
            _ => LONGEST_WAIT,
        }
    }
}

/// Sarvam may have taken a page and lost the answer, so sending it again could cost twice.
#[derive(Debug)]
pub struct Unsure;

impl std::fmt::Display for Unsure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("This page could not be read. Try it again.")
    }
}

impl std::error::Error for Unsure {}

/// Sarvam no longer has this job.
#[derive(Debug)]
pub struct Gone;

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(NO_ANSWER)
    }
}

impl std::error::Error for Gone {}

#[derive(Clone)]
pub struct Sarvam {
    line: Arc<Line>,
    payer: Option<(Arc<Limits>, Visitor)>,
    need: Need,
    /// Gone once nobody waits for the answer any more.
    waiting: Option<Weak<()>>,
    second_first: bool,
}

struct Line {
    http: Client,
    key: Option<String>,
    chat: Model,
    second_chat: Model,
    decide: Room,
    embed: Room,
    hand_in: Room,
    see: Room,
    listen: Room,
    dictate: Room,
    speak: Room,
}

struct Model {
    id: &'static str,
    path: &'static str,
    without_thinking: Value,
    price: (f64, f64),
    room: Room,
}

/// Keeps the requests of the last minute under what Sarvam allows for a model.
struct Pace {
    most: usize,
    lately: Mutex<Lately>,
}

#[derive(Default)]
struct Lately {
    begun: VecDeque<Instant>,
    closed_until: Option<Instant>,
}

impl Pace {
    fn new(most: usize) -> Self {
        Self {
            most,
            lately: Mutex::default(),
        }
    }

    /// Counts one more request, or tells how long until there is room for it.
    fn take(&self, need: Need, now: Instant) -> Result<(), Duration> {
        let mut lately = self.lately.lock();
        if let Some(until) = lately.closed_until.filter(|&until| until > now) {
            return Err(until - now);
        }
        while lately.begun.front().is_some_and(|&t| t + MINUTE <= now) {
            lately.begun.pop_front();
        }
        let share = need.share(self.most);
        if let Some(over) = lately.begun.len().checked_sub(share) {
            return Err(lately.begun[over] + MINUTE - now);
        }
        lately.begun.push_back(now);
        Ok(())
    }

    fn close(&self, time: Duration) {
        self.lately.lock().closed_until = Some(Instant::now() + time);
    }
}

/// How many calls of one kind may run at once.
struct Room {
    name: &'static str,
    /// Whether every call that arrives costs money, so it is paid before and never repeated blindly.
    once: bool,
    slots: Semaphore,
    pace: Option<Pace>,
}

impl Room {
    fn new(name: &'static str, most: usize) -> Self {
        Self {
            name,
            once: false,
            slots: Semaphore::new(most),
            pace: None,
        }
    }

    fn paced(name: &'static str, most: usize, each_minute: usize) -> Self {
        Self {
            pace: Some(Pace::new(each_minute)),
            ..Self::new(name, most)
        }
    }
}

pub struct Heard {
    pub text: String,
    pub language: String,
    pub sure: f64,
}

/// Joins the blocks of all pages, without page numbers and without a title repeated on each page.
fn words_seen(seen: &Value) -> String {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut headers = HashSet::new();
    let mut goes_on = false;
    for page in list(&seen["documents"])
        .iter()
        .flat_map(|d| list(&d["pages"]))
    {
        let mut blocks = list(&page["blocks"]);
        blocks.sort_by_key(|b| b["reading_order"].as_u64());
        for block in blocks {
            let text = html_text(block["text"].as_str().unwrap_or_default());
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let tag = block["layout_tag"].as_str().unwrap_or_default();
            let extra = ["page-number", "folio", "footer", "image"].contains(&tag)
                || tag == "header" && !headers.insert(text.clone());
            if text.is_empty() || extra {
                continue;
            }
            let plain = tag == "paragraph";
            match out.last_mut().filter(|_| goes_on && plain) {
                Some(last) => _ = write!(last, " {text}"),
                None => out.push(text.clone()),
            }
            goes_on = plain && text.ends_with(|c: char| c.is_alphabetic() || c == ',' || c == '-');
        }
    }
    out.join("\n\n")
}

/// More tokens than a request can hold, because hardly any token is shorter than two bytes.
fn most_tokens(body: &Value) -> f64 {
    body.to_string().len() as f64 / 2.0
}

fn asked_to_wait(reply: &Response) -> Option<u64> {
    let wait = reply.headers().get("retry-after")?;
    wait.to_str().ok()?.parse().ok()
}

fn seconds_of(audio: &[u8]) -> f64 {
    let number = |at: usize| Some(u32::from_le_bytes(audio.get(at..at + 4)?.try_into().ok()?));
    // The rate and the size of a sample decide the length. The bytes for each second are only a note.
    let told = || number(24)?.checked_mul(number(32)? & 0xffff);
    let each_second = audio
        .strip_prefix(b"RIFF")
        .and_then(|_| told())
        .unwrap_or(4000);
    audio.len() as f64 / f64::from(each_second.clamp(4000, 192_000))
}

impl Sarvam {
    pub fn new() -> Result<Self> {
        let line = Line {
            // A redirect would carry the key to another address.
            http: Client::builder()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(40))
                .pool_idle_timeout(Duration::from_secs(300))
                .tcp_keepalive(Duration::from_secs(30))
                .build()?,
            #[cfg(test)]
            key: None,
            #[cfg(not(test))]
            key: std::env::var("SARVAM_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
            // Sarvam allows 60 and 50 a minute. A few are left for what it counts differently.
            chat: Model {
                id: "sarvam-105b",
                path: "/v1/chat/completions",
                without_thinking: Value::Null,
                price: price::CHAT,
                room: Room::paced("chat", 12, 56),
            },
            second_chat: Model {
                id: "gemma4",
                path: "/v2/chat/completions",
                without_thinking: "none".into(),
                price: price::SECOND_CHAT,
                room: Room::paced("second chat", 12, 46),
            },
            decide: Room::new("decide", 10),
            embed: Room::new("embed", 4),
            hand_in: Room {
                once: true,
                ..Room::new("hand in pages", 4)
            },
            see: Room::new("see", 8),
            listen: Room::new("listen", 10),
            dictate: Room::new("dictate", 4),
            speak: Room::new("speak", 10),
        };
        Ok(Self {
            line: Arc::new(line),
            payer: None,
            need: Need::Talk,
            waiting: None,
            second_first: false,
        })
    }

    pub fn paid_by(&self, limits: &Arc<Limits>, visitor: &Visitor) -> Self {
        Self {
            payer: Some((limits.clone(), visitor.clone())),
            ..self.clone()
        }
    }

    /// For work that is not begun once nobody holds `waiting` any more.
    pub fn needed_for(&self, need: Need, waiting: Weak<()>) -> Self {
        Self {
            need,
            waiting: Some(waiting),
            ..self.clone()
        }
    }

    /// Asks the second model first, for when the first one's answer was no good.
    pub fn second_opinion(&self) -> Self {
        Self {
            second_first: true,
            ..self.clone()
        }
    }

    fn set_aside(&self, rupees: f64, listening: bool) -> Result<Option<Hold>> {
        let payer = self.payer.as_ref();
        payer
            .map(|(limits, visitor)| limits.hold(visitor, listening, rupees))
            .transpose()
    }

    async fn send(
        &self,
        room: &Room,
        most: f64,
        cost: impl Fn(&Value) -> f64,
        make: impl Fn() -> RequestBuilder,
    ) -> Result<Value> {
        let listening = room.name == "listen";
        let key = self
            .line
            .key
            .as_deref()
            .context("SARVAM_API_KEY is not set, so nothing that needs a model works")?;
        let mut hold = if most > 0.0 {
            self.set_aside(most, listening)?
        } else {
            None
        };
        let started = Instant::now();
        let mut stalled = false;
        for attempt in 0..5 {
            let slot = room.slots.acquire().await?;
            let request = make().header("api-subscription-key", key);
            let on_its_way = |hold: &mut Option<Hold>, yes| {
                if let Some(hold) = hold {
                    hold.sent = yes;
                }
            };
            on_its_way(&mut hold, true);
            let reply = request.send().await;
            if !reply.as_ref().is_ok_and(|r| r.status().is_success()) {
                on_its_way(&mut hold, false);
            }
            let reply = match reply {
                Err(error) if room.once && !error.is_connect() => {
                    self.failed(room, started);
                    return Err(anyhow::Error::new(error.without_url()).context(Unsure));
                }
                Err(error) if !stalled => {
                    stalled = true;
                    self.maybe_paid(most, &error, listening);
                    let took = started.elapsed().as_millis();
                    eprintln!(
                        "Sarvam gave no answer in {took} ms, trying again: {}",
                        error.without_url()
                    );
                    // The first try is counted by now, so the second one has to fit as well.
                    drop(hold.take());
                    if most > 0.0 {
                        hold = self.set_aside(most, listening)?;
                    }
                    continue;
                }
                sent => sent
                    .inspect_err(|error| {
                        self.maybe_paid(most, error, listening);
                        self.failed(room, started);
                    })
                    .context(NO_ANSWER)?,
            };
            let status = reply.status();
            if let Some(pace) = &room.pace
                && (status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error())
            {
                let wait = asked_to_wait(&reply).unwrap_or(3).clamp(1, 20);
                eprintln!("Sarvam {status} for {}: closed for {wait} s", room.name);
                pace.close(Duration::from_secs(wait));
                self.failed(room, started);
                bail!(Full);
            }
            if status.is_success() {
                let reply = match reply.json().await {
                    Err(error) if room.once => {
                        return Err(anyhow::Error::new(error.without_url()).context(Unsure));
                    }
                    reply => reply?,
                };
                if let Some((limits, visitor)) = &self.payer {
                    let rupees = cost(&reply);
                    match hold {
                        Some(hold) => hold.settle(rupees),
                        None if !room.once => limits.spend(visitor, rupees, listening),
                        None => {}
                    }
                    limits
                        .usage
                        .note(room.name, started.elapsed(), rupees, true);
                }
                return Ok(reply);
            }
            if status != StatusCode::TOO_MANY_REQUESTS && status != StatusCode::SERVICE_UNAVAILABLE
            {
                eprintln!("Sarvam {status} for {}", room.name);
                self.failed(room, started);
                if room.once && status.is_server_error() {
                    bail!(Unsure);
                }
                if GONE.contains(&status) {
                    bail!(Gone);
                }
                bail!(NO_ANSWER);
            }
            let wait = asked_to_wait(&reply).unwrap_or(1 << attempt);
            drop(slot);
            if started.elapsed().as_secs() + wait > PATIENCE {
                break;
            }
            eprintln!("Sarvam {status}: waiting {wait} s");
            sleep(Duration::from_secs(wait)).await;
        }
        self.failed(room, started);
        bail!(Busy)
    }

    /// Counts a call that was sent but never answered, because Sarvam may have charged for it.
    fn maybe_paid(&self, most: f64, error: &reqwest::Error, listening: bool) {
        if let Some((limits, visitor)) = &self.payer
            && error.is_timeout()
            && !error.is_connect()
        {
            limits.spend(visitor, most, listening);
        }
    }

    fn failed(&self, room: &Room, started: Instant) {
        if let Some((limits, _)) = &self.payer {
            limits.usage.note(room.name, started.elapsed(), 0.0, false);
        }
    }

    pub async fn chat(&self, system: &str, user: &str, max: u32) -> Result<String> {
        let messages =
            json!([{"role": "system", "content": system}, {"role": "user", "content": user}]);
        self.complete(messages, 0.2, max).await
    }

    /// Like `chat`, with worked examples that the model should follow.
    pub async fn follow(
        &self,
        system: &str,
        shots: &[(&str, &str)],
        user: &str,
        max: u32,
    ) -> Result<String> {
        let mut messages = vec![json!({"role": "system", "content": system})];
        for (ask, reply) in shots {
            messages.push(json!({"role": "user", "content": ask}));
            messages.push(json!({"role": "assistant", "content": reply}));
        }
        messages.push(json!({"role": "user", "content": user}));
        self.complete(messages.into(), 0.0, max).await
    }

    /// The first model with room for one more request. Waits for one if both are full.
    async fn model(&self, since: Instant) -> Result<&Model> {
        let Line {
            chat, second_chat, ..
        } = &*self.line;
        let models = if self.second_first {
            [second_chat, chat]
        } else {
            [chat, second_chat]
        };
        // Pages ahead can wait, so they do not use up the second model.
        let models = &models[..if self.need == Need::Ahead { 1 } else { 2 }];
        loop {
            let left = |waiting: &Weak<()>| waiting.strong_count() == 0;
            ensure!(!self.waiting.as_ref().is_some_and(left), Busy);
            ensure!(since.elapsed() < self.need.patience(), Busy);
            let mut soonest = MINUTE;
            for model in models {
                let pace = model.room.pace.as_ref().context("no pace")?;
                match pace.take(self.need, Instant::now()) {
                    Ok(()) => return Ok(model),
                    Err(wait) => soonest = soonest.min(wait),
                }
            }
            ensure!(since.elapsed() + soonest < self.need.patience(), Busy);
            sleep(soonest.min(LOOK_AGAIN)).await;
        }
    }

    async fn complete(&self, messages: Value, temperature: f32, max: u32) -> Result<String> {
        let since = Instant::now();
        loop {
            let model = self.model(since).await?;
            match self.ask(model, &messages, temperature, max).await {
                Err(error) if error.is::<Full>() => {}
                reply => return reply,
            }
        }
    }

    async fn ask(
        &self,
        model: &Model,
        messages: &Value,
        temperature: f32,
        max: u32,
    ) -> Result<String> {
        let body = json!({
            "model": model.id,
            "messages": messages,
            "temperature": temperature,
            "max_tokens": max,
            "reasoning_effort": model.without_thinking,
        });
        let url = format!("{BASE}{}", model.path);
        let limit = Duration::from_millis(3000 + u64::from(max) * 15);
        let (price_in, price_out) = model.price;
        let most = most_tokens(&body) * price_in + f64::from(max) * price_out;
        let reply = self
            .send(
                &model.room,
                most,
                |r| {
                    let tokens = |kind: &str| r["usage"][kind].as_f64().unwrap_or_default();
                    tokens("prompt_tokens") * price_in + tokens("completion_tokens") * price_out
                },
                || self.line.http.post(&url).json(&body).timeout(limit),
            )
            .await?;
        let text = reply["choices"][0]["message"]["content"]
            .as_str()
            .context("empty reply")?;
        Ok(text.trim().to_owned())
    }

    pub async fn decide(&self, state: &Value, questions: &Value) -> Result<Value> {
        let body = json!({"model": "sarvam-prism", "state": state, "questions": questions});
        let url = format!("{BASE}/v2/systemone");
        let mut reply = self
            .send(
                &self.line.decide,
                most_tokens(&body) * price::DECIDE_IN,
                |r| r["usage"]["input_tokens"].as_f64().unwrap_or_default() * price::DECIDE_IN,
                || self.line.http.post(&url).json(&body).timeout(DECIDE_LIMIT),
            )
            .await?;
        Ok(reply["answers"].take())
    }

    /// Turns each text into numbers that stand for its meaning.
    pub async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let body = json!({"model": "embeddinggemma-2", "input": texts});
        let url = format!("{BASE}/v2/embeddings");
        let limit = Duration::from_secs(if texts.len() > 1 { 30 } else { 2 });
        let reply = self
            .send(
                &self.line.embed,
                most_tokens(&body) * price::EMBED,
                |r| r["usage"]["total_tokens"].as_f64().unwrap_or_default() * price::EMBED,
                || self.line.http.post(&url).json(&body).timeout(limit),
            )
            .await?;
        let vectors: Vec<Vec<f32>> = reply["data"]
            .as_array()
            .context("no meaning came back")?
            .iter()
            .map(|d| serde_json::from_value(d["embedding"].clone()))
            .collect::<Result<_, _>>()?;
        ensure!(vectors.len() == texts.len(), "some meanings are missing");
        Ok(vectors)
    }

    /// Reads the words in a photo.
    pub async fn see(&self, name: &str, mime: &str, file: &[u8]) -> Result<Option<String>> {
        let job = self.hand_in(name, mime, file).await?;
        self.collect(&job).await
    }

    /// Sends one page to be read and returns the number of the job. The page is paid for here.
    pub async fn hand_in(&self, name: &str, mime: &str, file: &[u8]) -> Result<String> {
        multipart::Part::bytes(Vec::new()).mime_str(mime)?;
        let hold = self.set_aside(SEE_PRICE, false)?;
        let pay = |rupees| {
            if let Some((limits, visitor)) = &self.payer {
                limits.spend(visitor, rupees, false);
            }
        };
        pay(SEE_PRICE);
        drop(hold);
        let job = self
            .send(
                &self.line.hand_in,
                0.0,
                |_| SEE_PRICE,
                || {
                    let part = multipart::Part::bytes(file.to_vec())
                        .file_name(name.to_owned())
                        .mime_str(mime)
                        .expect("checked above");
                    let form = multipart::Form::new()
                        .part("file", part)
                        .text("model", "sarvam-vision-v1")
                        .text("output_format", "md");
                    let url = format!("{BASE}/doc-ai/v1/job/parse");
                    self.line.http.post(url).multipart(form)
                },
            )
            .await
            .inspect_err(|error| {
                if !error.is::<Unsure>() {
                    pay(-SEE_PRICE);
                }
            })?;
        Ok(job["job_id"].as_str().context(Unsure)?.to_owned())
    }

    /// Waits for a page that was sent before. None if Sarvam could not read it.
    pub async fn collect(&self, id: &str) -> Result<Option<String>> {
        let http = &self.line.http;
        let jobs = format!("{BASE}/doc-ai/v1/job");
        let started = Instant::now();
        loop {
            sleep(LOOK_AGAIN).await;
            let state = self
                .send(
                    &self.line.see,
                    0.0,
                    |_| 0.0,
                    || http.get(format!("{jobs}/{id}/status")),
                )
                .await?;
            match state["status"].as_str() {
                Some("completed" | "partially_completed") => break,
                Some("failed" | "rejected") => return Ok(None),
                _ => ensure!(started.elapsed() < LONGEST_LOOK, NO_ANSWER),
            }
        }
        let seen = self
            .send(
                &self.line.see,
                0.0,
                |_| 0.0,
                || http.get(format!("{jobs}/{id}/results")),
            )
            .await?;
        let pages = seen["documents"][0]["pages"].as_array();
        let read = pages.is_some_and(|p| !p.is_empty())
            && seen["usage"]["pages_succeeded"].as_u64() != Some(0);
        Ok(read.then(|| words_seen(&seen)))
    }

    pub async fn encyclopedia(&self, query: &str) -> Result<Vec<String>> {
        let ask = [
            ("action", "query"),
            ("list", "search"),
            ("format", "json"),
            ("srlimit", "5"),
            ("srsearch", query),
        ];
        let reply = self
            .line
            .http
            .get("https://en.wikipedia.org/w/api.php")
            .header("user-agent", "book-finder/0.1")
            .query(&ask)
            .timeout(Duration::from_secs(6))
            .send()
            .await?;
        let reply: Value = serde_json::from_slice(&bounded(reply, LARGEST_REPLY).await?)?;
        let hits = reply["query"]["search"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        Ok(hits
            .iter()
            .map(|h| {
                let about = h["snippet"]
                    .as_str()
                    .unwrap_or_default()
                    .replace("<span class=\"searchmatch\">", "")
                    .replace("</span>", "");
                format!("{}: {about}", h["title"].as_str().unwrap_or_default())
            })
            .collect())
    }

    pub async fn speak(&self, text: &str, language: &str, speaker: &str) -> Result<Vec<u8>> {
        let body = json!({
            "text": text, "target_language_code": to_sarvam(language),
            "model": "bulbul:v4-flash", "speaker": speaker,
        });
        let url = format!("{BASE}/text-to-speech");
        let letters = text.chars().count();
        let limit = Duration::from_millis(5000 + letters as u64 * 10);
        let reply = self
            .send(
                &self.line.speak,
                letters as f64 * price::SPEAK,
                |_| letters as f64 * price::SPEAK,
                || self.line.http.post(&url).json(&body).timeout(limit),
            )
            .await?;
        Ok(BASE64_STANDARD.decode(reply["audios"][0].as_str().context("no audio")?)?)
    }

    pub async fn listen(
        &self,
        audio: Vec<u8>,
        mime: &str,
        language: &str,
        terms: Option<&str>,
    ) -> Result<Heard> {
        let name = if mime.contains("wav") {
            "voice.wav"
        } else {
            "voice.webm"
        };
        let seconds = seconds_of(&audio);
        // Only a WAV tells its length. For other kinds this is a guess, and Saaras refuses long ones.
        ensure!(
            seconds <= LONGEST_CLIP || !audio.starts_with(b"RIFF"),
            Refused("That was too long. Say it in a few sentences.".to_owned())
        );
        let seconds = seconds.min(LONGEST_CLIP);
        let limit = Duration::from_secs_f64((5.0 + seconds / 3.0).min(40.0));
        let url = format!("{BASE}/speech-to-text");
        let mime = mime.split(';').next().unwrap_or("audio/webm").to_owned();
        multipart::Part::bytes(Vec::new()).mime_str(&mime)?;
        let reply = self
            .send(
                &self.line.listen,
                seconds * price::LISTEN,
                |_| seconds * price::LISTEN,
                || {
                    let part = multipart::Part::bytes(audio.clone())
                        .file_name(name)
                        .mime_str(&mime)
                        .expect("checked above");
                    let mut form = multipart::Form::new()
                        .part("file", part)
                        .text("model", "saaras:v4")
                        .text("mode", "transcribe")
                        .text("language_code", to_sarvam(language).to_owned());
                    if let Some(terms) = terms {
                        form = form.text("keyterms", terms.to_owned());
                    }
                    self.line.http.post(&url).multipart(form).timeout(limit)
                },
            )
            .await?;
        Ok(Heard {
            text: reply["transcript"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            language: from_sarvam(reply["language_code"].as_str().unwrap_or_default()).to_owned(),
            sure: reply["language_probability"].as_f64().unwrap_or(0.0),
        })
    }

    /// What the reader wants written down, without fillers and without the request around it. None
    /// when Dictate could only say what it heard, which it does not charge for.
    pub async fn dictate(&self, audio: Vec<u8>, title: &str) -> Result<Option<String>> {
        ensure!(
            audio.starts_with(b"RIFF"),
            Refused("I could not hear that. Try again.".to_owned())
        );
        ensure!(
            seconds_of(&audio) <= LONGEST_CLIP,
            Refused("That was too long. Say it in a few sentences.".to_owned())
        );
        let most = seconds_of(&audio) * price::DICTATE;
        let style = json!({"preset": "clean", "rules": NOTE}).to_string();
        let context = json!({"text": format!("The open book: {title}")}).to_string();
        let whole = |reply: &Value| reply["degraded"].is_null();
        let reply = self
            .send(
                &self.line.dictate,
                most,
                |reply| if whole(reply) { most } else { 0.0 },
                || {
                    let part = multipart::Part::bytes(audio.clone())
                        .file_name("note.wav")
                        .mime_str("audio/wav")
                        .expect("a known kind");
                    let form = multipart::Form::new()
                        .part("file", part)
                        .text("language_code", "auto")
                        .text("style", style.clone())
                        .text("context", context.clone());
                    let call = self.line.http.post(format!("{BASE}/v2/dictate"));
                    call.multipart(form).timeout(Duration::from_secs(15))
                },
            )
            .await?;
        let text = reply["text"].as_str().unwrap_or_default().trim();
        Ok((whole(&reply) && !text.is_empty()).then(|| text.to_owned()))
    }
}

const ODIA: (&str, &str) = ("or-IN", "od-IN");

/// Sarvam's speech calls name Odia "od-IN". Browsers and Wikipedia know only the standard "or".
fn to_sarvam(code: &str) -> &str {
    if code == ODIA.0 { ODIA.1 } else { code }
}

fn from_sarvam(code: &str) -> &str {
    if code == ODIA.1 { ODIA.0 } else { code }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_odia_as_each_side_expects() {
        assert_eq!(
            (to_sarvam("or-IN"), from_sarvam("od-IN")),
            ("od-IN", "or-IN")
        );
        assert_eq!(
            (to_sarvam("ml-IN"), from_sarvam("ml-IN")),
            ("ml-IN", "ml-IN")
        );
    }

    #[test]
    fn keeps_room_for_talking_when_requests_run_short() {
        let (pace, now) = (Pace::new(10), Instant::now());
        let taken = |need, now| (0..20).take_while(|_| pace.take(need, now).is_ok()).count();
        assert_eq!(taken(Need::Ahead, now), 4);
        assert_eq!(taken(Need::Page, now), 4);
        assert_eq!(taken(Need::Talk, now), 2);
        assert_eq!(pace.take(Need::Talk, now), Err(MINUTE));
        let later = now + MINUTE;
        assert_eq!(taken(Need::Talk, later), 10);
        pace.close(Duration::from_secs(5));
        assert!(pace.take(Need::Talk, later + MINUTE).is_ok());
        assert!(pace.take(Need::Talk, now).is_err());
    }

    #[tokio::test]
    async fn gives_up_in_time_although_a_model_has_room() {
        let sarvam = Sarvam::new().unwrap();
        let long_ago = Instant::now() - Duration::from_secs(PATIENCE);
        assert!(sarvam.model(long_ago).await.is_err());
    }

    #[tokio::test]
    async fn does_not_begin_what_nobody_waits_for() {
        let here = Arc::new(());
        let sarvam = Sarvam::new().unwrap();
        let asked = sarvam.needed_for(Need::Page, Arc::downgrade(&here));
        assert!(asked.model(Instant::now()).await.is_ok());
        drop(here);
        assert!(asked.model(Instant::now()).await.is_err());
    }

    #[tokio::test]
    async fn refuses_a_clip_that_is_too_long() {
        let mut clip = b"RIFF".to_vec();
        clip.resize(31 * 32_000, 0);
        clip[24..28].copy_from_slice(&16_000_u32.to_le_bytes());
        clip[28..32].copy_from_slice(&192_000_u32.to_le_bytes());
        clip[32] = 2;
        let sarvam = Sarvam::new().unwrap();
        let heard = sarvam.listen(clip, "audio/wav", "hi-IN", None).await;
        assert!(heard.is_err_and(|e| e.is::<Refused>()));
    }

    #[tokio::test]
    async fn asks_again_when_a_connection_hangs() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        tokio::spawn(async move {
            let (_silent, _) = server.accept().await.unwrap();
            let (mut works, _) = server.accept().await.unwrap();
            let _ = works.read(&mut [0; 1024]).await;
            let reply = b"HTTP/1.1 200 OK\r\ncontent-length: 11\r\n\r\n{\"ok\":true}";
            works.write_all(reply).await.unwrap();
        });
        let mut sarvam = Sarvam::new().unwrap();
        Arc::get_mut(&mut sarvam.line).unwrap().key = Some("test".into());
        let ask = || {
            sarvam
                .line
                .http
                .get(&url)
                .timeout(Duration::from_millis(200))
        };
        let reply = sarvam.send(&sarvam.line.decide, 0.0, |_| 0.0, ask).await;
        assert_eq!(reply.unwrap()["ok"], true);
    }

    #[test]
    fn charges_by_the_length_of_the_sound() {
        let mut wav = vec![0u8; 64_000];
        wav[..4].copy_from_slice(b"RIFF");
        wav[24..28].copy_from_slice(&16_000u32.to_le_bytes());
        wav[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
        wav[32] = 2;
        assert_eq!(seconds_of(&wav), 2.0);
        wav[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(seconds_of(&wav) > 0.3);
        assert_eq!(seconds_of(&[1; 8000]), 2.0);
        assert_eq!(seconds_of(&[]), 0.0);
    }

    #[test]
    fn joins_what_was_seen_on_two_pages() {
        let block = |order: u32, tag: &str, text: &str| json!({"reading_order": order, "layout_tag": tag, "text": text});
        let seen = json!({"documents": [{"pages": [
            {"blocks": [block(2, "paragraph", "वह नाव\nमें बैठा और"), block(1, "header", "नीली नाव"), block(3, "page-number", "4")]},
            {"blocks": [block(1, "header", "नीली नाव"), block(2, "paragraph", "चला गया।"), block(3, "paragraph", "अगली सुबह हुई।")]},
        ]}]});
        assert_eq!(
            words_seen(&seen),
            "नीली नाव\n\nवह नाव में बैठा और चला गया।\n\nअगली सुबह हुई।"
        );
        assert_eq!(words_seen(&Value::Null), "");
    }
}
