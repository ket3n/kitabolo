use crate::usage::Usage;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INDIA_OFFSET: u64 = 19_800;
const DAY: u64 = 86_400;
const LISTENING_SHARE: f64 = 0.4;
const READER_SHARE: f64 = 0.25;
const MOST_READERS: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Listen,
    Ask,
    Read,
    Speak,
    Upload,
}

impl Kind {
    fn allowance(self) -> (usize, Duration) {
        let minute = Duration::from_secs(60);
        match self {
            Kind::Listen => (30, minute),
            Kind::Ask => (30, minute),
            Kind::Read => (60, minute),
            Kind::Speak => (60, minute),
            Kind::Upload => (10, 60 * minute),
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Day {
    number: u64,
    spent: f64,
    listening: f64,
}

#[derive(Default)]
struct Reader {
    recent: HashMap<Kind, VecDeque<Instant>>,
    spent: f64,
    held: f64,
}

impl Reader {
    fn active(&self) -> bool {
        let mut last = self.recent.iter().filter_map(|(k, r)| Some((k, r.back()?)));
        last.any(|(k, t)| t.elapsed() < k.allowance().1)
    }
}

struct State {
    day: Day,
    held: f64,
    held_listening: f64,
    readers: HashMap<String, Reader>,
    /// The last amount is not on the disk yet.
    unsaved: bool,
}

pub struct Limits {
    pub usage: Usage,
    cap: Option<f64>,
    file: PathBuf,
    state: Mutex<State>,
}

/// Money set aside for a call that is still running.
pub struct Hold {
    limits: Arc<Limits>,
    reader: String,
    listening: bool,
    most: f64,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.limits.release(&self.reader, self.listening, self.most);
    }
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    TooFast,
    ReaderDone,
    DayDone,
    ListeningDone,
}

impl Stop {
    pub fn code(&self) -> &'static str {
        match self {
            Stop::TooFast => "slow",
            Stop::ReaderDone | Stop::DayDone => "used",
            Stop::ListeningDone => "quiet",
        }
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Stop::TooFast => "That was a lot at once. Wait a minute and try again.",
            Stop::ReaderDone => "You have used today's share of live reading. The examples and pages you already opened still work.",
            Stop::DayDone => "Today's live reading is used up. The examples and saved pages still work.",
            Stop::ListeningDone => "Listening is resting for today. You can still type and use the buttons.",
        })
    }
}

impl std::error::Error for Stop {}

fn today() -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (now + INDIA_OFFSET) / DAY
}

impl Limits {
    pub fn open(file: PathBuf, cap: Option<f64>) -> Result<Self> {
        ensure!(
            cap.is_none_or(|c| c.is_finite() && c > 0.0),
            "The daily limit must be a number of rupees above zero"
        );
        let day = match std::fs::read(&file) {
            Ok(raw) => serde_json::from_slice(&raw).with_context(|| {
                format!(
                    "{} holds what was spent today and is damaged. Repair or delete it",
                    file.display()
                )
            })?,
            Err(error) if error.kind() == ErrorKind::NotFound => Day::default(),
            Err(error) => return Err(error).with_context(|| file.display().to_string()),
        };
        Ok(Self {
            usage: Usage::open(file.parent().unwrap_or(Path::new("."))),
            cap,
            file,
            state: Mutex::new(State {
                day,
                held: 0.0,
                held_listening: 0.0,
                readers: HashMap::new(),
                unsaved: false,
            }),
        })
    }

    fn save(&self, state: &mut State) {
        let new = self.file.with_extension("new");
        let saved = serde_json::to_vec(&state.day)
            .map_err(std::io::Error::from)
            .and_then(|raw| std::fs::write(&new, raw))
            .and_then(|()| std::fs::rename(new, &self.file));
        state.unsaved = saved.is_err();
        if let Err(error) = saved {
            eprintln!("The amount spent today could not be saved: {error}");
        }
    }

