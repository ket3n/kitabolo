use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use memmap2::Mmap;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::{cell::RefCell, fs::File, io::Write, ops::Range, path::Path};

const K1: f32 = 1.2;
const B: f32 = 0.75;
const MAX_TF: f32 = K1 + 1.0;

const STOP: &[&str] = &[
    "the", "and", "for", "with", "from", "that", "this", "his", "her", "was", "were", "are", "who",
    "has", "have", "had", "they", "them", "she", "him", "not", "but", "you", "your", "one", "some",
    "very", "page", "about", "into", "out", "while", "when", "their", "then", "there",
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Term {
    name_at: u64,
    post_at: u64,
    name_len: u32,
    count: u32,
}

pub fn letter(c: char) -> bool {
    c.is_alphabetic()
        || (('\u{900}'..='\u{D7F}').contains(&c) && !c.is_numeric() && !"।॥".contains(c))
}

pub fn terms_of(text: &str, mut each: impl FnMut(&str)) {
    words_of(text, |word, stem| each(stem.unwrap_or(word)));
}

pub fn words_of(text: &str, mut each: impl FnMut(&str, Option<&str>)) {
    let mut word = String::with_capacity(48);
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphabetic() {
            word.push(c.to_ascii_lowercase());
            continue;
        }
        if !c.is_ascii() && letter(c) {
            word.extend(c.to_lowercase());
            continue;
        }
        if word.len() >= 3 && !STOP.contains(&word.as_str()) {
            let stem = ["ing", "ed", "es", "s"]
                .iter()
                .find_map(|end| word.strip_suffix(end));
            each(&word, stem);
        }
        word.clear();
    }
}

pub struct Index {
    names: Mmap,
    terms: Mmap,
    docs: Mmap,
    weights: Mmap,
    pages: usize,
}

pub fn unique_terms(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    terms_of(text, |w| {
        if !out.iter().any(|x| x == w) {
            out.push(w.to_owned());
        }
    });
    out
}

type Postings = FxHashMap<String, Vec<(u32, u16)>>;

pub fn build(dir: &Path, name: &str, texts: &[&str]) -> Result<()> {
    let lengths: Vec<u32> = texts
        .par_iter()
        .map(|t| {
            let mut n = 0;
            terms_of(t, |_| n += 1);
            n
        })
        .collect();
    let mean = lengths.iter().map(|&n| n as f64).sum::<f64>() as f32 / lengths.len().max(1) as f32;

    let merged: Postings = texts
        .par_iter()
        .enumerate()
        .fold(Postings::default, |mut acc, (doc, text)| {
            let mut counts: FxHashMap<String, u16> = FxHashMap::default();
            terms_of(text, |t| match counts.get_mut(t) {
                Some(n) => *n = n.saturating_add(1),
                None => {
                    counts.insert(t.to_owned(), 1);
                }
            });
            for (term, tf) in counts {
                acc.entry(term).or_default().push((doc as u32, tf));
            }
            acc
        })
        .reduce(Postings::default, |a, b| {
            let (mut big, small) = if a.len() >= b.len() { (a, b) } else { (b, a) };
            for (term, list) in small {
                big.entry(term).or_default().extend(list);
            }
            big
        });

    let mut sorted: Vec<(String, Vec<(u32, u16)>)> = merged.into_par_iter().collect();
    sorted.par_sort_unstable_by(|a, b| a.0.cmp(&b.0));
    sorted.par_iter_mut().for_each(|(_, l)| l.sort_unstable());

    let create = |part: &str| -> Result<std::io::BufWriter<File>> {
        Ok(std::io::BufWriter::with_capacity(
            1 << 20,
            File::create(dir.join(format!("{name}.{part}")))?,
        ))
    };
    let (mut names, mut terms, mut docs, mut weights) = (
        create("names")?,
        create("terms")?,
        create("docs")?,
        create("weights")?,
    );
    let (mut name_at, mut post_at) = (0u64, 0u64);
    for (term, list) in &sorted {
        terms.write_all(bytemuck::bytes_of(&Term {
            name_at,
            post_at,
            name_len: term.len() as u32,
            count: list.len() as u32,
        }))?;
        names.write_all(term.as_bytes())?;
        for &(doc, tf) in list {
            let tf = tf as f32;
            let len = lengths[doc as usize] as f32;
            let part = tf * MAX_TF / (tf + K1 * (1.0 - B + B * len / mean));
            docs.write_all(&doc.to_le_bytes())?;
            weights.write_all(&[(part / MAX_TF * 255.0).round().max(1.0) as u8])?;
        }
        name_at += term.len() as u64;
        post_at += list.len() as u64;
    }
    for w in [&mut names, &mut terms, &mut docs, &mut weights] {
        w.flush()?;
    }
    Ok(())
}

