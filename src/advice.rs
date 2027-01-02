//! What an agent cannot see from its own command: how long it usually takes, whether it
//! still does anything, why it ended, and how much of this computer it may use.
use crate::{
    agents,
    jobs::{self, Table},
    os,
};
use std::{
    sync::{
        atomic::{AtomicI32, AtomicU64, Ordering::Relaxed},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const GB: u64 = 1 << 30;
/// Less than this share of one core counts as doing nothing.
const IDLE: f64 = 0.01;
/// Commands that are this quick need no advice about time.
pub const LONG: u64 = 120;

/// "about 4 minutes"
pub fn about(seconds: u64) -> String {
    match seconds {
        0..=1 => "a moment".into(),
        2..=90 => format!("about {seconds} seconds"),
        91..=5400 => format!("about {} minutes", (seconds + 30) / 60),
        _ => format!("about {:.1} hours", seconds as f64 / 3600.0),
    }
}

/// The most that Claude Code allows a command in the foreground, in minutes.
const MOST: u64 = 10;

/// A limit in whole minutes that leaves room for a slow day. None: better in the background.
pub fn limit(usual: u64) -> Option<u64> {
    Some((usual * 2).div_ceil(60).max(1)).filter(|minutes| *minutes <= MOST)
}

/// What to do about a command that takes this long.
pub fn how_to_start(usual: u64) -> String {
    match limit(usual) {
        Some(minutes) => format!("with a time limit of {minutes} minutes"),
        None => "in the background".into(),
    }
}

/// How to tell this command how many things it may do at once.
fn workers_option(name: &str, n: usize) -> Option<String> {
    let has = |word: &str| name.split(' ').any(|w| w == word);
    Some(match name.split(' ').next()? {
        "cargo" => format!("CARGO_BUILD_JOBS={n}"),
        "make" | "gmake" | "ninja" => format!("-j{n}"),
        "go" => format!("-p {n}"),
        "xcodebuild" => format!("-jobs {n}"),
        "swift" => format!("--jobs {n}"),
        _ if has("jest") || has("vitest") => format!("--maxWorkers={n}"),
        _ => return None,
    })
}

/// "3, with: CARGO_BUILD_JOBS=3"
pub fn workers_text(name: Option<&str>, n: usize) -> String {
    match name.and_then(|name| workers_option(name, n)) {
        Some(option) => format!("{n}, with: {option}"),
        None => n.to_string(),
    }
}

/// A rule of thumb: 1 GB of free memory for each, and the cores that nobody uses. `reserve`
/// is the percentage of memory that has to stay free.
pub fn workers(ram: u64, free_pct: i32, reserve: i32, cores: usize, cpu_pct: u32, strained: bool) -> usize {
    let room = ram * (free_pct - reserve).max(0) as u64 / 100;
    let free = (cores * 100usize.saturating_sub(cpu_pct as usize) / 100).max(cores / 4);
    let most = if strained { cores / 2 } else { cores };
    ((room / GB) as usize).min(free).min(most).max(1)
}

/// One agent process that has grown far beyond the usual, without what it started.
pub struct Big {
    pub id: os::Id,
    pub name: String,
    pub mem: u64,
    /// How to get the memory back without losing the conversation.
    pub how: &'static str,
}

/// From this much memory, one agent process is not normal any more.
fn too_big(ram: u64) -> u64 {
    if let Some(mb) = std::env::var("AHENO_TEST_BIG").ok().and_then(|s| s.parse::<u64>().ok()) {
        return mb << 20;
    }
    (ram / 6).max(3 * GB)
}

pub fn big_agents(table: &Table) -> Vec<Big> {
    // Asking what an agent is called takes longer than looking at its size.
    if !table.values().any(|p| jobs::is_agent(p) && p.mem >= too_big(os::ram())) {
        return vec![];
    }
    let big = agents::find(table).into_iter().filter_map(|a| {
        let p = table.get(&a.id.pid).filter(|p| p.mem >= too_big(os::ram()))?;
        let how = reopen(&p.name, a.app.ends_with(" app"));
        Some(Big { id: a.id, name: a.app, mem: p.mem, how })
    });
    let mut big: Vec<_> = big.collect();
    big.sort_by_key(|b| std::cmp::Reverse(b.mem));
    big
}

fn reopen(agent: &str, in_app: bool) -> &'static str {
    match agent {
        _ if in_app => "When nothing is running in it, quit that app and open it again",
        "claude" => "When it is done, end that session and continue it with: claude --continue",
        "codex" => "When it is done, end that session and continue it with: codex resume --last",
        _ => "When it is done, close it and open it again",
    }
}

/// CPU time of a job with everything below it, its memory, and whether it is stopped.
pub fn measure(root: i32, table: &Table) -> (u64, u64, bool) {
    let kids = jobs::children(table);
    let all: Vec<_> = jobs::tree(root, &kids).into_iter().filter_map(|pid| table.get(&pid)).collect();
    (all.iter().map(|p| p.cpu_ns).sum(), all.iter().map(|p| p.mem).sum(), all.iter().any(|p| p.stopped))
}

/// For how long a job has done nothing.
struct Quiet {
    cpu: u64,
    looked: Instant,
    since: Instant,
    /// Said once, and then again each time it took twice as long.
    next: Duration,
    first: Duration,
}

impl Quiet {
    fn new(first: Duration, now: Instant) -> Self {
        Self { cpu: 0, looked: now, since: now, next: first, first }
    }
    /// Returns how long it has been quiet, when it is time to say so.
    fn see(&mut self, cpu: u64, stopped: bool, now: Instant) -> Option<Duration> {
        // It can also fall, when a part of the job has ended.
        let worked = cpu.abs_diff(self.cpu) as f64 > IDLE * now.duration_since(self.looked).as_nanos() as f64;
        (self.cpu, self.looked) = (cpu, now);
        if worked || stopped {
            (self.since, self.next) = (now, self.first);
            return None;
        }
        let quiet = now.duration_since(self.since);
        (quiet >= self.next).then(|| {
            self.next = quiet * 2;
            quiet
        })
    }
}

/// Programs that Linux ended so far because memory was full. Everybody may read it.
fn ended_for_memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/vmstat").ok()?;
    text.lines().find_map(|l| l.strip_prefix("oom_kill ")?.trim().parse().ok())
}

