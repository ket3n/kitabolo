use anyhow::Error;

pub const TROUBLE: &str = "Something went wrong. Try again.";

/// A request that cannot be done, in words for the reader.
#[derive(Debug)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The words of an error if they are fixed text of this app. Others can hold addresses and paths.
pub fn plain(error: &Error) -> Option<&'static str> {
    error.downcast_ref::<&'static str>().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, anyhow};

    #[test]
    fn shows_only_our_own_words() {
        let missing = || std::fs::read("/home/someone/secret").map(|_| ());
        assert_eq!(
            plain(&anyhow!("The book is gone")),
            Some("The book is gone")
        );
        let told = missing().context("The book is gone").unwrap_err();
        assert_eq!(plain(&told), Some("The book is gone"));
        assert_eq!(plain(&missing().unwrap_err().into()), None);
        assert_eq!(plain(&anyhow!("{} is gone", "/home/someone")), None);
    }
}
