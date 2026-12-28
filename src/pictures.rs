use crate::shelf::Page;

/// Chapters whose original illustrations are free to use, with words from the chapter's name and the file in `web/sketch`.
const ALICE: [(&str, &str); 12] = [
    ("rabbit-hole", "alice-01.webp"),
    ("pool of tears", "alice-02.webp"),
    ("caucus-race", "alice-03.webp"),
    ("little bill", "alice-04.webp"),
    ("caterpillar", "alice-05.webp"),
    ("pig and pepper", "alice-06.webp"),
    ("mad tea-party", "alice-07.webp"),
    ("croquet", "alice-08.webp"),
    ("mock turtle", "alice-09.webp"),
    ("lobster quadrille", "alice-10.webp"),
    ("stole the tarts", "alice-11.webp"),
    ("alice’s evidence", "alice-12.webp"),
];

/// The illustration of the chapter that has this name.
pub fn of_chapter(page: &Page, name: &str) -> Option<&'static str> {
    if !page.title.starts_with("Alice's Adventures in Wonderland")
        || !page.author.contains("Carroll")
    {
        return None;
    }
    let name = name.to_lowercase().replace('\'', "’");
    ALICE
        .iter()
        .find(|(words, _)| name.contains(words))
        .map(|(_, file)| *file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_illustration_exists() {
        for (_, file) in ALICE {
            let path = format!("{}/web/sketch/{file}", env!("CARGO_MANIFEST_DIR"));
            assert!(std::path::Path::new(&path).exists(), "{path}");
        }
    }
}
