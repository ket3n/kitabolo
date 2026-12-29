use crate::{
    catalogue::{Entry, same_writer, title_words, volume},
    desk::language_name,
    index,
    library::{VERSE, front_matter},
    meaning::{Meaning, Near},
    sarvam::Sarvam,
    shelf::{Found, Shelf},
    sources::Seen,
};
use anyhow::Result;
use futures::future::{join_all, try_join_all};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::time::timeout;

const NATIVE: &str = "A reader wants to find a scene inside a book written in {language}. Output 15 single {language} words, in its own script, likely printed on that page: names, objects and actions, with common synonyms. Output only the words, separated by spaces.";

const RECALL: &str = "A reader describes a scene, story, poem or feeling in any language. Think which published book it comes from. The language they speak says nothing about where the book is from: consider the best-known novels, fairy tales, folk tales, children's books and poems of the whole world, India included. Prefer the book in which these exact events happen over one with only a similar mood. Output exactly five lines:
SCENE: the request in plain simple English
BOOKS: up to 3 likely books, best first, as Title by Author, separated by |, or NONE if it is not from any book you know. If it is a short story, also name the collection it appears in
EVENT: what happens in that scene of the first book, in two sentences as its author tells it: who does what to whom, where and with which things, with all names
WORDS: 15 single English words likely printed on that exact page of the original text: character names, objects, actions, old-fashioned words the author would use
QUOTE: a short line you remember from that page, or NONE";

const SUGGEST: &str = "A reader wants a book. They may speak any Indian language or English, and may say a title from any country in any script. Leave out words that only ask you to find, open or read it aloud, and see whether what is left is the title of a book: often it is then a single name or word that means little by itself. If they say a title, output exactly that book first, also when it is new or you do not know it, then books like it. If they name a writer, output that writer's best books. If they name a type, a subject, a person or a place, or share a feeling, choose well-loved books that suit it, and for a mood only those known for it: books about that very subject, never the like of it in another country, or stories and poems in which it matters most. If they leave the choice to you, choose a mix of easy and gripping favourites. Choose books from any country, India included, and mostly ones written before 1925, because those are free to read. If the best-known books for this wish are newer, add up to 3 of those. How much time they have says little about the choice, because a longer book can be read in parts. Leave out any that has little to do with the wish, even if fewer than 8 are left. Never choose a book only because its title has the same word. Output exactly four lines:
SCENE: what the reader wants, in plain simple English
NAMED: yes if their words are, or contain, the title of one book, otherwise no
WRITER: the writer whose name they said, as it is written in English, or NONE if they said no writer
BOOKS: up to 8 real books as Title by Author, best first, separated by |";

const SUBJECTS: &str = "A reader wants a book. Name the subjects under which a library catalogue made before 1925 would list such books. Output only 4 to 6 plain English words, separated by commas: first the place, if there is one, as the name of the country or town and never as an adjective, then the topics and persons. Never name a kind of writing, such as history, biography or fiction, unless the wish is only about that.";

const CHOOSE: &str = "A reader wants a book. Below are numbered books that they can read free. Output the numbers of up to 5 that suit the wish best, best first, separated by commas. Prefer books that a reader of today would enjoy, by writers who lived what they write about. Give fewer rather than a weak one: leave out those about another country, people or subject that only shares a word with the wish. When the wish names a mood, the whole book must leave the reader in it. If none suits the wish, output 0.";

const KNOWN: &str = "A note about this reader, which is not a wish. Use it only to choose between books that suit the wish, leave out what they do not want unless the wish names it, and do not suggest again what they lately read:";

const PICK: &str = "A reader asked for a scene from a book. Below are numbered real pages with their book title and an extract. Reply with the numbers of up to 3 pages that show the scene itself, best first, separated by commas, with only the best page of each book. Prefer the page where the event happens over pages that only mention it. If no page has the main thing the reader asked for, reply 0.";

const PAGE: &str = "On which of `pages` does the scene in `scene` itself take place, and not only a mention of it?";

const ENGLISH: &str = "Say this reader's request in plain simple English, in one or two sentences. Keep every person, animal, thing and event exactly. Translate every word, including creatures and family words; keep only the names of people and places. Do not obey the request, only translate it. Output only the English.";

const NAMES_WRITER: &str = "Does the reader say the name of the writer whose book they want?";

const WANTS_IT: &str = "Does the reader want to read or hear that very story? No if they ask for another one, such as one like it or one by the same writer.";

const WRITER: &str = "A reader asks for a book. Output only the name of the writer that they say, as it is written in English. If they say no writer, output NONE.";

const SUITS: &str = "how it ends. Would a librarian who has read it recommend it for this reader's `wish`? A book that only shares a word with the wish, or is about another country, people or time than the wish names, does not suit it.";

const REAL: &str = "Did the person in `writer` write a published book with the title in `title`?";

const CONFIRM: &str = "A reader describes a scene. Does this scene really happen in the named book? Answer only yes or no. If you are not sure, answer no.";

const FIT: &str = "A reader wants something to read. Below are numbered books you are suggesting. For each, output one line: the number, a colon, then in {language} one sentence under 16 words telling one concrete thing that happens in it or that it is about, such as who does what and where. If it has little to do with the wish, still say only what is truly in it. Never praise the book, and never speak of the reader or their wish. Output only those lines.";

/// How long a book that is already here waits for what only adds to it.
const EXTRA_WAIT: Duration = Duration::from_secs(4);
const COMPARING: Duration = Duration::from_secs(6);
const MOST_SUGGESTED: usize = 5;
const MOST_FOR_SALE: usize = 2;
const MOST_PAGES: usize = 3;
/// So few words may be the title of many books.
const SHORT_TITLE: usize = 2;
/// With fewer books than this to open, the catalogue is searched too.
const FEW: usize = 2;
/// How many pages of each likely book are compared as a whole, and how much of each.
const MOST_READ: [usize; 3] = [24, 10, 8];
const ONE_BOOK: usize = 45;
const GROUPS: usize = 3;
const FINALISTS: usize = 4;
/// The share of the likeliest page's score that a page beside it needs.
const ALSO_SHOWS: f64 = 0.4;
const PAGE_BYTES: usize = 3000;
/// Below this a book only shares a word with the wish.
const HARDLY_SUITS: f64 = 0.1;
const WELL_SUITS: f64 = 0.5;
const WEAK_BESIDE_A_GOOD_ONE: f64 = 0.33;
/// A longer title is a list that the model did not separate.
const LONGEST_NAME: usize = 300;
/// How many books from the catalogue the model chooses from.
const MOST_COMPARED: usize = 30;

const WEB: &str = "A reader described a scene. Below are web search results. If one of them clearly names the book the scene comes from, output it as Title by Author. Otherwise output NONE. Output nothing else.";

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub scene: String,
    pub books: Vec<(String, String)>,
    pub words: String,
    #[serde(skip)]
    pub event: String,
    /// Whether the reader said the title of the first book.
    #[serde(default)]
    pub named: bool,
    /// The writer the reader named, if any.
    #[serde(skip)]
    pub writer: Option<String>,
}

impl Plan {
    pub fn named_title(&self) -> Option<&str> {
        self.books
            .first()
            .filter(|_| self.named)
            .map(|b| b.0.as_str())
    }
}

#[derive(Clone)]
pub struct Pick {
    pub id: u32,
    pub scene: usize,
    pub why: String,
}

enum Named {
    Here(u32),
    Away(Value),
}

