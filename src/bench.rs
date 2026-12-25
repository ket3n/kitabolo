use crate::library::Library;
use anyhow::Result;
use std::{
    fs::File,
    hint::black_box,
    os::{fd::AsRawFd, unix::fs::FileExt},
    path::Path,
    time::{Duration, Instant},
};

const ASKS: &[&str] = &[
    "a girl follows a white rabbit down a deep hole rabbit hole fall girl run",
    "the monster opens its eyes and the scientist runs away afraid monster eye open fear creature",
    "a ship is trapped under ice and the air is running out ice ship air breathe trapped",
    "a sister burns the book her sister wrote burn book angry sister fire",
    "a lonely old man remembers his dead wife lonely old man wife grave tears night",
    "two friends fight and forgive each other friend fight sorry forgive hand",
    "a detective finds a clue in the mud clue detective boot mud footprint",
    "a storm destroys a village by the sea storm wave village sea wind house",
    "a mother waits for her son to return from war mother son war wait letter soldier",
    "a feast in the forest with music and dancing forest feast music dance lantern",
];

struct Dice(u64);
impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn show(name: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let at = |p: f64| times[((times.len() - 1) as f64 * p) as usize].as_nanos() as f64 / 1000.0;
    println!(
        "{name:<44} middle {:>9.2} us   99th {:>9.2} us   runs {}",
        at(0.5),
        at(0.99),
        times.len()
    );
}

pub fn run(dir: &Path) -> Result<()> {
    let clock = Instant::now();
    let lib = Library::open(dir)?;
    let opened = clock.elapsed();
    let (terms, postings) = lib.stats();
    println!(
        "{} books, {} pages, {} MB, {} words, {} entries, opened in {:.1} ms",
        lib.books.len(),
        lib.page_count(),
        lib.bytes() / 1_000_000,
        terms,
        postings,
        opened.as_secs_f64() * 1000.0
    );
    let mut dice = Dice(0x9E3779B97F4A7C15);
    let sum = |s: &str| s.bytes().fold(0u64, |a, b| a.wrapping_add(b as u64));

    let path = dir.join("text");
    drop(lib);
    let file = File::open(&path)?;
    unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    let lib = Library::open(dir)?;
    let mut cold = Vec::new();
    for _ in 0..500 {
        let id = dice.below(lib.page_count()) as u32;
        let t = Instant::now();
        black_box(sum(lib.page(id).unwrap().0));
        cold.push(t.elapsed());
    }
    show("page, first read from disk", cold);

    let ids: Vec<u32> = (0..100_000)
        .map(|_| dice.below(lib.page_count()) as u32)
        .collect();
    for &id in &ids {
        black_box(sum(lib.page(id).unwrap().0));
    }
    let warm = ids.iter().map(|&id| {
        let t = Instant::now();
        black_box(sum(lib.page(id).unwrap().0));
        t.elapsed()
    });
    show("page, already in memory, every letter read", warm.collect());

    let naive = ids.iter().take(500).map(|&id| {
        let (page, book) = lib.page(id).unwrap();
        let start = page.as_ptr() as usize - lib.page(0).unwrap().0.as_ptr() as usize;
        let first = lib.page(book.first).unwrap().0.as_ptr() as usize
            - lib.page(0).unwrap().0.as_ptr() as usize;
        let last = lib.page(book.first + book.pages - 1).unwrap().0;
        let end = last.as_ptr() as usize + last.len() - lib.page(0).unwrap().0.as_ptr() as usize;
        let t = Instant::now();
        let mut whole = vec![0u8; end - first];
        file.read_exact_at(&mut whole, first as u64).unwrap();
        let whole = String::from_utf8(whole).unwrap();
        black_box(sum(&whole[start - first..start - first + page.len()]));
        t.elapsed()
    });
    show("usual way: load the whole book, then cut", naive.collect());

    let mut times = Vec::new();
    for round in 0..40 {
        for ask in ASKS {
            let t = Instant::now();
            black_box(lib.search(ask, 30, lib.everywhere()));
            if round > 0 {
                times.push(t.elapsed());
            }
        }
    }
    show("search every page", times);

    let mut times = Vec::new();
    for _ in 0..200 {
        for ask in ASKS {
            let t = Instant::now();
            black_box(lib.search(ask, 30, lib.books[0].range()));
            times.push(t.elapsed());
        }
    }
    show("search inside one book", times);
    Ok(())
}
