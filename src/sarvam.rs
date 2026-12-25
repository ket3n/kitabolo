use anyhow::{Context, Result, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{Client, RequestBuilder, StatusCode, multipart};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::{sync::Semaphore, time::sleep};

const BASE: &str = "https://api.sarvam.ai";
const PATIENCE: u64 = 12;

#[derive(Debug)]
pub struct Busy;

impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Many people are reading right now. Try again in a minute.")
    }
}

impl std::error::Error for Busy {}

pub struct Sarvam {
    http: Client,
    key: Option<String>,
    chat: Semaphore,
    decide: Semaphore,
    listen: Semaphore,
    speak: Semaphore,
}

pub struct Heard {
    pub text: String,
    pub language: String,
}

impl Sarvam {
    pub fn new() -> Result<Self> {
        Ok(Self {
            http: Client::builder()
                .timeout(Duration::from_secs(40))
                .pool_idle_timeout(Duration::from_secs(300))
                .tcp_keepalive(Duration::from_secs(30))
                .build()?,
            key: std::env::var("SARVAM_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
            chat: Semaphore::new(10),
            decide: Semaphore::new(10),
            listen: Semaphore::new(10),
            speak: Semaphore::new(10),
        })
    }

    pub fn ready(&self) -> bool {
        self.key.is_some()
    }

    async fn send(&self, slots: &Semaphore, make: impl Fn() -> RequestBuilder) -> Result<Value> {
        let key = self
            .key
            .as_deref()
            .context("SARVAM_API_KEY is not set, so only saved scenes work")?;
        let started = Instant::now();
        for attempt in 0..5 {
            let slot = slots.acquire().await?;
            let reply = make().header("api-subscription-key", key).send().await?;
            let status = reply.status();
            if status.is_success() {
                return Ok(reply.json().await?);
            }
            if status != StatusCode::TOO_MANY_REQUESTS && status != StatusCode::SERVICE_UNAVAILABLE
            {
                let text = reply.text().await?;
                bail!(
                    "Sarvam {status}: {}",
                    text.chars().take(200).collect::<String>()
                );
            }
            let wait = reply
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(1 << attempt);
            drop(slot);
            if started.elapsed().as_secs() + wait > PATIENCE {
                break;
            }
            sleep(Duration::from_secs(wait)).await;
        }
        bail!(Busy)
    }

    pub async fn chat(&self, system: &str, user: &str, max: u32) -> Result<String> {
        let body = json!({
            "model": "sarvam-105b",
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "temperature": 0.2,
            "max_tokens": max,
            "reasoning_effort": null,
        });
        let url = format!("{BASE}/v1/chat/completions");
        let reply = self
            .send(&self.chat, || self.http.post(&url).json(&body))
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
            .send(&self.decide, || self.http.post(&url).json(&body))
            .await?;
        Ok(reply["answers"].take())
    }

    pub async fn encyclopedia(&self, query: &str) -> Result<Vec<String>> {
        let ask = [
            ("action", "query"),
            ("list", "search"),
            ("format", "json"),
            ("srlimit", "5"),
            ("srsearch", query),
        ];
        let reply: Value = self
            .http
            .get("https://en.wikipedia.org/w/api.php")
            .header("user-agent", "book-finder/0.1")
            .query(&ask)
            .timeout(Duration::from_secs(6))
            .send()
            .await?
            .json()
            .await?;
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
            "text": text, "target_language_code": language,
            "model": "bulbul:v4-flash", "speaker": speaker,
        });
        let url = format!("{BASE}/text-to-speech");
        let reply = self
            .send(&self.speak, || self.http.post(&url).json(&body))
            .await?;
        Ok(BASE64_STANDARD.decode(reply["audios"][0].as_str().context("no audio")?)?)
    }

    pub async fn listen(&self, audio: Vec<u8>, mime: &str, language: &str) -> Result<Heard> {
        let name = if mime.contains("wav") {
            "voice.wav"
        } else {
            "voice.webm"
        };
        let url = format!("{BASE}/speech-to-text");
        let mime = mime.split(';').next().unwrap_or("audio/webm").to_owned();
        multipart::Part::bytes(Vec::new()).mime_str(&mime)?;
        let reply = self
            .send(&self.listen, || {
                let part = multipart::Part::bytes(audio.clone())
                    .file_name(name)
                    .mime_str(&mime)
                    .expect("checked above");
                let form = multipart::Form::new()
                    .part("file", part)
                    .text("model", "saaras:v4")
                    .text("mode", "transcribe")
                    .text("language_code", language.to_owned());
                self.http.post(&url).multipart(form)
            })
            .await?;
        Ok(Heard {
            text: reply["transcript"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            language: reply["language_code"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        })
    }
}
