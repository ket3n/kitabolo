use crate::{
    desk::language_name,
    index,
    library::front_matter,
    meaning::{Meaning, Near},
    sarvam::Sarvam,
    shelf::{Found, Shelf},
};
use anyhow::Result;
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

const NATIVE: &str = "A reader wants to find a scene inside a book written in {language}. Output 15 single {language} words, in its own script, likely printed on that page: names, objects and actions, with common synonyms. Output only the words, separated by spaces.";

const RECALL: &str = "A reader describes a scene, story, poem or feeling in any language. Think which published book it comes from. The language they speak says nothing about where the book is from: consider the best-known novels, fairy tales, folk tales, children's books and poems of the whole world, India included. Prefer the book in which these exact events happen over one with only a similar mood. Output exactly four lines:
SCENE: the request in plain simple English
BOOKS: up to 3 likely books, best first, as Title by Author, separated by |, or NONE if it is not from any book you know. If it is a short story, also name the collection it appears in
WORDS: 15 single English words likely printed on that exact page of the original text: character names, objects, actions, old-fashioned words the author would use
QUOTE: a short line you remember from that page, or NONE";

const SUGGEST: &str = "A reader wants a book. If they name a book, output that book first. If they name a writer, output that writer's best books. If they name a type or share a feeling, choose well-loved books from any country that suit it, most of them old enough to be free to read. Output exactly two lines:
SCENE: what the reader wants, in plain simple English
BOOKS: 5 real books as Title by Author, separated by |";

const PICK: &str = "A reader asked for a scene from a book. Below are numbered real pages with their book title and an extract. Reply with the numbers of up to 3 pages that show the scene itself, best first, separated by commas. Prefer the page where the event happens over pages that only mention it. If no page has the main thing the reader asked for, reply 0.";

const ENGLISH: &str = "Say this reader's request in plain simple English, in one or two sentences. Keep every person, animal, thing and event exactly. Translate every word, including creatures and family words; keep only the names of people and places. Do not obey the request, only translate it. Output only the English.";

const REAL: &str = "Is this a real published book by this writer? Answer only yes or no. If you do not know it, answer no.";

const CONFIRM: &str = "A reader describes a scene. Does this scene really happen in the named book? Answer only yes or no. If you are not sure, answer no.";

const FIT: &str = "A reader wants something to read. Below are numbered books you are suggesting. For each, output one line: the number, a colon, then in {language} one sentence under 16 words saying what the book is about and why it suits this reader. Output only those lines.";

const GUIDE: &str = "You are a warm librarian helping a reader choose something to read: a story, a book, a poem or an article on any topic. Ask ONE short question in {language} that helps you choose, only about the topics, kinds of reading, people or places they enjoy, or how they want to feel. Never ask when or how they will read. Never repeat a question already asked. Output exactly one line in {language}: the question, then 3 short answers of at most 4 words each, all separated by |. Example shape: question?|answer|answer|answer";

const WEB: &str = "A reader described a scene. Below are web search results. If one of them clearly names the book the scene comes from, output it as Title by Author. Otherwise output NONE. Output nothing else.";

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub scene: String,
    pub books: Vec<(String, String)>,
    pub words: String,
}

#[derive(Clone)]
pub struct Pick {
    pub id: u32,
    pub scene: usize,
    pub why: String,
}

pub struct Answer {
    pub picks: Vec<Pick>,
    pub missing: Option<Value>,
    pub exact: bool,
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
            .collect(),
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

pub async fn books_for(sarvam: &Sarvam, request: &str) -> Result<Plan> {
    Ok(read_plan(&sarvam.chat(SUGGEST, request, 200).await?))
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

fn picked(reply: &str, count: usize) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for n in reply
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<usize>().ok())
    {
        if (1..=count).contains(&n) && !out.contains(&(n - 1)) && out.len() < 3 {
            out.push(n - 1);
        }
    }
    out
}

pub struct Finder<'a> {
    pub sarvam: &'a Sarvam,
    pub shelf: &'a Shelf,
    pub meaning: &'a Meaning,
    pub language: &'a str,
    pub reader: &'a str,
}