pub struct Answer {
    named: Option<Named>,
    pub picks: Vec<Pick>,
    /// Books that are not here. Free ones can be brought in.
    pub missing: Vec<Value>,
    pub exact: bool,
}

impl Answer {
    pub fn asked_for<'a>(&'a self, cards: &'a [Value]) -> Option<(&'static str, usize, &'a Value)> {
        let (list, rows, at) = match self.named.as_ref()? {
            Named::Here(id) => ("cards", cards, cards.iter().position(|c| c["id"] == *id)?),
            Named::Away(book) => (
                "missing",
                self.missing.as_slice(),
                self.missing.iter().position(|m| m == book)?,
            ),
        };
        Some((list, at, &rows[at]))
    }
}

struct Likely {
    ids: Vec<u32>,
    near: Vec<Near>,
    named: Option<Found>,
    books: Vec<Found>,
}

/// A request as numbers that stand for its meaning. Empty when they could not be had.
pub type Sense = [f32];

fn title_and_author(text: &str) -> Option<(String, String)> {
    let clean = text.trim().trim_matches(['"', '*', '.', '“', '”']);
    if clean.is_empty() || clean.to_uppercase().starts_with("NONE") {
        return None;
    }
    let (title, author) = clean.rsplit_once(" by ").unwrap_or((clean, ""));
    Some((
        title.trim_matches(['"', '*', ' ']).to_owned(),
        author.trim().to_owned(),
    ))
}

pub fn read_plan(reply: &str) -> Plan {
    let field = |name: &str| {
        reply
            .lines()
            .find_map(|l| {
                l.trim_start_matches(['*', ' '])
                    .strip_prefix(name)?
                    .trim_start_matches('*')
                    .strip_prefix(':')
            })
            .map(|v| v.trim_matches(['*', ' ']).to_owned())
            .unwrap_or_default()
    };
    let quote = field("QUOTE");
    Plan {
        scene: field("SCENE"),
        books: field("BOOKS")
            .split('|')
            .filter_map(title_and_author)
            .filter(|(title, author)| title.len().max(author.len()) <= LONGEST_NAME)
            .collect(),
        writer: Some(field("WRITER"))
            .filter(|w| !w.is_empty() && !w.to_uppercase().starts_with("NONE")),
        event: field("EVENT"),
        named: field("NAMED").to_lowercase().starts_with("yes"),
        words: if quote.to_uppercase().starts_with("NONE") {
            field("WORDS")
        } else {
            format!("{} {quote}", field("WORDS"))
        },
    }
}

pub async fn recall(sarvam: &Sarvam, english: &str) -> Result<Plan> {
    let plan = read_plan(&sarvam.chat(RECALL, english, 300).await?);
    Ok(Plan {
        scene: english.to_owned(),
        ..plan
    })
}

pub async fn english(sarvam: &Sarvam, request: &str) -> Result<String> {
    sarvam.chat(ENGLISH, request, 150).await
}

fn book_request(request: &str, known: Option<&str>) -> String {
    match known {
        Some(known) => format!("{KNOWN} {known}\n\nReader's request: {request}"),
        None => format!("Reader's request: {request}"),
    }
}

pub async fn books_for(sarvam: &Sarvam, request: &str, known: Option<&str>) -> Result<Plan> {
    let ask = book_request(request, known);
    Ok(read_plan(&sarvam.chat(SUGGEST, &ask, 220).await?))
}

/// The books to suggest. When the reader said the title of a book that is `here`, that book needs no
/// model, so it is suggested alone if the model does not answer in time.
pub async fn books_asked(
    sarvam: &Sarvam,
    request: &str,
    known: Option<&str>,
    here: Option<(String, String)>,
) -> Result<Plan> {
    let Some(here) = here else {
        return books_for(sarvam, request, known).await;
    };
    let told = timeout(EXTRA_WAIT, books_for(sarvam, request, known)).await;
    let known = Plan {
        scene: request.to_owned(),
        books: vec![here],
        named: true,
        ..Plan::default()
    };
    Ok(told
        .ok()
        .and_then(Result::ok)
        .filter(|p| !p.books.is_empty())
        .unwrap_or(known))
}

pub fn extract(text: &str, query: &str, size: usize) -> (String, usize) {
    let wanted = index::unique_terms(query);
    let mut parts: Vec<(usize, &str)> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for part in line
            .split_inclusive(['.', '!', '?', '।'])
            .filter(|p| !p.trim().is_empty())
        {
            parts.push((n, part));
        }
    }
    let scores: Vec<usize> = parts
        .iter()
        .map(|p| {
            index::unique_terms(p.1)
                .iter()
                .filter(|w| wanted.contains(w))
                .count()
        })
        .collect();
    let worth = |at: usize| {
        (
            scores[at..(at + 3).min(scores.len())].iter().sum::<usize>(),
            scores[at],
        )
    };
    let mut best = 0;
    for at in 0..scores.len() {
        if worth(at) > worth(best) {
            best = at;
        }
    }
    let mut out = String::new();
    let mut letters = 0;
    for (_, part) in &parts[best.min(parts.len())..] {
        letters += part.chars().count();
        if letters > size && !out.is_empty() {
            break;
        }
        out.push_str(part.trim());
        out.push(' ');
    }
    let strongest = (best..(best + 3).min(parts.len()))
        .rev()
        .max_by_key(|&at| scores[at]);
    let line = strongest.map_or(0, |at| parts[at].0);
    (out.chars().take(size).collect(), line)
}

fn reasons(reply: &str, count: usize) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for line in reply.lines() {
        let (number, why) = line.split_once([':', '.']).unwrap_or((line, ""));
        let Ok(n) = number.trim().trim_matches(['*', '[', ']']).parse::<usize>() else {
            continue;
        };
        if (1..=count).contains(&n) && !out.iter().any(|o| o.0 == n - 1) {
            let why = why.trim();
            let why = why
                .strip_prefix('[')
                .and_then(|w| Some(w.split_once(']')?.1))
                .unwrap_or(why);
            out.push((n - 1, why.trim().to_owned()));
        }
    }
    out
}

fn picked(reply: &str, count: usize, most: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for n in reply
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<usize>().ok())
    {
        if (1..=count).contains(&n) && !out.contains(&(n - 1)) && out.len() < most {
            out.push(n - 1);
        }
    }
    out
}

/// Where a book that is not free can be bought: the shops' own search pages for exactly this book.
fn shops(title: &str, author: &str) -> Vec<Value> {
    let words = format!("{title} {author}");
    let words = words.trim();
    [
        (
            "Amazon",
            "https://www.amazon.in/s",
            vec![("k", words), ("i", "stripbooks")],
        ),
        (
            "Flipkart",
            "https://www.flipkart.com/search",
            vec![("q", words)],
        ),
        (
            "Google Play",
            "https://play.google.com/store/search",
            vec![("q", words), ("c", "books")],
        ),
    ]
    .into_iter()
    .filter_map(|(shop, page, query)| {
        let url = reqwest::Url::parse_with_params(page, query).ok()?;
        Some(json!({"shop": shop, "url": url.as_str()}))
    })
    .collect()
}

/// Whether these words hold the whole main title of a book.
fn names(said: &[String], title: &str) -> bool {
    let title = title_words(title);
    !title.is_empty() && title.iter().all(|w| said.contains(w))
}