struct List<'a> {
    docs: &'a [u32],
    weights: &'a [u8],
    scale: f32,
}

#[derive(Default)]
struct Scratch {
    scores: Vec<f32>,
    touched: Vec<u32>,
}

thread_local!(static SCRATCH: RefCell<Scratch> = RefCell::default());

impl Index {
    pub fn open(dir: &Path, name: &str, pages: usize) -> Result<Self> {
        let map = |part: &str| -> Result<Mmap> {
            let path = dir.join(format!("{name}.{part}"));
            let file = File::open(&path).with_context(|| path.display().to_string())?;
            Ok(unsafe { Mmap::map(&file)? })
        };
        Ok(Self {
            names: map("names")?,
            terms: map("terms")?,
            docs: map("docs")?,
            weights: map("weights")?,
            pages,
        })
    }

    pub fn stats(&self) -> (usize, usize) {
        (self.table().len(), self.weights.len())
    }

    fn table(&self) -> &[Term] {
        bytemuck::cast_slice(&self.terms)
    }

    fn list(&self, word: &str, within: &Range<u32>) -> Option<List<'_>> {
        let table = self.table();
        let name = |t: &Term| &self.names[t.name_at as usize..][..t.name_len as usize];
        let at = table
            .binary_search_by(|t| name(t).cmp(word.as_bytes()))
            .ok()?;
        let term = table[at];
        let start = term.post_at as usize;
        let all: &[u32] = bytemuck::cast_slice(&self.docs);
        let docs = &all[start..start + term.count as usize];
        let (n, df) = (self.pages as f32, docs.len() as f32);
        let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
        let from = docs.partition_point(|&d| d < within.start);
        let to = docs.partition_point(|&d| d < within.end);
        (from < to).then(|| List {
            docs: &docs[from..to],
            weights: &self.weights[start + from..start + to],
            scale: idf * MAX_TF / 255.0,
        })
    }

    pub fn search(&self, query: &str, k: usize, within: Range<u32>) -> Vec<(u32, f32)> {
        let words = unique_terms(query);
        SCRATCH.with_borrow_mut(|s| {
            s.scores.resize(self.pages.max(s.scores.len()), 0.0);
            for list in words.iter().filter_map(|w| self.list(w, &within)) {
                for (&doc, &w) in list.docs.iter().zip(list.weights) {
                    let score = &mut s.scores[doc as usize];
                    if *score == 0.0 {
                        s.touched.push(doc);
                    }
                    *score += w as f32 * list.scale;
                }
            }
            let mut hits: Vec<(u32, f32)> = s
                .touched
                .drain(..)
                .map(|d| (d, std::mem::take(&mut s.scores[d as usize])))
                .collect();
            let order = |a: &(u32, f32), b: &(u32, f32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
            if hits.len() > k {
                hits.select_nth_unstable_by(k, order);
                hits.truncate(k);
            }
            hits.sort_unstable_by(order);
            hits
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_indian_words_whole() {
        let mut words = Vec::new();
        terms_of(
            "हामिद ने चिमटा खरीदा। Seven boys",
            |w| words.push(w.to_owned()),
        );
        assert_eq!(words, ["हामिद", "ने", "चिमटा", "खरीदा", "seven", "boy"]);
    }
}
