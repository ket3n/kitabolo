use crate::{
    agent,
    catalogue::title_words,
    desk::{
        self, App, Desk, LANGUAGES, Unread, WEB, groups, language, language_name, one_line,
        page_json, word_times,
    },
    feedback::{allowed, feedback},
    finder::{Plan, books_asked, books_for, english, recall},
    import::{self, Opened},
    intent::{Act, CHANGES, Intent, Screen, call, names, understand, wakes},
    library::{Library, VERSE, is_heading},
    limits::{Kind, Limits, SESSION_CREDITS, Stop, Visitor, neighbourhood},
    sarvam::{Busy, Gone, Heard, Need, Sarvam, Unsure},
    shelf::{No, Page, Shelf},
    sources::{self, Piece, Seen, Site, asks_for_article},
    talk,
    taste::Taste,
    told::{self, Refused},
    who,
};
use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        ConnectInfo, DefaultBodyLimit, FromRequestParts, MatchedPath, Path as Param, Query,
        Request, State,
    },
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header, request::Parts},
    middleware::{Next, from_fn, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use futures::{FutureExt, StreamExt, stream::FuturesUnordered};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    convert::Infallible,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    panic::AssertUnwindSafe,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::OwnedSemaphorePermit;

/// How the page marks a book that was found before but not read.
const NEVER_OPENED: &str = ", never opened, found earlier for: ";
/// Well-known books to start with, one for each look, by their numbers at Project Gutenberg.
const EXAMPLES: [u32; 7] = [120, 345, 11, 1342, 1661, 236, 35];
/// Indian stories in their own words, whose writers died before 1942.
const STORIES: &str = include_str!("stories.json");
const MOST_CHAT: usize = 8;
const MOST_INTRODUCED: usize = 5;
/// Steps that the planner reads into mere talk, such as "I finished that book and did not like it".
const TALKED_ABOUT: [&str; 8] = [
    "find", "read", "finished", "done", "remove", "help", "pick", "open",
];
const BARE_NO: usize = 2;
const FAIRLY_SURE: f32 = 0.35;
const LONGEST_SAID: usize = 600;
const LONGEST_CHANGES: usize = 220;
const LONGEST_WISH: usize = 280;
/// Letters of a page that go with a question about it. Usual pages have about 3,000.
const LONGEST_PAGE: usize = 12_000;
const BEFORE: usize = 8_000;
const CHECKING: Duration = Duration::from_secs(2);
const TELLS_LATER: &str = "Does `answer` tell or hint at something that happens in this story after the end of `read`? A chapter name in a list of contents does not count as read. What the reader names in `question` does not count, and neither do facts about the writer or the real world.";
const INVENTS: &str = "Does `answer` say something about this story that `read` does not say, or that `read` tells differently? Facts about words, the writer, the real world or the book itself, such as whether it is a true story, do not count.";
const SURELY_INVENTED: f64 = 0.7;
const ONLY_TOLD: &str = " An earlier answer told something about the story that is not in the text below. About the story, say only what that text tells, in one or two short sentences, and add no detail of your own. Only when it tells nothing of the answer, say to them that you do not find that in what you have read together so far. About the writer, the book itself, the real world or the meaning of a word, answer from what you know.";
const ONLY_READ: &str = " For this answer use nothing but the text below, unless they ask what a word means, or about the writer, the real world or the book itself. The reader does not want to hear about the story beyond that text, not even what everyone knows about it. When they ask about the story and that text does not hold the answer, guess nothing and give no part of it: say to them only that you do not find that in what you have read together so far. When it does hold the answer, give it and stop there, with no word about what is missing.";
const MOST_AHEAD: u32 = 2;
const MOST_SEEN: usize = 100;
const GUEST: &str = "guest ";
const LARGEST_UPLOAD: usize = 30 << 20;
const LONGEST_PAUSE: Duration = Duration::from_secs(8);
/// The fewest bytes that have to arrive in each such pause.
const SLOWEST_UPLOAD: usize = 32 << 10;
const LONGEST_UPLOAD: Duration = Duration::from_secs(90);

struct Fail(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Fail {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}

fn require(right: bool, otherwise: &'static str) -> Result<()> {
    ensure!(right, Refused(otherwise.to_owned()));
    Ok(())
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        eprintln!("{:#}", self.0);
        let (status, code, text) = reason(&self.0);
        failure(status, &text, code)
    }
}

/// A fault in the app itself still gets an answer, so that the reader is told and can go on.
async fn rescued(request: Request, next: Next) -> Response {
    let answer = AssertUnwindSafe(next.run(request)).catch_unwind().await;
    answer.unwrap_or_else(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, told::TROUBLE, "trouble"))
}

fn failure(status: StatusCode, error: &str, code: &str) -> Response {
    (status, Json(json!({"error": error, "code": code}))).into_response()
}

/// The status, the code and the words of a failure. Anything unexpected is only written to the log.
fn reason(error: &anyhow::Error) -> (StatusCode, &'static str, String) {
    let (status, code) = if let Some(stop) = error.downcast_ref::<Stop>() {
        (StatusCode::TOO_MANY_REQUESTS, stop.code())
    } else if error.is::<Busy>() {
        (StatusCode::SERVICE_UNAVAILABLE, "busy")
    } else if let Some(no) = error.downcast_ref::<No>() {
        match no {
            No::Full => (StatusCode::BAD_REQUEST, "full"),
            No::Long => (StatusCode::BAD_REQUEST, "long"),
            No::Room => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
            No::Missing => (StatusCode::NOT_FOUND, "trouble"),
        }
    } else if let Some(page) = error.downcast_ref::<Unread>() {
        let code = match page.0 {
            "blank" => "blank",
            "failed" => "unclear",
            _ => "unscanned",
        };
        (StatusCode::CONFLICT, code)
    } else if error.is::<Refused>() {
        (StatusCode::BAD_REQUEST, "trouble")
    } else {
        let known = error.is::<Unsure>() || error.is::<Gone>();
        let text = match told::plain(error) {
            Some(text) => text.to_owned(),
            None if known => error.to_string(),
            None => told::TROUBLE.to_owned(),
        };
        return (StatusCode::BAD_GATEWAY, "trouble", text);
    };
    (status, code, error.to_string())
}