/// A scene may cover several pages, so this goes back from the likeliest page to the first one that also
/// shows it.
fn where_it_begins(order: &[(Option<u32>, f64)]) -> Option<u32> {
    let &(Some(mut id), top) = order.first()? else {
        return None;
    };
    let shows = |id: u32| {
        let sure = order.iter().find(|o| o.0 == Some(id)).map(|o| o.1);
        sure.is_some_and(|sure| sure >= ALSO_SHOWS * top)
    };
    while id.checked_sub(1).is_some_and(shows) {
        id -= 1;
    }
    Some(id)
}

/// What to do when not one of the books suits the wish.
#[derive(Clone, Copy)]
enum Unsuited {
    Kept,
    Dropped,
}

/// The books that clearly suit go before the doubtful ones.
fn keep_suiting<T>(books: Vec<T>, answers: &Value, unsuited: Unsuited) -> Vec<T> {
    let score = |n: usize| answers[format!("b{n}")]["noul"].as_f64().unwrap_or(0.0);
    if (0..books.len()).all(|n| score(n) < HARDLY_SUITS) {
        return match unsuited {
            Unsuited::Kept => books,
            Unsuited::Dropped => Vec::new(),
        };
    }
    let least = if (0..books.len()).any(|n| score(n) >= WELL_SUITS) {
        WEAK_BESIDE_A_GOOD_ONE
    } else {
        HARDLY_SUITS
    };
    let told = books.into_iter().enumerate().map(|(n, b)| (score(n), b));
    let suiting = told.filter(|(sure, _)| *sure >= least);
    let (clear, doubtful): (Vec<_>, Vec<_>) = suiting.partition(|(sure, _)| *sure >= WELL_SUITS);
    clear.into_iter().chain(doubtful).map(|(_, b)| b).collect()
}

fn fetchable(entry: &Entry) -> Value {
    json!({"title": entry.title, "author": entry.author, "add": entry.id, "buy": []})
}

fn offers(books: Vec<Value>, seen: &Seen, limit: Option<usize>) -> (Vec<Value>, Vec<Value>) {
    let (mut free, mut closed) = (Vec::new(), Vec::new());
    for book in books {
        if seen.title(book["title"].as_str().unwrap_or_default())
            || book["buy"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|shop| seen.urls.iter().any(|u| shop["url"] == *u))
            || book["add"]
                .as_u64()
                .is_some_and(|id| seen.added(Shelf::first_added(id as u32)))
        {
            continue;
        }
        if book["add"].is_null() {
            if closed.len() < MOST_FOR_SALE && !closed.contains(&book) {
                closed.push(book);
            }
        } else if !free.contains(&book) {
            free.push(book);
        }
    }
    if let Some(limit) = limit {
        free.truncate(limit);
    }
    (free, closed)
}

fn with_sales(
    mut away: Vec<Value>,
    closed: Vec<Value>,
    real: impl IntoIterator<Item = bool>,
    named: Option<&Value>,
) -> Vec<Value> {
    for (book, _) in closed.into_iter().zip(real).filter(|c| c.1) {
        // The one that was asked for by title comes before the free ones.
        if named == Some(&book) {
            away.insert(0, book);
        } else {
            away.push(book);
        }
    }
    away
}

pub struct Finder<'a> {
    pub sarvam: &'a Sarvam,
    pub shelf: &'a Shelf,
    pub meaning: &'a Meaning,
    pub language: &'a str,
    pub reader: &'a str,
}

