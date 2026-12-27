use crate::{
    desk::{LANGUAGES, minutes},
    import::html_text,
    sarvam::Sarvam,
    store::bounded,
};
use anyhow::{Context, Result, ensure};
use futures::future::join_all;
use reqwest::{StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

const TOPIC: &str = "A reader wants something to read, such as an article, a story, a poem, a guide or facts. Output exactly four lines:
OWN: 1 to 4 search words in {language}, in its own script: the topic, the title or the writer, never words such as read, article or find
ENGLISH: the same search words in English
SITES: the one or two best sites for it, from: wikipedia for facts and people, wikisource for stories, poems and old books, wikibooks for how to do or make something, wikivoyage for places to visit, storyweaver only for children's stories
WANT: what the reader wants, in one plain English sentence";
const EXAMPLE: (&str, &str) = (
    "I want to read something about whales",
    "OWN: whales\nENGLISH: whales\nSITES: wikipedia\nWANT: The reader wants to read about whales.",
);
const CHOOSE: &str = "A reader wants something to read. Below are numbered search results, each with its site, language, title and a few words. Choose up to 5 they would enjoy reading for this request, best first. The app translates every page, so prefer the fullest and clearest one, which is often English. But for a story, poem or book first written in an Indian language, choose the original. Put the main page on the topic itself first, not something else with the same name. Prefer the text itself over lists, indexes, and pages about something else. Never choose shops, videos or pages that do not match. For each, output one line in exactly this form:
number: title in {language} | one sentence in {language} under 16 words on what that same result is about
The title is only that result's own title, translated. If nothing fits, output 0.";
const CHOICE: (&str, &str) = (
    "Reader: something about whales\nIn English: The reader wants to read about whales.\nTheir language: English\n\n1. [shop.example, en-IN] Whale toys: Buy soft toys online\n2. [Wikipedia, en-IN] Blue whale: The largest animal known ever to have lived\n3. [Wikisource, en-IN] The Whale Fishery/Chapter 2: On the hunting of whales in 1820",
    "2: Blue whale | The largest animal that ever lived, and how it feeds and travels.\n3: The Whale Fishery, chapter 2 | How sailors hunted whales two hundred years ago.",
);
const ASKS: &str =
    "Does the reader ask for an article, news or facts, and not for a story, a poem or a book?";
const FITS: &str = "about what `wish` asks for, and suitable for a reader of any age, so not made to sell or promote drugs, gambling, adult content or anything else?";
const AGENT: &str = "reading-app/0.1";
const EXA: &str = "https://api.exa.ai/search";
const STORYWEAVER: &str = "https://storyweaver.org.in";
const WEB_SEARCH: &str = "http://127.0.0.1:29483";
const WAIT: Duration = Duration::from_secs(5);
const BUSY: Duration = Duration::from_millis(1200);
const FEWEST_WORDS: u64 = 120;
/// Of 100 words these sites count, about this many are text, and the rest are references and tables.
const TO_READ: u64 = 65;
const FEWEST_LETTERS: usize = 400;
/// A Wikisource page with a larger share of its letters in links only leads to other pages. Recipes link most of what goes into them.
const MOST_LINKED: f64 = 1.0 / 3.0;
const CHECKING: Duration = Duration::from_secs(4);
const MOST_SHOWN: usize = 5;
pub const LARGEST_REPLY: usize = 16 << 20;
const MOST_REMEMBERED: usize = 200;
const STILL_FRESH: Duration = Duration::from_secs(600);

/// Sites whose text may be shared freely, so it can be read inside the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Site {
    Wikipedia,
    Wikisource,
    Wikibooks,
    Wikivoyage,
}

impl Site {
    pub fn name(self) -> &'static str {
        match self {
            Site::Wikipedia => "Wikipedia",
            Site::Wikisource => "Wikisource",
            Site::Wikibooks => "Wikibooks",
            Site::Wikivoyage => "Wikivoyage",
        }
    }

    fn host(self, language: &str) -> String {
        let short = language.split('-').next().unwrap_or("en");
        format!("{short}.{}.org", self.name().to_lowercase())
    }
}