fn reader_of(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("x-reader")
        .and_then(|v| v.to_str().ok())
        .filter(|id| (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The visitor's address. Behind a proxy every connection comes from the proxy, which writes the
/// real address at the end of a header. Anything before that may be made up by the visitor.
fn address_of(headers: &HeaderMap, named: Option<&HeaderName>, connection: IpAddr) -> String {
    let told = named.and_then(|name| {
        let last = headers.get_all(name).iter().next_back()?.to_str().ok()?;
        last.rsplit(',').next()?.trim().parse().ok()
    });
    neighbourhood(told.unwrap_or(connection))
}

impl FromRequestParts<Arc<App>> for Desk {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Result<Self, Infallible> {
        let connection = parts.extensions.get::<ConnectInfo<SocketAddr>>();
        let connection = connection.map_or(Ipv4Addr::LOCALHOST.into(), |c| c.0.ip());
        let address = address_of(&parts.headers, app.address_header.as_ref(), connection);
        // The space keeps this apart from every id that a browser may send.
        let reader =
            reader_of(&parts.headers).map_or_else(|| format!("{GUEST}{address}"), str::to_owned);
        Ok(app.desk(Visitor { reader, address }))
    }
}

fn ms(from: Instant) -> f64 {
    (from.elapsed().as_secs_f64() * 1e4).round() / 10.0
}

/// Another website must not spend the owner's credit through a visitor's browser.
fn from_elsewhere(headers: &HeaderMap) -> bool {
    let text = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let origin = text("origin").map(|o| o.split_once("://").map_or(o, |o| o.1));
    matches!(text("sec-fetch-site"), Some("cross-site" | "same-site"))
        || origin.is_some() && origin != text("host")
}

/// The names this app answers to: this computer, and those in `KITABOLO_HOSTS`. A page that points
/// its own name at this computer would otherwise pass as Kitabolo in the reader's browser.
struct Hosts(Vec<String>);

const OWN_NAMES: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

impl Hosts {
    fn from(listed: &str) -> Self {
        let own = OWN_NAMES.map(str::to_owned);
        let more = listed.split(',').map(|h| h.trim().to_lowercase());
        Self(
            own.into_iter()
                .chain(more.filter(|h| !h.is_empty()))
                .collect(),
        )
    }

    /// Whether anyone but the owner of this computer can come here.
    fn shared(&self) -> bool {
        self.0.iter().any(|h| !OWN_NAMES.contains(&h.as_str()))
    }

    fn know(&self, host: &str) -> bool {
        let host = host.to_lowercase();
        let port = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        let bare = host.rsplit_once(':').filter(|(_, p)| port(p)).map(|h| h.0);
        [Some(host.as_str()), bare]
            .into_iter()
            .flatten()
            .any(|h| self.0.iter().any(|known| known == h))
    }
}

const POLICY: &str = "default-src 'self'; script-src 'self' blob:; style-src 'self'; font-src 'self'; img-src 'self' data: blob:; media-src 'self' data: blob:; connect-src 'self' data: blob:; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Tells the browser what a page may load, and to keep replies about the reader out of its cache.
fn guarded(mut reply: Response, api: bool) -> Response {
    let headers = reply.headers_mut();
    let mut set = |name, value| _ = headers.insert(name, HeaderValue::from_static(value));
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::CONTENT_SECURITY_POLICY, POLICY);
    if api {
        set(header::CACHE_CONTROL, "no-store");
    }
    reply
}

async fn only_ours(State(hosts): State<Arc<Hosts>>, request: Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/");
    let host = request.headers().get(header::HOST);
    let host = host.and_then(|h| h.to_str().ok()).unwrap_or_default();
    if !hosts.know(host) || api && from_elsewhere(request.headers()) {
        let error = "Other websites cannot use Kitabolo.";
        return guarded(failure(StatusCode::FORBIDDEN, error, "trouble"), api);
    }
    guarded(explained(next.run(request).await, api), api)
}

/// Gives a request that could not even be read the same kind of answer as any other failure.
fn explained(reply: Response, api: bool) -> Response {
    let kind = reply.headers().get(header::CONTENT_TYPE);
    let json = kind.is_some_and(|k| k.as_bytes() == b"application/json");
    if api && reply.status().is_client_error() && !json {
        let error = "Something in this request is missing or wrong.";
        return failure(reply.status(), error, "trouble");
    }
    reply
}

/// Notes how long the reader waited for each kind of request.
async fn timed(
    State(app): State<Arc<App>>,
    path: MatchedPath,
    request: Request,
    next: Next,
) -> Response {
    let started = Instant::now();
    let reply = next.run(request).await;
    if path.as_str().starts_with("/api/") {
        let ok = reply.status().is_success();
        app.note(path.as_str(), started.elapsed(), ok);
    }
    reply
}

async fn info(desk: Desk) -> Json<Value> {
    let languages: Vec<_> = LANGUAGES.iter().map(|l| [l.0, l.1]).collect();
    let hello: serde_json::Map<String, Value> = LANGUAGES
        .iter()
        .filter_map(|l| {
            let words = desk::labels(l.0).ok()?;
            Some((
                l.0.into(),
                json!({"title": words["home_title"], "tap": words["push_talk"]}),
            ))
        })
        .collect();
    let library = &desk.app.shelf.library;
    Json(
        json!({"books": library.books.len(), "pages": library.page_count(), "languages": languages, "hello": hello, "examples": examples(library)}),
    )
}

#[derive(Clone, Serialize, Deserialize)]
struct Story {
    site: Site,
    language: String,
    name: String,
    title: String,
    author: String,
    /// Other ways in which the title is written.
    #[serde(skip_serializing)]
    also: Vec<String>,
}

impl Story {
    fn is_called(&self, title: &str) -> bool {
        let said = title_words(title);
        std::iter::once(&self.title)
            .chain(&self.also)
            .any(|name| title_words(name).iter().all(|w| said.contains(w)))
    }

    fn url(&self) -> String {
        sources::link(self.site, &self.language, &self.name)
    }
}

fn stories() -> Vec<Story> {
    serde_json::from_str(STORIES).expect("stories.json is checked by a test")
}

/// The stories and the books take turns, so that a narrow screen shows both.
fn examples(library: &Library) -> Vec<Value> {
    let mut books = EXAMPLES
        .iter()
        .filter_map(|id| library.books.iter().find(|b| b.id == *id))
        .map(|b| json!({"first": b.first, "title": b.title, "author": b.author, "pages": b.pages}));
    let mut all = Vec::new();
    for story in stories() {
        let mut told = json!(story);
        told["url"] = story.url().into();
        all.push(told);
        all.extend(books.next());
    }
    all.extend(books);
    all
}

/// The credits this reader has used today, and the most they may use, or null.
async fn spent(desk: Desk) -> Json<Value> {
    let (used, most) = desk.session();
    Json(json!({"used": used, "most": most}))
}

#[derive(Deserialize)]
struct In {
    language: String,
}

async fn labels(Query(q): Query<In>) -> Result<Json<Value>, Fail> {
    Ok(Json(desk::labels(&q.language)?.clone().into()))
}

#[derive(Deserialize)]
struct Place {
    scene: Option<usize>,
}

async fn go(
    desk: Desk,
    Param((id, to)): Param<(u32, String)>,
    Query(place): Query<Place>,
) -> Result<Json<Value>, Fail> {
    let page = desk.page(id)?;
    if to == "story" {
        let found = desk.app.shelf.story(&page);
        // The headings right above the story belong to its opening.
        let top = |id, line| {
            let Some(page) = desk.app.shelf.page(id) else {
                return 0;
            };
            let above: Vec<_> = page.text.lines().take(line).collect();
            let is_name = |n: usize| match &page.named {
                Some(named) => named.contains(&n),
                None => is_heading(above[n]),
            };
            (0..above.len())
                .rfind(|&n| !is_name(n))
                .map_or(0, |n| n + 1)
        };
        return Ok(Json(json!(found.map(|(id, s)| {
            match desk.app.shelf.heading_before(id, s.line) {
                Some((id, line)) => json!({"id": id, "scene": line, "heading": line, "top": line}),
                None => {
                    json!({"id": id, "scene": s.line, "heading": s.heading, "top": top(id, s.line)})
                }
            }
        }))));
    }
    let found = desk.app.shelf.go(&page, &to, place.scene);
    Ok(Json(json!(
        found.map(|(id, scene)| json!({"id": id, "scene": scene}))
    )))
}

async fn chapter(
    desk: Desk,
    Param(id): Param<u32>,
    Query(place): Query<Place>,
) -> Result<Json<Value>, Fail> {
    let page = desk.page(id)?;
    let at = place.scene.unwrap_or(0);
    let (title, next) = desk.app.shelf.chapter(&page, at);
    Ok(Json(json!({"title": title, "next": next})))
}

async fn sketch(
    desk: Desk,
    Param(id): Param<u32>,
    Query(place): Query<Place>,
) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Read)?;
    let page = desk.page(id)?;
    let sketch = desk.sketch(&page, place.scene.unwrap_or(0)).await?;
    Ok(Json(json!({"sketch": sketch})))
}

async fn look(desk: Desk, Param(id): Param<u32>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Read)?;
    let page = desk.page(id)?;
    Ok(Json(json!({"look": desk.look(&page).await?})))
}

/// Serves the page that is built in, or the folder named in `KITABOLO_PAGES`.
async fn file(State(app): State<Arc<App>>, uri: Uri, asked: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let whole = path.is_empty() || app.pages.is_some() && !path.contains('.');
    if path.starts_with("api/") {
        return failure(StatusCode::NOT_FOUND, "There is no such request", "trouble");
    }
    let path = if whole { "index.html" } else { path };
    let kind = match path.rsplit_once('.').map(|p| p.1) {
        Some("html") => "text/html; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("css") => "text/css",
        Some("js" | "mjs") => "text/javascript",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("mp3") => "audio/mpeg",
        Some("wasm") => "application/wasm",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let found = match &app.pages {
        Some(folder) => tokio::fs::canonicalize(folder.join(path))
            .await
            .ok()
            .filter(|full| full.starts_with(folder)),
        None => None,
    };
    let bytes = match (&app.pages, found) {
        (Some(_), Some(full)) => tokio::fs::read(full).await.ok().map(Bytes::from),
        (Some(_), None) => None,
        (None, _) => WEB.get_file(path).map(|f| Bytes::from_static(f.contents())),
    };
    let Some(bytes) = bytes else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let tag = format!("\"{}\"", &desk::digest(&bytes)[..16]);
    let keep = if path.starts_with("fonts/") || path.starts_with("sketch/") {
        "max-age=2592000"
    } else {
        "no-cache"
    };
    let headers = [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, keep),
        (header::ETAG, &tag),
    ];
    let known = asked.get(header::IF_NONE_MATCH);
    if known.is_some_and(|k| k.as_bytes() == tag.as_bytes()) {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }
    (headers, bytes).into_response()
}

#[derive(Deserialize)]
struct Speech {
    #[serde(default)]
    language: String,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    asleep: bool,
    #[serde(default)]
    long: u32,
}

const SHORT: u32 = 3000;
const CLEAR: u32 = 1700;
const CERTAIN: f64 = 0.9;
/// In a test with 100 short commands only 2 of them had this much for a wrong language.
const SURE_AT_ONCE: f64 = 0.98;

/// How many words make a sentence in another language. "Next page" and "go back" are said in the
/// middle of any language, so English needs one more.
fn sentence(language: &str) -> usize {
    if language == "en-IN" { 4 } else { 3 }
}

/// Whether the reader has changed language. Fewer words must agree with the clip before them.
fn changed(speech: &Speech, heard: &Heard) -> bool {
    let words = heard.text.split_whitespace().count();
    let clear = speech.long >= CLEAR && heard.sure >= CERTAIN
        || heard.sure >= SURE_AT_ONCE && words >= sentence(&heard.language);
    let again = heard.sure >= CERTAIN && heard.language == speech.hint;
    heard.language != speech.language
        && LANGUAGES.iter().any(|l| l.0 == heard.language)
        && (clear || again)
}

/// What the next clip may confirm. A word or two of English says nothing about the language.
fn hinted(heard: &Heard) -> Option<String> {
    let words = heard.text.split_whitespace().count();
    (heard.language != "en-IN" || words >= 3).then(|| heard.language.clone())
}

/// Saaras knows more languages than the app offers, and those requests stay in the usual one.
fn offered(heard: &str) -> Option<&str> {
    Some(heard).filter(|l| language(l).is_ok())
}

/// Hears short clips twice: finding the language by itself, and expecting command words in the usual one.
async fn hear(
    desk: Desk,
    Query(speech): Query<Speech>,
    headers: HeaderMap,
    audio: Bytes,
) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Listen)?;
    let clock = Instant::now();
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("audio/webm");
    let terms = desk::terms(&speech.language).filter(|_| speech.long < SHORT);
    if speech.asleep {
        let heard = desk
            .sarvam
            .listen(audio.to_vec(), mime, "unknown", Some(&names()))
            .await?;
        let text = if wakes(&heard.text) { &heard.text } else { "" };
        return Ok(Json(json!({"text": text, "call": call(text)})));
    }
    let names = names();
    let free = desk
        .sarvam
        .listen(audio.to_vec(), mime, "unknown", Some(&names));
    let (heard, told, hint) = if let Some(terms) = &terms {
        let usual = desk
            .sarvam
            .listen(audio.to_vec(), mime, &speech.language, Some(terms));
        let (free, usual) = tokio::join!(free, usual);
        let both = || [&usual, &free].into_iter().flatten();
        let called = both().any(|h| wakes(&h.text));
        let told = both().find_map(|h| call(&h.text));
        // Forced into the usual language, a short call in another one turns into words without a meaning.
        let elsewhere = |free: &Heard| {
            if called {
                wakes(&free.text) && free.language != speech.language && free.sure >= CERTAIN
            } else {
                changed(&speech, free)
            }
        };
        match free {
            Ok(free) if usual.is_err() || elsewhere(&free) => (free, told, None),
            free => (usual?, told, free.ok().and_then(|f| hinted(&f))),
        }
    } else {
        let free = free.await?;
        let told = call(&free.text);
        (free, told, None)
    };
    Ok(Json(
        json!({"text": heard.text, "language": offered(&heard.language), "hint": hint, "call": told, "ms": ms(clock)}),
    ))
}

#[derive(Deserialize)]
struct Jotted {
    title: String,
}

/// Writes down a spoken note. The page keeps it, and neither the sound nor the words stay here.
async fn jot(desk: Desk, Query(about): Query<Jotted>, audio: Bytes) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Listen)?;
    short([&about.title])?;
    let text = desk.sarvam.dictate(audio.to_vec(), &about.title).await?;
    Ok(Json(json!({"text": text})))
}

