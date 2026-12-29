use crate::shelf::Page;
use serde::Deserialize;
use std::sync::LazyLock;

/// Books whose own illustrations are built in, because no illustrated edition with the same text can be fetched.
static BUILT_IN: LazyLock<Vec<Illustrated>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("pictures.json")).expect("pictures.json is checked by a test")
});

#[derive(Deserialize)]
struct Illustrated {
    title: String,
    author: String,
    /// The first words of a paragraph, and the picture that stands before it.
    before: Vec<(String, String)>,
}

fn even(text: &str) -> String {
    text.replace('\'', "’")
}

impl Illustrated {
    fn is(&self, page: &Page) -> bool {
        let title = even(&page.title).to_lowercase();
        title.starts_with(&self.title.to_lowercase()) && page.author.contains(&self.author)
    }

    fn before(&self, line: &str) -> Option<&str> {
        // A list of contents begins like the first chapter.
        if line.matches("CHAPTER ").count() > 1 {
            return None;
        }
        let line = even(line);
        let found = self
            .before
            .iter()
            .find(|(words, _)| line.starts_with(words));
        found.map(|(_, file)| file.as_str())
    }
}

fn of(page: &Page) -> Option<&'static Illustrated> {
    BUILT_IN.iter().find(|book| book.is(page))
}

/// Whether the illustrations of this book are built in.
pub fn has(page: &Page) -> bool {
    of(page).is_some()
}

/// The illustrations on this page, each with the paragraph that it belongs to.
pub fn on_page(page: &Page) -> Vec<(usize, &'static str)> {
    let Some(book) = of(page) else {
        return Vec::new();
    };
    let lines = page.text.lines().enumerate();
    lines
        .filter_map(|(at, line)| Some((at, book.before(line)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_illustration_exists_and_is_used_once() {
        for book in BUILT_IN.iter() {
            let files: HashSet<&str> = book.before.iter().map(|(_, file)| file.as_str()).collect();
            assert!(files.len() == book.before.len() && !files.is_empty());
            for file in files {
                let path = format!("{}/web/sketch/{file}", env!("CARGO_MANIFEST_DIR"));
                assert!(std::path::Path::new(&path).exists(), "{path}");
            }
        }
    }

    #[test]
    fn a_scene_begins_with_its_own_illustration() {
        for (line, file) in [
            ("CHAPTER I. Down the Rabbit-Hole", Some("tenniel-02.webp")),
            ("CHAPTER II. The Pool of Tears", Some("tenniel-05.webp")),
            ("CHAPTER XII. Alice’s Evidence", Some("tenniel-40.webp")),
            (
                "An enormous puppy was looking down at her with large round eyes",
                Some("tenniel-14.webp"),
            ),
            (
                "CHAPTER I. Down the Rabbit-Hole\u{b}CHAPTER II. The Pool of Tears",
                None,
            ),
            ("Alice was not a bit hurt", None),
        ] {
            assert_eq!(BUILT_IN[0].before(line), file, "{line}");
        }
    }
}
