//! What the rest of the program asks the system. `mac.rs` and `linux.rs` answer; what is the
//! same on both, and the made-up readings of the tests, is here.
use crate::policy::Vitals;
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::CString,
    mem, ptr,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
use crate::linux as system;
#[cfg(target_os = "macos")]
use crate::mac as system;
pub use system::{
    about, core_ticks, fast_cores, folder, front_app, graphics, has_cool_cores, id_of, is_stopped, now, open_files, pause_below,
    processes, ram, services, set_slow, squeezed, swapped, wall, CORES, FAST,
};

/// Where this program is. After an update Linux says that the old file is gone, but we want the new one.
pub fn program() -> std::io::Result<std::path::PathBuf> {
    let path = std::env::current_exe()?;
    Ok(path.to_str().and_then(|p| p.strip_suffix(" (deleted)")).map(Into::into).unwrap_or(path))
}

/// Identifies a process safely. Systems reuse pids, so a pid alone is not enough
/// to be sure we signal the process we meant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id {
    pub pid: i32,
    pub start: u64,
}

#[derive(Clone, Debug)]
pub struct Proc {
    pub id: Id,
    pub ppid: i32,
    pub uid: u32,
    pub name: String,
    pub stopped: bool,
    /// Slowed from outside, by us or a tool like us. `taskpolicy -b` is different.
    pub slowed: bool,
    /// Belongs to a terminal window, so a person may be looking at it.
    pub tty: bool,
    /// Physical footprint in bytes, the number Activity Monitor shows.
    pub mem: u64,
    /// How much of it was compressed or moved to the disk, and has to come back.
    pub away: u64,
    /// Total CPU time used so far, in nanoseconds, with that of children that have ended.
    pub cpu_ns: u64,
    /// The same without those children.
    pub own_ns: u64,
}

/// What a program is and where it lives hardly ever changes, so the guard asks once in a while.
struct Known {
    start: u64,
    name: String,
    since: Instant,
    path: Option<String>,
    args: Option<Vec<String>>,
    by_agent: Option<bool>,
    usage: (u64, u64, u64, u64),
    /// It hardly ran, so for this many looks its numbers are the same.
    resting: u8,
}

thread_local! {
    /// Only the guard uses this. None: always ask.
    static KNOWN: RefCell<Option<HashMap<i32, Known>>> = const { RefCell::new(None) };
}

/// From now on, `path` and `args` may be up to 30 seconds old.
pub fn remember() {
    KNOWN.with(|k| *k.borrow_mut() = Some(HashMap::new()));
}

/// Forgets what may have changed. A program that just started may still turn into another one.
pub fn refresh(all: &HashMap<i32, Proc>) {
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        let Some(k) = k.as_mut() else { return };
        let same = |pid: &i32, was: &Known| all.get(pid).is_some_and(|p| p.id.start == was.start && p.name == was.name);
        k.retain(|pid, was| was.since.elapsed() < Duration::from_secs(30) && same(pid, was));
        let now = now();
        for p in all.values().filter(|p| now.saturating_sub(p.id.start) > 5_000_000) {
            k.entry(p.id.pid).or_insert_with(|| Known {
                start: p.id.start,
                name: p.name.clone(),
                since: Instant::now(),
                path: None,
                args: None,
                by_agent: None,
                usage: (p.mem, p.away, p.cpu_ns, p.own_ns),
                resting: 0,
            });
        }
    });
}

fn known<T: Clone>(pid: i32, which: fn(&mut Known) -> &mut Option<T>, ask: fn(i32) -> T) -> T {
    KNOWN.with(|k| match k.borrow_mut().as_mut().and_then(|k| k.get_mut(&pid)) {
        Some(was) => which(was).get_or_insert_with(|| ask(pid)).clone(),
        None => ask(pid),
    })
}

/// Most programs do nothing most of the time, and then their numbers do not change.
pub fn usage_of(pid: i32, start: u64) -> (u64, u64, u64, u64) {
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        let Some(was) = k.as_mut().and_then(|k| k.get_mut(&pid)).filter(|was| was.start == start) else {
            return system::usage(pid);
        };
        if was.resting > 0 {
            was.resting -= 1;
            return was.usage;
        }
        let new = system::usage(pid);
        // Less than a millisecond of work since we last asked.
        was.resting = if new.2.saturating_sub(was.usage.2) < 1_000_000 { 3 } else { 0 };
        was.usage = new;
        new
    })
}