/// Something found to read. Without a site it is a page elsewhere, which is only linked to.
#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    pub title: String,
    pub name: String,
    pub about: String,
    pub from: String,
    pub url: String,
    pub language: String,
    pub site: Option<Site>,
    pub minutes: Option<u64>,
}

/// What the reader has been shown for a request, which must not come again.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub pages: Vec<u32>,
    pub titles: Vec<String>,
    pub urls: Vec<String>,
}

impl Seen {
    pub fn title(&self, title: &str) -> bool {
        self.titles.iter().any(|s| s.eq_ignore_ascii_case(title))
    }

    pub fn added(&self, first: u32) -> bool {
        self.pages
            .iter()
            .any(|&id| (first..first + crate::shelf::ROOM).contains(&id))
    }

    fn has(&self, piece: &Piece) -> bool {
        self.urls.contains(&piece.url) || self.title(&piece.title) || self.title(&piece.name)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Article {
    pub title: String,
    pub from: String,
    pub url: String,
    pub language: String,
    pub text: String,
}

#[derive(Clone)]
pub struct Sources {
    http: reqwest::Client,
    /// For the search that takes a key, which a redirect would carry to another address.
    keyed: reqwest::Client,
    web: String,
    exa: Option<String>,
    recent: Arc<Mutex<HashMap<String, (Instant, Value)>>>,
}

pub fn link(site: Site, language: &str, title: &str) -> String {
    let mut url = reqwest::Url::parse(&format!("https://{}/", site.host(language)))
        .expect("the host is one of ours");
    url.set_path(&format!("wiki/{}", title.replace(' ', "_")));
    url.into()
}

fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    format!("{}…", line.chars().take(most).collect::<String>())
}

impl Sources {
    pub fn new() -> Result<Self> {
        // The open sites allow more searches to an app that says how to reach its owner.
        let agent = match std::env::var("KITABOLO_CONTACT") {
            Ok(contact) => format!("{AGENT} ({contact})"),
            Err(_) => AGENT.to_owned(),
        };
        Ok(Self {
            keyed: reqwest::Client::builder()
                .redirect(Policy::none())
                .build()?,
            http: reqwest::Client::builder()
                .user_agent(agent)
                .timeout(Duration::from_secs(12))
                .build()?,
            web: std::env::var("KITABOLO_WEB_SEARCH").unwrap_or_else(|_| WEB_SEARCH.to_owned()),
            exa: std::env::var("EXA_API_KEY")
                .ok()
                .filter(|k| !k.trim().is_empty()),
            recent: Arc::default(),
        })
    }

    async fn ask(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        let ask = || async {
            let sent = self.http.get(url).query(query).timeout(WAIT).send().await;
            sent.map_err(reqwest::Error::without_url)
        };
        let mut sent = ask().await?;
        if sent.status() == StatusCode::TOO_MANY_REQUESTS {
            sleep(BUSY).await;
            sent = ask().await?;
        }
        let sent = sent
            .error_for_status()
            .map_err(reqwest::Error::without_url)?;
        let reply: Value = serde_json::from_slice(&bounded(sent, LARGEST_REPLY).await?)?;
        // The open sites also report trouble inside a reply that looks successful.
        let trouble = reply["error"]["code"].as_str();
        ensure!(trouble.is_none(), "{}", trouble.unwrap_or_default());
        Ok(reply)
    }

    /// Remembers recent searches, because the open sites turn away an app that repeats itself.
    async fn search(&self, url: &str, query: &[(&str, &str)]) -> Result<Value> {
        let name = format!("{url} {query:?}");
        if let Some((at, known)) = self.recent.lock().unwrap().get(&name)
            && at.elapsed() < STILL_FRESH
        {
            return Ok(known.clone());
        }
        let reply = self.ask(url, query).await?;
        let lists = [&reply["query"]["search"], &reply["results"], &reply["data"]];
        if lists.iter().all(|l| l.as_array().is_none_or(Vec::is_empty)) {
            return Ok(reply);
        }
        let mut recent = self.recent.lock().unwrap();
        if recent.len() >= MOST_REMEMBERED {
            recent.clear();
        }
        recent.insert(name, (Instant::now(), reply.clone()));
        Ok(reply)
    }