/// Looks after one command of `aheno run` while it runs.
pub struct Watch {
    name: Option<String>,
    folder: std::path::PathBuf,
    started: Instant,
    ended_before: Option<u64>,
    seen: Arc<Seen>,
}

struct Seen {
    least_free: AtomicI32,
    most_mem: AtomicU64,
}

impl Watch {
    pub fn start(cmd: &[String], pid: i32) -> Self {
        let here = std::env::current_dir().unwrap_or_default();
        let name = crate::balance::heavy_words(cmd);
        let folder = crate::balance::project(cmd, here.canonicalize().unwrap_or(here));
        if let Some((name, usual)) = name.as_ref().and_then(|n| Some((n, crate::sizes::takes(n, &folder)?))) {
            if usual >= LONG {
                eprintln!("aheno: `{name}` usually takes {} here", about(usual));
            }
        }
        let seen = Arc::new(Seen { least_free: AtomicI32::new(100), most_mem: AtomicU64::new(0) });
        let (watched, what) = (seen.clone(), name.clone());
        let limit = std::env::var("AHENO_TEST_STUCK").ok().and_then(|s| s.parse().ok()).unwrap_or(600_000);
        let limit = Duration::from_millis(limit);
        thread::spawn(move || {
            let mut quiet = Quiet::new(limit, Instant::now());
            let mut n = 0u64;
            loop {
                watched.least_free.fetch_min(os::vitals().free_pct, Relaxed);
                // The whole list of processes is more work, so look less often.
                if n % 10 == 0 {
                    let (cpu, mem, stopped) = measure(pid, &os::processes());
                    watched.most_mem.fetch_max(mem, Relaxed);
                    // A command we do not know may be a server, and those are quiet.
                    if let (Some(name), Some(time)) = (&what, quiet.see(cpu, stopped, Instant::now())) {
                        eprintln!("aheno: `{name}` has done nothing for {}. It may wait for an answer, a lock or the network. Look at it before you wait longer.", about(time.as_secs()));
                    }
                }
                n += 1;
                thread::sleep((limit / 20).min(Duration::from_secs(1)));
            }
        });
        Self { name, folder, started: Instant::now(), ended_before: ended_for_memory(), seen }
    }