#[derive(Deserialize)]
struct Ask {
    text: String,
    language: String,
    /// What the reader said and what was answered, oldest first. An empty answer stands for a search.
    #[serde(default)]
    chat: Vec<(String, String)>,
    #[serde(default)]
    screen: Screen,
    #[serde(default)]
    taste: Taste,
    #[serde(default)]
    voice: bool,
    /// The reader pressed a button to speak, so it is no talk in the room.
    #[serde(default)]
    meant: bool,
    #[serde(default)]
    agreed: Option<String>,
}

fn short<'a>(texts: impl IntoIterator<Item = &'a String>) -> Result<()> {
    require(
        texts.into_iter().all(|t| t.chars().count() <= LONGEST_SAID),
        "That is too long. Say it in a few sentences.",
    )?;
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
            talk,
            recent,
            back,
            search,
            search_kind,
            now,
            ..
        } = &self.screen;
        require(
            self.chat.len() <= MOST_CHAT
                && cards.len() <= 12
                && past.len() <= 12
                && recent.len() <= 6
                && self.taste.fits(),
            "That is too much at once.",
        )?;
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
                .chain(talk)
                .chain(recent)
                .chain(back)
                .chain(search)
                .chain(search_kind)
                .chain([&now.title])
                .chain(&self.agreed),
        )
    }
}

/// Whether these are only a word or two, however often repeated, such as "no, no, no".
fn bare(said: &str) -> bool {
    let said = said.to_lowercase();
    let words: HashSet<&str> = said
        .split(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || c == '।')
        .filter(|w| !w.is_empty())
        .collect();
    words.len() <= BARE_NO
}

/// A wish with one more change. The newest change comes first, and when there is no room for all of them
/// the oldest are left out, so that the text never outgrows what the page may send back.
fn changed_wish(search: &str, said: &str) -> String {
    let cut = |text: &str, most: usize| text.trim().chars().take(most).collect::<String>();
    let (wish, earlier) = search.split_once(CHANGES).unwrap_or((search, ""));
    let mut changes = cut(&said.replace(['\n', ';'], " "), LONGEST_CHANGES);
    for change in earlier.split("; ").filter(|c| !c.is_empty()) {
        if changes.chars().count() + change.chars().count() + 2 > LONGEST_CHANGES {
            break;
        }
        changes = format!("{changes}; {change}");
    }
    format!("{}{CHANGES}{changes}", cut(wish, LONGEST_WISH))
}

/// Whether an article is about a book that was asked for by name. The name may be in the script of the
/// reader while the model writes it in English letters.
fn bears_name(article: &str, names: &[&str], said: &str) -> bool {
    let (whole, heard) = (title_words(article), title_words(said));
    let article = article.to_lowercase();
    names.iter().any(|n| article.contains(&n.to_lowercase()))
        || !whole.is_empty() && whole.iter().all(|w| heard.contains(w))
}

fn articles(cards: &[Value], missing: &[Value], scene: bool, named: Option<&Value>) -> bool {
    if missing.is_empty() {
        return cards.is_empty();
    }
    match named {
        Some(book) => book.get("add").is_some_and(Value::is_null),
        None => scene && missing.iter().all(|m| m["add"].is_null()),
    }
}

