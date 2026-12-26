use crate::{store::write_whole, usage::Usage};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    hash::{BuildHasher, RandomState},
    io::ErrorKind,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const INDIA_OFFSET: u64 = 19_800;
const DAY: u64 = 86_400;
const LISTENING_SHARE: f64 = 0.4;
const READER_SHARE: f64 = 0.25;
/// Rupees for one reader in a day, unless `KITABOLO_SESSION_CREDITS` says otherwise. A Sarvam credit is a rupee.
pub const SESSION_CREDITS: f64 = 10.0;
/// A family or a school shares one address, so an address may do more than one reader.
const ADDRESS_SHARE: f64 = 0.5;
const ADDRESS_TIMES: usize = 4;
const MOST_NAMES: usize = 40_000;

/// Who is asking. The browser makes up the reader, so only the address holds back someone who
/// takes a new name for every request.
#[derive(Clone, Debug, PartialEq)]
pub struct Visitor {
    pub reader: String,
    pub address: String,
}

/// One home or one server usually has a whole /64 of IPv6 addresses.
pub fn neighbourhood(address: IpAddr) -> String {
    match address.to_canonical() {
        IpAddr::V6(six) => {
            let [a, b, c, d, ..] = six.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
        }
        four => four.to_string(),
    }
}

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
            Kind::Read => (120, minute),
            Kind::Speak => (60, minute),
            Kind::Upload => (10, 60 * minute),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Day {
    number: u64,
    spent: f64,
    listening: f64,
    /// Mixed into the names below, so that the file does not say who was here.
    #[serde(default = "salt")]
    salt: u64,
    #[serde(default)]
    shares: HashMap<String, f64>,
}

fn salt() -> u64 {
    RandomState::new().hash_one(SystemTime::now())
}

/// One reader or one address, and how many times the requests of one reader it may make.
struct Share {
    name: String,
    times: usize,
}

impl Day {
    fn new(number: u64) -> Self {
        Self {
            number,
            spent: 0.0,
            listening: 0.0,
            salt: salt(),
            shares: HashMap::new(),
        }
    }