    async fn open_site(
        &self,
        site: Site,
        language: &str,
        words: &str,
        most: u32,
    ) -> Result<Vec<Piece>> {
        let url = format!("https://{}/w/api.php", site.host(language));
        let any = words.split_whitespace().collect::<Vec<_>>().join(" OR ");
        // The two lists differ a little each time, so the one that is only checked is longer.
        let (twice, most) = ((most * 2).to_string(), most.to_string());
        let mut hits = Vec::new();
        // These sites want every word on the page, so an extra name can leave nothing.
        for words in [words, &any] {
            let query = [
                ("action", "query"),
                ("list", "search"),
                ("format", "json"),
                ("srlimit", &most),
                ("srnamespace", "0"),
                ("srsearch", words),
                // The same search as a list of pages, because only pages say that they are lists of names.
                ("generator", "search"),
                ("gsrlimit", &twice),
                ("gsrnamespace", "0"),
                ("gsrsearch", words),
                ("prop", "pageprops"),
                ("ppprop", "disambiguation"),
            ];
            let mut reply = self.search(&url, &query).await?;
            let names = lists_of_names(&reply);
            if let Value::Array(found) = reply["query"]["search"].take() {
                hits = found;
                hits.retain(|h| !names.contains(&h["title"]));
            }
            if !hits.is_empty() || !any.contains(' ') {
                break;
            }
        }
        Ok(hits
            .iter()
            .filter(|h| h["wordcount"].as_u64().unwrap_or(0) >= FEWEST_WORDS)
            .filter_map(|h| {
                let title = h["title"].as_str()?.to_owned();
                Some(Piece {
                    about: short(&html_text(h["snippet"].as_str()?), 160),
                    from: site.name().to_owned(),
                    url: link(site, language, &title),
                    language: language.to_owned(),
                    site: Some(site),
                    minutes: h["wordcount"]
                        .as_u64()
                        .map(|words| minutes(words * TO_READ / 100)),
                    name: title.clone(),
                    title,
                })
            })
            .collect())
    }

    /// Exa when there is a key for it, and otherwise, or when it fails, RustXNG if that is running.
    async fn web(&self, words: &str) -> Result<Vec<Piece>> {
        if let Some(key) = &self.exa {
            match self.exa(key, words).await {
                Ok(found) if !found.is_empty() => return Ok(found),
                Ok(_) => {}
                Err(error) => eprintln!("Exa gave nothing: {error:#}"),
            }
        }
        let query = [
            ("q", words),
            ("format", "json"),
            ("max_results", "8"),
            ("language", "en"),
        ];
        let reply = self.search(&format!("{}/search", self.web), &query).await?;
        Ok(websites(&reply["results"], |r| {
            r["content"].as_str().unwrap_or_default().to_owned()
        }))
    }

    async fn exa(&self, key: &str, words: &str) -> Result<Vec<Piece>> {
        let ask = json!({
            "query": words, "type": "lite", "numResults": 8, "contents": {"highlights": true},
        });
        let sent = self
            .keyed
            .post(EXA)
            .header("x-api-key", key)
            .json(&ask)
            .timeout(WAIT)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(reqwest::Error::without_url)?;
        let reply: Value = serde_json::from_slice(&bounded(sent, LARGEST_REPLY).await?)?;
        Ok(websites(&reply["results"], |r| {
            r["highlights"][0].as_str().unwrap_or_default().to_owned()
        }))
    }

    /// Children's stories, which are free to share but open only on their own site.
    async fn storyweaver(&self, words: &str, name: &str) -> Result<Vec<Piece>> {
        let query = [("query", words), ("languages[]", name), ("per_page", "4")];
        let url = format!("{STORYWEAVER}/api/v1/books-search");
        let reply = self.search(&url, &query).await?;
        let stories = reply["data"].as_array().cloned().unwrap_or_default();
        Ok(stories
            .iter()
            .filter_map(|s| {
                let title = short(s["title"].as_str()?, 120);
                Some(Piece {
                    name: title.clone(),
                    title,
                    about: short(s["description"].as_str().unwrap_or_default(), 160),
                    from: "StoryWeaver".to_owned(),
                    url: format!("{STORYWEAVER}/stories/{}", s["slug"].as_str()?),
                    language: name.to_owned(),
                    site: None,
                    minutes: None,
                })
            })
            .collect())
    }