async fn ask(desk: Desk, Json(ask): Json<Ask>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    ask.check()?;
    let clock = Instant::now();
    let finder = desk.finder(&ask.language)?;
    let mut request = ask.text.clone();
    let said = &ask.text;
    let own = desk.app.shelf.own_books(&desk.reader);
    let screen = Screen {
        own: own
            .iter()
            .map(|b| format!("{} {}", b.2.title, b.2.author))
            .collect(),
        ..ask.screen
    };
    let reading = screen.open.is_some();
    let lately: Vec<&str> = screen
        .past
        .iter()
        .filter(|b| !b.contains(NEVER_OPENED))
        .map(|b| b.split(": ").next().unwrap_or(b))
        .collect();
    let known = ask.taste.told(&lately);
    let (_, spoken, _) = *language(&ask.language)?;

    let sorted = async {
        match &ask.agreed {
            // The planner asked for a search, and what kind it is depends on the words.
            Some(kind) if kind == "find" => {
                let mut found = understand(&desk.sarvam, &request, &Screen::default()).await?;
                if !found.searches() {
                    found.kind = "book".to_owned();
                }
                (found.sure, found.meant) = (1.0, 1.0);
                Ok(found)
            }
            Some(kind) => Ok(Intent {
                kind: kind.clone(),
                sure: 1.0,
                count: 1,
                meant: 1.0,
                single: true,
                ..Intent::default()
            }),
            None => understand(&desk.sarvam, &request, &screen).await,
        }
    };
    let planned = ask.agreed.is_none().then(|| {
        let (desk, said, screen, name) = (
            desk.clone(),
            said.clone(),
            screen.clone(),
            spoken.to_owned(),
        );
        tokio::spawn(async move { agent::plan(&desk.sarvam, &said, &screen, &name).await })
    });
    let (sorted, mut early) = tokio::join!(sorted, async {
        if reading {
            None
        } else {
            Some(english(&desk.sarvam, &request).await)
        }
    });
    let mut intent = sorted?;
    let understood = ms(clock);
    let changed = screen.search.is_some() && intent.changes_search();
    if let Some(search) = screen.search.as_deref().filter(|_| changed) {
        request = changed_wish(search, said);
        early = None;
        if intent.kind != "scene" {
            let articles = screen.search_kind.as_deref() == Some("material");
            intent.kind = if articles { "material" } else { "book" }.to_owned();
        }
        (intent.sure, intent.meant) = (1.0, 1.0);
    }
    if ask.meant {
        intent.meant = 1.0;
    }
    let addressed = ask.meant || !ask.voice;
    if addressed && intent.kind == "none" {
        intent.kind = "chat".to_owned();
    }
    // A wish that was barely understood gets a question about it, not a search for the wrong thing.
    if ask.voice && !reading && intent.searches() && intent.sure < FAIRLY_SURE {
        intent.kind = "unsure".to_owned();
    }
    let mut act = if intent.kind == "chat" && addressed {
        Act::Reply
    } else if ask.voice {
        intent.act(reading, screen.aloud, screen.talk.is_some())
    } else {
        Act::Do
    };
    if act == Act::Check && intent.kind == "mood" {
        act = Act::Reply;
    }
    // A bare "no" leaves the results, and anything more is worth a talk about what was wrong with them.
    let doubts = act == Act::Do && intent.kind == "other" && !bare(said);
    let small_talk =
        act == Act::Reply && ["none", "chat", "mood"].contains(&intent.kind.as_str()) || doubts;
    let open_wish =
        act == Act::Do && ["mood", "unsure", "book", "material"].contains(&intent.kind.as_str());
    // Whatever is no command is a conversation first, and the librarian says when to look for something.
    let turn = (ask.agreed.is_none() && !changed && (small_talk || open_wish)).then(|| {
        let (desk, before, said) = (desk.clone(), ask.chat.clone(), said.clone());
        let (screen, known) = (screen.clone(), known.clone());
        tokio::spawn(async move {
            talk::turn(
                &desk.sarvam,
                &before,
                &said,
                &screen,
                known.as_deref(),
                spoken,
            )
            .await
        })
    });
    let mut plan = None;
    let (mut aloud, mut titled) = (false, None);
    if act == Act::Do || act == Act::Reply {
        let agreed = ask.agreed.is_some();
        let made = agent::respond(&intent, agreed, said, &screen, async {
            match planned {
                Some(planned) => planned.await?,
                None => agent::plan(&desk.sarvam, said, &screen, spoken).await,
            }
        });
        let own_way = !intent.controls() && act == Act::Do;
        if !own_way {
            let mut made = made.await?;
            if intent.kind == "language" && !screen.cards.is_empty() && !intent.names_a_result {
                made.stay_on_results();
            }
            plan = Some(made);
        } else if !agreed && !changed {
            plan = made
                .await
                .ok()
                .map(|mut p| {
                    if intent.searches() {
                        p.without_language(&ask.language, intent.changes_tongue);
                        aloud = p.only_searches(&screen, &intent.kind) && p.has("read");
                        titled = p.opens().map(str::to_owned);
                    }
                    p.pick_instead(&intent, &screen);
                    p
                })
                .filter(|p| p.say.is_none() && !p.steps.is_empty())
                .filter(|p| intent.kind != "unsure" || !p.only("library"))
                .filter(|p| {
                    !p.only_searches(&screen, &intent.kind) || p.has("read") && !intent.searches()
                })
                .filter(|_| intent.kind != "no" || !bare(said))
                // The page holds what the reader is agreeing to, so a new plan would only ask again.
                .filter(|_| intent.kind != "yes");
        }
    }
    if let Some(plan) = plan.as_mut() {
        plan.ask_in_full(said);
    }
    let does = |p: &agent::Plan| {
        p.steps
            .iter()
            .filter_map(|s| s["do"].as_str())
            .any(|s| !TALKED_ABOUT.contains(&s))
    };
    let mut wish = None;
    if let Some(turn) = turn.filter(|_| !plan.as_ref().is_some_and(does)) {
        plan = None;
        match turn.await?? {
            Some(talk::Turn::Say(text, choices)) => {
                desk.said(&text, None);
                let ms = json!({"understand": understood, "talk": ms(clock) - understood});
                // A book or the results stay where they are, and elsewhere the talk fills the screen.
                return Ok(Json(if reading || !screen.cards.is_empty() {
                    json!({"act": Act::Reply, "intent": intent, "steps": [], "wrote": "", "text": text, "ms": ms})
                } else {
                    json!({"act": Act::Do, "intent": intent, "question": text, "answers": choices, "ms": ms})
                }));
            }
            // By themselves the reader's own words say more than a summary of them.
            Some(talk::Turn::Look(whole)) if !ask.chat.is_empty() && !whole.is_empty() => {
                (request, early) = (whole.clone(), None);
                wish = Some(whole);
            }
            _ => {}
        }
        act = Act::Do;
        if wish.is_some() || !["book", "material"].contains(&intent.kind.as_str()) {
            intent = understand(&desk.sarvam, &request, &Screen::default()).await?;
            let said = ask.chat.iter().map(|c| c.0.as_str()).chain([said.as_str()]);
            let own_words = said.collect::<Vec<_>>().join("\n");
            let article = intent.kind != "material"
                || wish.is_none()
                || asks_for_article(&desk.sarvam, &own_words).await;
            if !["book", "material", "scene"].contains(&intent.kind.as_str()) || !article {
                intent.kind = "book".to_owned();
            }
        }
    }
    if let Some(mut plan) = plan {
        let nothing = plan.steps.is_empty() && plan.say.is_none();
        let latest = || screen.past.iter().find(|p| !p.ends_with(", open now"));
        let past = screen.past.get(intent.item.wrapping_sub(1));
        let past = past.or_else(|| latest().filter(|_| nothing));
        if let Some(book) = past.filter(|_| intent.kind == "past") {
            plan.open_instead(book.split(": ").next().unwrap_or(book));
        }
        let ms = json!({"understand": understood, "plan": ms(clock) - understood});
        let told = feedback(&plan.steps, &screen);
        let steps = allowed(&plan.steps, &told);
        if let Some(asked) = plan.beyond(screen.now.of) {
            intent.kind = "beyond".to_owned();
            return Ok(Json(json!({
                "act": Act::Check, "intent": intent, "steps": [{"do": "page", "last": 0}], "wrote": "page =last",
                "beyond": {"asked": asked, "of": screen.now.of}, "ms": ms,
            })));
        }
        if let Some(step) = plan.unasked(&intent) {
            intent.kind = step.to_owned();
            return Ok(Json(json!({
                "act": Act::Check, "intent": intent, "steps": steps, "wrote": agent::written(&steps), "feedback": told, "ms": ms,
            })));
        }
        if let Some(text) = &plan.say {
            desk.said(text, None);
        }
        let act = if plan.say.is_some() {
            Act::Reply
        } else {
            Act::Do
        };
        return Ok(Json(json!({
            "act": act, "intent": intent, "steps": steps, "wrote": agent::written(&steps), "text": plan.say, "feedback": told, "ms": ms,
        })));
    }
    if act != Act::Do || !intent.searches() {
        let book = own
            .get(intent.item.wrapping_sub(1))
            .filter(|_| intent.kind == "own");
        return Ok(Json(json!({
            "act": act, "intent": intent, "book": book.and_then(|b| own_json(&desk, b.0)), "ms": {"understand": understood},
        })));
    }
    let looking = Instant::now();
    let unseen = Seen::default();
    let look = || {
        let sources = &desk.app.sources;
        sources.look(&desk.sarvam, &request, &ask.language, spoken, &unseen)
    };
    if intent.kind == "material" {
        let pieces = look().await?;
        return Ok(Json(json!({
            "act": act, "intent": intent, "cards": [], "pieces": pieces, "missing": [], "exact": true, "read": aloud,
            "asked": changed.then_some(&request), "wish": wish,
            "ms": {"understand": understood, "find": ms(looking)},
        })));
    }
    let (mut plan, mut answer) = if intent.kind == "book" {
        let shelf = &desk.app.shelf;
        let here = [Some(said.as_str()), titled.as_deref()];
        let here = here.into_iter().flatten();
        let here = here.filter_map(|t| shelf.titled(&desk.reader, t)).next();
        let wish = match &titled {
            Some(title) => format!("{request}\n(The title they said, as it was heard: {title})"),
            None => request.clone(),
        };
        let by_title = titled.is_some() || ask.agreed.as_deref() == Some("book");
        let (plan, writer) = tokio::join!(
            books_asked(&desk.sarvam, &wish, known.as_deref(), here),
            async { by_title && finder.names_writer(&request).await }
        );
        let mut plan = plan?;
        if writer && plan.writer.is_none() {
            plan.writer = finder.writer_said(&request).await;
        }
        finder.as_heard(&mut plan, titled.as_deref());
        finder
            .keep_writer(&mut plan, &request, titled.as_deref())
            .await;
        let mut answer = finder.suggest(&request, &plan).await?;
        finder
            .add_free(&request, known.as_deref(), &mut answer)
            .await;
        (plan, answer)
    } else {
        let plainly = match early {
            Some(text) => text?,
            None => english(&desk.sarvam, &request).await?,
        };
        let (recalled, native, sense) = tokio::join!(
            recall(&desk.sarvam, &plainly),
            finder.native(&plainly),
            finder.sense(&request)
        );
        let mut plan = recalled?;
        plan.words = format!("{} {native}", plan.words);
        let answer = finder.scene(&request, &plan, &sense).await?;
        let named = plan.books.iter().take(2);
        let named = named.filter_map(|(t, a)| desk.app.shelf.book(&desk.reader, t, a));
        desk.prepare(named.map(|b| b.range).collect());
        (plan, answer)
    };
    let scene = intent.kind == "scene";
    if scene && answer.picks.is_empty() && answer.missing.is_empty() {
        intent.kind = "book".to_owned();
        plan = books_for(&desk.sarvam, &request, known.as_deref()).await?;
        answer = finder.suggest(&request, &plan).await?;
        answer.exact = false;
    }
    let cards: Vec<Value> = answer.picks.iter().filter_map(|p| desk.card(p)).collect();
    let unread: Vec<Value> = own
        .iter()
        .filter(|b| scene && !desk.app.shelf.whole(b.1.range.start))
        .map(|b| json!({"book": b.0, "title": b.2.title, "scan": desk.progress(b.0)}))
        .collect();
    let mut story = [plan.named_title(), titled.as_deref(), Some(said.as_str())]
        .into_iter()
        .flatten()
        .filter(|_| !scene)
        .find_map(|title| stories().into_iter().find(|s| s.is_called(title)));
    if let Some(named) = &story {
        answer
            .missing
            .retain(|m| !m["title"].as_str().is_some_and(|t| named.is_called(t)));
        if finder.wants_it(&request).await {
            answer.exact = true;
        } else {
            story = None;
        }
    }
    let named = answer.asked_for(&cards);
    let asked_for = named.filter(|_| !scene).map(|(list, at, book)| {
        json!({"title": book["title"], "list": list, "at": at, "open": titled.is_some(), "read": aloud})
    });
    let looked = if articles(
        &cards,
        &answer.missing,
        scene,
        named.map(|(_, _, book)| book),
    ) {
        look().await
    } else {
        Ok(Vec::new())
    };
    let silent = looked
        .as_ref()
        .inspect_err(|e| eprintln!("Nothing to read was searched: {e:#}"))
        .is_err();
    let mut pieces = looked.unwrap_or_default();
    // Beside a book that was asked for by name, only what bears that name is of use.
    if let Some(title) = plan.named_title().filter(|_| !scene) {
        let names = [Some(title), titled.as_deref()];
        let names: Vec<&str> = names.into_iter().flatten().collect();
        pieces.retain(|p| bears_name(&p.name, &names, said));
    }
    let asked_for = match story {
        Some(story) => {
            let url = story.url();
            pieces.retain(|p| p.url != url);
            pieces.insert(
                0,
                Piece {
                    title: story.name,
                    name: story.title.clone(),
                    about: String::new(),
                    from: story.author,
                    url,
                    language: story.language,
                    site: Some(story.site),
                    minutes: None,
                },
            );
            Some(
                json!({"title": story.title, "list": "pieces", "at": 0, "open": titled.is_some(), "read": aloud}),
            )
        }
        None => asked_for,
    };
    Ok(Json(json!({
        "act": act, "intent": intent, "cards": cards, "pieces": pieces, "missing": answer.missing, "exact": answer.exact, "unread": unread, "silent": silent, "read": aloud, "asked_for": asked_for,
        "plan": plan, "asked": changed.then_some(&request), "wish": wish, "ms": {"understand": understood, "find": ms(looking)},
    })))
}

#[derive(Deserialize)]
struct Told {
    text: String,
    language: String,
    #[serde(default)]
    taste: Taste,
}

/// The reader's note about their taste, with what they just said. It is kept only by the page.
async fn remember(desk: Desk, Json(told): Json<Told>) -> Result<Json<Taste>, Fail> {
    desk.pace(Kind::Read)?;
    require(told.taste.fits(), "That is too much at once.")?;
    short([&told.text])?;
    let (_, name, _) = *language(&told.language)?;
    Ok(Json(
        told.taste.learn(&desk.sarvam, &told.text, name).await?,
    ))
}

#[derive(Deserialize)]
struct Found {
    wish: String,
    language: String,
    results: Vec<talk::Shown>,
    #[serde(flatten)]
    how: talk::How,
    /// The book that was asked for by name, when it is only for sale.
    #[serde(default)]
    sold: Option<String>,
}

/// Results are shown before this is ready, so that nobody waits for the words about them.
async fn introduce(desk: Desk, Json(found): Json<Found>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    let Found { results, wish, .. } = &found;
    require(
        (1..=MOST_INTRODUCED).contains(&results.len()),
        "That is too much at once.",
    )?;
    short(
        [wish]
            .into_iter()
            .chain(&found.sold)
            .chain(results.iter().flat_map(|r| [&r.title, &r.by, &r.why])),
    )?;
    let (_, name, _) = *language(&found.language)?;
    let told = talk::present(
        &desk.sarvam,
        wish,
        results,
        found.how,
        found.sold.as_deref(),
        name,
    )
    .await?;
    let Some(text) = told else {
        return Ok(Json(
            json!({"text": desk::labels(&found.language)?["none_here"]}),
        ));
    };
    require(!text.is_empty(), "There is nothing to say.")?;
    desk.said(&text, None);
    Ok(Json(json!({"text": text})))
}

#[derive(Deserialize)]
struct Bring {
    id: u32,
    text: String,
    language: String,
    wanted: String,
    plan: Plan,
}

/// The plan of a search comes back from the page, so its size is checked again.
fn check_plan(plan: &Plan) -> Result<()> {
    let Plan {
        scene,
        books,
        words,
        ..
    } = plan;
    require(
        books.len() <= 10 && words.chars().count() <= 4 * LONGEST_SAID,
        "That is too much at once.",
    )?;
    short(
        [scene]
            .into_iter()
            .chain(books.iter().flat_map(|(t, a)| [t, a])),
    )
}

#[derive(Deserialize)]
struct More {
    text: String,
    language: String,
    kind: String,
    #[serde(default)]
    plan: Option<Plan>,
    #[serde(default)]
    seen: Seen,
    #[serde(default)]
    taste: Taste,
}

/// How many results were added, and the first of them, in the order in which the page shows them.
fn more_found<T: serde::Serialize>(
    code: &str,
    cards: &[Value],
    missing: &[Value],
    pieces: &[T],
) -> Option<String> {
    let count = cards.len() + missing.len() + pieces.len();
    let first = cards
        .first()
        .or(missing.first())
        .map(|b| b["title"].clone());
    let first = first.or_else(|| Some(json!(pieces.first()?)["name"].clone()))?;
    let words = desk::labels(code).ok()?["more_found"].as_str()?;
    Some(
        words
            .replace("{n}", &count.to_string())
            .replace("{title}", first.as_str()?),
    )
}

