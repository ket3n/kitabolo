use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "usage.jsonl";
const LARGEST: u64 = 10 << 20;

/// How long one step took and what it cost. It never holds what was said or read.
#[derive(Serialize, Deserialize)]
struct Step {
    at: u64,
    step: String,
    ms: u64,
    rupees: f64,
    ok: bool,
}

pub struct Usage {
    file: PathBuf,
    turn: Mutex<()>,
}

impl Usage {
    pub fn open(dir: &Path) -> Self {
        Self {
            file: dir.join(FILE),
            turn: Mutex::default(),
        }
    }

    pub fn note(&self, step: &str, took: Duration, rupees: f64, ok: bool) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH);
        let step = Step {
            at: at.map_or(0, |d| d.as_secs()),
            step: step.to_owned(),
            ms: took.as_millis() as u64,
            rupees,
            ok,
        };
        let _turn = self.turn.lock().unwrap();
        if let Err(error) = self.write(&step) {
            eprintln!("The usage could not be noted: {error}");
        }
    }

    fn write(&self, step: &Step) -> Result<()> {
        if std::fs::metadata(&self.file).is_ok_and(|m| m.len() > LARGEST) {
            std::fs::rename(&self.file, self.file.with_extension("old"))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)?;
        Ok(file.write_all(format!("{}\n", serde_json::to_string(step)?).as_bytes())?)
    }
}

fn table(lines: &str) -> String {
    let mut steps: BTreeMap<String, Vec<Step>> = BTreeMap::new();
    for step in lines
        .lines()
        .filter_map(|l| serde_json::from_str::<Step>(l).ok())
    {
        steps.entry(step.step.clone()).or_default().push(step);
    }
    let mut out = format!(
        "{:<34}{:>7}{:>8}{:>12}{:>13}{:>10}\n",
        "step", "times", "failed", "middle ms", "slowest ms", "rupees"
    );
    let mut all = 0.0;
    for (name, mut steps) in steps {
        steps.sort_by_key(|s| s.ms);
        let rupees: f64 = steps.iter().map(|s| s.rupees).sum();
        all += rupees;
        out += &format!(
            "{name:<34}{:>7}{:>8}{:>12}{:>13}{rupees:>10.2}\n",
            steps.len(),
            steps.iter().filter(|s| !s.ok).count(),
            steps[steps.len() / 2].ms,
            steps[steps.len() - 1].ms,
        );
    }
    out + &format!("{:<74}{all:>10.2}", "all")
}

pub fn show(dir: &Path) -> Result<()> {
    let file = dir.join(FILE);
    let lines = std::fs::read_to_string(&file)
        .with_context(|| format!("{} has nothing yet", file.display()))?;
    println!("{}", table(&lines));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_time_and_cost() {
        let dir = tempfile::tempdir().unwrap();
        let usage = Usage::open(dir.path());
        for (ms, ok) in [(100, true), (300, true), (900, false)] {
            usage.note("think", Duration::from_millis(ms), 0.25, ok);
        }
        let lines = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        let table = table(&lines);
        let row: Vec<&str> = table.lines().nth(1).unwrap().split_whitespace().collect();
        assert_eq!(row, ["think", "3", "1", "300", "900", "0.75"]);
        assert!(table.ends_with("0.75"));
    }
}
