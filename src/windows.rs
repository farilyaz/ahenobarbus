//! What works on Windows: heavy commands take turns, by hand or through a hook, and wait while
//! memory is short. A turn is a file opened without sharing, so Windows frees it even if
//! we crash. Nothing here slows other jobs or looks at heat.
use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{exit, Command},
    thread,
    time::{Duration, Instant},
};

mod agents;
mod history;
mod hooks;

const HELP: &str = "
  aheno run [options] <command>        run a heavy command when it is its turn
    --slots <n>              heavy jobs allowed at once (default: one per 8 GB, at least one)
    --max-wait <seconds>     longest wait for memory to recover (default: 60)
  aheno check [--json]       for agents: is there room for heavy work?
                             the exit code is 0 to go ahead, 75 to wait
  aheno status               the agents at work, and the programs they started
  aheno log                  who waited lately, and for how long
  aheno setup <agent>        connect claude, codex or cursor, after you confirm it
  aheno uninstall <agent>    remove this copy's hook for that agent
  aheno help                 this text
  aheno version              the version

  Example: aheno run --slots 2 cargo test
  On Windows only these commands work. Jobs take turns and wait for memory, but
  nothing is slowed or paused, and nobody looks at the heat.

";

const ERROR_SHARING_VIOLATION: i32 = 32;

/// Percent of memory free. The same limits as on a Mac.
const TOO_LITTLE: u32 = 15;
const TIGHT: u32 = 25;
/// "Try again later" in the list of standard exit codes.
const WAIT_CODE: i32 = 75;

/// MEMORYSTATUSEX
#[repr(C)]
#[derive(Default)]
struct Memory {
    size: u32,
    percent_used: u32,
    /// Total and free, of the memory, the page file and our own address space, and one unused.
    bytes: [u64; 7],
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(memory: *mut Memory) -> i32;
    fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
}

/// Ctrl-C and Ctrl-Break already reach the child through the console. We stay to
/// keep its turn and to pass on its exit code.
unsafe extern "system" fn leave_to_child(event: u32) -> i32 {
    (event <= 1) as i32
}

/// Percent of memory free, or nothing if Windows does not say.
fn free_percent() -> Option<u32> {
    // Only a debug build lets a test make this up.
    if let Some(made_up) = env::var("AHENO_TEST_FREE").ok().filter(|_| cfg!(debug_assertions)) {
        return fs::read_to_string(made_up).ok()?.trim().parse().ok();
    }
    memory().map(|m| 100 - m.percent_used.min(100))
}

fn memory() -> Option<Memory> {
    let mut m = Memory { size: std::mem::size_of::<Memory>() as u32, ..Memory::default() };
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m)
}

/// One per 8 GB. Windows leaves out what the hardware keeps for itself, so a computer with
/// 16 GB often says 15.7. Up to 1 GB may be missing.
fn default_slots(bytes: u64) -> usize {
    (((bytes >> 20) + 1024) / 8192).max(1) as usize
}

fn slots_here() -> usize {
    memory().map_or(1, |m| default_slots(m.bytes[0]))
}

/// The answer for agents, the reason, what to do, and the exit code.
fn answer(free: Option<u32>) -> (&'static str, &'static str, &'static str, i32) {
    let careful = "Start one heavy job at a time, with: aheno run <command>";
    match free {
        None => ("careful", "Windows did not say how much memory is free", careful, 0),
        Some(n) if n <= TOO_LITTLE => {
            ("wait", "memory is running out", "Do something light, and check again in a minute.", WAIT_CODE)
        }
        Some(n) if n < TIGHT => ("careful", "memory is getting tight", careful, 0),
        Some(_) => ("go", "there is enough memory", "Start heavy work with: aheno run <command>", 0),
    }
}

/// The same fields as on a Mac. Nothing in them needs escaping.
fn check(json: bool) -> i32 {
    let free = free_percent();
    let (word, reason, advice, code) = answer(free);
    let handling = "Nothing: on Windows nothing runs in the background yet. aheno run waits for its turn and for memory.";
    if json {
        let free = free.map_or("null".into(), |n| n.to_string());
        println!(
            r#"{{"answer":"{word}","reason":"{reason}","advice":"{advice}","handling":"{handling}","memory_free_percent":{free},"heat":"not measured","guard":"off","mode":"safe","held_back":[],"biggest_apps":[]}}"#
        );
    } else {
        println!("{word}: {reason}. {advice}");
        println!("handling: {handling}");
        println!("not measured on Windows: heat");
    }
    code
}

