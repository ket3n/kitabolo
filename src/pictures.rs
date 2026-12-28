use crate::shelf::Page;

/// Tenniel's illustrations of Alice, free to use, each with the first words of the paragraph that it stands before.
const ALICE: [(&str, &str); 42] = [
    ("CHAPTER I.", "tenniel-02.webp"),
    (
        "Suddenly she came upon a little three-legged table",
        "tenniel-03.webp",
    ),
    (
        "There seemed to be no use in waiting by the little door",
        "tenniel-04.webp",
    ),
    ("CHAPTER II.", "tenniel-05.webp"),
    (
        "After a time she heard a little pattering of feet in the distance",
        "tenniel-06.webp",
    ),
    (
        "As she said these words her foot slipped",
        "tenniel-07.webp",
    ),
    (
        "“Would it be of any use, now,” thought Alice",
        "tenniel-08.webp",
    ),
    ("CHAPTER III.", "tenniel-10.webp"),
    (
        "Then they all crowded round her once more, while the Dodo",
        "tenniel-09.webp",
    ),
    ("CHAPTER IV.", "tenniel-11.webp"),
    ("“That you won’t!” thought Alice", "tenniel-12.webp"),
    (
        "The first thing she heard was a general chorus",
        "tenniel-13.webp",
    ),
    (
        "An enormous puppy was looking down at her",
        "tenniel-14.webp",
    ),
    ("CHAPTER V.", "tenniel-15.webp"),
    (
        "“You are old, Father William,” the young man said",
        "tenniel-16.webp",
    ),
    (
        "“You are old,” said the youth, “as I mentioned before",
        "tenniel-17.webp",
    ),
    (
        "“You are old,” said the youth, “and your jaws",
        "tenniel-18.webp",
    ),
    (
        "“You are old,” said the youth, “one would hardly",
        "tenniel-19.webp",
    ),
    ("CHAPTER VI.", "tenniel-20.webp"),
    ("The door led right into a large kitchen", "tenniel-21.webp"),
    ("The baby grunted again", "tenniel-22.webp"),
    ("So she set the little creature down", "tenniel-23.webp"),
    (
        "“All right,” said the Cat; and this time it vanished",
        "tenniel-24.webp",
    ),
    ("CHAPTER VII.", "tenniel-25.webp"),
    ("The Hatter shook his head mournfully", "tenniel-26.webp"),
    (
        "This piece of rudeness was more than Alice could bear",
        "tenniel-27.webp",
    ),
    ("CHAPTER VIII.", "tenniel-28.webp"),
    ("The Queen turned crimson with fury", "tenniel-29.webp"),
    (
        "The chief difficulty Alice found at first",
        "tenniel-30.webp",
    ),
    ("When she got back to the Cheshire Cat", "tenniel-31.webp"),
    ("CHAPTER IX.", "tenniel-32.webp"),
    ("They very soon came upon a Gryphon", "tenniel-33.webp"),
    ("So they went up to the Mock Turtle", "tenniel-34.webp"),
    ("CHAPTER X.", "tenniel-35.webp"),
    ("“’Tis the voice of the Lobster", "tenniel-36.webp"),
    ("CHAPTER XI.", "tenniel-01.webp"),
    (
        "On this the White Rabbit blew three blasts",
        "tenniel-37.webp",
    ),
    ("The first witness was the Hatter", "tenniel-38.webp"),
    (
        "“You may go,” said the King, and the Hatter",
        "tenniel-39.webp",
    ),
    ("CHAPTER XII.", "tenniel-40.webp"),
    (
        "“All right, so far,” said the King, and he went on muttering",
        "tenniel-41.webp",
    ),
    (
        "At this the whole pack rose up into the air",
        "tenniel-42.webp",
    ),
];

/// Whether the illustrations of this book are built in.
pub fn has(page: &Page) -> bool {
    let title = page.title.to_lowercase().replace('\'', "’");
    title.starts_with("alice’s adventures in wonderland") && page.author.contains("Carroll")
}

/// The illustrations on this page, each with the paragraph that it belongs to.
pub fn on_page(page: &Page) -> Vec<(usize, &'static str)> {
    if !has(page) {
        return Vec::new();
    }
    let lines = page.text.lines().enumerate();
    lines
        .filter_map(|(at, line)| Some((at, before(line)?)))
        .collect()
}

fn before(line: &str) -> Option<&'static str> {
    // A list of contents begins like the first chapter.
    if line.matches("CHAPTER ").count() > 1 {
        return None;
    }
    let line = line.replace('\'', "’");
    let found = ALICE.iter().find(|(words, _)| line.starts_with(words));
    found.map(|(_, file)| *file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_illustration_exists_and_is_used_once() {
        for (_, file) in ALICE {
            let path = format!("{}/web/sketch/{file}", env!("CARGO_MANIFEST_DIR"));
            assert!(std::path::Path::new(&path).exists(), "{path}");
        }
        assert_eq!(
            ALICE
                .map(|(_, file)| file)
                .iter()
                .collect::<HashSet<_>>()
                .len(),
            42
        );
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
            assert_eq!(before(line), file, "{line}");
        }
    }
}