/// `AHENO_TEST_VITALS` points to a file holding "level free_pct swap_mb thermal", and maybe the CPU, the free disk in MB and how busy the fast cores are.
/// The tests use it to rehearse an emergency without causing one.
pub fn vitals() -> Vitals {
    if let Ok(path) = std::env::var("AHENO_TEST_VITALS") {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let n: Vec<u64> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if let [level, free, swap, heat, ..] = n[..] {
            return Vitals {
                level: level as i32,
                free_pct: free as i32,
                swap_used: swap << 20,
                thermal: heat,
                disk_mb: n.get(5).copied().unwrap_or(99_999),
            };
        }
    }
    system::vitals()
}

fn faked(field: usize) -> Option<Option<u64>> {
    let text = std::fs::read_to_string(std::env::var_os("AHENO_TEST_VITALS")?).unwrap_or_default();
    Some(text.split_whitespace().nth(field).and_then(|n| n.parse().ok()))
}

/// In tests: how busy each job keeps the graphics chip.
pub fn fake_graphics() -> Option<u64> {
    faked(9).map(|n| n.unwrap_or(0))
}

/// In tests: MB per second of that.
pub fn fake_squeezing() -> Option<u64> {
    faked(10).map(|n| n.unwrap_or(0))
}

/// MB per second moved, from two readings. Tests write it into their file.
pub fn swap_speed(before: u64, after: u64, time: std::time::Duration) -> u64 {
    match faked(7) {
        Some(fake) => fake.unwrap_or(0),
        None => (after.saturating_sub(before) as f64 / time.as_secs_f64().max(0.001) / 1e6) as u64,
    }
}

/// Seconds since a person last typed, or also moved the mouse where the system tells us. It says when, not what.
pub fn untouched() -> f64 {
    match faked(8) {
        Some(fake) => fake.map_or(f64::MAX, |n| n as f64),
        None => system::untouched(),
    }
}

/// CPU time of the whole computer since it started: user, system, idle, nice.
/// Added up from the cores, because macOS repeats an old total when asked
/// often, which would look like 0%.
pub fn cpu_ticks() -> [u32; 4] {
    core_ticks().iter().fold([0; 4], |sum, core| std::array::from_fn(|i| u32::wrapping_add(sum[i], core[i])))
}

/// Percent of the fast cores, between two readings. `system::fast` picks those.
pub fn fast_percent(before: &[[u32; 4]], after: &[[u32; 4]]) -> u32 {
    if let Some(fake) = faked(6) {
        return fake.unwrap_or(0) as u32;
    }
    let sum = |all: &[[u32; 4]]| {
        let fast = all.iter().enumerate().filter(|(n, _)| system::is_fast(*n, after.len()));
        fast.fold([0u32; 4], |s, (_, core)| std::array::from_fn(|i| s[i].wrapping_add(core[i])))
    };
    share(sum(before), sum(after))
}

/// Percent of all cores together, between two readings.
pub fn cpu_percent(before: [u32; 4], after: [u32; 4]) -> u32 {
    let file = std::env::var("AHENO_TEST_VITALS").ok().and_then(|p| std::fs::read_to_string(p).ok());
    let fake = file.and_then(|t| t.split_whitespace().nth(4).map(String::from)).or_else(|| std::env::var("AHENO_TEST_CPU").ok());
    if let Some(fake) = fake.and_then(|s| s.parse().ok()) {
        return fake;
    }
    share(before, after)
}

pub fn share(before: [u32; 4], after: [u32; 4]) -> u32 {
    let d: Vec<u64> = (0..4).map(|i| after[i].wrapping_sub(before[i]) as u64).collect();
    let all: u64 = d.iter().sum();
    ((all - d[2]) * 100 / all.max(1)) as u32
}

/// Such as `2026-12-26T04:05:00`, from microseconds.
pub fn utc(at: u64) -> String {
    unsafe {
        let at = (at / 1_000_000) as _;
        let mut tm = mem::zeroed();
        libc::gmtime_r(&at, &mut tm);
        let mut buf = [0 as libc::c_char; 32];
        libc::strftime(buf.as_mut_ptr(), buf.len(), c"%Y-%m-%dT%H:%M:%S".as_ptr(), &tm);
        text(&buf)
    }
}