    fn name(&self, kind: &str, text: &str) -> String {
        let hash = Sha256::digest(format!("{} {kind} {text}", self.salt));
        hash[..12].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn shares_of(&self, visitor: &Visitor) -> [Share; 2] {
        [
            Share {
                name: self.name("reader", &visitor.reader),
                times: 1,
            },
            Share {
                name: self.name("address", &visitor.address),
                times: ADDRESS_TIMES,
            },
        ]
    }
}

#[derive(Default)]
struct Now {
    recent: HashMap<Kind, VecDeque<Instant>>,
    held: f64,
}

impl Now {
    fn active(&self) -> bool {
        let mut last = self.recent.iter().filter_map(|(k, r)| Some((k, r.back()?)));
        self.held > 0.0 || last.any(|(k, t)| t.elapsed() < k.allowance().1)
    }
}

struct State {
    day: Day,
    held: f64,
    held_listening: f64,
    now: HashMap<String, Now>,
    /// The last amount is not on the disk yet.
    unsaved: bool,
}

pub struct Limits {
    pub usage: Usage,
    cap: Option<f64>,
    session: Option<f64>,
    file: PathBuf,
    state: Mutex<State>,
}

/// Money set aside for a call that is still running.
pub struct Hold {
    limits: Arc<Limits>,
    visitor: Visitor,
    /// Whether Sarvam has the request, so that it may cost money even if nobody waits for the reply.
    pub sent: bool,
    names: [String; 2],
    listening: bool,
    most: f64,
}

impl Hold {
    pub fn settle(mut self, rupees: f64) {
        self.sent = false;
        self.limits.spend(&self.visitor, rupees, self.listening);
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if self.sent {
            self.limits.spend(&self.visitor, self.most, self.listening);
        }
        self.limits.release(&self.names, self.listening, self.most);
    }
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    TooFast,
    ReaderDone,
    AddressDone,
    DayDone,
    ListeningDone,
}

impl Stop {
    pub fn code(&self) -> &'static str {
        match self {
            Stop::TooFast => "slow",
            Stop::ReaderDone => "session",
            Stop::AddressDone => "network",
            Stop::DayDone => "used",
            Stop::ListeningDone => "quiet",
        }
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Stop::TooFast => "That was a lot at once. Wait a minute and try again.",
            Stop::ReaderDone => "You have used the credits of your session for today. The pages you already opened still work.",
            Stop::AddressDone => "The people on your network have used their share for today. The pages you already opened still work.",
            Stop::DayDone => "Today's live reading is used up. The pages you already opened still work.",
            Stop::ListeningDone => "Listening is resting for today. You can still type.",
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
            Err(error) if error.kind() == ErrorKind::NotFound => Day::new(0),
            Err(error) => return Err(error).with_context(|| file.display().to_string()),
        };
        Ok(Self {
            usage: Usage::open(file.parent().unwrap_or(Path::new("."))),
            session: cap.map(|c| c * READER_SHARE),
            cap,
            file,
            state: Mutex::new(State {
                day,
                held: 0.0,
                held_listening: 0.0,
                now: HashMap::new(),
                unsaved: false,
            }),
        })
    }

    /// Never more than the part of the daily limit that one reader may use.
    pub fn with_session(mut self, credits: f64) -> Result<Self> {
        ensure!(
            credits.is_finite() && credits > 0.0,
            "The credits of a session must be a number above zero"
        );
        let part = self.cap.map_or(f64::MAX, |c| c * READER_SHARE);
        self.session = Some(credits.min(part));
        Ok(self)
    }

    fn limited(&self) -> bool {
        self.cap.is_some() || self.session.is_some()
    }

    /// What this reader has spent today, and the most they may.
    pub fn session(&self, visitor: &Visitor) -> (f64, Option<f64>) {
        let state = self.state.lock().unwrap();
        let [reader, _] = state.day.shares_of(visitor);
        let spent = state.day.shares.get(&reader.name).copied();
        let spent = spent.filter(|_| state.day.number == today());
        (spent.unwrap_or(0.0), self.session)
    }

    fn save(&self, state: &mut State) {
        let saved = serde_json::to_vec(&state.day)
            .map_err(std::io::Error::from)
            .and_then(|raw| write_whole(&self.file, &raw));
        state.unsaved = saved.is_err();
        if let Err(error) = saved {
            eprintln!("The amount spent today could not be saved: {error}");
        }
    }

    pub fn pace(&self, visitor: &Visitor, kind: Kind) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let State { day, now, .. } = &mut *state;
        if now.len() >= MOST_NAMES {
            now.retain(|_, n| n.active());
        }
        let (most, window) = kind.allowance();
        let shares = day.shares_of(visitor);
        let new = |full: bool, known: &dyn Fn(&str) -> bool| {
            full && shares.iter().any(|s| !known(&s.name))
        };
        if new(now.len() >= MOST_NAMES, &|n| now.contains_key(n))
            || new(day.shares.len() >= MOST_NAMES, &|n| {
                day.shares.contains_key(n)
            })
        {
            bail!(Stop::TooFast);
        }
        for share in &shares {
            let own = now.entry(share.name.clone()).or_default();
            let recent = own.recent.entry(kind).or_default();
            while recent.front().is_some_and(|t| t.elapsed() > window) {
                recent.pop_front();
            }
            if recent.len() >= most * share.times {
                bail!(Stop::TooFast);
            }
        }
        for share in shares {
            let own = now.entry(share.name).or_default();
            let recent = own.recent.entry(kind).or_default();
            recent.push_back(Instant::now());
        }
        Ok(())
    }

    fn set_aside_on(
        &self,
        number: u64,
        visitor: &Visitor,
        listening: bool,
        most: f64,
    ) -> Result<[String; 2]> {
        let mut state = self.state.lock().unwrap();
        if state.day.number != number {
            state.day = Day::new(number);
            state.now.clear();
        }
        let shares = state.day.shares_of(visitor);
        if !self.limited() {
            return Ok(shares.map(|s| s.name));
        }
        let cap = self.cap.unwrap_or(f64::INFINITY);
        let most_each = [
            (self.session.unwrap_or(f64::INFINITY), Stop::ReaderDone),
            (cap * ADDRESS_SHARE, Stop::AddressDone),
        ];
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
        for (Share { name, .. }, (share, stop)) in shares.iter().zip(most_each) {
            let spent = state.day.shares.get(name).copied().unwrap_or(0.0);
            let held = state.now.get(name).map_or(0.0, |n| n.held);
            if over(spent + held, share) {
                bail!(stop);
            }
        }
        state.held += most;
        if listening {
            state.held_listening += most;
        }
        let names = shares.map(|s| s.name);
        for name in &names {
            state.now.entry(name.clone()).or_default().held += most;
        }
        Ok(names)
    }

    /// Sets money aside for a call, so that calls made at the same time cannot pass the limit together.
    pub fn hold(self: &Arc<Self>, visitor: &Visitor, listening: bool, most: f64) -> Result<Hold> {
        Ok(Hold {
            names: self.set_aside_on(today(), visitor, listening, most)?,
            limits: self.clone(),
            visitor: visitor.clone(),
            sent: false,
            listening,
            most,
        })
    }

    fn release(&self, names: &[String], listening: bool, most: f64) {
        if !self.limited() {
            return;
        }
        let mut state = self.state.lock().unwrap();
        state.held = (state.held - most).max(0.0);
        if listening {
            state.held_listening = (state.held_listening - most).max(0.0);
        }
        for name in names {
            if let Some(own) = state.now.get_mut(name) {
                own.held = (own.held - most).max(0.0);
            }
        }
    }

    pub fn spend(&self, visitor: &Visitor, rupees: f64, listening: bool) {
        let mut state = self.state.lock().unwrap();
        state.day.spent += rupees;
        if listening {
            state.day.listening += rupees;
        }
        for share in state.day.shares_of(visitor) {
            *state.day.shares.entry(share.name).or_default() += rupees;
        }
        self.save(&mut state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped(result: Result<()>) -> Option<String> {
        result.err().map(|e| e.to_string())
    }

    /// A reader at an address of their own.
    fn at_home(reader: &str) -> Visitor {
        from(reader, &format!("home of {reader}"))
    }

    fn from(reader: &str, address: &str) -> Visitor {
        Visitor {
            reader: reader.to_owned(),
            address: address.to_owned(),
        }
    }

    fn afford(limits: &Limits, day: u64, who: &Visitor, listening: bool) -> Result<()> {
        limits.set_aside_on(day, who, listening, 0.0).map(drop)
    }

    fn limits(cap: Option<f64>) -> (tempfile::TempDir, Limits) {
        let dir = tempfile::tempdir().unwrap();
        let limits = Limits::open(dir.path().join("spent.json"), cap).unwrap();
        (dir, limits)
    }

    #[test]
    fn one_reader_cannot_use_the_whole_day() {
        let (_dir, limits) = limits(Some(100.0));
        afford(&limits, 5, &at_home("a"), false).unwrap();
        limits.spend(&at_home("a"), 25.0, false);
        assert_eq!(
            stopped(afford(&limits, 5, &at_home("a"), false)),
            Some(Stop::ReaderDone.to_string())
        );
        assert!(afford(&limits, 5, &at_home("b"), false).is_ok());
        assert!(afford(&limits, 6, &at_home("a"), false).is_ok());
    }

    #[test]
    fn calls_at_the_same_time_cannot_pass_the_limit_together() {
        let (_dir, limits) = limits(Some(100.0));
        let limits = Arc::new(limits);
        let holds: Vec<_> = (0..50)
            .filter_map(|n| limits.hold(&at_home(&format!("r{n}")), false, 10.0).ok())
            .collect();
        assert_eq!(holds.len(), 10);
        drop(holds);
        let listening: Vec<_> = (0..50)
            .filter_map(|n| limits.hold(&at_home(&format!("r{n}")), true, 10.0).ok())
            .collect();
        assert_eq!(listening.len(), 4);
        assert!(limits.hold(&at_home("r60"), false, 10.0).is_ok());
        drop(listening);
        assert!(limits.hold(&at_home("r1"), false, 10.0).is_ok());
    }

    #[test]
    fn a_long_scan_that_does_not_fit_is_refused_and_a_short_one_is_not() {
        let (_dir, limits) = limits(Some(20.0));
        let limits = Arc::new(limits);
        assert_eq!(
            limits
                .hold(&at_home("a"), false, 50.0)
                .err()
                .map(|e| e.to_string()),
            Some(Stop::DayDone.to_string())
        );
        assert_eq!(
            limits
                .hold(&at_home("a"), false, 6.0)
                .err()
                .map(|e| e.to_string()),
            Some(Stop::ReaderDone.to_string())
        );
        assert!(limits.hold(&at_home("a"), false, 0.5).is_ok());
    }

    #[test]
    fn the_day_cap_survives_a_restart() {
        let (dir, limits) = limits(Some(10.0));
        afford(&limits, 5, &at_home("a"), false).unwrap();
        limits.spend(&at_home("a"), 10.0, false);
        let again = Limits::open(dir.path().join("spent.json"), Some(10.0)).unwrap();
        assert_eq!(
            stopped(afford(&again, 5, &at_home("b"), false)),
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
        afford(&limits, 5, &at_home("a"), false).unwrap();
        std::fs::create_dir(file.with_extension("new")).unwrap();
        limits.spend(&at_home("a"), 1.0, false);
        assert!(afford(&limits, 5, &at_home("b"), false).is_err());
        std::fs::remove_dir(file.with_extension("new")).unwrap();
        assert!(afford(&limits, 5, &at_home("b"), false).is_ok() && file.exists());
    }

    #[test]
    fn background_talk_cannot_use_up_reading() {
        let (_dir, limits) = limits(Some(100.0));
        for reader in ["a", "b"] {
            afford(&limits, 5, &at_home(reader), true).unwrap();
            limits.spend(&at_home(reader), 20.0, true);
        }
        assert_eq!(
            stopped(afford(&limits, 5, &at_home("c"), true)),
            Some(Stop::ListeningDone.to_string())
        );
        assert!(afford(&limits, 5, &at_home("c"), false).is_ok());
    }

    #[test]
    fn no_cap_means_no_money_limit() {
        let (_dir, limits) = limits(None);
        limits.spend(&at_home("a"), 9000.0, true);
        assert!(afford(&limits, 5, &at_home("a"), true).is_ok());
    }

    #[test]
    fn a_session_has_its_own_credits() {
        let day = today();
        for cap in [None, Some(100.0)] {
            let (_dir, limits) = limits(cap);
            let limits = limits.with_session(10.0).unwrap();
            afford(&limits, day, &at_home("a"), false).unwrap();
            limits.spend(&at_home("a"), 4.0, false);
            assert_eq!(limits.session(&at_home("a")), (4.0, Some(10.0)));
            assert!(limits.set_aside_on(day, &at_home("a"), false, 6.5).is_err());
            limits.spend(&at_home("a"), 6.0, false);
            assert_eq!(
                stopped(afford(&limits, day, &at_home("a"), false)),
                Some(Stop::ReaderDone.to_string())
            );
            assert!(afford(&limits, day, &at_home("b"), false).is_ok());
            assert_eq!(limits.session(&at_home("b")), (0.0, Some(10.0)));
        }
        let small = limits(Some(20.0)).1.with_session(10.0).unwrap();
        assert_eq!(small.session(&at_home("a")).1, Some(5.0));
        assert!(limits(None).1.with_session(f64::NAN).is_err());
        assert_eq!(limits(None).1.session(&at_home("a")), (0.0, None));
    }

    #[test]
    fn slows_down_a_flood() {
        let (_dir, limits) = limits(None);
        let passed = (0..50)
            .filter(|_| limits.pace(&at_home("a"), Kind::Ask).is_ok())
            .count();
        assert_eq!(passed, 30);
        assert!(
            limits.pace(&at_home("b"), Kind::Ask).is_ok()
                && limits.pace(&at_home("a"), Kind::Read).is_ok()
        );
    }

    #[test]
    fn new_names_from_one_address_do_not_help() {
        let (dir, limits) = limits(Some(100.0));
        let passed = (0..500)
            .filter(|n| limits.pace(&from(&format!("r{n}"), "x"), Kind::Ask).is_ok())
            .count();
        assert_eq!(passed, 120);
        assert!(limits.pace(&from("r1", "y"), Kind::Ask).is_ok());

        for reader in ["a", "b"] {
            afford(&limits, 5, &from(reader, "x"), false).unwrap();
            limits.spend(&from(reader, "x"), 25.0, false);
        }
        let again = Limits::open(dir.path().join("spent.json"), Some(100.0)).unwrap();
        for limits in [&limits, &again] {
            let why = |reader, address| {
                let visitor = from(reader, address);
                stopped(afford(limits, 5, &visitor, false))
            };
            assert_eq!(why("c", "x"), Some(Stop::AddressDone.to_string()));
            assert_eq!(why("a", "y"), Some(Stop::ReaderDone.to_string()));
            assert!(afford(limits, 5, &from("c", "y"), false).is_ok());
        }
    }

    #[test]
    fn a_call_nobody_waited_for_is_still_paid() {
        let (_dir, limits) = limits(Some(100.0));
        let limits = Arc::new(limits);
        let spent = || limits.state.lock().unwrap().day.spent;
        drop(limits.hold(&at_home("a"), false, 2.0).unwrap());
        assert_eq!(spent(), 0.0);
        let mut left = limits.hold(&at_home("a"), false, 2.0).unwrap();
        left.sent = true;
        drop(left);
        assert_eq!(spent(), 2.0);
        let mut done = limits.hold(&at_home("a"), false, 2.0).unwrap();
        done.sent = true;
        done.settle(0.5);
        assert_eq!(spent(), 2.5);
        assert_eq!(limits.state.lock().unwrap().held, 0.0);
    }

    #[test]
    fn a_refused_request_counts_for_nobody() {
        let (_dir, limits) = limits(None);
        for _ in 0..500 {
            _ = limits.pace(&from("a", "x"), Kind::Ask);
        }
        assert!(limits.pace(&from("b", "x"), Kind::Ask).is_ok());
    }

    #[test]
    fn the_file_does_not_say_who_was_here() {
        let (dir, limits) = limits(Some(100.0));
        let file = dir.path().join("spent.json");
        std::fs::write(&file, r#"{"number":5,"spent":1.5,"listening":0.5}"#).unwrap();
        let old = Limits::open(file.clone(), Some(100.0)).unwrap();
        assert_eq!(old.state.lock().unwrap().day.spent, 1.5);
        limits.spend(&from("0123456789abcdef", "203.0.113.7"), 1.0, false);
        let raw = std::fs::read_to_string(file).unwrap();
        assert!(!raw.contains("0123456789abcdef") && !raw.contains("203.0.113.7"));
    }

    #[test]
    fn a_whole_home_counts_as_one_address() {
        let near = |a: &str| neighbourhood(a.parse().unwrap());
        assert_eq!(near("2001:db8:1:2::1"), near("2001:db8:1:2:ffff::9"));
        assert_ne!(near("2001:db8:1:2::1"), near("2001:db8:1:3::1"));
        assert_eq!(near("::ffff:203.0.113.7"), near("203.0.113.7"));
        assert_ne!(near("203.0.113.7"), near("203.0.113.8"));
    }
}