/// Further results for an earlier search, without the ones the reader has seen.
async fn more(desk: Desk, Json(more): Json<More>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    let More {
        text,
        language: code,
        kind,
        plan,
        seen,
        taste,
    } = &more;
    let shown = [seen.pages.len(), seen.titles.len(), seen.urls.len()];
    require(
        taste.fits()
            && shown.iter().all(|n| *n <= MOST_SEEN)
            && seen.urls.iter().all(|u| u.len() <= 2000),
        "That is too much at once.",
    )?;
    short([text].into_iter().chain(&seen.titles))?;
    let clock = Instant::now();
    let finder = desk.finder(code)?;
    let (_, name, _) = *language(code)?;
    let (mut picks, mut missing) = (Vec::new(), Vec::new());
    let mut pieces = Vec::new();
    match (kind.as_str(), plan) {
        ("scene", Some(plan)) => {
            check_plan(plan)?;
            let sense = finder.sense(text).await;
            picks = finder.further(text, plan, &sense, &seen.pages).await?;
        }
        ("book", _) => {
            (picks, missing) = finder
                .others(text, taste.told(&[]).as_deref(), seen)
                .await?
        }
        _ => {}
    }
    let cards: Vec<Value> = picks
        .iter()
        .filter_map(|p| desk.card(p))
        .filter(|c| {
            !seen.title(c["title"].as_str().unwrap_or_default())
                && !seen.pages.iter().any(|id| c["id"] == *id)
        })
        .collect();
    if articles(&cards, &missing, false, None) {
        let sources = &desk.app.sources;
        pieces = sources.look(&desk.sarvam, text, code, name, seen).await?;
        pieces.retain(|p| {
            !desk
                .app
                .shelf
                .article(&p.url)
                .is_some_and(|id| seen.added(id))
        });
    }
    let said = more_found(code, &cards, &missing, &pieces);
    if let Some(said) = &said {
        desk.said(said, None);
    }
    Ok(Json(
        json!({"cards": cards, "missing": missing, "pieces": pieces, "said": said, "ms": {"find": ms(clock)}}),
    ))
}

impl Bring {
    fn check(&self) -> Result<()> {
        check_plan(&self.plan)?;
        short([&self.text, &self.wanted])
    }
}

async fn bring(desk: Desk, Json(bring): Json<Bring>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    bring.check()?;
    let clock = Instant::now();
    let book = desk.app.shelf.add(bring.id).await?;
    let fetched = ms(clock);
    let finder = desk.finder(&bring.language)?;
    desk.draw_first(book.range.clone());
    desk.prepare(vec![book.range.clone()]);
    let mut picks = Vec::new();
    if bring.wanted == "scene" {
        picks = finder.inside(&bring.text, &bring.plan, &[], &book).await?;
    }
    let exact = bring.wanted != "scene" || !picks.is_empty();
    if picks.is_empty() {
        picks = if exact {
            finder.starts(&bring.text, &[book]).await?
        } else {
            finder.near(&bring.text, &bring.plan, &book).await?
        };
    }
    let cards: Vec<Value> = picks.iter().filter_map(|p| desk.card(p)).collect();
    Ok(Json(
        json!({"kind": "cards", "cards": cards, "exact": exact, "ms": {"fetch": fetched, "all": ms(clock)}}),
    ))
}

#[derive(Deserialize)]
struct Wanted {
    site: Site,
    language: String,
    title: String,
}

async fn article(desk: Desk, Json(wanted): Json<Wanted>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    short([&wanted.title])?;
    language(&wanted.language)?;
    let App { shelf, sources, .. } = &*desk.app;
    let url = sources::link(wanted.site, &wanted.language, &wanted.title);
    let id = match shelf.article(&url) {
        Some(id) => id,
        None => {
            let found = sources
                .article(wanted.site, &wanted.language, &wanted.title)
                .await?;
            shelf.keep_article(&found)?
        }
    };
    Ok(Json(desk.opened(&desk.page(id)?)))
}

#[derive(Deserialize)]
struct Question {
    page: u32,
    text: String,
    language: String,
    sentence: Option<String>,
    #[serde(default)]
    chat: Vec<(String, String)>,
    /// How far on the page the reader has come. The whole page without it.
    #[serde(default)]
    upto: Option<Reached>,
}

/// The last paragraph the reader has seen, and how much of it.
#[derive(Deserialize)]
struct Reached {
    /// The page of that paragraph, when it is not the one that is asked about.
    #[serde(default)]
    page: Option<u32>,
    i: usize,
    share: f64,
}

fn title_and_writer(page: &Page) -> String {
    let (title, author) = (one_line(&page.title), one_line(&page.author));
    if author.is_empty() {
        title
    } else {
        format!("{title}, by {author}")
    }
}

/// Models know famous stories so well that they tell of later events in spite of being told not to,
/// and they add details that the book does not have. Says what a new answer has to keep to.
async fn slip(
    sarvam: &Sarvam,
    title: &str,
    read: &str,
    question: &str,
    answer: &str,
) -> Option<&'static str> {
    let state = json!({"book": title, "read": read, "question": question, "answer": answer});
    let questions = json!({
        "later": {"type": "noul", "instructions": TELLS_LATER},
        "invents": {"type": "noul", "instructions": INVENTS},
    });
    let told = tokio::time::timeout(CHECKING, sarvam.decide(&state, &questions)).await;
    let told = told.ok()?.ok()?;
    let sure = |name: &str| told[name]["noul"].as_f64().unwrap_or_default();
    if sure("later") >= 0.5 {
        Some(ONLY_READ)
    } else if sure("invents") >= SURELY_INVENTED {
        Some(ONLY_TOLD)
    } else {
        None
    }
}

fn last_part(text: &str, most: usize) -> &str {
    let skipped = text.chars().count().saturating_sub(most);
    text.char_indices()
        .nth(skipped)
        .map_or("", |(at, _)| &text[at..])
}

impl Reached {
    fn cut(&self, text: &str) -> String {
        let mut lines: Vec<&str> = text.lines().take(self.i.saturating_add(1)).collect();
        if let Some(last) = lines.get_mut(self.i) {
            let most = last.chars().count() as f64 * self.share.clamp(0.0, 1.0);
            let end = last.char_indices().nth(most.ceil() as usize);
            *last = &last[..end.map_or(last.len(), |(at, _)| at)];
        }
        lines.join("\n")
    }
}

const IS_NAME: &str = "Is `word`, as it stands in `sentence`, the name of a person, an animal or another character of the story, or a part of such a name?";
const SPELL: &str = "Below are the names in a book, or a page of it, and then words that a reader said or saw in another language or script. Output the names that stand in those words, each one spelled exactly as in the book, separated by commas. If there are none, output NONE.";
const MOST_NAMES: usize = 150;
const TOLD_BEFORE: &str =
    "Passages they have read, some long ago, that hold words of the question:";
const FOUND_IN_BOOK: &str = "Earlier in the book, where the names in the question stand:";

/// The pages up to the place where the reader has come, which is all that may be told.
fn read_so_far(desk: &Desk, page: &Page, upto: Option<&Reached>) -> Vec<String> {
    let last = upto.and_then(|u| u.page).unwrap_or(page.id);
    let last = last.clamp(page.first, page.first + page.of - 1);
    // A foreword often tells the whole story, so it counts only while it is being read.
    let story = desk.app.shelf.story(page).filter(|(id, _)| *id <= last);
    let (first, line) = story.map_or((page.first, 0), |(id, story)| (id, story.line));
    let mut pages: Vec<String> = (first..last)
        .filter_map(|id| Some(desk.read_page(id).ok()?.text))
        .collect();
    if let Ok(open) = desk.read_page(last) {
        pages.push(upto.map_or(open.text.clone(), |upto| upto.cut(&open.text)));
    }
    if let Some(opening) = pages.first_mut() {
        *opening = opening.lines().skip(line).collect::<Vec<_>>().join("\n");
    }
    pages
}

/// Names that were said or shown in another language, as the book spells them.
async fn spelled(desk: &Desk, page: &Page, names: &[String], said: &str) -> Vec<String> {
    let book = if names.is_empty() {
        last_part(&page.text, LONGEST_PAGE).to_owned()
    } else {
        names[..names.len().min(MOST_NAMES)].join(", ")
    };
    let ask = format!("Book:\n{book}\n\nWords: {said}");
    let told = desk.sarvam.chat(SPELL, &ask, 40).await.unwrap_or_default();
    told.lines()
        .next()
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty() && book.contains(name))
        .take(3)
        .map(str::to_owned)
        .collect()
}

/// Who somebody in the story is, from what the reader has read of it.
async fn who_is(desk: &Desk, page: &Page, q: &Question, name: &str) -> Result<Option<String>> {
    let pages = tokio::task::block_in_place(|| read_so_far(desk, page, q.upto.as_ref()));
    let spelled = if page.language == q.language {
        vec![who::bare(&q.text)]
    } else {
        spelled(desk, page, &who::names(&pages), &q.text).await
    };
    let Some((called, met)) = spelled
        .iter()
        .map(|name| (name, who::met(&pages, name)))
        .find(|(_, met)| !met.is_empty())
    else {
        return Ok(None);
    };
    let title = one_line(&page.title);
    let system = format!(
        "You are Kitabolo, a warm librarian. A reader of the book {title} asks who {called} is. Below are the places where they have met this name so far. Say in simple spoken {name}, in at most two short sentences and 35 words, who this is and what we last saw of them, going only by these places. You may know this book: never tell, hint at or add anything that does not stand below. If the places hardly say who it is, say what they do tell. Start with the name. Do not use lists or symbols."
    );
    let read = who::in_order(&met);
    let ask = async |rule: &str| {
        let system = format!("{system}{rule}");
        desk.sarvam.chat(&system, &read, 160).await
    };
    let told = ask("").await?;
    let question = format!("Who is {called}?");
    let so_far = pages.join("\n");
    let so_far = format!("{read}\n{}", last_part(&so_far, LONGEST_PAGE / 2));
    Ok(Some(
        match slip(&desk.sarvam, &title, &so_far, &question, &told).await {
            Some(rule) => ask(rule).await?,
            None => told,
        },
    ))
}