    pub fn pace(&self, reader: &str, kind: Kind) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.readers.len() >= MOST_READERS && !state.readers.contains_key(reader) {
            state
                .readers
                .retain(|_, r| r.spent > 0.0 || r.held > 0.0 || r.active());
            if state.readers.len() >= MOST_READERS {
                bail!(Stop::TooFast);
            }
        }
        let (most, window) = kind.allowance();
        let recent = state
            .readers
            .entry(reader.to_owned())
            .or_default()
            .recent
            .entry(kind)
            .or_default();
        while recent.front().is_some_and(|t| t.elapsed() > window) {
            recent.pop_front();
        }
        if recent.len() >= most {
            bail!(Stop::TooFast);
        }
        recent.push_back(Instant::now());
        Ok(())
    }

    #[cfg(test)]
    fn afford_on(&self, day: u64, reader: &str, listening: bool) -> Result<()> {
        self.set_aside_on(day, reader, listening, 0.0)
    }

    fn set_aside_on(&self, day: u64, reader: &str, listening: bool, most: f64) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if state.day.number != day {
            *state = State {
                day: Day {
                    number: day,
                    ..Day::default()
                },
                held: state.held,
                held_listening: state.held_listening,
                readers: HashMap::new(),
                unsaved: state.unsaved,
            };
        }
        let Some(cap) = self.cap else { return Ok(()) };
        if state.unsaved {
            self.save(&mut state);
        }
        // Without a record a restart would forget the money, so nothing more is spent.
        if state.unsaved {
            bail!(Stop::DayDone);
        }
        let over = |used: f64, share: f64| used >= share || used + most > share;
        if over(state.day.spent + state.held, cap) {
            bail!(Stop::DayDone);
        }
        let listened = state.day.listening + state.held_listening;
        if listening && over(listened, cap * LISTENING_SHARE) {
            bail!(Stop::ListeningDone);
        }
        let own = state.readers.get(reader).map_or(0.0, |r| r.spent + r.held);
        if over(own, cap * READER_SHARE) {
            bail!(Stop::ReaderDone);
        }
        state.held += most;
        if listening {
            state.held_listening += most;
        }
        state.readers.entry(reader.to_owned()).or_default().held += most;
        Ok(())
    }

    /// Sets money aside for a call, so that calls made at the same time cannot pass the limit together.
    pub fn hold(self: &Arc<Self>, reader: &str, listening: bool, most: f64) -> Result<Hold> {
        self.set_aside_on(today(), reader, listening, most)?;
        Ok(Hold {
            limits: self.clone(),
            reader: reader.to_owned(),
            listening,
            most,
        })
    }

    fn release(&self, reader: &str, listening: bool, most: f64) {
        if self.cap.is_none() {
            return;
        }
        let mut state = self.state.lock().unwrap();
        state.held = (state.held - most).max(0.0);
        if listening {
            state.held_listening = (state.held_listening - most).max(0.0);
        }
        if let Some(own) = state.readers.get_mut(reader) {
            own.held = (own.held - most).max(0.0);
        }
    }

    pub fn spend(&self, reader: &str, rupees: f64, listening: bool) {
        let mut state = self.state.lock().unwrap();
        state.day.spent += rupees;
        if listening {
            state.day.listening += rupees;
        }
        state.readers.entry(reader.to_owned()).or_default().spent += rupees;
        self.save(&mut state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped(result: Result<()>) -> Option<String> {
        result.err().map(|e| e.to_string())
    }

    fn limits(cap: Option<f64>) -> (tempfile::TempDir, Limits) {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits::open(dir.path().join("spent.json"), cap).unwrap();
        (dir, limits)
    }

    #[test]
    fn one_reader_cannot_use_the_whole_day() {
        let (_dir, limits) = limits(Some(100.0));
        limits.afford_on(5, "a", false).unwrap();
        limits.spend("a", 25.0, false);
        assert_eq!(
            stopped(limits.afford_on(5, "a", false)),
            Some(Stop::ReaderDone.to_string())
        );
        assert!(limits.afford_on(5, "b", false).is_ok());
        assert!(limits.afford_on(6, "a", false).is_ok());
    }

    #[test]
    fn calls_at_the_same_time_cannot_pass_the_limit_together() {
        let (_dir, limits) = limits(Some(100.0));
        let limits = Arc::new(limits);
        let holds: Vec<_> = (0..50)
            .filter_map(|n| limits.hold(&format!("r{n}"), false, 10.0).ok())
            .collect();
        assert_eq!(holds.len(), 10);
        drop(holds);
        let listening: Vec<_> = (0..50)
            .filter_map(|n| limits.hold(&format!("r{n}"), true, 10.0).ok())
            .collect();
        assert_eq!(listening.len(), 4);
        assert!(limits.hold("r60", false, 10.0).is_ok());
        drop(listening);
        assert!(limits.hold("r1", false, 10.0).is_ok());
    }

    #[test]
    fn a_long_scan_that_does_not_fit_is_refused_and_a_short_one_is_not() {
        let (_dir, limits) = limits(Some(20.0));
        let limits = Arc::new(limits);
        assert_eq!(
            limits.hold("a", false, 50.0).err().map(|e| e.to_string()),
            Some(Stop::DayDone.to_string())
        );
        assert_eq!(
            limits.hold("a", false, 6.0).err().map(|e| e.to_string()),
            Some(Stop::ReaderDone.to_string())
        );
        assert!(limits.hold("a", false, 0.5).is_ok());
    }

    #[test]
    fn the_day_cap_survives_a_restart() {
        let (dir, limits) = limits(Some(10.0));
        limits.afford_on(5, "a", false).unwrap();
        limits.spend("a", 10.0, false);
        let again = Limits::open(dir.path().join("spent.json"), Some(10.0)).unwrap();
        assert_eq!(
            stopped(again.afford_on(5, "b", false)),
            Some(Stop::DayDone.to_string())
        );
    }

    #[test]
    fn refuses_a_limit_that_is_none() {
        let dir = tempfile::tempdir().unwrap();
        for cap in [f64::NAN, f64::INFINITY, 0.0, -5.0] {
            assert!(Limits::open(dir.path().join("spent.json"), Some(cap)).is_err());
        }
    }

    #[test]
    fn never_forgets_what_was_spent() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("spent.json");
        std::fs::write(&file, "{\"number\": 5").unwrap();
        assert!(Limits::open(file.clone(), Some(10.0)).is_err());
        std::fs::remove_file(&file).unwrap();

        let limits = Limits::open(file.clone(), Some(100.0)).unwrap();
        limits.afford_on(5, "a", false).unwrap();
        std::fs::create_dir(file.with_extension("new")).unwrap();
        limits.spend("a", 1.0, false);
        assert!(limits.afford_on(5, "b", false).is_err());
        std::fs::remove_dir(file.with_extension("new")).unwrap();
        assert!(limits.afford_on(5, "b", false).is_ok() && file.exists());
    }

    #[test]
    fn background_talk_cannot_use_up_reading() {
        let (_dir, limits) = limits(Some(100.0));
        for reader in ["a", "b"] {
            limits.afford_on(5, reader, true).unwrap();
            limits.spend(reader, 20.0, true);
        }
        assert_eq!(
            stopped(limits.afford_on(5, "c", true)),
            Some(Stop::ListeningDone.to_string())
        );
        assert!(limits.afford_on(5, "c", false).is_ok());
    }

    #[test]
    fn no_cap_means_no_money_limit() {
        let (_dir, limits) = limits(None);
        limits.spend("a", 9000.0, true);
        assert!(limits.afford_on(5, "a", true).is_ok());
    }

    #[test]
    fn slows_down_a_flood() {
        let (_dir, limits) = limits(None);
        let passed = (0..50)
            .filter(|_| limits.pace("a", Kind::Ask).is_ok())
            .count();
        assert_eq!(passed, 30);
        assert!(limits.pace("b", Kind::Ask).is_ok() && limits.pace("a", Kind::Read).is_ok());
    }
}