    /// Searches every source at once. A source that is slow or missing is left out.
    pub async fn look(
        &self,
        sarvam: &Sarvam,
        request: &str,
        language: &str,
        name: &str,
        seen: &Seen,
    ) -> Result<Vec<Piece>> {
        let system = TOPIC.replace("{language}", name);
        let mut reply = sarvam.follow(&system, &[EXAMPLE], request, 120).await?;
        if !reply.contains("ENGLISH:") {
            reply = sarvam.chat(&system, request, 120).await?;
        }
        let line = |start: &str| {
            reply
                .lines()
                .find_map(|l| l.trim().strip_prefix(start))
                .map(|l| l.trim().to_owned())
                .unwrap_or_default()
        };
        let (mut own, mut english, want) = (line("OWN:"), line("ENGLISH:"), line("WANT:"));
        if own.is_empty() {
            own = short(request, 80);
        }
        if english.is_empty() {
            english = own.clone();
        }
        let named = line("SITES:").to_lowercase();
        let mut sites: Vec<Site> = [
            Site::Wikisource,
            Site::Wikibooks,
            Site::Wikivoyage,
            Site::Wikipedia,
        ]
        .into_iter()
        .filter(|s| named.contains(&s.name().to_lowercase()))
        .take(2)
        .collect();
        if sites.is_empty() {
            sites.push(Site::Wikipedia);
        }
        let mut places: Vec<_> = sites.iter().map(|&s| (s, "en-IN", &english)).collect();
        if language != "en-IN" {
            let own_site = |s: &&Site| [Site::Wikipedia, Site::Wikisource].contains(s);
            places.extend(sites.iter().filter(own_site).map(|&s| (s, language, &own)));
        }
        let first = seen.urls.is_empty() && seen.titles.is_empty();
        let most = if first { 6 } else { 20 };
        let open = join_all(
            places
                .into_iter()
                .filter(|p| !p.2.is_empty())
                .map(|(site, language, words)| self.open_site(site, language, words, most)),
        );
        let children = async {
            if named.contains("storyweaver") {
                self.storyweaver(&own, name).await
            } else {
                Ok(Vec::new())
            }
        };
        let (open, web, children) = tokio::join!(open, self.web(&english), children);
        let mut found = Vec::new();
        let mut silent = false;
        for reply in open.into_iter().chain([children]) {
            match reply {
                Ok(pieces) => found.extend(pieces),
                Err(error) => {
                    silent = true;
                    eprintln!("A source gave nothing: {error}");
                }
            }
        }
        // The web search is an extra that many installations do not run.
        let extra = web.inspect_err(|error| eprintln!("The web search gave nothing: {error}"));
        found.extend(extra.unwrap_or_default());
        found.retain(|p: &Piece| !seen.has(p));
        if found.is_empty() {
            ensure!(!silent, "The reading sites did not answer. Try again.");
            return Ok(found);
        }
        let list: String = found
            .iter()
            .enumerate()
            .map(|(n, p)| {
                format!(
                    "{}. [{}, {}] {}: {}\n",
                    n + 1,
                    p.from,
                    p.language,
                    p.title,
                    p.about
                )
            })
            .collect();
        let ask =
            format!("Reader: {request}\nIn English: {want}\nTheir language: {name}\n\n{list}");
        let reply = sarvam
            .follow(&CHOOSE.replace("{language}", name), &[CHOICE], &ask, 400)
            .await?;
        let mut pieces = chosen(&reply, &found);
        pieces.retain(|p| !seen.has(p));
        let (readable, fitting) = tokio::join!(
            join_all(pieces.iter().map(|p| self.readable(p))),
            fitting(sarvam, &want, &pieces)
        );
        let mut kept = readable.into_iter().zip(fitting).map(|(a, b)| a && b);
        pieces.retain(|_| kept.next().unwrap_or(false));
        Ok(pieces)
    }

