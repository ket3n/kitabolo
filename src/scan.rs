use crate::{
    desk::Desk,
    import,
    limits::Stop,
    sarvam::{Gone, SEE_PRICE, Unsure},
    shelf::{No, Sheet, Shelf},
};
use anyhow::{Context, Result};
use futures::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
use tokio::sync::{OwnedMutexGuard, Semaphore};

const AT_ONCE: usize = 4;
/// A cover is often blank or a picture, so a few more pages are read to find the first words.
const FIRST_LOOK: u32 = 3;

#[derive(Default)]
pub struct Turns(Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>);

impl Turns {
    pub async fn take(&self, name: String) -> OwnedMutexGuard<()> {
        let turn = {
            let mut all = self.0.lock().unwrap();
            all.retain(|_, turn| Arc::strong_count(turn) > 1);
            all.entry(name).or_default().clone()
        };
        turn.lock_owned().await
    }
}

pub struct Scans {
    pub turns: Turns,
    cuts: Semaphore,
    /// The page each book is open at, so pages ahead are not read for a reader who has moved on.
    open_at: Mutex<HashMap<u32, u32>>,
    /// Books that are being read to the end.
    whole: Mutex<HashSet<u32>>,
}

impl Default for Scans {
    fn default() -> Self {
        Self {
            turns: Turns::default(),
            cuts: Semaphore::new(2),
            open_at: Mutex::default(),
            whole: Mutex::default(),
        }
    }
}

impl Scans {
    pub fn forget(&self, book: u32) {
        self.open_at.lock().unwrap().remove(&book);
        self.stop(book);
    }

    pub fn stop(&self, book: u32) {
        self.whole.lock().unwrap().remove(&book);
    }

    fn reading_whole(&self, book: u32) -> bool {
        self.whole.lock().unwrap().contains(&book)
    }
}

impl Desk {
    /// Reads a page of a scan unless it was read before. It goes on if the reader leaves, because the
    /// page is paid for by then. A page that failed is paid for again only when the reader asks.
    pub async fn read_sheet(&self, id: u32, again: bool) -> Result<()> {
        let desk = self.clone();
        tokio::spawn(async move { desk.sheet(id, again).await }).await?
    }

    async fn sheet(&self, id: u32, again: bool) -> Result<()> {
        let shelf = &self.app.shelf;
        let _turn = self.app.scans.turns.take(format!("sheet {id}")).await;
        let job = match shelf.sheet(id).context(No::Missing)? {
            Sheet::Ready { .. } | Sheet::Blank => return Ok(()),
            Sheet::Failed | Sheet::Sending if !again => return Ok(()),
            Sheet::Sent(job) => job,
            Sheet::Unread => self.hand_in(id, Sheet::Unread).await?,
            Sheet::Failed | Sheet::Sending => self.hand_in(id, Sheet::Failed).await?,
        };
        let sheet = match self.sarvam.collect(&job).await {
            Ok(Some(words)) => Sheet::with(&words),
            Ok(None) => Sheet::Failed,
            Err(error) => {
                if error.is::<Gone>() {
                    shelf.set_sheet(id, Sheet::Failed)?;
                }
                return Err(error);
            }
        };
        shelf.set_sheet(id, sheet)?;
        let page = shelf.page(id).context(No::Missing)?;
        if shelf.whole(page.first) {
            let book = page.first..page.first + page.of;
            self.prepare(std::iter::once(book).collect());
        }
        Ok(())
    }

    async fn hand_in(&self, id: u32, before: Sheet) -> Result<String> {
        let shelf = &self.app.shelf;
        let book = Shelf::own_book(id).context(No::Missing)?;
        let number = id - Shelf::first_of_own(book) + 1;
        let cut = {
            let _slot = self.app.scans.cuts.acquire().await?;
            let app = self.app.clone();
            let cut = move || import::sheet_apart(number, app.shelf.pdf(book)?);
            tokio::task::spawn_blocking(cut).await?
        };
        let job = match cut {
            Ok(sheet) => {
                shelf.set_sheet(id, Sheet::Sending)?;
                let name = format!("page-{number}.pdf");
                self.sarvam.hand_in(&name, "application/pdf", &sheet).await
            }
            Err(error) => Err(error.context(Unsure)),
        };
        match job {
            Ok(job) => {
                shelf.set_sheet(id, Sheet::Sent(job.clone()))?;
                Ok(job)
            }
            Err(error) => {
                let after = if error.is::<Unsure>() {
                    Sheet::Failed
                } else {
                    before
                };
                shelf.set_sheet(id, after)?;
                Err(error)
            }
        }
    }

    pub async fn read_first(&self, first: u32) {
        for id in first..first + FIRST_LOOK {
            if let Err(error) = self.read_sheet(id, false).await {
                eprintln!("The first page was not read: {error:#}");
                return;
            }
            if self.app.shelf.page(id).is_none_or(|p| p.state != "blank") {
                return;
            }
        }
    }

    pub fn open_at(&self, id: u32) {
        if let Some(book) = Shelf::own_book(id) {
            self.app.scans.open_at.lock().unwrap().insert(book, id);
        }
    }

    /// Reads the next pages one by one, for as long as the reader stays on this one.
    pub fn read_ahead(&self, id: u32, most: u32) {
        let desk = self.clone();
        tokio::spawn(async move {
            let Some(book) = Shelf::own_book(id) else {
                return;
            };
            for next in id + 1..=id + most {
                let here = desk.app.scans.open_at.lock().unwrap().get(&book) == Some(&id);
                let there = desk.app.shelf.sheet(next).is_some();
                if !here || !there || desk.read_sheet(next, false).await.is_err() {
                    return;
                }
            }
        });
    }

    /// Reads every page that is left, once the reader has agreed to the price.
    pub fn read_whole(&self, book: u32) {
        if !self.app.scans.whole.lock().unwrap().insert(book) {
            return;
        }
        let desk = self.clone();
        tokio::spawn(async move {
            let sheets = desk.app.shelf.own(book).map_or(0, |m| m.sheets.len()) as u32;
            let first = Shelf::first_of_own(book);
            stream::iter(first..first + sheets)
                .for_each_concurrent(AT_ONCE, |id| {
                    let desk = &desk;
                    async move {
                        if !desk.app.scans.reading_whole(book) {
                            return;
                        }
                        let Err(error) = desk.read_sheet(id, false).await else {
                            return;
                        };
                        eprintln!("A page was not read: {error:#}");
                        if error.is::<Stop>() || error.is::<No>() {
                            desk.app.scans.stop(book);
                        }
                    }
                })
                .await;
            desk.app.scans.stop(book);
        });
    }

    /// How much of a scan has been read and what the rest costs, or null for other books.
    pub fn progress(&self, book: u32) -> Value {
        let own = self.app.shelf.own(book).filter(|m| m.is_scan());
        own.map_or(Value::Null, |own| {
            let left = own.count(|s| *s == Sheet::Unread);
            json!({
                "read": own.count(|s| matches!(s, Sheet::Ready { .. } | Sheet::Blank)),
                "failed": own.count(|s| *s == Sheet::Failed),
                "pages": own.sheets.len(),
                "rupees": left as f64 * SEE_PRICE,
                "reading": self.app.scans.reading_whole(book),
            })
        })
    }
}
