use crate::{
    catalogue::{Catalogue, spoken_name},
    library,
    meaning::Meaning,
    sarvam::Sarvam,
    shelf::{Shelf, readable},
};
use anyhow::{Context, Result};
use futures::{StreamExt, stream};
use serde_json::json;
use std::{io::Write, path::Path, time::Duration};

pub const MIRROR: &str = "https://gutenberg.pglaf.org/cache/epub";
const STARTER: &[u32] = &[
    11, 12, 16, 21, 28, 35, 36, 43, 45, 46, 55, 74, 76, 84, 98, 103, 113, 120, 128, 164, 174, 215,
    236, 271, 289, 345, 500, 514, 521, 550, 730, 768, 829, 996, 1184, 1260, 1342, 1400, 1513, 1533,
    1661, 1837, 2226, 2502, 2591, 2701, 2852, 5230, 6145, 6519, 6520, 6522, 7128, 7164, 7166, 7256,
    13268, 18307, 23245, 24460, 24869, 36696, 38488, 72086, 16865, 11703, 27000, 43600,
];
const SHORT_POEMS: &[u32] = &[6519, 6520, 6522, 7164];

async fn fetch(http: &reqwest::Client, url: &str, file: &Path) -> Result<()> {
    if file.exists() {
        return Ok(());
    }
    let bytes = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    std::fs::write(file, bytes)?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    Ok(())
}

pub fn run(dir: &Path) -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(download(dir))
}

/// Gets the starter books ready to be found by meaning, which costs about 20 rupees once.
pub fn prepare(dir: &Path) -> Result<()> {
    let shelf = Shelf::open(dir)?;
    let meaning = Meaning::open(dir.join("meaning"), &shelf)?;
    let sarvam = Sarvam::new()?;
    let books = shelf.library.books.iter();
    let books: Vec<_> = books.filter(|b| STARTER.contains(&b.id)).collect();
    let work = async {
        for (n, book) in books.iter().enumerate() {
            println!("{} of {}: {}", n + 1, books.len(), book.title);
            meaning.prepare(&sarvam, &shelf, &book.range()).await?;
        }
        Ok(())
    };
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(work)
}

async fn download(dir: &Path) -> Result<()> {
    let raw = dir.join("downloads");
    std::fs::create_dir_all(&raw)?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;
    let list = dir.join("pg_catalog.csv");
    println!("Getting the Project Gutenberg catalogue");
    fetch(
        &http,
        "https://www.gutenberg.org/cache/epub/feeds/pg_catalog.csv",
        &list,
    )
    .await?;
    let catalogue = Catalogue::open(&list)?;
    let mut wanted = Vec::new();
    for id in STARTER {
        let entry = catalogue
            .get(*id)
            .with_context(|| format!("Book {id} is not in the catalogue"))?;
        if entry.free {
            wanted.push((*id, &entry.title, &entry.people));
        } else {
            println!(
                "Left out {}: may still be under copyright in India",
                entry.title
            );
        }
    }
    println!("Getting {} books", wanted.len());
    let results: Vec<_> = stream::iter(&wanted)
        .map(|(id, ..)| {
            let (http, file) = (&http, raw.join(format!("{id}.txt")));
            async move { fetch(http, &format!("{MIRROR}/{id}/pg{id}.txt"), &file).await }
        })
        .buffered(4)
        .collect()
        .await;
    let books = dir.join("books.jsonl");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&books)?);
    for ((id, title, people), result) in wanted.into_iter().zip(results) {
        if let Err(error) = result {
            println!("Left out {title}: {error}");
            continue;
        }
        let text =
            String::from_utf8_lossy(&std::fs::read(raw.join(format!("{id}.txt")))?).into_owned();
        let book = json!({
            "id": id, "title": title, "author": spoken_name(people), "people": people,
            "words": if SHORT_POEMS.contains(&id) { 130 } else { 450 }, "text": readable(&text),
        });
        writeln!(out, "{book}")?;
    }
    out.flush()?;
    library::build(&[&books], dir)
}