fn fail(msg: &str) -> ! {
    eprintln!("aheno: {msg}");
    exit(2)
}

fn home() -> PathBuf {
    env::var_os("AHENO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join(".aheno"))
}

fn try_lock(name: &str) -> io::Result<Option<File>> {
    fs::create_dir_all(home())?;
    let path = home().join(format!("{name}.lock"));
    match OpenOptions::new().create(true).truncate(false).write(true).share_mode(0).open(path) {
        Ok(f) => Ok(Some(f)),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => Ok(None),
        Err(e) => Err(e),
    }
}

fn free_slot(slots: usize) -> io::Result<Option<File>> {
    for i in 0..slots {
        if let Some(f) = try_lock(&format!("slot-{i}"))? {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// Stands in line until it is this job's turn. It ends when the file is closed.
fn turn(slots: usize, max_wait: Duration) -> io::Result<File> {
    let began = Instant::now();
    let mut told = false;
    let mut reason = "queue";
    let mut wait = |why: &str| {
        if !told {
            eprintln!("aheno: waiting, {why}");
            told = true;
        }
        thread::sleep(Duration::from_millis(100));
    };
    let _line = loop {
        match try_lock("run-line")? {
            Some(f) => break f,
            None => wait("other jobs are ahead"),
        }
    };
    let turn = loop {
        match free_slot(slots)? {
            Some(f) => break f,
            None => wait(&format!("{slots} heavy job(s) already running")),
        }
    };
    // It keeps its place in the line meanwhile, so the others do not all start at once.
    let since = Instant::now();
    while since.elapsed() < max_wait && free_percent().is_some_and(|n| n <= TOO_LITTLE) {
        reason = "low memory";
        wait("this computer is almost out of memory");
    }
    if told {
        history::record(&format!("waited {} ms, last reason: {reason}", began.elapsed().as_millis()));
    }
    Ok(turn)
}

/// Rust already looks for .exe. Try the other extensions only for a missing bare name.
fn on_path(name: &OsStr) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.extension().is_some() || path.file_name() != Some(name) {
        return None;
    }
    let extensions = env::var_os("PATHEXT").unwrap_or_else(|| ".COM;.BAT;.CMD".into());
    for dir in env::split_paths(&env::var_os("PATH")?).filter(|p| !p.as_os_str().is_empty()) {
        for ext in env::split_paths(&extensions) {
            let Some(suffix) = ext.to_str().and_then(|s| s.strip_prefix('.')) else { continue };
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
                let candidate = dir.join(name).with_extension(suffix);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn run(slots: usize, max_wait: Duration, cmd: &[OsString]) -> io::Result<i32> {
    // A job inside a job already has a turn. Waiting again would deadlock.
    let _turn = match env::var_os("AHENO_JOB") {
        Some(_) => None,
        // Without a place to write nobody can take turns. The command matters more.
        None => turn(slots, max_wait).map_err(|e| eprintln!("aheno: not waiting for a turn: {}: {e}", home().display())).ok(),
    };
    unsafe { SetConsoleCtrlHandler(Some(leave_to_child), 1) };
    let start = |name: &OsStr| Command::new(name).args(&cmd[1..]).env("AHENO_JOB", "1").spawn();
    let mut child = match start(&cmd[0]).or_else(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            if let Some(path) = on_path(&cmd[0]) {
                return start(path.as_os_str());
            }
        }
        Err(e)
    }) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("aheno: {}: {e}", cmd[0].to_string_lossy());
            return Ok(if e.kind() == io::ErrorKind::NotFound { 127 } else { 126 });
        }
    };
    Ok(child.wait()?.code().unwrap_or(1))
}

/// Takes the options of `run` from the front; returns the slots, the longest wait for memory
/// and the command.
fn options(mut a: &[OsString]) -> (usize, Duration, &[OsString]) {
    let (mut slots, mut max_wait) = (None, 60);
    while let Some(flag) = a.first().map(|f| f.to_string_lossy()).filter(|f| f.starts_with("--")) {
        if flag == "--" {
            a = &a[1..];
            break;
        }
        if flag != "--slots" && flag != "--max-wait" {
            fail(&format!("unknown option {flag}"));
        }
        let Some(n) = a.get(1).and_then(|v| v.to_str()?.parse::<u64>().ok()) else { fail(&format!("{flag} needs a number")) };
        if flag == "--slots" {
            slots = Some(usize::try_from(n.max(1)).unwrap_or_else(|_| fail("--slots is too large")));
        } else {
            max_wait = n;
        }
        a = &a[2..];
    }
    let slots = slots.unwrap_or_else(slots_here);
    (slots, Duration::from_secs(max_wait), a)
}

pub fn main() {
    let a: Vec<OsString> = env::args_os().skip(1).collect();
    let words: Vec<_> = a.iter().map(|w| w.to_string_lossy()).collect();
    let words: Vec<&str> = words.iter().map(|w| w.as_ref()).collect();
    match words[..] {
        []
        | ["help" | "--help" | "-h"]
        | ["help", "run" | "check" | "log" | "status"]
        | ["log", "--help" | "-h"]
        | ["status" | "check" | "hook", "--help" | "-h"]
        | ["run", "--help" | "-h", ..] => print!("{HELP}"),
        ["log"] => history::log().unwrap_or_else(|e| fail(&e.to_string())),
        ["log", ..] => fail("log takes no arguments on Windows"),
        ["version" | "--version" | "-V"] => println!("aheno {}", env!("CARGO_PKG_VERSION")),
        ["version" | "--version" | "-V", extra, ..] => {
            fail(&format!("version takes nothing after it, but got {extra}. Try: aheno help"))
        }
        ["status"] => agents::show().unwrap_or_else(|e| fail(&e.to_string())),
        ["status", ..] => fail("status takes no arguments on Windows"),
        ["check"] => exit(check(false)),
        ["check", "--json"] => exit(check(true)),
        ["check", other, ..] => fail(&format!("check does not know {other}. Try: aheno help")),
        ["hook"] => hooks::hook(hooks::longest_wait(None)),
        ["hook", "--wait", seconds] => hooks::hook(hooks::longest_wait(Some(seconds))),
        ["hook", ..] => fail("hook takes only --wait <seconds> on Windows"),
        ["setup" | "uninstall", "--help" | "-h"] | ["help", "setup" | "uninstall"] => print!("{HELP}"),
        ["setup" | "uninstall", agent] => hooks::configure(agent, words[0] == "setup").unwrap_or_else(|e| fail(&e.to_string())),
        ["setup" | "uninstall", ..] => fail("choose claude, codex or cursor"),
        ["run", ..] => {
            let (slots, max_wait, cmd) = options(&a[1..]);
            if cmd.is_empty() {
                fail("run needs a command, for example: aheno run --slots 2 cargo test");
            }
            exit(run(slots, max_wait, cmd).unwrap_or_else(|e| fail(&e.to_string())))
        }
        ["help" | "--help" | "-h", other, ..] | [other, ..] => {
            fail(&format!("{other} is not supported on Windows. Try: aheno help"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_an_override_run_uses_total_physical_memory() {
        let total = memory().unwrap().bytes[0];
        assert!(total > 0);
        let args = [OsString::from("cargo"), OsString::from("test")];
        let (slots, _, command) = options(&args);
        assert_eq!(slots, default_slots(total));
        assert_eq!(command, args);
    }

    #[test]
    fn one_slot_per_eight_gb_unless_overridden() {
        for (gb, slots) in [(0, 1), (4, 1), (8, 1), (12, 1), (16, 2), (24, 3), (32, 4), (64, 8)] {
            assert_eq!(default_slots(gb << 30), slots);
        }
        assert_eq!(default_slots(15_700 << 20), 2, "16 GB, less what the hardware keeps");
        assert_eq!(default_slots(14 << 30), 1);
        assert_eq!(options(&["--slots".into(), "3".into()]).0, 3);
        assert_eq!(options(&["--slots".into(), "0".into()]).0, 1);
    }
}
