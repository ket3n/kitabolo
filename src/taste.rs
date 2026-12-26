use crate::sarvam::Sarvam;
use anyhow::Result;
use serde::{Deserialize, Serialize};

const SYSTEM: &str = include_str!("taste.txt");
const MOST_NOTED: usize = 8;
const LONGEST_NOTE: usize = 60;
const MOST_LATELY: usize = 6;

/// What a reader has said they like to read, kept only in their own browser.
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taste {
    pub likes: Vec<String>,
    pub avoids: Vec<String>,
}

impl Taste {
    pub fn fits(&self) -> bool {
        let small = |list: &[String]| {
            list.len() <= MOST_NOTED && list.iter().all(|n| n.chars().count() <= LONGEST_NOTE)
        };
        small(&self.likes) && small(&self.avoids)
    }

    /// The note in words, for choosing books or questions. None when nothing is known.
    pub fn told(&self, lately: &[&str]) -> Option<String> {
        let parts = [
            ("They like", self.likes.join(", ")),
            ("They do not want", self.avoids.join(", ")),
            (
                "They lately read",
                lately[..lately.len().min(MOST_LATELY)].join(", "),
            ),
        ];
        let known: Vec<String> = parts
            .into_iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(name, list)| format!("{name}: {list}."))
            .collect();
        (!known.is_empty()).then(|| known.join(" "))
    }

    /// The note after the reader said something about their taste.
    pub async fn learn(&self, sarvam: &Sarvam, said: &str, language: &str) -> Result<Self> {
        let list = |items: &[String]| {
            if items.is_empty() {
                "NONE".to_owned()
            } else {
                items.join(" | ")
            }
        };
        let now = format!(
            "The note now:\nLIKES: {}\nAVOIDS: {}\n\nThe reader said: {said}",
            list(&self.likes),
            list(&self.avoids)
        );
        let system = SYSTEM.replace("{language}", language);
        Ok(read(&sarvam.chat(&system, &now, 200).await?).unwrap_or_else(|| self.clone()))
    }
}

fn read(reply: &str) -> Option<Taste> {
    let line = |name: &str| {
        let line = reply.lines().find_map(|l| l.trim().strip_prefix(name))?;
        let mut items: Vec<String> = Vec::new();
        for item in line.split('|').map(str::trim) {
            let fits = !item.is_empty() && item != "NONE" && item.chars().count() <= LONGEST_NOTE;
            if fits && items.len() < MOST_NOTED && !items.iter().any(|i| i == item) {
                items.push(item.to_owned());
            }
        }
        Some(items)
    };
    let (mut likes, avoids) = (line("LIKES:")?, line("AVOIDS:")?);
    likes.retain(|item| !avoids.contains(item));
    Some(Taste { likes, avoids })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taste(likes: &[&str], avoids: &[&str]) -> Taste {
        let list = |items: &[&str]| items.iter().map(|i| (*i).to_owned()).collect();
        Taste {
            likes: list(likes),
            avoids: list(avoids),
        }
    }

    #[test]
    fn reads_a_note() {
        let note = "LIKES: short stories | ghosts | short stories\nAVOIDS: ghosts | NONE";
        assert_eq!(read(note), Some(taste(&["short stories"], &["ghosts"])));
        assert_eq!(read("LIKES: NONE\nAVOIDS: NONE"), Some(Taste::default()));
        assert_eq!(read("I cannot do that"), None);
    }

    #[test]
    fn tells_only_what_is_known() {
        assert_eq!(Taste::default().told(&[]), None);
        assert_eq!(
            taste(&["ghosts"], &[]).told(&["Emma"]).as_deref(),
            Some("They like: ghosts. They lately read: Emma.")
        );
        assert!(!taste(&["x"; 9], &[]).fits());
    }
}
