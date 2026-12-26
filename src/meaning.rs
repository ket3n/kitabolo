use crate::{
    sarvam::{Busy, Sarvam},
    shelf::{Found, Shelf},
};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use memmap2::Mmap;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::Semaphore, time::sleep};

pub const SIZE: usize = 768;
const PARTS: usize = 3;
const AT_ONCE: usize = 32;
/// Longer collections would take minutes and most of Sarvam's calls for each minute.
const MOST_PAGES: usize = 1000;
/// Books beyond this are found by their words only.
const MOST_BYTES: u64 = 1 << 30;
const BREATH: Duration = Duration::from_secs(20);

/// One third of a page as numbers that stand for its meaning, kept small.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Part {
    page: u32,
    shrink: f32,
    values: [i8; SIZE],
}

impl Part {
    fn new(page: u32, vector: &[f32]) -> Result<Self> {
        ensure!(vector.len() == SIZE, "The meaning has the wrong size");
        let most = vector.iter().fold(f32::MIN_POSITIVE, |m, v| m.max(v.abs()));
        let mut values = [0; SIZE];
        for (small, v) in values.iter_mut().zip(vector) {
            *small = (v / most * 127.0).round() as i8;
        }
        let length = values.iter().map(|&v| f32::from(v).powi(2)).sum::<f32>();
        Ok(Self {
            page,
            shrink: 1.0 / length.sqrt().max(1.0),
            values,
        })
    }

    fn near(&self, wanted: &[f32]) -> f32 {
        let sum: f32 = self
            .values
            .iter()
            .zip(wanted)
            .map(|(&v, w)| f32::from(v) * w)
            .sum();
        sum * self.shrink
    }
}

/// Finds pages by what they mean, in any language. A book is prepared once, when it is first used.
pub struct Meaning {
    folder: PathBuf,
    ready: Mutex<HashMap<u32, Arc<Mmap>>>,
    busy: Mutex<HashSet<u32>>,
    turn: Semaphore,
}

fn thirds(text: &str) -> Vec<String> {
    let size = text.len() / PARTS;
    let mut out = vec![String::new()];
    for sentence in text.split_inclusive(['.', '!', '?', '।', '\n']) {
        if out.last().is_some_and(|l| l.len() > size) && out.len() < PARTS {
            out.push(String::new());
        }
        out.last_mut().unwrap().push_str(sentence);
    }
    out.retain(|p| !p.trim().is_empty());
    out
}

/// A page and the third of it that is nearest to what was asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Near {
    pub page: u32,
    part: usize,
}

impl Near {
    /// The words of that third, and the paragraph they start in.
    pub fn words(self, page: &str) -> (String, usize) {
        let parts = thirds(page);
        let part = self.part.min(parts.len().saturating_sub(1));
        let text = parts.get(part).map_or("", String::as_str);
        let words = text.trim_start();
        let before = parts[..part].concat() + &text[..text.len() - words.len()];
        (words.to_owned(), before.matches('\n').count())
    }
}

fn best(parts: &[Part], wanted: &[f32], out: &mut Vec<(Near, f32)>, first: u32) {
    for on_page in parts.chunk_by(|a, b| a.page == b.page) {
        let near = on_page.iter().map(|p| p.near(wanted)).enumerate();
        if let Some((part, near)) = near.max_by(|a, b| a.1.total_cmp(&b.1)) {
            let page = first + on_page[0].page;
            out.push((Near { page, part }, near));
        }
    }
}

impl Meaning {
    pub fn open(folder: PathBuf, shelf: &Shelf) -> Result<Self> {
        std::fs::create_dir_all(&folder)?;
        let mut ready = HashMap::new();
        for file in std::fs::read_dir(&folder)? {
            let path = file?.path();
            let name = path.file_stem().and_then(|n| n.to_str());
            let Some((first, _)) = name.and_then(|n| n.split_once('-')) else {
                continue;
            };
            if let Ok(first) = first.parse()
                && Self::file(&folder, shelf, first).is_some_and(|f| f == path)
                && let Ok(map) = Self::map(&path)
            {
                ready.insert(first, Arc::new(map));
            }
        }
        Ok(Self {
            folder,
            ready: Mutex::new(ready),
            busy: Mutex::default(),
            turn: Semaphore::new(1),
        })
    }

    /// The name holds the first words, so numbers made for another book are never used.
    fn file(folder: &Path, shelf: &Shelf, first: u32) -> Option<PathBuf> {
        let page = shelf.page(first)?;
        let mut hash = Sha256::new();
        for part in [&page.title, &page.author, &page.text] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        hash.update(page.of.to_le_bytes());
        let hash: String = hash.finalize()[..8]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(folder.join(format!("{first}-{hash}.meaning")))
    }

    fn map(path: &Path) -> Result<Mmap> {
        let map = unsafe { Mmap::map(&File::open(path)?)? };
        ensure!(
            bytemuck::try_cast_slice::<u8, Part>(&map).is_ok(),
            "{} is damaged",
            path.display()
        );
        Ok(map)
    }