    /// `code`: the exit code as a shell shows it, so 137 for a program that was ended by force.
    pub fn done(self, code: i32, guarded: bool) {
        let most = self.seen.most_mem.load(Relaxed);
        if let (Some(name), false, 0) = (&self.name, guarded, code) {
            // The guard measures every job. Without it, we do.
            let _ = crate::sizes::ran(name, &self.folder, most, self.started.elapsed().as_secs());
        }
        let ended = ended_for_memory().zip(self.ended_before).is_some_and(|(now, before)| now > before);
        let least = self.seen.least_free.load(Relaxed);
        if let Some(why) = why(code, ended, least, os::vitals().disk_mb) {
            let fewer =
                self.name.as_deref().and_then(|n| workers_option(n, 2)).map_or(String::new(), |o| format!(", such as {o}"));
            match why {
                Why::Memory(why) => {
                    eprintln!("aheno: {why} Start it again with fewer workers{fewer}, when `aheno check` says go.")
                }
                Why::Storage(why) => eprintln!("aheno: {why}"),
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Why {
    Memory(String),
    Storage(String),
}

/// Only what we have a reason to believe. Most commands just fail, and say why themselves.
fn why(code: i32, ended_for_memory: bool, least_free: i32, disk_mb: u64) -> Option<Why> {
    match code {
        0 => None,
        _ if ended_for_memory => {
            Some(Why::Memory("the memory was full while this ran, and Linux ended a program to make room.".into()))
        }
        137 if least_free <= 10 => Some(Why::Memory(format!(
            "this was ended by force while only {least_free}% of the memory was free, so that is probably why."
        ))),
        _ if disk_mb < 1024 => {
            Some(Why::Storage(format!("only {disk_mb} MB of storage is left, which may be why this failed. Free some first.")))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_a_person_says_them() {
        assert_eq!(
            (about(45), about(240), about(9000)),
            ("about 45 seconds".into(), "about 4 minutes".into(), "about 2.5 hours".into())
        );
        assert_eq!((limit(20), limit(240), limit(372)), (Some(1), Some(8), None));
    }
    #[test]
    fn workers_fit_the_memory_and_the_free_cores() {
        let ask = |ram_gb: u64, free, cpu, strained| workers(ram_gb * GB, free, 15, 8, cpu, strained);
        assert_eq!(ask(64, 80, 0, false), 8, "never more than there are cores");
        assert_eq!(ask(8, 65, 0, false), 4, "4 GB of 8 to spend");
        assert_eq!(ask(64, 80, 50, false), 4, "half of the cores are busy");
        assert_eq!(ask(64, 80, 100, false), 2, "a busy computer shares");
        assert_eq!(ask(64, 80, 0, true), 4);
        assert_eq!(ask(8, 10, 0, false), 1, "at least one");
        assert_eq!(workers_text(Some("cargo test"), 3), "3, with: CARGO_BUILD_JOBS=3");
        assert_eq!(workers_text(Some("npx jest"), 2), "2, with: --maxWorkers=2");
        assert_eq!((workers_text(Some("train.py"), 2), workers_text(None, 2)), ("2".into(), "2".into()));
    }
    #[test]
    fn says_how_to_get_the_memory_back() {
        assert!(reopen("claude", false).contains("claude --continue") && reopen("codex", false).contains("codex resume"));
        assert!(!reopen("claude", true).contains("--continue"), "the app has no such command");
    }
    #[test]
    fn silence_is_told_once_and_then_more_rarely() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut q = Quiet::new(Duration::from_secs(600), t);
        assert_eq!(q.see(5_000_000_000, false, at(10)), None);
        assert_eq!(q.see(5_000_000_000, false, at(600)), None);
        assert_eq!(q.see(5_000_000_000, false, at(611)), Some(Duration::from_secs(601)));
        assert_eq!(q.see(5_000_000_000, false, at(900)), None, "not again so soon");
        assert!(q.see(5_000_000_000, false, at(1300)).is_some());
        assert_eq!(q.see(9_000_000_000, false, at(1310)), None, "it works again");
        assert_eq!(q.see(9_000_000_000, false, at(1800)), None);
        assert_eq!(q.see(1_000_000, false, at(1810)), None, "a part of it has ended");
        assert_eq!(q.see(1_000_000, true, at(9000)), None, "a pause is not its fault");
    }
    #[test]
    fn says_why_only_with_a_reason() {
        let memory = |w: Option<Why>| matches!(w, Some(Why::Memory(_)));
        assert_eq!(why(0, true, 1, 0), None, "it worked");
        assert_eq!(why(1, false, 3, 50_000), None, "tests that fail are not about memory");
        assert_eq!(why(137, false, 40, 50_000), None, "somebody ended it");
        assert!(memory(why(137, false, 6, 50_000)) && memory(why(2, true, 60, 50_000)));
        assert!(matches!(why(1, false, 60, 300), Some(Why::Storage(_))));
    }
}