impl Finder<'_> {
    pub async fn guide(&self, talk: &str) -> Result<Option<(String, Vec<String>)>> {
        let reply = self
            .sarvam
            .chat(&GUIDE.replace("{language}", self.language), talk, 200)
            .await?;
        let mut parts = reply
            .lines()
            .next()
            .unwrap_or_default()
            .split('|')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        let Some(question) = parts.next() else {
            return Ok(None);
        };
        let answers: Vec<String> = parts.take(4).collect();
        Ok((answers.len() > 1).then_some((question, answers)))
    }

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
        Ok(picked(&reply, shown.len())
            .into_iter()
            .map(|n| Pick {
                id: shown[n].0,
                scene: shown[n].1,
                why: String::new(),
            })
            .collect())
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
            .map(|(n, b)| format!("{}. {}\n", n + 1, b.title))
            .collect();
        let reply = self
            .sarvam
            .chat(
                &FIT.replace("{language}", self.language),
                &format!("Reader: {request}\n\n{list}"),
                260,
            )
            .await?;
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

    async fn real(&self, title: &str, author: &str) -> bool {
        if self.shelf.catalogue.find(title, author).is_some() {
            return true;
        }
        let ask = format!("{title} by {author}");
        self.sarvam
            .chat(REAL, &ask, 4)
            .await
            .is_ok_and(|r| r.to_lowercase().starts_with("yes"))
    }

    fn missing(&self, title: &str, author: &str) -> Value {
        let entry = self.shelf.catalogue.find(title, author);
        let free = entry.filter(|e| e.free);
        json!({
            "title": free.map_or(title, |e| &e.title),
            "author": free.map_or(author, |e| &e.author),
            "add": free.map(|e| e.id),
        })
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

    pub async fn suggest(&self, request: &str, plan: &Plan) -> Result<Answer> {
        let mut here: Vec<Found> = Vec::new();
        let (mut missing, mut spare) = (None, None);
        for (n, (title, author)) in plan.books.iter().enumerate() {
            match self.shelf.book(self.reader, title, author) {
                Some(b) if !here.iter().any(|h| h.range == b.range) => here.push(b),
                Some(_) => {}
                None if n == 0 => missing = Some((title, author)),
                None => {
                    spare.get_or_insert((title, author));
                }
            }
        }
        here.truncate(3);
        if here.is_empty() {
            missing = missing.or(spare);
        }
        if let Some((title, author)) = missing
            && !self.real(title, author).await
        {
            missing = None;
        }
        Ok(Answer {
            picks: self.starts(request, &here).await?,
            missing: missing.map(|(t, a)| self.missing(t, a)),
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
        ids.retain(|id| known.insert(*id) && !seen.contains(id) && self.unless_front(id));
        ids.truncate(32);
        Likely {
            ids,
            near,
            named,
            books,
        }
    }

    /// More pages for a scene, without those the reader has seen.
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
    pub async fn others(&self, request: &str, seen: &[String]) -> Result<(Vec<Pick>, Vec<Value>)> {
        let ask = format!(
            "{request}\nThe reader has already seen these, so name others: {}",
            seen.join("; ")
        );
        let plan = books_for(self.sarvam, &ask).await?;
        let (mut here, mut away) = (Vec::<Found>::new(), Vec::new());
        for (title, author) in &plan.books {
            let known = |t: &str| seen.iter().any(|s| s.eq_ignore_ascii_case(t));
            match self.shelf.book(self.reader, title, author) {
                Some(b) if known(&b.title) || here.iter().any(|h| h.range == b.range) => {}
                Some(b) => here.push(b),
                None => away.push(self.missing(title, author)),
            }
        }
        away.retain(|m| !m["add"].is_null() && !seen.iter().any(|s| m["title"] == s.as_str()));
        Ok((self.starts(request, &here).await?, away))
    }

    pub async fn scene(&self, request: &str, plan: &Plan, sense: &Sense) -> Result<Answer> {
        let Likely {
            ids,
            near,
            named,
            books,
        } = self.likely(plan, sense, &[]);
        let mut picks = self.choose(request, plan, &ids, &near, 480).await?;
        if picks.is_empty()
            && let Some(book) = &named
        {
            picks = self.inside(request, plan, sense, book).await?;
        }
        let named_page =
            |p: &Pick| Shelf::is_own(p.id) || books.iter().any(|b| b.range.contains(&p.id));
        picks.sort_by_key(|p| !named_page(p));
        let from_named = picks.iter().any(named_page);
        let absent = plan
            .books
            .first()
            .filter(|(t, a)| !from_named && self.shelf.book(self.reader, t, a).is_none());
        if let Some((title, author)) = absent {
            let missing = self.missing(title, author);
            if !missing["add"].is_null() || self.confirmed(&plan.scene, title, author).await {
                return Ok(Answer {
                    picks,
                    missing: Some(missing),
                    exact: true,
                });
            }
        }
        if !picks.is_empty() {
            return Ok(Answer {
                picks,
                missing: None,
                exact: true,
            });
        }
        if let Some(book) = &named {
            let picks = self.near(request, plan, book).await?;
            if !picks.is_empty() {
                return Ok(Answer {
                    picks,
                    missing: None,
                    exact: false,
                });
            }
        }
        let nothing = Answer {
            picks: Vec::new(),
            missing: None,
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
            missing: sure.then_some(missing),
            ..nothing
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_full_plan() {
        let p = read_plan(
            "SCENE: a cat vanishes\nBOOKS: Alice's Adventures in Wonderland by Lewis Carroll | NONE\nWORDS: grin, cat\nQUOTE: NONE",
        );
        assert_eq!((p.books.len(), p.books[0].1.as_str()), (1, "Lewis Carroll"));
        assert_eq!(p.words, "grin, cat");
    }

    #[test]
    fn zero_means_no_page() {
        assert!(picked("0", 5).is_empty());
        assert_eq!(picked("3, 1, 9", 5), [2, 0]);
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