async fn answer(desk: Desk, Json(q): Json<Question>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Ask)?;
    let (_, name, _) = *language(&q.language)?;
    let page = desk.read_page(q.page)?;
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    require(q.chat.len() <= MOST_CHAT, "That is too much at once.")?;
    short(q.chat.iter().flat_map(|(said, answer)| [said, answer]))?;
    let before: Vec<(&str, &str)> = q
        .chat
        .iter()
        .filter(|(_, answer)| !answer.is_empty())
        .map(|(said, answer)| (said.as_str(), answer.as_str()))
        .collect();
    let reply = match &q.sentence {
        Some(sentence) => {
            let system = format!(
                "Explain what the given word means in the given sentence, in very simple {name}, under 15 words. Do not repeat the sentence. Output only the meaning."
            );
            let (word, sentence) = (cut(&q.text, 60), cut(sentence, 600));
            let state = json!({"word": word, "sentence": sentence});
            let ask = json!({"name": {"type": "noul", "instructions": IS_NAME}});
            let words = format!("Word: {word}\nSentence: {sentence}");
            let (meaning, kind) = tokio::join!(
                desk.sarvam.chat(&system, &words, 120),
                tokio::time::timeout(CHECKING, desk.sarvam.decide(&state, &ask))
            );
            let is_name =
                kind.is_ok_and(|k| k.is_ok_and(|k| k["name"]["noul"].as_f64() >= Some(0.5)));
            let who = if is_name && page.url.is_none() {
                who_is(&desk, &page, &q, name).await.ok().flatten()
            } else {
                None
            };
            match who {
                Some(who) => who,
                None => meaning?,
            }
        }
        None => {
            let read = match &q.upto {
                Some(upto) => {
                    // Without the pages just before, a question about them would seem to be about what follows.
                    let mut read = upto.cut(&page.text);
                    for id in (page.first..page.id).rev() {
                        match desk.read_page(id) {
                            Ok(before) if read.len() < BEFORE => {
                                read = format!("{}\n{read}", before.text)
                            }
                            _ => break,
                        }
                    }
                    read
                }
                None => cut(&page.text, LONGEST_PAGE),
            }
            .replace(VERSE, " ");
            let named = if page.url.is_none() && q.upto.is_some() {
                let pages =
                    tokio::task::block_in_place(|| read_so_far(&desk, &page, q.upto.as_ref()));
                let known = who::names(&pages);
                let mut asked = cut(&q.text, LONGEST_SAID);
                if page.language == "en-IN" && q.language != page.language {
                    let told = english(&desk.sarvam, &asked);
                    if let Ok(Ok(english)) = tokio::time::timeout(CHECKING, told).await {
                        asked = english;
                    }
                }
                let mut names = who::asked_for(&asked, &known);
                let foreign = q.text.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
                if names.is_empty() && foreign && page.language != q.language {
                    names = spelled(&desk, &page, &known, &q.text).await;
                }
                let met: Vec<String> = names
                    .iter()
                    .map(|name| (name, who::met(&pages, name)))
                    .filter(|(_, met)| !met.is_empty())
                    .map(|(name, met)| format!("{name}\n{}\n", who::in_order(&met)))
                    .collect();
                let told = tokio::task::block_in_place(|| who::told(&pages, &asked));
                let mut found = String::new();
                if !met.is_empty() {
                    found = format!("{FOUND_IN_BOOK}\n{}\n", met.join("\n"));
                }
                if !told.is_empty() {
                    found += &format!("{TOLD_BEFORE}\n{}\n\n", told.join("\n"));
                }
                found
            } else {
                String::new()
            };
            let system = format!(
                "You are Kitabolo, a warm and well read librarian, a woman, talking with a reader about the book they are reading. Answer in simple spoken {name}, in at most 3 short sentences, and keep to every condition the reader names. Go by the text below first. It holds the last pages they have read and ends where they have come to. You may speak of anything up to that point, also from earlier in the book, and of the writer or the world when they ask. They do not know what follows, so never tell, hint at or offer to talk about anything that happens after the end of the text. When the text tells anything of what they ask about the story, answer with that and end there. When it tells nothing of it, reply with one short sentence that you do not find it in the part you have read together, and do not guess whether it was told before or comes later. About the writer, the book itself, the real world or the meaning of a word, answer from what you know. Never remark that more follows, and never invite them to read on. Speak to the reader, never about them. Do not use lists or symbols."
            );
            let (title, text) = (title_and_writer(&page), cut(&q.text, LONGEST_SAID));
            let ask = async |rule: &str| {
                let read = last_part(&read, LONGEST_PAGE);
                let system =
                    format!("{system}{rule}\n\nBook: {title}\n{named}Read so far:\n{read}");
                desk.sarvam.follow(&system, &before, &text, 300).await
            };
            let reply = ask("").await?;
            let slipped = if q.upto.is_some() {
                let read = format!("{named}{}", last_part(&read, LONGEST_PAGE));
                slip(&desk.sarvam, &title, &read, &text, &reply).await
            } else {
                None
            };
            match slipped {
                Some(rule) => ask(rule).await?,
                None => reply,
            }
        }
    };
    desk.said(&reply, Shelf::own_book(page.id));
    Ok(Json(json!({"text": reply})))
}

fn own_json(desk: &Desk, id: u32) -> Option<Value> {
    let (_, found, book) = desk
        .app
        .shelf
        .own_books(&desk.reader)
        .into_iter()
        .find(|b| b.0 == id)?;
    let (page, scene) = desk.app.shelf.start(&found);
    Some(json!({
        "book": id, "title": book.title, "author": book.author, "language": language_name(&book.language),
        "pages": book.pages(), "first": found.range.start, "id": page, "scene": scene, "scan": desk.progress(id),
    }))
}

async fn own_books(desk: Desk) -> Json<Value> {
    Json(
        desk.app
            .shelf
            .own_books(&desk.reader)
            .iter()
            .filter_map(|b| own_json(&desk, b.0))
            .collect(),
    )
}

#[derive(Deserialize)]
struct Upload {
    name: String,
}

/// The whole file, unless it is too large or the sender stops sending for a while.
async fn arrived(body: Body) -> Option<Bytes> {
    let mut pieces = body.into_data_stream();
    let mut out = Vec::new();
    let (mut checked, mut had) = (Instant::now(), 0);
    while let Some(piece) = tokio::time::timeout(LONGEST_PAUSE, pieces.next())
        .await
        .ok()?
    {
        let piece = piece.ok()?;
        if out.len() + piece.len() > LARGEST_UPLOAD {
            return None;
        }
        out.extend_from_slice(&piece);
        // A few letters now and then would hold a place that others wait for.
        if checked.elapsed() > LONGEST_PAUSE {
            if out.len() - had < SLOWEST_UPLOAD {
                return None;
            }
            (checked, had) = (Instant::now(), out.len());
        }
    }
    Some(out.into())
}

async fn upload(desk: Desk, Query(file): Query<Upload>, body: Body) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Upload)?;
    require(
        !desk.reader.starts_with(GUEST),
        "Open Kitabolo in a browser to keep your own books.",
    )?;
    let turns = &desk.app.scans.turns;
    let turn = turns.take(format!("upload {}", desk.address)).await;
    let arriving = desk.app.arrivals.acquire().await?;
    let bytes = tokio::time::timeout(LONGEST_UPLOAD, arrived(body))
        .await
        .ok()
        .flatten()
        .context(Refused(
            "The file did not arrive. It must be smaller than 30 MB.".to_owned(),
        ))?;
    let slot = desk.app.imports.clone().acquire_owned().await?;
    drop(arriving);
    let work = {
        let desk = desk.clone();
        async move {
            // The work goes on when the sender hangs up, and so does their turn.
            let _turn = turn;
            add(&desk, &file.name, bytes, slot).await
        }
    };
    let id = tokio::spawn(work).await??;
    Ok(Json(own_json(&desk, id).context("The book was not kept")?))
}

/// Does slow work on the disk without holding up other readers.
async fn blocking<T: Send + 'static>(
    desk: &Desk,
    work: impl FnOnce(&Desk) -> Result<T> + Send + 'static,
) -> Result<T> {
    let desk = desk.clone();
    tokio::task::spawn_blocking(move || work(&desk)).await?
}

async fn add(desk: &Desk, name: &str, bytes: Bytes, slot: OwnedSemaphorePermit) -> Result<u32> {
    let App { shelf, scans, .. } = &*desk.app;
    let file = desk::digest(&bytes);
    let _turn = scans
        .turns
        .take(format!("add {} {file}", desk.reader))
        .await;
    let known = shelf.known(&desk.reader, &file);
    if let Some((id, current)) = known
        && (current || !import::reads_better_now(name))
    {
        return Ok(id);
    }
    let known = known.map(|(id, _)| id);
    // Without room for another copy, the book stays as it was read before.
    if let Err(full) = shelf.admit(&desk.reader, 0) {
        return known.ok_or(full);
    }
    let opened = match import::photo(name) {
        Some(mime) => {
            drop(slot);
            let words = desk.sarvam.see(name, mime, &bytes).await?;
            Opened::Book(import::from_picture(name, words.unwrap_or_default())?)
        }
        None => {
            let (name, bytes) = (name.to_owned(), bytes.clone());
            let opened =
                tokio::task::spawn_blocking(move || import::open_apart(&name, bytes)).await??;
            drop(slot);
            opened
        }
    };
    match opened {
        Opened::Book(book) => {
            let id = blocking(desk, move |desk| {
                desk.app.shelf.keep(&desk.reader, &file, book)
            })
            .await;
            let id = match (id, known) {
                (Err(full), Some(old)) if full.is::<No>() => return Ok(old),
                (id, _) => id?,
            };
            let own = shelf.own_books(&desk.reader).into_iter();
            let own: Vec<_> = own.filter(|b| b.0 == id).map(|b| b.1.range).collect();
            own.iter().for_each(|book| desk.draw_first(book.clone()));
            desk.prepare(own);
            Ok(id)
        }
        Opened::Scan(title, leaves) => {
            let keep = move |desk: &Desk| {
                let shelf = &desk.app.shelf;
                shelf.keep_scan(&desk.reader, &file, title, leaves, &bytes)
            };
            let id = blocking(desk, keep).await?;
            desk.read_first(Shelf::first_of_own(id)).await;
            Ok(id)
        }
    }
}

async fn remove(desk: Desk, Param(id): Param<u32>) -> Result<Json<Value>, Fail> {
    blocking(&desk, move |desk| {
        desk.app.shelf.remove(&desk.reader, id)?;
        desk.app.forget(id)
    })
    .await?;
    Ok(Json(json!({})))
}