    /// Whether a page that opens here holds text, and not only a list of other pages.
    async fn readable(&self, piece: &Piece) -> bool {
        let Some(site) = piece.site.filter(|s| *s != Site::Wikipedia) else {
            return true;
        };
        let opened = self.article(site, &piece.language, &piece.title);
        matches!(timeout(CHECKING, opened).await, Ok(Ok(_)))
    }

    pub async fn article(&self, site: Site, language: &str, title: &str) -> Result<Article> {
        ensure!(
            LANGUAGES.iter().any(|l| l.0 == language),
            "Unknown language"
        );
        let url = format!("https://{}/w/api.php", site.host(language));
        let plain = site == Site::Wikipedia;
        let mut query = if plain {
            vec![
                ("action", "query"),
                ("prop", "extracts"),
                ("explaintext", "1"),
                ("redirects", "1"),
                ("titles", title),
            ]
        } else {
            vec![
                ("action", "parse"),
                ("prop", "text"),
                ("redirects", "1"),
                ("disabletoc", "1"),
                ("disableeditsection", "1"),
                ("page", title),
            ]
        };
        query.extend([("format", "json"), ("formatversion", "2")]);
        let reply = self.ask(&url, &query).await?;
        let text = if plain {
            sections(reply["query"]["pages"][0]["extract"].as_str().unwrap_or(""))
        } else {
            let html = main_text(reply["parse"]["text"].as_str().unwrap_or(""));
            ensure!(
                site != Site::Wikisource || !leads_elsewhere(&html),
                "This page has no text to read"
            );
            html_text(&html)
        };
        ensure!(
            letters(&text) >= FEWEST_LETTERS,
            "This page has no text to read"
        );
        Ok(Article {
            title: title
                .rsplit('/')
                .next()
                .context("The page has no title")?
                .to_owned(),
            from: site.name().to_owned(),
            url: link(site, language, title),
            language: language.to_owned(),
            text,
        })
    }
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphabetic()).count()
}

/// Lists of editions, translations or chapters are mostly links.
fn leads_elsewhere(html: &str) -> bool {
    let (mut all, mut linked, mut inside) = (0, 0, false);
    for piece in html.split('<').skip(1) {
        let (tag, text) = piece.split_once('>').unwrap_or((piece, ""));
        if tag == "a" || tag.starts_with("a ") {
            inside = true;
        } else if tag.starts_with("/a") {
            inside = false;
        }
        all += letters(text);
        linked += if inside { letters(text) } else { 0 };
    }
    linked as f64 > all as f64 * MOST_LINKED
}

/// Whether someone who talked about their wish asked for an article. Little time alone does not mean that.
pub async fn asks_for_article(sarvam: &Sarvam, said: &str) -> bool {
    let questions = json!({"article": {"type": "noul", "instructions": ASKS}});
    let state = json!({"reader": said});
    let told = timeout(CHECKING, sarvam.decide(&state, &questions)).await;
    told.is_ok_and(|r| r.is_ok_and(|r| r["article"]["noul"].as_f64() >= Some(0.5)))
}

/// Pages of unknown sites are shown only when they are known to suit the wish and any reader.
async fn fitting(sarvam: &Sarvam, wish: &str, pieces: &[Piece]) -> Vec<bool> {
    let unknown = || pieces.iter().enumerate().filter(|(_, p)| p.site.is_none());
    let name = |n: usize| format!("p{n}");
    let pages: Map<String, Value> = unknown()
        .map(|(n, p)| {
            (
                name(n),
                json!({"site": p.from, "title": p.title, "about": p.about}),
            )
        })
        .collect();
    let questions: Map<String, Value> = pages
        .keys()
        .map(|key| {
            let ask = format!("Is the page `pages.{key}` {FITS}");
            (key.clone(), json!({"type": "noul", "instructions": ask}))
        })
        .collect();
    let mut told = Value::Null;
    if !pages.is_empty() {
        let state = json!({"wish": wish, "pages": pages});
        let reply = timeout(CHECKING, sarvam.decide(&state, &questions.into())).await;
        told = reply.ok().and_then(Result::ok).unwrap_or_default();
    }
    let suits = |n: usize| told[name(n)]["noul"].as_f64() >= Some(0.5);
    let known = |p: &Piece| p.site.is_some();
    pieces
        .iter()
        .enumerate()
        .map(|(n, p)| known(p) || suits(n))
        .collect()
}

