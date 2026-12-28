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
    let plain = |words: &str| words.to_lowercase().replace('\'', "’");
    if !plain(&page.title).starts_with("alice’s adventures in wonderland")
        || !page.author.contains("Carroll")
    {
        return None;
    }
    in_alice(&plain(name))
}

fn in_alice(name: &str) -> Option<&'static str> {
    let found = ALICE.iter().find(|(words, _)| name.contains(words));
    found.map(|(_, file)| *file)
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

    #[test]
    fn chapters_get_their_own_illustration() {
        let names = [
            "chapter i. down the rabbit-hole",
            "chapter ii. the pool of tears",
            "chapter iii. a caucus-race and a long tale",
            "chapter iv. the rabbit sends in a little bill",
            "chapter v. advice from a caterpillar",
            "chapter vi. pig and pepper",
            "chapter vii. a mad tea-party",
            "chapter viii. the queen’s croquet-ground",
            "chapter ix. the mock turtle’s story",
            "chapter x. the lobster quadrille",
            "chapter xi. who stole the tarts?",
            "chapter xii. alice’s evidence",
        ];
        for (name, (_, file)) in names.iter().zip(ALICE) {
            assert_eq!(in_alice(name), Some(file), "{name}");
        }
        assert_eq!(in_alice("contents"), None);
    }
}