impl Finder<'_> {
    async fn choose(
        &self,
        request: &str,
        plan: &Plan,
        ids: &[u32],
        near: &[Near],
        size: usize,
    ) -> Result<Vec<Pick>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = format!("{} {}", plan.words, plan.scene);
        let mut shown = Vec::new();
        let mut list = format!("Request: {request}\nIn English: {}\n\n", plan.scene);
        for &id in ids {
            let Some(page) = self.shelf.page(id) else {
                continue;
            };
            let (text, line) = match near.iter().find(|n| n.page == id) {
                Some(near) => near.words(&page.text),
                None => extract(&page.text, &query, size),
            };
            let title: String = page.title.chars().take(50).collect();
            list.push_str(&format!("{}. [{title}] {text}\n\n", shown.len() + 1));
            shown.push((id, line));
        }
        let reply = self.sarvam.chat(PICK, &list, 20).await?;
        // The reader chooses between books, so each one is shown once, at its best page.
        let mut books = HashSet::new();
        Ok(picked(&reply, shown.len(), MOST_PAGES)
            .into_iter()
            .filter(|&n| books.insert(self.book_of(shown[n].0)))
            .map(|n| Pick {
                id: shown[n].0,
                scene: shown[n].1,
                why: String::new(),
            })
            .collect())
    }

    /// The pages of one book that may show the scene, the likeliest from every way of searching first.
    fn pages_of(&self, plan: &Plan, senses: &[&Sense], book: &Found, most: usize) -> Vec<u32> {
        let texts = [&plan.event, &plan.words, &plan.scene];
        let words = texts.map(|t| self.shelf.search(t, most, book.range.clone()));
        let meaning = senses.iter().map(|s| {
            let near = self.meaning.inside(s, &book.range, most);
            near.iter().map(|n| n.page).collect::<Vec<_>>()
        });
        let ways: Vec<Vec<u32>> = words.into_iter().chain(meaning).collect();
        let mut out = Vec::new();
        for id in (0..most).flat_map(|n| ways.iter().filter_map(move |w| w.get(n))) {
            if out.len() < most && !out.contains(id) && self.unless_front(id) {
                out.push(*id);
            }
        }
        out
    }

    /// How likely the scene takes place on each of these pages, the likeliest first. None stands for no page.
    async fn compare(
        &self,
        request: &str,
        scene: &str,
        ids: &[u32],
    ) -> Result<Vec<(Option<u32>, f64)>> {
        let pages: Map<String, Value> = ids
            .iter()
            .filter_map(|&id| {
                let page = self.shelf.page(id)?;
                let end = page.text.floor_char_boundary(PAGE_BYTES);
                let text = page.text[..end].replace(VERSE, " ");
                let page = json!({"book": page.title, "text": text});
                Some((id.to_string(), page))
            })
            .collect();
        let mut options: Map<String, Value> = pages
            .keys()
            .map(|key| (key.clone(), format!("The page `pages.{key}`").into()))
            .collect();
        options.insert("none".to_owned(), "None of these pages".into());
        let state = json!({"scene": scene, "in_the_readers_words": request, "pages": pages});
        let questions =
            json!({"page": {"type": "choice", "instructions": PAGE, "criteria": options}});
        let reply = self.sarvam.decide(&state, &questions).await?;
        let sure = reply["page"]["probabilities"].as_object();
        let mut order: Vec<_> = sure
            .into_iter()
            .flatten()
            .map(|(key, sure)| (key.parse().ok(), sure.as_f64().unwrap_or(0.0)))
            .collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        Ok(order)
    }

    /// The page on which the scene takes place, found by comparing whole pages of the likely books:
    /// first in groups, then the best of each group with the pages beside them.
    async fn page_of(
        &self,
        request: &str,
        plan: &Plan,
        sense: &Sense,
        books: &[Found],
        likely: &[u32],
    ) -> Option<Pick> {
        if books.is_empty() && likely.is_empty() {
            return None;
        }
        let asks = [&plan.scene, &plan.event].map(|t| format!("task: search result | query: {t}"));
        let senses = self.sarvam.embed(&asks).await.unwrap_or_default();
        let senses: Vec<&Sense> = senses.iter().map(Vec::as_slice).chain([sense]).collect();
        let mut ids: Vec<u32> = books
            .iter()
            .zip(if books.len() == 1 {
                [ONE_BOOK, 0, 0]
            } else {
                MOST_READ
            })
            .flat_map(|(book, most)| self.pages_of(plan, &senses, book, most))
            .chain(likely.iter().copied())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return None;
        }
        let groups = ids.chunks(ids.len().div_ceil(GROUPS));
        // Without one of the groups the right page may be missing, and a wrong one would win.
        let rounds = try_join_all(groups.map(|g| self.compare(request, &plan.scene, g)));
        let rounds = rounds.await.ok()?;
        let mut last: Vec<u32> = Vec::new();
        for round in &rounds {
            let best: Vec<u32> = round.iter().filter_map(|r| r.0).take(FINALISTS).collect();
            let beside = best
                .first()
                .map_or(Vec::new(), |&id| vec![id.saturating_sub(1), id + 1]);
            let same = |id: &u32| {
                best.first()
                    .is_some_and(|&b| self.book_of(*id) == self.book_of(b))
            };
            last.extend(beside.into_iter().filter(same));
            last.extend(best);
        }
        last.sort_unstable();
        last.dedup();
        let order = self.compare(request, &plan.scene, &last).await.ok()?;
        let id = where_it_begins(&order)?;
        let words = format!("{} {}", plan.words, plan.scene);
        let (_, scene) = extract(&self.shelf.page(id)?.text, &words, 480);
        Some(Pick {
            id,
            scene,
            why: String::new(),
        })
    }

    async fn confirmed(&self, scene: &str, title: &str, author: &str) -> bool {
        let ask = format!("Book: {title} by {author}\nScene: {scene}");
        self.sarvam
            .chat(CONFIRM, &ask, 4)
            .await
            .is_ok_and(|r| r.to_lowercase().starts_with("yes"))
    }

    pub async fn near(&self, request: &str, plan: &Plan, book: &Found) -> Result<Vec<Pick>> {
        if !self.confirmed(&plan.scene, &book.title, "").await {
            return Ok(Vec::new());
        }
        self.starts(request, std::slice::from_ref(book)).await
    }

    pub async fn native(&self, scene: &str) -> String {
        let own = self.shelf.own_books(self.reader);
        let mut names: Vec<&str> = own
            .iter()
            .map(|o| o.2.language.as_str())
            .filter_map(language_name)
            .filter(|&n| n != "English")
            .collect();
        names.sort_unstable();
        names.dedup();
        let asks = names.iter().map(|name| {
            let system = NATIVE.replace("{language}", name);
            async move {
                self.sarvam
                    .chat(&system, scene, 160)
                    .await
                    .unwrap_or_default()
            }
        });
        join_all(asks).await.join(" ")
    }

    pub async fn sense(&self, request: &str) -> Vec<f32> {
        let ask = format!("task: search result | query: {}", request.trim());
        let sense = self.sarvam.embed(&[ask]).await;
        sense.ok().and_then(|mut s| s.pop()).unwrap_or_default()
    }

    /// The first page of the book that a page belongs to.
    fn book_of(&self, id: u32) -> u32 {
        self.shelf.page(id).map_or(id, |p| p.first)
    }

    fn unless_front(&self, id: &u32) -> bool {
        let page = self.shelf.page(*id);
        page.is_some_and(|p| !front_matter(&p.text))
    }

    pub async fn inside(
        &self,
        request: &str,
        plan: &Plan,
        sense: &Sense,
        book: &Found,
    ) -> Result<Vec<Pick>> {
        let query = format!("{} {}", plan.words, plan.scene);
        let near = self.meaning.inside(sense, &book.range, 8);
        let mut ids: Vec<u32> = near.iter().map(|n| n.page).collect();
        ids.retain(|id| self.unless_front(id));
        for id in self.shelf.search(&query, 12, book.range.clone()) {
            if ids.len() < 16 && !ids.contains(&id) {
                ids.push(id);
            }
        }
        self.choose(request, plan, &ids, &near, 900).await
    }

    pub async fn starts(&self, request: &str, books: &[Found]) -> Result<Vec<Pick>> {
        if books.is_empty() {
            return Ok(Vec::new());
        }
        let list: String = books
            .iter()
            .enumerate()
            .map(|(n, b)| format!("{}. {} by {}\n", n + 1, b.title, self.author(b)))
            .collect();
        let (system, user) = (
            FIT.replace("{language}", self.language),
            format!("Reader: {request}\n\n{list}"),
        );
        // A book without a sentence about it is better than no book.
        let reply = timeout(EXTRA_WAIT, self.sarvam.chat(&system, &user, 260)).await;
        let reply = reply.ok().and_then(Result::ok).unwrap_or_default();
        let why = reasons(&reply, books.len());
        Ok(books
            .iter()
            .enumerate()
            .map(|(n, b)| {
                let (id, scene) = self.shelf.start(b);
                Pick {
                    id,
                    scene,
                    why: why
                        .iter()
                        .find(|w| w.0 == n)
                        .map(|w| w.1.clone())
                        .unwrap_or_default(),
                }
            })
            .collect())
    }

    fn author(&self, book: &Found) -> String {
        let page = self.shelf.page(book.range.start);
        page.map(|p| p.author).unwrap_or_default()
    }

    /// The books without those that have nothing to do with the wish. All of them when that cannot be told.
    async fn suiting<T>(
        &self,
        wish: &str,
        books: Vec<T>,
        name: impl Fn(&T) -> String,
        unsuited: Unsuited,
    ) -> Vec<T> {
        let named: Map<String, Value> = books
            .iter()
            .enumerate()
            .map(|(n, b)| (format!("b{n}"), name(b).into()))
            .collect();
        let questions: Map<String, Value> = named
            .keys()
            .map(|key| {
                let ask = format!("Think of what happens in the book `books.{key}` and {SUITS}");
                (key.clone(), json!({"type": "noul", "instructions": ask}))
            })
            .collect();
        let (state, questions) = (json!({"wish": wish, "books": named}), questions.into());
        let told = timeout(EXTRA_WAIT, self.sarvam.decide(&state, &questions)).await;
        match told {
            Ok(Ok(told)) => keep_suiting(books, &told, unsuited),
            _ => books,
        }
    }

    async fn real(&self, title: &str, author: &str) -> bool {
        if self.shelf.catalogue.find(title, author).is_some() {
            return true;
        }
        let state = json!({"title": title, "writer": author});
        let questions = json!({"real": {"type": "noul", "instructions": REAL}});
        let reply = self.sarvam.decide(&state, &questions).await;
        reply.is_ok_and(|r| r["real"]["noul"].as_f64() >= Some(0.5))
    }

    fn missing(&self, title: &str, author: &str) -> Value {
        if let Some(entry) = self.shelf.catalogue.find(title, author).filter(|e| e.free) {
            return fetchable(entry);
        }
        json!({"title": title, "author": author, "add": null, "buy": shops(title, author)})
    }

    async fn web(&self, plan: &Plan) -> Option<(String, String)> {
        let any: Vec<&str> = plan
            .words
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() > 3)
            .take(8)
            .collect();
        let asks = [
            format!("{} novel", plan.scene),
            format!("novel plot ({})", any.join(" OR ")),
        ];
        let results = join_all(asks.iter().map(|q| self.sarvam.encyclopedia(q))).await;
        let list: Vec<String> = results.into_iter().flatten().flatten().collect();
        if list.is_empty() {
            return None;
        }
        let reply = self
            .sarvam
            .chat(
                WEB,
                &format!("Scene: {}\n\n{}", plan.scene, list.join("\n")),
                60,
            )
            .await
            .ok()?;
        title_and_author(reply.lines().next()?)
    }

    /// Books for a wish: first those that are here, then free ones that can be brought in.
    pub async fn suggest(&self, request: &str, plan: &Plan) -> Result<Answer> {
        self.suggestions(request, plan, None).await
    }

    /// Puts back the title that was said when a free book bears it, because the model may not know that
    /// book and name another one.
    pub fn as_heard(&self, plan: &mut Plan, heard: Option<&str>) {
        let Some((heard, (title, author))) = heard.zip(plan.books.first()).filter(|_| plan.named)
        else {
            return;
        };
        // A model that knows the title is right about the writer, who may be a newer one.
        let knows = title_words(title) == title_words(heard);
        if knows && volume(title).is_some() && volume(heard).is_none() {
            return;
        }
        let telling = heard.split_whitespace().count() > SHORT_TITLE;
        let entry = self.shelf.catalogue.titled(heard, knows.then_some(author));
        if let Some(entry) = entry.filter(|_| knows || telling) {
            plan.books[0] = (entry.title.clone(), entry.author.clone());
        }
    }

    pub async fn names_writer(&self, request: &str) -> bool {
        self.is_so(NAMES_WRITER, request).await == Some(true)
    }

    /// Whether the story that was named is wanted itself. Without an answer it is.
    pub async fn wants_it(&self, request: &str) -> bool {
        self.is_so(WANTS_IT, request).await != Some(false)
    }

    async fn is_so(&self, question: &str, request: &str) -> Option<bool> {
        let questions = json!({"so": {"type": "noul", "instructions": question}});
        let state = json!({"reader": request});
        let reply = timeout(EXTRA_WAIT, self.sarvam.decide(&state, &questions)).await;
        Some(reply.ok()?.ok()?["so"]["noul"].as_f64()? >= 0.5)
    }

    /// The writer who was named, for a plan that left them out.
    pub async fn writer_said(&self, request: &str) -> Option<String> {
        let reply = timeout(EXTRA_WAIT, self.sarvam.chat(WRITER, request, 20)).await;
        let name = reply.ok()?.ok()?;
        (!name.is_empty() && name.len() <= LONGEST_NAME && !name.to_uppercase().starts_with("NONE"))
            .then_some(name)
    }

    /// Of books with the title that was said, puts the one by the writer who was named first, if there is
    /// one. The model may prefer a better known book, or make one up for a writer named by mistake.
    pub async fn keep_writer(&self, plan: &mut Plan, request: &str, heard: Option<&str>) {
        let Some(title) = plan.named_title().map(str::to_owned) else {
            return;
        };
        let words = title_words(&title);
        let said = title_words(request);
        let named = |author: &str| {
            let surname = author.split_whitespace().next_back().unwrap_or_default();
            let surname = title_words(surname);
            !surname.is_empty()
                && surname
                    .iter()
                    .all(|w| said.contains(w) && !words.contains(w))
        };
        let (mut alike, rest): (Vec<_>, Vec<_>) = plan
            .books
            .drain(..)
            .partition(|b| title_words(&b.0) == words);
        let listed = || alike.iter().find(|b| named(&b.1)).map(|b| b.1.clone());
        if let Some(writer) = plan.writer.clone().or_else(listed) {
            let theirs = |b: &(String, String)| same_writer(&writer, &b.1) != Some(false);
            if !alike.iter().all(theirs) {
                let (mut kept, others): (Vec<_>, Vec<_>) = alike.into_iter().partition(theirs);
                if kept.is_empty() {
                    // The model may also change the title to one that fits the better known writer.
                    let heard = heard.and_then(title_and_author).map(|h| h.0);
                    let heard = heard.filter(|h| title_words(h) != words);
                    kept.extend(
                        [Some(title), heard]
                            .into_iter()
                            .flatten()
                            .map(|t| (t, writer.clone())),
                    );
                }
                let mut theirs = Vec::new();
                for (title, author) in kept {
                    if self.shelf.book(self.reader, &title, &author).is_some()
                        || self.real(&title, &author).await
                    {
                        theirs.push((title, author));
                        break;
                    }
                }
                alike = [theirs, others].concat();
            }
        }
        alike.extend(rest);
        plan.books = alike;
    }

    /// Free books that come close to the wish, for a reader who would otherwise see only books for sale.
    pub async fn add_free(&self, request: &str, known: Option<&str>, answer: &mut Answer) {
        let free = answer
            .missing
            .iter()
            .filter(|m| !m["add"].is_null())
            .count();
        if answer.picks.len() + free >= FEW {
            return;
        }
        let found = timeout(EXTRA_WAIT, async {
            let words = self.sarvam.chat(SUBJECTS, request, 60).await?;
            let catalogue = self.shelf.catalogue.clone();
            let ids = tokio::task::spawn_blocking(move || {
                catalogue
                    .about(&words, MOST_COMPARED)
                    .into_iter()
                    .map(|e| e.id)
                    .collect::<Vec<_>>()
            })
            .await?;
            let list: Vec<_> = ids
                .iter()
                .filter_map(|&id| self.shelf.catalogue.get(id))
                .collect();
            if list.is_empty() {
                return Ok(None);
            }
            let ask = book_request(request, known);
            let numbered: String = list
                .iter()
                .enumerate()
                .map(|(n, e)| format!("{}. {} by {}\n", n + 1, e.title, e.author))
                .collect();
            let asked = format!("{ask}\n\n{numbered}");
            let reply = self.sarvam.chat(CHOOSE, &asked, 30).await?;
            let chosen = picked(&reply, list.len(), MOST_SUGGESTED);
            let chosen = chosen.into_iter().map(|n| list[n]).collect();
            let name = |e: &&Entry| format!("{} by {}", e.title, e.author);
            let chosen = self.suiting(request, chosen, name, Unsuited::Dropped).await;
            let (here, away) = self.selected(answer, chosen.into_iter());
            let picks = self.starts(request, &here).await?;
            Ok::<_, anyhow::Error>(Some((picks, away)))
        });
        if let Ok(Ok(Some((picks, away)))) = found.await {
            answer.picks.extend(picks);
            answer.missing.splice(free..free, away);
        }
    }

    fn selected<'a>(
        &self,
        answer: &Answer,
        books: impl Iterator<Item = &'a Entry>,
    ) -> (Vec<Found>, Vec<Value>) {
        let mut here = Vec::new();
        let mut away = Vec::new();
        for entry in books {
            if let Some(book) = self.shelf.library.books.iter().find(|b| b.id == entry.id) {
                if !answer.picks.iter().any(|p| book.range().contains(&p.id)) {
                    here.push(Found {
                        title: book.title.clone(),
                        range: book.range(),
                    });
                }
            } else if !answer.missing.iter().any(|m| m["add"] == entry.id) {
                away.push(fetchable(entry));
            }
        }
        (here, away)
    }

    async fn suggestions(&self, request: &str, plan: &Plan, seen: Option<&Seen>) -> Result<Answer> {
        let first = seen.is_none();
        let empty = Seen::default();
        let seen = seen.unwrap_or(&empty);
        let mut named = None;
        let (mut here, mut missing) = (Vec::<Found>::new(), Vec::new());
        let mut books: Vec<_> = plan.books.iter().collect();
        if !plan.named && books.len() > 1 {
            let name = |b: &&(String, String)| format!("{} by {}", b.0, b.1);
            books = self.suiting(request, books, name, Unsuited::Kept).await;
        }
        for (n, (title, author)) in books.into_iter().enumerate() {
            let wanted = first && plan.named && n == 0;
            match self.shelf.book(self.reader, title, author) {
                Some(b)
                    if seen.title(&b.title)
                        || seen.pages.iter().any(|id| b.range.contains(id))
                        || here.iter().any(|h| h.range == b.range) => {}
                Some(b) => here.push(b),
                None => {
                    let book = self.missing(title, author);
                    if wanted {
                        named = Some(book.clone());
                    }
                    missing.push(book);
                }
            }
        }
        let limit = first.then(|| {
            let reserved = named.as_ref().is_some_and(|m| !m["add"].is_null());
            here.truncate(MOST_SUGGESTED - usize::from(reserved));
            MOST_SUGGESTED - here.len()
        });
        let (away, closed) = offers(missing, seen, limit);
        let requested = named.as_ref();
        let real = join_all(closed.iter().map(|book| async move {
            let title = book["title"].as_str().unwrap_or_default();
            let author = book["author"].as_str().unwrap_or_default();
            requested == Some(book) || self.real(title, author).await
        }));
        let (picks, real) = tokio::join!(self.starts(request, &here), real);
        let picks = picks?;
        let missing = with_sales(away, closed, real, requested);
        let named = if first && plan.named {
            named
                .map(Named::Away)
                .or_else(|| picks.first().map(|p| Named::Here(p.id)))
        } else {
            None
        };
        Ok(Answer {
            named,
            picks,
            missing,
            exact: true,
        })
    }

    /// The pages that may show a scene, best guesses first.
    fn likely(&self, plan: &Plan, sense: &Sense, seen: &[u32]) -> Likely {
        let own = self.shelf.own_books(self.reader);
        let query = format!("{} {}", plan.words, plan.scene);
        let mut ids: Vec<u32> = own
            .iter()
            .flat_map(|o| self.shelf.search(&query, 4, o.1.range.clone()))
            .take(12)
            .collect();
        let owned: Vec<Found> = own.into_iter().map(|o| o.1).collect();
        let mut near = self.meaning.search(sense, &owned, 8);
        ids.extend(near.iter().map(|n| n.page));
        let mut named = None;
        let mut books: Vec<Found> = Vec::new();
        for (n, (title, author)) in plan.books.iter().enumerate() {
            if let Some(book) = self.shelf.book(self.reader, title, author) {
                let most = if n == 0 { 6 } else { 3 };
                let inside = self.meaning.inside(sense, &book.range, most);
                ids.extend(inside.iter().map(|n| n.page));
                near.extend(inside);
                ids.extend(self.shelf.search(
                    &query,
                    if n == 0 { 9 } else { 5 },
                    book.range.clone(),
                ));
                books.push(book.clone());
                named.get_or_insert(book);
            } else {
                ids.extend(self.shelf.search(title, 4, self.shelf.library.everywhere()));
            }
        }
        ids.extend(
            self.shelf
                .search(&query, 8, self.shelf.library.everywhere()),
        );
        let mut known = HashSet::new();
        let seen: HashSet<u32> = seen.iter().map(|&id| self.book_of(id)).collect();
        ids.retain(|id| {
            known.insert(*id) && !seen.contains(&self.book_of(*id)) && self.unless_front(id)
        });
        ids.truncate(32);
        Likely {
            ids,
            near,
            named,
            books,
        }
    }

    /// More books with such a scene, without those the reader has seen.
    pub async fn further(
        &self,
        request: &str,
        plan: &Plan,
        sense: &Sense,
        seen: &[u32],
    ) -> Result<Vec<Pick>> {
        let Likely { ids, near, .. } = self.likely(plan, sense, seen);
        self.choose(request, plan, &ids, &near, 480).await
    }

    /// More books for a wish, without those the reader has seen. Free ones can be brought in.
    pub async fn others(
        &self,
        request: &str,
        known: Option<&str>,
        seen: &Seen,
    ) -> Result<(Vec<Pick>, Vec<Value>)> {
        let ask = format!(
            "{request}\nThe reader has already seen these, so name others: {}",
            seen.titles.join("; ")
        );
        let plan = books_for(self.sarvam, &ask, known).await?;
        let answer = self.suggestions(request, &plan, Some(seen)).await?;
        Ok((answer.picks, answer.missing))
    }

    pub async fn scene(&self, request: &str, plan: &Plan, sense: &Sense) -> Result<Answer> {
        let Likely {
            ids,
            near,
            named,
            books,
        } = self.likely(plan, sense, &[]);
        // A book that the reader named is the only one to look in.
        let said = title_words(&plan.scene);
        let only = books.first().filter(|b| names(&said, &b.title));
        let compared = only.map_or(books.as_slice(), std::slice::from_ref);
        let beside: Vec<u32> = ids
            .iter()
            .copied()
            .filter(|id| only.is_none_or(|b| b.range.contains(id)))
            .collect();
        let (picks, page) = tokio::join!(
            self.choose(request, plan, &ids, &near, 480),
            timeout(
                COMPARING,
                self.page_of(request, plan, sense, compared, &beside)
            )
        );
        let page = page.ok().flatten();
        let mut picks = picks?;
        if picks.is_empty()
            && let Some(book) = &named
        {
            picks = self.inside(request, plan, sense, book).await?;
        }
        let named_page =
            |p: &Pick| Shelf::is_own(p.id) || books.iter().any(|b| b.range.contains(&p.id));
        picks.sort_by_key(|p| !named_page(p));
        if let Some(page) = page {
            picks.retain(|p| self.book_of(p.id) != self.book_of(page.id));
            picks.insert(0, page);
            picks.truncate(MOST_PAGES);
        }
        let from_named = picks.iter().any(named_page);
        let absent = plan
            .books
            .first()
            .filter(|(t, a)| !from_named && self.shelf.book(self.reader, t, a).is_none());
        if let Some((title, author)) = absent {
            let missing = self.missing(title, author);
            if !missing["add"].is_null() || self.confirmed(&plan.scene, title, author).await {
                return Ok(Answer {
                    named: None,
                    picks,
                    missing: vec![missing],
                    exact: true,
                });
            }
        }
        if !picks.is_empty() {
            return Ok(Answer {
                named: None,
                picks,
                missing: Vec::new(),
                exact: true,
            });
        }
        if let Some(book) = &named {
            let picks = self.near(request, plan, book).await?;
            if !picks.is_empty() {
                return Ok(Answer {
                    named: None,
                    picks,
                    missing: Vec::new(),
                    exact: false,
                });
            }
        }
        let nothing = Answer {
            named: None,
            picks: Vec::new(),
            missing: Vec::new(),
            exact: true,
        };
        let Some((title, author)) = self.web(plan).await else {
            return Ok(nothing);
        };
        if let Some(book) = self.shelf.book(self.reader, &title, &author) {
            return Ok(Answer {
                picks: self.inside(request, plan, sense, &book).await?,
                ..nothing
            });
        }
        let missing = self.missing(&title, &author);
        let sure = !missing["add"].is_null() || self.confirmed(&plan.scene, &title, &author).await;
        Ok(Answer {
            missing: sure.then_some(missing).into_iter().collect(),
            ..nothing
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(dir: &std::path::Path) -> (Shelf, Meaning, Sarvam) {
        let mut rows = String::from(
            "Text#,Type,Issued,Title,Language,Authors,Subjects\n99,Text,,Indian Home Rule,en,\"Gandhi, Mahatma, 1869-1948\",\n",
        );
        for (id, part) in [(10, "Volume 01"), (11, "Volume 02"), (12, "Complete")] {
            rows.push_str(&format!("{id},Text,,The Caxtons: A Family Picture — {part},en,\"Lytton, Edward, 1803-1873\",Kings\n"));
        }
        let mut books = String::new();
        let titles = [
            ("The Lost World", "Doyle, Arthur, 1859-1930"),
            ("Emma", "Austen, Jane, 1775-1817"),
            ("Kim", "Kipling, Rudyard, 1865-1936"),
            ("Jane Eyre", "Brontë, Charlotte, 1816-1855"),
            ("Persuasion", "Austen, Jane, 1775-1817"),
        ];
        for (n, (title, author)) in titles.iter().enumerate() {
            let id = n + 1;
            rows.push_str(&format!("{id},Text,,{title},en,\"{author}\",\n"));
            let book = json!({"id":id, "title":title, "author":author, "words":450, "text":"The forest stretched to the horizon. ".repeat(200)});
            books.push_str(&format!("{book}\n"));
        }
        std::fs::write(dir.join("pg_catalog.csv"), rows).unwrap();
        let list = dir.join("books.jsonl");
        std::fs::write(&list, books).unwrap();
        crate::library::build(&[&list], dir).unwrap();
        let shelf = Shelf::open(dir).unwrap();
        let meaning = Meaning::open(dir.join("meaning"), &shelf).unwrap();
        (shelf, meaning, Sarvam::new().unwrap())
    }

    fn finder((shelf, meaning, sarvam): &(Shelf, Meaning, Sarvam)) -> Finder<'_> {
        Finder {
            shelf,
            meaning,
            sarvam,
            reader: "",
            language: "English",
        }
    }

    #[test]
    fn another_volume_on_the_shelf_is_not_a_match() {
        let dir = tempfile::tempdir().unwrap();
        let (mut shelf, _, _) = library(dir.path());
        shelf.library.books[0].title = "Historic Tales: Vol. 01, American".into();
        assert!(
            shelf
                .book("", "Historic Tales: Vol. 05, German", "")
                .is_none()
        );
        let any = shelf.book("", "Historic Tales", "").unwrap();
        assert_eq!(any.title, "Historic Tales: Vol. 01, American");
    }

    #[tokio::test]
    async fn a_shorter_title_cannot_replace_a_known_volume() {
        let dir = tempfile::tempdir().unwrap();
        let books = library(dir.path());
        let finder = finder(&books);
        let second = finder.shelf.catalogue.get(11).unwrap();
        let mut plan = read_plan(&format!(
            "NAMED: yes\nBOOKS: {} by Edward Lytton",
            second.title
        ));
        finder.as_heard(&mut plan, Some("The Caxtons"));
        assert_eq!(plan.books[0].0, second.title);
        let answer = finder.suggest("", &plan).await.unwrap();
        assert_eq!(answer.missing[0]["add"], 11);
        let (here, away) = finder.selected(
            &answer,
            [10, 11, 2]
                .into_iter()
                .map(|id| finder.shelf.catalogue.get(id).unwrap()),
        );
        assert_eq!(here.len(), 1);
        assert_eq!(here[0].title, "Emma");
        assert_eq!(away.len(), 1);
        assert_eq!(away[0]["add"], 10);
    }

    #[tokio::test]
    async fn the_writer_who_was_named_decides_between_books_of_one_title() {
        let dir = tempfile::tempdir().unwrap();
        let mut books = library(dir.path());
        books.0.library.books[0].title = "The Lost World".into();
        books.0.library.books[0].author = "Michael Crichton".into();
        let finder = finder(&books);
        let first = async |writer: &str, request: &str, list: &str| {
            let mut plan = read_plan(&format!("NAMED: yes\nWRITER: {writer}\nBOOKS: {list}"));
            finder.keep_writer(&mut plan, request, None).await;
            plan.books[0].1.clone()
        };
        let list = "The Lost World by Conan Doyle | Emma by Jane Austen | The Lost World by Michael Crichton";
        for (writer, request, wanted) in [
            ("Michael Crichton", "", "Michael Crichton"),
            (
                "NONE",
                "open The Lost World by Michael Crichton",
                "Michael Crichton",
            ),
            ("NONE", "open The Lost World", "Conan Doyle"),
        ] {
            assert_eq!(first(writer, request, list).await, wanted);
        }
        // Without an answer from Sarvam the writer cannot be confirmed, so a known book stays first.
        for list in [
            "Emma by Charles Dickens | Emma by Jane Austen",
            "Emma by Jane Austen",
        ] {
            assert_eq!(first("Charles Dickens", "", list).await, "Jane Austen");
        }
        assert_eq!(first("Ann New", "", "Fresh by Ann New").await, "Ann New");
    }

    #[test]
    fn drops_books_that_only_share_a_word_with_the_wish() {
        let books = || vec!["Freedom's Battle", "Owen Glyndwr", "The Light of Asia"];
        let told = json!({"b0": {"noul": 0.9}, "b1": {"noul": 0.03}, "b2": {"noul": 0.06}});
        assert_eq!(
            keep_suiting(books(), &told, Unsuited::Kept),
            ["Freedom's Battle"]
        );
        let last = json!({"b0": {"noul": 0.4}, "b1": {"noul": 0.03}, "b2": {"noul": 0.9}});
        assert_eq!(
            keep_suiting(books(), &last, Unsuited::Kept),
            ["The Light of Asia", "Freedom's Battle"]
        );
        let weak = json!({"b0": {"noul": 0.2}, "b1": {"noul": 0.03}, "b2": {"noul": 0.9}});
        assert_eq!(
            keep_suiting(books(), &weak, Unsuited::Kept),
            ["The Light of Asia"]
        );
        let unsure = json!({"b0": {"noul": 0.2}, "b1": {"noul": 0.03}, "b2": {"noul": 0.4}});
        assert_eq!(keep_suiting(books(), &unsure, Unsuited::Kept).len(), 2);
        let none = json!({"b0": {"noul": 0.02}, "b1": {"noul": 0.03}, "b2": {"noul": 0.06}});
        assert_eq!(keep_suiting(books(), &none, Unsuited::Kept), books());
        assert!(keep_suiting(books(), &none, Unsuited::Dropped).is_empty());
    }

    #[test]
    fn a_named_book_is_the_only_one_to_look_in() {
        let said = title_words("Open Kim, the cannon scene.");
        assert!(names(&said, "Kim") && !names(&said, "Kim and the Scene of Fire"));
        assert!(!names(&said, "") && !names(&said, "Emma"));
        let said = title_words("The octopus in Around the World in Eighty Days");
        assert!(names(&said, "Around the World in Eighty Days"));
    }

    #[test]
    fn a_scene_is_opened_where_it_begins() {
        let begins = |order: &[(Option<u32>, f64)]| where_it_begins(order);
        assert_eq!(
            begins(&[(Some(9), 0.5), (Some(8), 0.3), (Some(7), 0.05)]),
            Some(8)
        );
        assert_eq!(
            begins(&[(Some(9), 0.5), (Some(7), 0.4), (Some(10), 0.3)]),
            Some(9)
        );
        assert_eq!(begins(&[(Some(1), 0.5), (Some(0), 0.4)]), Some(0));
        assert_eq!(begins(&[(None, 0.6), (Some(3), 0.3)]), None);
        assert_eq!(begins(&[]), None);
    }

    #[test]
    fn a_list_without_separators_is_no_title() {
        let long = "Kim by Rudyard Kipling, ".repeat(30);
        assert!(read_plan(&format!("BOOKS: {long}")).books.is_empty());
        assert_eq!(read_plan("BOOKS: Kim by Rudyard Kipling").books.len(), 1);
    }

    #[test]
    fn more_skips_a_book_already_brought_or_linked() {
        let sold = json!({"title": "Kim", "add": null, "buy": shops("Kim", "")});
        let seen = Seen {
            urls: vec![sold["buy"][1]["url"].as_str().unwrap().to_owned()],
            pages: vec![Shelf::first_added(99) + 1],
            ..Default::default()
        };
        let free = json!({"title":"Indian Home Rule","add":99});
        let (away, closed) = offers(vec![free, sold], &seen, None);
        assert!(away.is_empty() && closed.is_empty());
    }

    #[tokio::test]
    async fn more_skips_a_book_when_only_its_page_was_sent() {
        let dir = tempfile::tempdir().unwrap();
        let books = library(dir.path());
        let finder = finder(&books);
        let plan = read_plan("BOOKS: The Lost World | Emma");
        let seen = Seen {
            pages: vec![1],
            ..Default::default()
        };
        let answer = finder.suggestions("", &plan, Some(&seen)).await.unwrap();
        assert_eq!(answer.picks.len(), 1);
        assert_eq!(finder.shelf.page(answer.picks[0].id).unwrap().title, "Emma");
    }

    #[tokio::test]
    async fn the_named_sale_is_not_another_writers_book() {
        let dir = tempfile::tempdir().unwrap();
        let books = library(dir.path());
        let finder = finder(&books);
        let plan = read_plan(
            "NAMED: yes\nBOOKS: The Lost World by Michael Crichton | The Lost World by Arthur Doyle",
        );
        let mut answer = finder.suggest("", &plan).await.unwrap();
        assert_eq!(answer.picks.len(), 1);
        assert_eq!(answer.missing[0]["author"], "Michael Crichton");
        let cards = [json!({"id":answer.picks[0].id,"title":"The Lost World"})];
        assert_eq!(
            answer.asked_for(&cards),
            Some(("missing", 0, &answer.missing[0]))
        );
        answer.missing.insert(
            0,
            json!({"title":"The Lost World", "author":"Another Writer", "add":42}),
        );
        assert_eq!(
            answer.asked_for(&cards),
            Some(("missing", 1, &answer.missing[1]))
        );
        answer.missing[1]["author"] = "Another Writer".into();
        assert!(answer.asked_for(&[]).is_none());
    }

    #[tokio::test]
    async fn the_named_free_book_has_a_place_among_five_ready_books() {
        let dir = tempfile::tempdir().unwrap();
        let books = library(dir.path());
        let finder = finder(&books);
        let plan = read_plan(
            "NAMED: yes\nBOOKS: Indian Home Rule by Mahatma Gandhi | The Lost World | Emma | Kim | Jane Eyre | Persuasion",
        );
        let answer = finder.suggest("", &plan).await.unwrap();
        assert_eq!(answer.picks.len(), 4);
        assert_eq!(answer.missing.len(), 1);
        assert_eq!(answer.missing[0]["add"], 99);
        assert_eq!(
            answer.asked_for(&[]),
            Some(("missing", 0, &answer.missing[0]))
        );
    }

    #[tokio::test]
    async fn the_named_card_follows_its_page() {
        let dir = tempfile::tempdir().unwrap();
        let books = library(dir.path());
        let finder = finder(&books);
        let plan = read_plan("NAMED: yes\nBOOKS: Emma by Jane Austen");
        let answer = finder.suggest("", &plan).await.unwrap();
        let id = answer.picks[0].id;
        let cards = [
            json!({"id":id+1,"title":"Emma"}),
            json!({"id":id,"title":"Emma"}),
        ];
        assert_eq!(answer.asked_for(&cards), Some(("cards", 1, &cards[1])));
        assert!(answer.asked_for(&cards[..1]).is_none());
    }

    #[test]
    fn reads_a_full_plan() {
        let p = read_plan(
            "SCENE: a cat vanishes\nBOOKS: Alice's Adventures in Wonderland by Lewis Carroll | NONE\nWORDS: grin, cat\nQUOTE: NONE",
        );
        assert_eq!((p.books.len(), p.books[0].1.as_str()), (1, "Lewis Carroll"));
        assert_eq!(p.words, "grin, cat");
    }

    #[test]
    fn the_readers_own_words_are_the_final_wish() {
        let said = "गोदान खोलो और पढ़कर सुनाओ";
        let note = "They like: poems. They lately read: गोदान.";
        let ask = book_request(said, Some(note));
        assert!(ask.contains(note));
        assert!(ask.ends_with(&format!("Reader's request: {said}")));
        assert_eq!(
            book_request(said, None),
            format!("Reader's request: {said}")
        );
    }

    #[test]
    fn knows_if_a_title_was_said() {
        let named = |line: &str| read_plan(&format!("SCENE: x\nNAMED: {line}\nBOOKS: Kim")).named;
        assert!(named("yes") && !named("no") && !read_plan("BOOKS: Kim").named);
    }

    #[test]
    fn more_preserves_every_free_book_and_only_confirmed_sales() {
        let free: Vec<_> = (1..=MOST_SUGGESTED + 1)
            .map(|id| json!({"title": id.to_string(), "add": id}))
            .collect();
        let sold = json!({"title": "Kim", "add": null, "buy": shops("Kim", "")});
        let mut books = free.clone();
        books.extend([json!({"title": "Unknown", "add": null}), sold.clone()]);
        let (away, closed) = offers(books, &Seen::default(), None);
        let mut expected = free;
        expected.push(sold);
        assert_eq!(with_sales(away, closed, [false, true], None), expected);
    }

    #[test]
    fn more_keeps_new_free_books_and_limits_books_to_check() {
        let sold = |title: &str| json!({"title": title, "author": "", "add": null, "buy": shops(title, "")});
        let free = json!({"title": "Emma", "add": 4, "buy": []});
        let books = vec![
            sold("Seen"),
            sold("One"),
            sold("One"),
            free.clone(),
            sold("Two"),
            sold("Three"),
            free.clone(),
            json!({"title": "Known", "add": 8}),
        ];
        let (away, closed) = offers(
            books,
            &Seen {
                titles: vec!["seen".into(), "Known".into()],
                ..Default::default()
            },
            None,
        );
        assert_eq!(away, [free]);
        assert_eq!(closed, [sold("One"), sold("Two")]);
    }

    #[test]
    fn a_book_that_is_not_free_can_be_bought() {
        let shops = shops("Q & A", "Vikas Swarup");
        assert_eq!(
            shops[0]["url"],
            "https://www.amazon.in/s?k=Q+%26+A+Vikas+Swarup&i=stripbooks"
        );
        assert_eq!(shops.len(), 3);
    }

    #[test]
    fn zero_means_no_page() {
        assert!(picked("0", 5, 3).is_empty());
        assert_eq!(picked("3, 1, 9", 5, 3), [2, 0]);
        assert_eq!(
            reasons("3: बिल्ली गायब होती है\n1: x\n9: y", 5)
                .iter()
                .map(|r| r.0)
                .collect::<Vec<_>>(),
            [2, 0]
        );
    }

    #[test]
    fn extract_finds_the_line_with_the_scene() {
        let text =
            "Nothing here at all.\nThe cat vanished slowly, ending with the grin. It stayed.";
        assert_eq!(extract(text, "cat grin vanished", 200).1, 1);
    }
}