    pub async fn prepare(&self, sarvam: &Sarvam, shelf: &Shelf, book: &Range<u32>) -> Result<()> {
        let first = book.start;
        if book.len() > MOST_PAGES
            || !shelf.whole(first)
            || self.ready.lock().unwrap().contains_key(&first)
            || !self.busy.lock().unwrap().insert(first)
        {
            return Ok(());
        }
        let done = self.make(sarvam, shelf, book).await;
        self.busy.lock().unwrap().remove(&first);
        done
    }

    async fn make(&self, sarvam: &Sarvam, shelf: &Shelf, book: &Range<u32>) -> Result<()> {
        let _turn = self.turn.acquire().await?;
        if self.size() >= MOST_BYTES {
            return Ok(());
        }
        let first = book.start;
        let path = Self::file(&self.folder, shelf, first).context("The book is gone")?;
        let texts: Vec<(u32, String)> = book
            .clone()
            .filter_map(|id| Some((id - first, shelf.page(id)?.text)))
            .flat_map(|(n, text)| thirds(&text).into_iter().map(move |t| (n, t)))
            .collect();
        let mut parts: Vec<Part> = Vec::with_capacity(texts.len());
        for some in texts.chunks(AT_ONCE) {
            let asks: Vec<String> = some
                .iter()
                .map(|(_, t)| format!("title: none | text: {t}"))
                .collect();
            let mut tries = 0;
            let vectors = loop {
                match sarvam.embed(&asks).await {
                    Err(error) if error.is::<Busy>() && tries < 5 => {
                        tries += 1;
                        sleep(BREATH).await;
                    }
                    vectors => break vectors?,
                }
            };
            for ((n, _), vector) in some.iter().zip(&vectors) {
                parts.push(Part::new(*n, vector)?);
            }
        }
        let still = Self::file(&self.folder, shelf, first);
        ensure!(still.as_ref() == Some(&path), "The book was removed");
        shelf.while_kept(Shelf::own_book(first), || {
            let new = path.with_extension("new");
            File::create(&new)?.write_all(bytemuck::cast_slice(&parts))?;
            std::fs::rename(&new, &path)?;
            let map = Self::map(&path)?;
            self.ready.lock().unwrap().insert(first, Arc::new(map));
            Ok(())
        })
    }

    fn size(&self) -> u64 {
        let ready = self.ready.lock().unwrap();
        ready.values().map(|map| map.len() as u64).sum()
    }

    pub fn forget(&self, first: u32) -> Result<()> {
        self.ready.lock().unwrap().remove(&first);
        for file in std::fs::read_dir(&self.folder)? {
            let file = file?;
            let name = file.file_name();
            let start = name.to_str().and_then(|n| n.split_once('-')).map(|n| n.0);
            if start == Some(&first.to_string()) {
                std::fs::remove_file(file.path())?;
            }
        }
        Ok(())
    }

    /// The nearest pages of the prepared books, best first. Only the reader's own books are passed in `own`.
    pub fn search(&self, wanted: &[f32], own: &[Found], k: usize) -> Vec<Near> {
        let books: Vec<(u32, Arc<Mmap>)> = self
            .ready
            .lock()
            .unwrap()
            .iter()
            .filter(|(first, _)| {
                !Shelf::is_own(**first) || own.iter().any(|o| o.range.start == **first)
            })
            .map(|(first, map)| (*first, map.clone()))
            .collect();
        Self::nearest(&books, wanted, k)
    }

    pub fn inside(&self, wanted: &[f32], book: &Range<u32>, k: usize) -> Vec<Near> {
        let map = self.ready.lock().unwrap().get(&book.start).cloned();
        map.map_or_else(Vec::new, |map| {
            Self::nearest(&[(book.start, map)], wanted, k)
        })
    }

    fn nearest(books: &[(u32, Arc<Mmap>)], wanted: &[f32], k: usize) -> Vec<Near> {
        if wanted.len() != SIZE {
            return Vec::new();
        }
        let mut order = Vec::new();
        for (first, map) in books {
            best(bytemuck::cast_slice(map), wanted, &mut order, *first);
        }
        order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.page.cmp(&b.0.page)));
        order.into_iter().take(k).map(|p| p.0).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn towards(at: usize) -> Vec<f32> {
        (0..SIZE)
            .map(|n| if n == at { 0.9 } else { 0.01 })
            .collect()
    }

    #[test]
    fn the_nearest_page_comes_first() {
        let parts: Vec<Part> = [(0, 5), (0, 6), (1, 7), (2, 8)]
            .map(|(page, at)| Part::new(page, &towards(at)).unwrap())
            .to_vec();
        let mut pages = Vec::new();
        best(&parts, &towards(6), &mut pages, 100);
        let nearest = pages.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(nearest.0, Near { page: 100, part: 1 });
        assert!((nearest.1 - 0.9_f32.hypot(0.01 * 767_f32.sqrt())).abs() < 0.01);
        assert!(Part::new(0, &[1.0]).is_err());
    }

    #[test]
    fn a_page_is_cut_into_three_without_losing_words() {
        let text = "एक बिल्ली थी। वह हँसी। फिर वह चली गई। बस।";
        let parts = thirds(text);
        assert_eq!(parts.concat(), text);
        assert_eq!(parts.len(), PARTS);
        assert!(thirds(" \n ").is_empty());
        let near = Near { page: 0, part: 1 };
        assert_eq!(near.words("पहला यहाँ है।\nदूसरा यहाँ है।\nतीसरा।").1, 1);
    }
}