/// Pages that only list others with the same name, which are not something to read.
fn lists_of_names(reply: &Value) -> Vec<Value> {
    let pages = reply["query"]["pages"].as_object();
    pages
        .into_iter()
        .flat_map(|pages| pages.values())
        .filter(|p| !p["pageprops"]["disambiguation"].is_null())
        .map(|p| p["title"].clone())
        .collect()
}

/// Pages elsewhere. The open sites are searched on their own, so their pages are left out here.
fn websites(results: &Value, about: impl Fn(&Value) -> String) -> Vec<Piece> {
    let results = results.as_array().map(Vec::as_slice).unwrap_or_default();
    results
        .iter()
        .filter_map(|r| {
            let url = reqwest::Url::parse(r["url"].as_str()?).ok()?;
            let host = url.host_str()?.trim_start_matches("www.").to_owned();
            let ours = host.ends_with("wikipedia.org") || host.ends_with("wikisource.org");
            if ours || !["http", "https"].contains(&url.scheme()) {
                return None;
            }
            let title = short(r["title"].as_str()?, 120);
            Some(Piece {
                name: title.clone(),
                title,
                about: short(&about(r), 160),
                from: host,
                url: url.into(),
                language: "en-IN".to_owned(),
                site: None,
                minutes: None,
            })
        })
        .take(5)
        .collect()
}

/// Reads lines such as "3: name | about", in the order the model put them.
fn chosen(reply: &str, found: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for line in reply.lines() {
        let Some((number, words)) = line.split_once([':', '.']) else {
            continue;
        };
        let piece = number.trim().parse::<usize>().ok();
        let Some(piece) = piece.and_then(|n| found.get(n.wrapping_sub(1))) else {
            continue;
        };
        if out.len() == MOST_SHOWN || out.iter().any(|p| p.url == piece.url) {
            continue;
        }
        let split = words.split_once('|').or_else(|| words.split_once(": "));
        let (name, about) = split.unwrap_or((words, ""));
        let mut piece = piece.clone();
        for (field, text) in [(&mut piece.name, name), (&mut piece.about, about)] {
            if !text.trim().is_empty() {
                *field = text.trim().to_owned();
            }
        }
        out.push(piece);
    }
    // Only pages from the open sites can be opened by voice, so the first ones offered are those.
    out.sort_by_key(|p| p.site.is_none());
    out
}

/// Turns "== Heading ==" lines into plain ones and drops headings with nothing under them.
fn sections(extract: &str) -> String {
    let lines: Vec<&str> = extract
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let heading = |line: &str| line.starts_with("==") && line.ends_with("==");
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if !heading(line) {
            out.push(*line);
        } else if lines.get(n + 1).is_some_and(|next| !heading(next)) {
            out.push(line.trim_matches(['=', ' ']));
        }
    }
    out.join("\n\n")
}

const SKIPPED: [&str; 11] = [
    "noprint",
    "ws-noexport",
    "pagenum",
    "navbox",
    "reference",
    "mw-editsection",
    "thumb",
    "infobox",
    "metadata",
    "licensecontainer",
    "hatnote",
];