/// The log records local wall time without an offset. Let the system choose daylight saving time.
pub fn log_time(stamp: &str) -> Option<i64> {
    if stamp.len() != 19 {
        return None;
    }
    let stamp = CString::new(stamp).ok()?;
    unsafe {
        let mut tm: libc::tm = mem::zeroed();
        tm.tm_isdst = -1;
        let format = c"%Y-%m-%d %H:%M:%S";
        let end = libc::strptime(stamp.as_ptr(), format.as_ptr(), &mut tm);
        if end.is_null() || *end != 0 {
            return None;
        }
        let seconds = libc::mktime(&mut tm);
        // mktime normalizes impossible dates such as February 31.
        let mut check = [0 as libc::c_char; 32];
        libc::strftime(check.as_mut_ptr(), check.len(), format.as_ptr(), &tm);
        (text(&check).as_bytes() == stamp.as_bytes()).then_some(seconds)
    }
}

/// Local time, for the history file.
pub fn clock() -> String {
    unsafe {
        let now = libc::time(ptr::null_mut());
        let mut tm = mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        let mut buf = [0 as libc::c_char; 32];
        libc::strftime(buf.as_mut_ptr(), buf.len(), c"%Y-%m-%d %H:%M:%S".as_ptr(), &tm);
        text(&buf)
    }
}

pub fn text(raw: &[libc::c_char]) -> String {
    let raw = unsafe { std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), raw.len()) };
    String::from_utf8_lossy(raw.split(|c| *c == 0).next().unwrap_or_default()).into_owned()
}

/// Forgets helpers that have ended, such as the safety net of the guard before an update.
pub fn reap() {
    while unsafe { libc::waitpid(-1, ptr::null_mut(), libc::WNOHANG) } > 0 {}
}

/// Command line of a process. Empty if the system will not tell us.
pub fn args(pid: i32) -> Vec<String> {
    known(pid, |k| &mut k.args, ask_args)
}

fn ask_args(pid: i32) -> Vec<String> {
    let (n, words) = system::started_with(pid);
    words.split(|b| *b == 0).take(n).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
}

/// Agents mark the commands they run, and whatever those start has the mark too, also
/// when nothing else connects them any more. Only the names are looked at.
pub fn started_by_agent(pid: i32) -> bool {
    known(
        pid,
        |k| &mut k.by_agent,
        |pid| {
            let (n, words) = system::started_with(pid);
            words.split(|b| *b == 0).skip(n).any(is_mark)
        },
    )
}

fn is_mark(word: &[u8]) -> bool {
    const MARKS: &[&str] =
        &["CLAUDECODE", "CODEX_THREAD_ID", "CODEX_SANDBOX", "GEMINI_CLI", "CURSOR_AGENT", "OPENCODE", "AI_AGENT"];
    let mut parts = word.splitn(2, |b| *b == b'=');
    let name = parts.next().unwrap_or_default();
    parts.next().is_some_and(|value| !value.is_empty()) && MARKS.iter().any(|m| m.as_bytes() == name)
}

/// Full path of the program a process runs.
pub fn path(pid: i32) -> String {
    known(pid, |k| &mut k.path, system::ask_path)
}

/// Signals a process only if it is still the one we saw.
pub fn signal(id: Id, sig: i32) -> bool {
    id.pid > 1 && id_of(id.pid) == Some(id) && unsafe { libc::kill(id.pid, sig) } == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_a_program_until_it_turns_into_another() {
        remember();
        let me = std::process::id() as i32;
        let mut all = processes();
        let p = all.get_mut(&me).unwrap();
        p.id.start = p.id.start.saturating_sub(60_000_000); // It has run for a while.
        refresh(&all);
        assert_eq!(known(me, |k| &mut k.path, |_| "first".into()), "first");
        refresh(&all);
        assert_eq!(known(me, |k| &mut k.path, |_| "second".into()), "first");
        all.get_mut(&me).unwrap().name = "other".into();
        refresh(&all);
        assert_eq!(known(me, |k| &mut k.path, |_| "third".into()), "third");
        all.get_mut(&me).unwrap().id.start = u64::MAX / 2; // Just started, so ask every time.
        refresh(&all);
        assert_eq!(known(me, |k| &mut k.path, |_| "fourth".into()), "fourth");
        assert_eq!(known(me, |k| &mut k.path, |_| "fifth".into()), "fifth");
    }
    #[test]
    fn knows_the_marks_of_agents() {
        assert!(is_mark(b"CLAUDECODE=1") && is_mark(b"CODEX_THREAD_ID=x"));
        for word in ["CLAUDECODE=", "CLAUDECODE", "MY_CLAUDECODE=1", "PATH=/CLAUDECODE=1", ""] {
            assert!(!is_mark(word.as_bytes()), "{word}");
        }
    }
}