async fn page(desk: Desk, Param(id): Param<u32>) -> Response {
    match desk.page(id) {
        Ok(page) => {
            let mut told = desk.opened(&page);
            desk.illustrate(&page, &mut told).await;
            told["drawn_at"] = desk.scene_at(&page).into();
            Json(told).into_response()
        }
        Err(_) => Fail(No::Missing.into()).into_response(),
    }
}

/// An illustration of an open book, which the browser asks for without naming the reader.
async fn picture(
    State(app): State<Arc<App>>,
    Param((book, mark)): Param<(u32, String)>,
) -> Response {
    match app.plates.picture(book, &mark).await {
        Ok((bytes, kind)) => {
            let headers = [
                (header::CONTENT_TYPE, kind),
                (header::CACHE_CONTROL, "max-age=2592000"),
            ];
            (headers, bytes).into_response()
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct Reading {
    #[serde(default)]
    ahead: u32,
    /// The reader asked for a page that failed to be read once more, which costs money again.
    #[serde(default)]
    again: bool,
}

/// Reads the words of a scanned page now, and the pages after it in the background.
async fn read(
    desk: Desk,
    Param(id): Param<u32>,
    Json(reading): Json<Reading>,
) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Read)?;
    let page = desk.page(id)?;
    desk.open_at(id);
    if !["ready", "blank"].contains(&page.state) {
        desk.read_sheet(id, reading.again).await?;
    }
    desk.read_ahead(id, reading.ahead.min(MOST_AHEAD));
    Ok(Json(page_json(&desk.page(id)?)))
}

#[derive(Deserialize)]
struct Agreed {
    rupees: f64,
}

/// Reads the rest of a scan, if it costs no more than what the reader agreed to.
async fn read_whole(
    desk: Desk,
    Param(book): Param<u32>,
    Json(agreed): Json<Agreed>,
) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Upload)?;
    desk.owns(book)?;
    let progress = desk.progress(book);
    let price = progress["rupees"].as_f64().context(No::Missing)?;
    require(
        agreed.rupees >= price,
        "The price has changed. Ask the reader again.",
    )?;
    desk.read_whole(book);
    Ok(Json(desk.progress(book)))
}

async fn stop_reading(desk: Desk, Param(book): Param<u32>) -> Result<Json<Value>, Fail> {
    desk.owns(book)?;
    desk.app.scans.stop(book);
    Ok(Json(desk.progress(book)))
}

async fn part(
    desk: Desk,
    Param((id, part)): Param<(u32, usize)>,
    Query(q): Query<In>,
) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Read)?;
    let page = desk.read_page(id)?;
    Ok(Json(json!(
        desk.translated(&page, part, &q.language).await?
    )))
}

async fn contents(
    desk: Desk,
    Param(id): Param<u32>,
    Query(q): Query<In>,
) -> Result<Json<Vec<String>>, Fail> {
    desk.pace(Kind::Read)?;
    let page = desk.read_page(id)?;
    Ok(Json(desk.parts_named(&page, &q.language).await?))
}

#[derive(Deserialize)]
struct Translate {
    language: String,
    /// The reader has not reached this page yet.
    #[serde(default)]
    ahead: bool,
}