/// The page without menus, notes, tables and page numbers.
fn main_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut inside: Option<(String, usize)> = None;
    while let Some(at) = rest.find('<') {
        if inside.is_none() {
            out.push_str(&rest[..at]);
        }
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |c| c.1);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let whole = &rest[..=end];
        let tag = whole[1..end].to_ascii_lowercase();
        rest = &rest[end + 1..];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next()
            .unwrap_or_default();
        if let Some((skipped, depth)) = &mut inside {
            if name == skipped && !tag.ends_with('/') {
                *depth = if closing { *depth - 1 } else { *depth + 1 };
                if *depth == 0 {
                    inside = None;
                }
            }
            continue;
        }
        let empty = tag.ends_with('/') || ["br", "img", "hr", "link", "meta"].contains(&name);
        let class = tag
            .split_once("class=\"")
            .and_then(|(_, c)| c.split('"').next())
            .unwrap_or_default();
        let skip = ["table", "sup", "style", "script"].contains(&name)
            || SKIPPED.iter().any(|s| class.contains(s));
        if skip && !empty && !closing {
            inside = Some((name.to_owned(), 1));
        } else if !skip {
            out.push_str(whole);
        }
    }
    if inside.is_none() {
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_list_of_editions_from_a_text() {
        let list = "<p>Editions include:</p><ul><li><a href=\"/a\">Alice in Wonderland, first edition</a> 1866</li><li><a href=\"/b\">Alice in Wonderland, second edition</a></li></ul>";
        let story = "<p>Alice was beginning to get very tired of sitting by her <a href=\"/s\">sister</a> on the bank, and of having nothing to do.</p>";
        assert!(leads_elsewhere(list));
        assert!(!leads_elsewhere(story));
        assert!(!leads_elsewhere(""));
    }

    #[test]
    fn keeps_only_the_text_of_a_page() {
        let html = "<div class=\"ws-noexport noprint\"><div>menu</div> next</div><p>एक<sup>[1]</sup> कहानी<span class=\"pagenum\">४५</span></p><table><tr><td>x</td></tr></table><p>अंत</p><!-- a > b -->";
        assert_eq!(
            html_text(&main_text(html))
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["एक", "कहानी", "अंत"]
        );
    }

    #[test]
    fn knows_lists_of_names_in_any_language() {
        let reply = json!({"query": {"pages": {
            "1": {"title": "Dreams", "pageprops": {"disambiguation": ""}}, "2": {"title": "Dream"},
        }}});
        assert_eq!(lists_of_names(&reply), ["Dreams"]);
        assert!(lists_of_names(&json!({})).is_empty());
    }

    #[test]
    fn leaves_out_what_was_shown() {
        let seen: Seen =
            serde_json::from_value(json!({"urls": ["https://a"], "titles": ["Rain"]})).unwrap();
        let piece = |title: &str, url: &str| Piece {
            title: title.into(),
            name: title.into(),
            about: String::new(),
            from: "Wikipedia".into(),
            url: url.into(),
            language: "en-IN".into(),
            site: None,
            minutes: None,
        };
        assert!(seen.has(&piece("Cloud", "https://a")) && seen.has(&piece("Rain", "https://b")));
        assert!(seen.has(&piece("rain", "https://b")));
        let mut translated = piece("Cloud", "https://b");
        translated.name = "Rain".into();
        assert!(seen.has(&translated));
        assert!(!seen.has(&piece("Cloud", "https://b")));
    }

    #[test]
    fn reads_the_choice_in_order() {
        let piece = |n: u32| Piece {
            title: format!("T{n}"),
            name: format!("T{n}"),
            about: "old".into(),
            from: "Wikipedia".into(),
            url: format!("https://en.wikipedia.org/{n}"),
            language: "en-IN".into(),
            site: Some(Site::Wikipedia),
            minutes: None,
        };
        let found = [piece(1), piece(2), piece(3)];
        let out = chosen(
            "3: चाय | चाय की कहानी।\n1: T |\n3: again | x\n9: no | no",
            &found,
        );
        let seen: Vec<_> = out
            .iter()
            .map(|p| (&*p.title, &*p.name, &*p.about))
            .collect();
        assert_eq!(seen, [("T3", "चाय", "चाय की कहानी।"), ("T1", "T", "old")]);
        assert!(chosen("0", &found).is_empty());
    }

    #[test]
    fn drops_empty_sections() {
        let text = sections("Intro.\n\n\n== Life ==\nBorn.\n== Notes ==\n== Links ==");
        assert_eq!(text, "Intro.\n\nLife\n\nBorn.");
    }

    #[test]
    fn links_to_the_page_it_came_from() {
        assert_eq!(
            link(Site::Wikisource, "en-IN", "The Book of Tea/Chapter I"),
            "https://en.wikisource.org/wiki/The_Book_of_Tea/Chapter_I"
        );
    }
}
