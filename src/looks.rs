/// The kinds of book that have a look of their own, and what the model is told about each.
pub const LOOKS: [(&str, &str); 7] = [
    (
        "sea",
        "adventure, sea voyages, pirates, survival, exploration or the Wild West",
    ),
    ("dark", "horror, ghosts, vampires or gothic stories"),
    (
        "tale",
        "fairy tales, fables, myths, fantasy or stories for children",
    ),
    ("heart", "love, marriage, family or life at home"),
    ("clue", "detectives, crimes and mysteries"),
    ("star", "science fiction, space or the future"),
    (
        "india",
        "India: its epics, folk tales, poems, religion or stories that take place there",
    ),
];

/// Library subjects that speak for a kind. A plain "fantasy" says less than the others.
const SIGNS: [(&str, &[&str]); 7] = [
    (
        "india",
        &[
            "india --",
            "-- india ",
            "india, ",
            "indic ",
            "hindu",
            "sanskrit",
            "mahabharata",
            "ramayana",
            "jataka",
            "bengali",
            "krishna",
            "panchatantra",
        ],
    ),
    (
        "dark",
        &[
            "horror",
            "ghost stories",
            "vampire",
            "gothic fiction",
            "haunted",
            "monsters",
            "supernatural",
            "paranormal",
        ],
    ),
    (
        "clue",
        &[
            "detective",
            "mystery fiction",
            "sherlock",
            "private investigators",
        ],
    ),
    (
        "star",
        &[
            "science fiction",
            "time travel",
            "space flight",
            "interplanetary",
            "martians",
            "mars (planet)",
            "dystopia",
            "life on other planets",
        ],
    ),
    (
        "sea",
        &[
            "sea stories",
            "pirates",
            "adventure stories",
            "adventure and adventurers",
            "shipwreck",
            "seafaring",
            "whaling",
            "treasure troves",
            "western stories",
            "survival",
            "voyages",
            "castaways",
        ],
    ),
    (
        "tale",
        &[
            "fairy tales",
            "fairies",
            "folklore",
            "fables",
            "mythology",
            "toys",
            "nursery",
            "wizards",
            "imaginary place",
            "tales --",
            "knights and knighthood",
            "children's poetry",
            "fantasy",
        ],
    ),
    (
        "heart",
        &[
            "love stories",
            "courtship",
            "domestic fiction",
            "man-woman",
            "marriage",
            "sisters",
            "young women",
            "governesses",
            "mate selection",
            "triangles (interpersonal",
        ],
    ),
];
const FOR_CHILDREN: [&str; 2] = ["juvenile fiction", "children's stories"];

fn votes(subjects: &str) -> [u32; SIGNS.len()] {
    let mut votes = [0; SIGNS.len()];
    for subject in subjects.split(';') {
        let subject = format!("{} ", subject.trim());
        let found = SIGNS.iter().enumerate().find_map(|(n, (_, signs))| {
            let sign = signs.iter().find(|sign| subject.contains(**sign))?;
            Some((n, if *sign == "fantasy" { 1 } else { 2 }))
        });
        if let Some((n, weight)) = found {
            votes[n] += weight;
        }
    }
    votes
}

/// The look of a book, going by its subjects in the catalogue, or by its shelves when they say nothing.
pub fn look_of(subjects: &str, shelves: &str) -> Option<&'static str> {
    let subjects = subjects.to_lowercase();
    let mut votes_here = votes(&subjects);
    if votes_here[0] > 0 {
        return Some(SIGNS[0].0);
    }
    if votes_here.iter().all(|v| *v == 0) {
        if FOR_CHILDREN.iter().any(|sign| subjects.contains(sign)) {
            return Some("tale");
        }
        // One shelf holds both science fiction and fantasy, so it says neither.
        let shelves = shelves
            .to_lowercase()
            .replace("science-fiction & fantasy", "");
        votes_here = votes(&shelves);
    }
    let most = *votes_here.iter().max()?;
    let best = votes_here.iter().position(|v| *v == most)?;
    (most > 0).then_some(SIGNS[best].0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subjects_choose_the_look() {
        for (subjects, shelves, look) in [
            (
                "Horror tales; Gothic fiction; Vampires -- Fiction",
                "Mystery Fiction",
                Some("dark"),
            ),
            (
                "Science fiction; Horror tales; London (England) -- Fiction",
                "",
                Some("dark"),
            ),
            (
                "Sea stories; Pirates -- Fiction; Treasure Island (Imaginary place) -- Fiction",
                "",
                Some("sea"),
            ),
            (
                "Science fiction; Sea stories; Adventure stories",
                "",
                Some("sea"),
            ),
            (
                "Fantasy fiction; Children's stories; Imaginary places -- Juvenile fiction",
                "",
                Some("tale"),
            ),
            (
                "Jungles -- Fiction; India -- Fiction; Adventure stories, English",
                "",
                Some("india"),
            ),
            (
                "Young women -- Fiction; Love stories; Sisters -- Fiction",
                "Category: Romance",
                Some("heart"),
            ),
            (
                "East Indians -- England -- Fiction; Mystery fiction",
                "",
                Some("clue"),
            ),
            (
                "Orphans -- Fiction; Prince Edward Island -- Fiction",
                "Children's Literature",
                None,
            ),
            (
                "Gardens -- Juvenile fiction",
                "Children's Literature",
                Some("tale"),
            ),
            ("Fairy tales -- India; Tales -- India", "", Some("india")),
            ("Philosophy", "Category: Science-Fiction & Fantasy", None),
            ("", "", None),
        ] {
            assert_eq!(look_of(subjects, shelves), look, "{subjects}");
        }
    }

    #[test]
    fn every_sign_leads_to_a_look() {
        for (name, _) in SIGNS {
            assert!(LOOKS.iter().any(|(look, _)| *look == name), "{name}");
        }
    }
}