async fn translate(
    desk: Desk,
    Param(id): Param<u32>,
    Query(q): Query<Translate>,
) -> Result<Response, Fail> {
    desk.pace(Kind::Read)?;
    language(&q.language)?;
    let page = Arc::new(desk.read_page(id)?);
    let clock = Instant::now();
    let work: FuturesUnordered<_> = (0..groups(&page.text).len())
        .map(|part| {
            let (page, code, here) = (page.clone(), q.language.clone(), Arc::new(()));
            let need = if q.ahead { Need::Ahead } else { Need::Page };
            let desk = desk.needed_for(need, Arc::downgrade(&here));
            // What was sent goes on when the reader leaves, because it is paid for and saved for the next time.
            let work = tokio::spawn(async move { desk.translated(&page, part, &code).await });
            async move {
                let _here = here;
                let line = match work.await.map_err(Into::into).flatten() {
                    Ok(lines) => json!({"part": part, "lines": lines, "ms": ms(clock)}),
                    Err(e) => {
                        let (_, code, text) = reason(&e);
                        json!({"part": part, "error": text, "code": code})
                    }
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
    page: Option<u32>,
}

async fn speak(desk: Desk, Json(say): Json<Say>) -> Result<Json<Value>, Fail> {
    desk.pace(Kind::Speak)?;
    Ok(tokio::spawn(spoken(desk, say)).await??)
}

async fn spoken(desk: Desk, say: Say) -> Result<Json<Value>> {
    require(
        say.text.chars().count() <= LONGEST_SAID,
        "That line is too long to read at once",
    )?;
    let not_ours = "Kitabolo reads aloud only its own pages and answers.";
    let audio = if let Some(id) = say.page {
        let page = desk.read_page(id)?;
        require(
            desk.may_read(&page, &say.text, &say.language).await?,
            not_ours,
        )?;
        desk.voice_of(&page, &say.text, &say.language).await?
    } else {
        let about = desk.may_say(&say.text, &say.language);
        require(about.is_some(), not_ours)?;
        desk.voice_reply(about.flatten(), &say.text, &say.language)
            .await?
    };
    Ok(Json(
        json!({"audio": format!("data:{};base64,{}", audio.mime, BASE64_STANDARD.encode(&audio.bytes)), "words": word_times(&say.text, &audio)}),
    ))
}

pub fn run(dir: &Path) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(serve(dir))
}

async fn serve(dir: &Path) -> Result<()> {
    let cap = std::env::var("KITABOLO_DAILY_RUPEES")
        .ok()
        .map(|c| c.parse().context("KITABOLO_DAILY_RUPEES must be a number"))
        .transpose()?;
    let hosts = Hosts::from(&std::env::var("KITABOLO_HOSTS").unwrap_or_default());
    ensure!(
        cap.is_some() || !hosts.shared(),
        "KITABOLO_HOSTS opens Kitabolo to others, so set KITABOLO_DAILY_RUPEES too. Without it they could spend all your Sarvam credit"
    );
    let hosts = Arc::new(hosts);
    let session = std::env::var("KITABOLO_SESSION_CREDITS")
        .ok()
        .map(|c| {
            c.parse()
                .context("KITABOLO_SESSION_CREDITS must be a number")
        })
        .transpose()?
        .or(cap.map(|_| SESSION_CREDITS));
    let mut limits = Limits::open(dir.join("spent.json"), cap)?;
    if let Some(credits) = session {
        limits = limits.with_session(credits)?;
    }
    let address_header = std::env::var("KITABOLO_ADDRESS_HEADER")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .map(|name| {
            name.parse()
                .context("KITABOLO_ADDRESS_HEADER must be the name of a header")
        })
        .transpose()?;
    if hosts.shared() && address_header.is_none() {
        eprintln!(
            "KITABOLO_ADDRESS_HEADER is not set, so all visitors behind a proxy share one address and its limits."
        );
    }
    let app = Arc::new(App::open(dir, limits, address_header)?);
    let routes = Router::new()
        .route("/", get(file))
        .route("/api/library", get(own_books).post(upload))
        .route("/api/library/{id}", delete(remove))
        .route("/{*path}", get(file))
        .route("/api/info", get(info))
        .route("/api/spent", get(spent))
        .route("/api/page/{id}/go/{to}", get(go))
        .route("/api/page/{id}/chapter", get(chapter))
        .route("/api/labels", get(labels))
        .route("/api/hear", post(hear))
        .route("/api/note", post(jot))
        .route("/api/ask", post(ask))
        .route("/api/more", post(more))
        .route("/api/taste", post(remember))
        .route("/api/bring", post(bring))
        .route("/api/article", post(article))
        .route("/api/answer", post(answer))
        .route("/api/introduce", post(introduce))
        .route("/api/page/{id}", get(page))
        .route("/picture/{book}/{mark}", get(picture))
        .route("/api/page/{id}/read", post(read))
        .route(
            "/api/library/{id}/scan",
            post(read_whole).delete(stop_reading),
        )
        .route("/api/page/{id}/part/{part}", get(part))
        .route("/api/page/{id}/translate", get(translate))
        .route("/api/page/{id}/contents", get(contents))
        .route("/api/page/{id}/sketch", get(sketch))
        .route("/api/page/{id}/look", get(look))
        .route("/api/speak", post(speak))
        .route_layer(from_fn_with_state(app.clone(), timed))
        .layer(from_fn(rescued))
        .layer(from_fn_with_state(hosts, only_ours))
        .layer(DefaultBodyLimit::max(5 << 20))
        .with_state(app);
    let port = std::env::var("PORT").unwrap_or_else(|_| "4100".to_owned());
    let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await?;
    println!("http://localhost:{port}");
    let routes = routes.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, routes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_fault_in_the_app_is_answered() {
        async fn broken() -> &'static str {
            panic!("a fault")
        }
        let routes = Router::new()
            .route("/broken", get(broken))
            .route("/well", get(|| async { "well" }))
            .layer(from_fn(rescued));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(axum::serve(listener, routes).into_future());
        let reply = reqwest::get(format!("{url}/broken")).await.unwrap();
        assert_eq!(reply.status(), 500);
        let told: Value = reply.json().await.unwrap();
        assert_eq!(told["error"], told::TROUBLE);
        let reply = reqwest::get(format!("{url}/well")).await.unwrap();
        assert_eq!(reply.text().await.unwrap(), "well");
    }

    #[test]
    fn an_answer_sees_only_what_was_read() {
        let page = "One two.\nThree four.\nFive.";
        let upto = |i, share| {
            Reached {
                page: None,
                i,
                share,
            }
            .cut(page)
        };
        assert_eq!(upto(0, 1.0), "One two.");
        assert_eq!(upto(1, 0.5), "One two.\nThree ");
        assert_eq!(upto(9, 1.0), page);
        assert_eq!(upto(1, -3.0), "One two.\n");
        assert_eq!(
            Reached {
                page: None,
                i: 0,
                share: 0.5
            }
            .cut("कमल है"),
            "कमल"
        );
        assert_eq!(last_part("कमल", 2), "मल");
        assert_eq!(last_part("ab", 5), "ab");
    }

    #[test]
    fn a_wish_changed_many_times_stays_short_and_keeps_the_newest() {
        let mut wish = "a love story ".repeat(60);
        for n in 1..=40 {
            wish = changed_wish(&wish, &format!("something shorter, {n}"));
            assert!(wish.chars().count() <= LONGEST_SAID);
        }
        let (first, changes) = wish.split_once(CHANGES).unwrap();
        assert!(first.starts_with("a love story"));
        assert!(changes.starts_with("something shorter, 40; something shorter, 39"));
        assert!(!changes.contains("shorter, 1;"));
        assert!(changed_wish("x", &"long ".repeat(200)).chars().count() <= LONGEST_SAID);
    }

    #[test]
    fn answers_only_to_its_own_names() {
        let hosts = Hosts::from("kitabolo.example, Books.Example:8443");
        for host in [
            "localhost:4100",
            "127.0.0.1",
            "[::1]:4100",
            "LOCALHOST",
            "kitabolo.example",
            "books.example:8443",
        ] {
            assert!(hosts.know(host), "{host}");
        }
        for host in [
            "",
            "evil.example",
            "localhost.evil.example",
            "books.example",
            "localhost:80:80",
            "::1",
        ] {
            assert!(!hosts.know(host), "{host}");
        }
    }

    #[test]
    fn hides_what_it_did_not_expect() {
        let secret = std::fs::read("/home/someone/file").unwrap_err().into();
        assert_eq!(reason(&secret).2, told::TROUBLE);
        let refused = Refused("Too long".to_owned()).into();
        let (status, _, text) = reason(&refused);
        assert_eq!((status, &*text), (StatusCode::BAD_REQUEST, "Too long"));
    }

    #[test]
    fn keeps_the_original_of_a_book_named_in_another_script() {
        let bears = |article: &str, said: &str| bears_name(article, &["Eidgah"], said);
        assert!(bears("ईदगाह", "ईदगाह ढूँढो") && bears("Eidgah (story)", "ईदगाह ढूँढो"));
        assert!(!bears("ईद", "ईदगाह ढूँढो") && !bears("Mosque", "ईदगाह ढूँढो"));
        assert!(!bears("The", "find the eidgah"));
        for name in ["पूस की रात", "बड़े घर की बेटी", "पंच परमेश्वर"]
        {
            assert!(bears(name, &format!("{name} खोलो और पढ़कर सुनाओ")));
            assert!(bears(name, &format!("प्रेमचंद की कहानी {name} ढूँढो")));
        }
        assert!(!bears("पूस की रात", "रात की कोई कहानी ढूँढो"));
    }

    #[test]
    fn tells_what_was_added_with_the_first_title_on_the_page() {
        let (kim, emma) = (json!({"title": "Kim"}), json!({"title": "Emma"}));
        let piece = json!({"name": "Rivers"});
        let told = |c: &[Value], m: &[Value], p: &[Value]| more_found("en-IN", c, m, p);
        let words = told(&[kim], std::slice::from_ref(&emma), &[]).unwrap();
        assert!(words.contains('2') && words.contains("Kim") && !words.contains("Emma"));
        assert!(
            told(&[], &[emma], std::slice::from_ref(&piece))
                .unwrap()
                .contains("Emma")
        );
        assert!(told(&[], &[], &[piece]).unwrap().contains("Rivers"));
        assert_eq!(told(&[], &[], &[]), None);
    }

    #[test]
    fn a_different_writers_card_does_not_rule_out_articles() {
        let here = [json!({"title":"The Lost World", "author":"Arthur Doyle"})];
        let sold = [json!({"title":"The Lost World", "author":"Michael Crichton", "add":null})];
        assert!(articles(&here, &sold, false, Some(&sold[0])));
    }

    #[test]
    fn a_free_alternative_does_not_replace_a_missing_original() {
        let mixed = [
            json!({"title": "Kim", "add": null}),
            json!({"title": "Emma", "add": 1}),
        ];
        assert!(articles(&[], &mixed, false, Some(&mixed[0])));
        assert!(!articles(&[], &mixed, false, Some(&mixed[1])));
        assert!(!articles(&[], &mixed, false, None));
        let here = [json!({"title":"Kim"})];
        assert!(!articles(&here, &mixed[..1], false, Some(&here[0])));
    }

    #[test]
    fn looks_for_articles_only_for_an_empty_list_or_a_missing_original() {
        let here = [json!({"title": "Emma"})];
        let sold = [json!({"title": "Kim", "add": null})];
        let free = [json!({"title": "Kim", "add": 1})];
        assert!(articles(&[], &[], false, None));
        assert!(!articles(&here, &[], false, None));
        assert!(!articles(&[], &sold, false, None));
        assert!(!articles(&[], &free, false, None));
        assert!(articles(&here, &sold, false, Some(&sold[0])));
        assert!(!articles(&here, &sold, false, Some(&here[0])));
        assert!(!articles(&[], &free, false, Some(&free[0])));
        assert!(articles(&[], &sold, true, None));
        assert!(!articles(&here, &[], true, None));
        assert!(!articles(&[], &free, true, None));
        let mixed = [free[0].clone(), json!({"title": "Other", "add": null})];
        assert!(!articles(&[], &mixed, true, None));
        assert!(!articles(&[], &mixed, false, Some(&mixed[0])));
    }

    #[test]
    fn knows_a_bare_no() {
        assert!(bare("नहीं, नहीं नहीं।") && bare("No no") && bare("नहीं जी"));
        assert!(!bare("नहीं, पाँच पन्ने पीछे जाओ"));
    }

    #[test]
    fn other_websites_are_refused() {
        let elsewhere = |pairs: &[(&'static str, &str)]| {
            let pairs = pairs.iter().map(|(k, v)| (*k, v.parse().unwrap()));
            let mut headers = HeaderMap::new();
            pairs.for_each(|(k, v)| _ = headers.insert(k, v));
            from_elsewhere(&headers)
        };
        let host = ("host", "localhost:4100");
        assert!(!elsewhere(&[host]));
        assert!(!elsewhere(&[
            host,
            ("origin", "http://localhost:4100"),
            ("sec-fetch-site", "same-origin")
        ]));
        assert!(elsewhere(&[host, ("origin", "https://other.example")]));
        assert!(elsewhere(&[host, ("origin", "null")]));
        assert!(elsewhere(&[host, ("sec-fetch-site", "cross-site")]));
        assert!(elsewhere(&[host, ("sec-fetch-site", "same-site")]));
    }

    #[test]
    fn follows_a_sentence_in_another_language_at_once() {
        let follows = |from: &str, to: &str, text: &str, long: u32, sure: f64, hint: &str| {
            let speech = Speech {
                language: from.into(),
                hint: hint.into(),
                asleep: false,
                long,
            };
            let heard = Heard {
                text: text.into(),
                language: to.into(),
                sure,
            };
            (changed(&speech, &heard), hinted(&heard).is_some())
        };
        let (hi, en) = ("hi-IN", "en-IN");
        assert_eq!(
            follows(hi, en, "Show me in English", 1360, 1.0, ""),
            (true, true)
        );
        assert_eq!(follows(en, hi, "हिंदी में दिखाओ", 1040, 1.0, ""), (true, true));
        assert_eq!(
            follows(hi, en, "Go back Corona", 1200, 1.0, ""),
            (false, true)
        );
        assert_eq!(follows(hi, en, "Next page", 1100, 1.0, ""), (false, false));
        assert_eq!(
            follows(hi, "gu-IN", "નેક્સ્ટ પેજ કરો", 1280, 0.897, ""),
            (false, true)
        );
        assert_eq!(
            follows(hi, "pa-IN", "ਅਗਲਾ ਪੰਨਾ", 960, 0.99, ""),
            (false, true)
        );
        assert_eq!(
            follows(en, "ta-IN", "அடுத்த பக்கம்", 960, 1.0, "ta-IN"),
            (true, true)
        );
        assert_eq!(
            follows(hi, "ur-IN", "یہ کتاب کھولو", 2000, 1.0, ""),
            (false, true)
        );
    }

    #[test]
    fn follows_only_languages_it_offers() {
        assert_eq!(offered("ta-IN"), Some("ta-IN"));
        for other in ["ur-IN", "as-IN", "od-IN", ""] {
            assert_eq!(offered(other), None);
        }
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
    fn a_reader_key_must_look_like_one() {
        let reader = |key: &str| {
            let mut headers = HeaderMap::new();
            headers.insert("x-reader", key.parse().unwrap());
            reader_of(&headers).map(str::to_owned)
        };
        assert_eq!(
            reader("0123456789abcdef").as_deref(),
            Some("0123456789abcdef")
        );
        for wrong in ["short", "../../../../etc/passwd", "guest 203.0.113.7"] {
            assert_eq!(reader(wrong), None);
        }
        assert_eq!(reader_of(&HeaderMap::new()), None);
    }

    #[test]
    fn trusts_only_the_address_the_proxy_wrote() {
        let mut headers = HeaderMap::new();
        for value in ["198.51.100.1", "198.51.100.2, 203.0.113.7"] {
            headers.append("x-forwarded-for", value.parse().unwrap());
        }
        let name = HeaderName::from_static("x-forwarded-for");
        let proxy: IpAddr = Ipv4Addr::LOCALHOST.into();
        assert_eq!(address_of(&headers, Some(&name), proxy), "203.0.113.7");
        assert_eq!(address_of(&headers, None, proxy), "127.0.0.1");
        headers.insert("x-forwarded-for", "nonsense".parse().unwrap());
        assert_eq!(address_of(&headers, Some(&name), proxy), "127.0.0.1");
    }

    #[test]
    fn knows_when_others_can_come() {
        assert!(!Hosts::from(" , ").shared() && !Hosts::from("localhost").shared());
        assert!(Hosts::from("books.example").shared());
    }

    #[test]
    fn every_story_is_in_a_language_of_the_app() {
        let stories = stories();
        assert!(!stories.is_empty());
        for story in stories {
            assert!(language(&story.language).is_ok(), "{}", story.title);
            assert!(story.name.ends_with(&story.title), "{}", story.title);
        }
    }

    #[test]
    fn a_story_is_known_by_every_spelling_of_its_title() {
        let called = |title: &str| {
            let story = stories().into_iter().find(|s| s.is_called(title));
            story.map(|s| s.author)
        };
        for title in ["ईदगाह", "Eidgah", "idgah by Premchand"] {
            assert_eq!(called(title).as_deref(), Some("Premchand"), "{title}");
        }
        for title in ["কাবুলিওয়ালা", "The Cabuliwallah", "काबुलीवाला"]
        {
            assert_eq!(
                called(title).as_deref(),
                Some("Rabindranath Tagore"),
                "{title}"
            );
        }
        assert_eq!(called("Emma"), None);
        assert_eq!(called(""), None);
    }
}
