//! `aheno check`: what an agent asks before it starts something heavy.
use crate::{
    advice, balance, guard,
    handover::{self, Now},
    jobs, mode, os,
    policy::{self, Cause, Health, State},
    sizes, ui,
};
use serde_json::json;
use std::{collections::HashMap, thread, time::Duration};

/// "Try again later" in the list of standard exit codes.
const WAIT_CODE: i32 = 75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Go,
    Careful,
    Wait,
}

impl Answer {
    /// Heat can last for hours, so it asks for care. Only low memory says wait.
    fn to(state: State) -> Self {
        match (state.health, state.cause) {
            (Health::Calm, _) => Answer::Go,
            (Health::Danger, Cause::Memory) => Answer::Wait,
            _ => Answer::Careful,
        }
    }
    fn word(self) -> &'static str {
        match self {
            Answer::Go => "go",
            Answer::Careful => "careful",
            Answer::Wait => "wait",
        }
    }
    fn advice(self) -> &'static str {
        match self {
            Answer::Go => "Start heavy work with: aheno run <command>",
            Answer::Careful => "Start one heavy job at a time, with: aheno run <command>",
            Answer::Wait => "Do something light, and check again in a minute.",
        }
    }
}

fn plural(n: usize) -> String {
    format!("{n} job{}", if n == 1 { "" } else { "s" })
}

/// What happens about it, in one or two sentences.
fn handling(guard: &str, slowed: usize, paused: usize) -> String {
    let done = match (slowed, paused) {
        _ if guard == "watching only" => return "Nothing: the guard only watches and writes a log.".into(),
        _ if guard != "on" => {
            return "Nothing: the guard is off. If this computer struggles, ask the person whether to turn it on with: aheno setup"
                .into()
        }
        (0, 0) => return "Nothing is held back.".into(),
        (s, 0) => format!("slowed {}", plural(s)),
        (0, p) => format!("paused {}", plural(p)),
        (s, p) => format!("slowed {} and paused {p}", plural(s)),
    };
    format!("aheno {done}. They continue by themselves, so do not kill or restart them.")
}

/// What we know about the command that the agent wants to start.
struct Plan {
    name: String,
    takes: Option<u64>,
    needs: Option<u64>,
}

/// `aheno check cargo test`, or the same as one text in quotes.
fn plan(command: &[String]) -> Option<Plan> {
    let name = match command {
        [] => return None,
        [line] => balance::heavy(line)?,
        words => balance::heavy_words(words)?,
    };
    let here = std::env::current_dir().ok()?;
    let folder = balance::project(command, here.canonicalize().unwrap_or(here));
    Some(Plan { takes: sizes::takes(&name, &folder), needs: sizes::expect(&name, &folder), name })
}

/// A job that the agent who asks has started, and that runs for a while already.
struct Mine {
    pid: i32,
    name: String,
    seconds: u64,
    usual: Option<u64>,
    idle: bool,
}

/// Jobs younger than this are nothing to talk about.
const YOUNG: u64 = 60;

fn mine(me: os::Id, table: &jobs::Table) -> Vec<Mine> {
    if me.pid <= 0 {
        return vec![];
    }
    let kids = jobs::children(table);
    let age = |id: os::Id| os::now().saturating_sub(id.start) / 1_000_000;
    let work = jobs::all(table, &kids, None, false, &HashMap::new());
    let work: Vec<_> = work.into_iter().filter(|w| w.owner == me && age(w.id) >= YOUNG).collect();
    if work.is_empty() {
        return vec![];
    }
    // Two looks, to see if it still does anything.
    let cpu = |table: &jobs::Table| work.iter().map(|w| advice::measure(w.id.pid, table).0).collect::<Vec<_>>();
    let before = cpu(&os::processes());
    thread::sleep(Duration::from_millis(400));
    let after = cpu(&os::processes());
    let mut all: Vec<_> = work
        .iter()
        .enumerate()
        .map(|(i, w)| {
            // Started by a script, it is the script that the agent knows.
            let up =
                std::iter::successors(table.get(&w.id.pid), |p| table.get(&p.ppid)).take(6).take_while(|p| !jobs::is_agent(p));
            let known = up
                .map(|p| (p.id.pid, os::args(p.id.pid)))
                .find_map(|(pid, args)| Some((balance::heavy_words(&args)?, pid, args)));
            let usual = known.as_ref().and_then(|(n, pid, args)| sizes::takes(n, &balance::project(args, os::folder(*pid)?)));
            let known = known.map(|(name, ..)| name);
            // Something we do not know may wait on purpose.
            let idle = known.is_some() && !w.stopped && before[i].abs_diff(after[i]) < 2_000_000;
            Mine { pid: w.id.pid, name: known.unwrap_or(w.name.clone()), seconds: age(w.id), usual, idle }
        })
        .collect();
    all.sort_by_key(|m| std::cmp::Reverse(m.seconds));
    all
}

/// "running for about 12 minutes, usually about 4 minutes. It does nothing right now, so it may be stuck"
fn about_job(m: &Mine) -> String {
    let usual = m.usual.map_or(String::new(), |u| format!(", usually {}", advice::about(u)));
    let late = m.usual.is_none_or(|u| m.seconds > u * 2);
    let idle = if m.idle && late { ". It does nothing right now, so it may be stuck" } else { "" };
    format!("{} (pid {}) runs for {}{usual}{idle}", m.name, m.pid, advice::about(m.seconds))
}

/// Less storage than this, in MB, is worth a word before a big build.
const LITTLE_STORAGE: u64 = 10_000;

/// Prints the answer and returns the exit code: 0 to go ahead, 75 to wait.
pub fn run(json: bool, command: &[String]) -> i32 {
    let ticks = os::cpu_ticks();
    let v = os::vitals();
    let plan = plan(command);
    let state = policy::assess(v, 0, os::pause_below());
    let (state, answer) = match mode::no_room().filter(|_| mode::strict()) {
        Some(closed) => (closed, Answer::Wait),
        None => (state, Answer::to(state)),
    };
    // It needed more last time than there is now.
    let free = os::ram() / 100 * v.free_pct.max(0) as u64;
    let too_big = plan.as_ref().and_then(|p| p.needs).filter(|needs| *needs > free);
    let (why, answer) = match too_big {
        Some(needs) if answer == Answer::Go => {
            (format!("it needed {} last time, and {} is free", guard::gb(needs), guard::gb(free)), Answer::Careful)
        }
        _ => (state.why.to_string(), answer),
    };
    let held = handover::now();
    let paused = held.iter().filter(|h| h.paused).count();
    let handled = handling(ui::guard_mode(), held.len() - paused, paused);
    let short = state.cause == Cause::Memory;
    let table = os::processes();
    // The agent that asks may have started some of them.
    let me = jobs::owner(std::process::id() as i32, &table);
    let own = |h: &Now| me.pid > 0 && jobs::owner(h.id.pid, &table) == me;
    let mine = mine(me, &table);
    let big = advice::big_agents(&table);
    // The time all this took is enough to see how busy the cores are.
    thread::sleep(Duration::from_millis(100));
    let busy = os::cpu_percent(ticks, os::cpu_ticks());
    let cores = thread::available_parallelism().map_or(1, |n| n.get());
    let strained = answer != Answer::Go;
    let workers = advice::workers(os::ram(), v.free_pct, os::pause_below(), cores, busy, strained);
    let word = |h: &Now| if h.paused { "paused" } else { "slowed" };
    let apps = if short { guard::app_sizes(&table) } else { vec![] };
    let apps: Vec<_> = apps.into_iter().filter(|(_, mem)| *mem > 512 << 20).take(3).collect();
    if json {
        let held: Vec<_> = held
            .iter()
            .map(|h| {
                json!({ "pid": h.id.pid, "name": h.name, "state": word(h), "why": h.why, "seconds": h.seconds,
                    "started_by_you": own(h) })
            })
            .collect();
        let apps: Vec<_> = apps.iter().map(|(app, mem)| json!({ "name": app, "memory_mb": mem >> 20 })).collect();
        let mine: Vec<_> = mine
            .iter()
            .map(|m| json!({ "pid": m.pid, "name": m.name, "seconds": m.seconds, "usual_seconds": m.usual, "does_nothing": m.idle }))
            .collect();
        let big: Vec<_> = big
            .iter()
            .map(|b| json!({ "pid": b.id.pid, "name": b.name, "memory_mb": b.mem >> 20, "is_you": b.id == me, "advice": b.how }))
            .collect();
        let command = plan.as_ref().map(|p| {
            json!({ "name": p.name, "usual_seconds": p.takes, "usual_memory_mb": p.needs.map(|n| n >> 20),
                "time_limit_minutes": p.takes.and_then(advice::limit) })
        });
        let out = json!({ "answer": answer.word(), "reason": why, "command": command, "workers": workers,
            "storage_free_mb": v.disk_mb, "your_jobs": mine, "big_agents": big, "advice": answer.advice(), "handling": handled,
            "memory_free_percent": v.free_pct, "heat": ui::heat(v.thermal), "guard": ui::guard_mode(),
            "mode": if mode::strict() { "strict" } else { "safe" }, "held_back": held, "biggest_apps": apps });
        println!("{out}");
    } else {
        println!("{}: {}. {}", answer.word(), why, answer.advice());
        print_plan(command, plan.as_ref(), workers);
        println!("handling: {handled}");
        for h in &held {
            let own = if own(h) { ", started by you" } else { "" };
            let why = if h.why.is_empty() { String::new() } else { format!(": {}", h.why) };
            println!("  {} for {} s: {} (pid {}{own}){why}", word(h), h.seconds, h.name, h.id.pid);
        }
        for m in &mine {
            println!("your job: {}", about_job(m));
        }
        for b in &big {
            let who = if b.id == me { "you" } else { &b.name };
            println!("big agent: {who} (pid {}) has grown to {}. {}. Tell the person.", b.id.pid, guard::gb(b.mem), b.how);
        }
        if v.disk_mb < LITTLE_STORAGE {
            println!("storage: only {:.1} GB is free. A big build or install may fail.", v.disk_mb as f64 / 1000.0);
        }
        if !apps.is_empty() {
            let apps: Vec<_> = apps.iter().map(|(app, mem)| format!("{app} {}", guard::gb(*mem))).collect();
            println!("biggest apps: {}. Only a person can close them.", apps.join(", "));
        }
    }
    if answer == Answer::Wait {
        WAIT_CODE
    } else {
        0
    }
}

fn print_plan(command: &[String], plan: Option<&Plan>, workers: usize) {
    if let Some(p) = plan {
        let needs = p.needs.filter(|n| *n >= 100 << 20).map_or(String::new(), |n| format!(" and {}", guard::gb(n)));
        match p.takes {
            Some(t) if t >= advice::LONG => {
                println!("{}: usually takes {}{needs} here. Start it {}.", p.name, advice::about(t), advice::how_to_start(t))
            }
            Some(t) => println!("{}: usually takes {}{needs} here", p.name, advice::about(t)),
            None => println!("{}: not seen in this folder before", p.name),
        }
    } else if !command.is_empty() {
        println!("{}: not a command that aheno knows as heavy", command.join(" "));
    }
    println!("workers: {}", advice::workers_text(plan.map(|p| p.name.as_str()), workers));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{assess, Vitals};

    #[test]
    fn only_low_memory_says_wait() {
        let ask =
            |free_pct, thermal| Answer::to(assess(Vitals { level: 1, free_pct, swap_used: 0, thermal, disk_mb: 99_999 }, 0, 15));
        assert_eq!(ask(80, 0), Answer::Go);
        assert_eq!(ask(80, 3), Answer::Careful);
        assert_eq!(ask(20, 0), Answer::Careful);
        assert_eq!(ask(10, 0), Answer::Wait);
        assert_eq!(ask(10, 3), Answer::Wait);
    }
    #[test]
    fn only_a_late_and_quiet_job_may_be_stuck() {
        let job = |seconds, usual, idle| about_job(&Mine { pid: 7, name: "cargo test".into(), seconds, usual, idle });
        assert_eq!(job(720, Some(240), false), "cargo test (pid 7) runs for about 12 minutes, usually about 4 minutes");
        assert!(job(720, Some(240), true).ends_with("so it may be stuck"));
        assert!(!job(200, Some(240), true).contains("stuck") && job(200, None, true).contains("stuck"));
    }
    #[test]
    fn says_what_happens_about_it() {
        assert_eq!(handling("on", 0, 0), "Nothing is held back.");
        assert!(handling("on", 1, 0).starts_with("aheno slowed 1 job. "));
        assert!(handling("on", 2, 1).starts_with("aheno slowed 2 jobs and paused 1. "));
        assert!(handling("off", 0, 0).contains("aheno setup"));
        assert!(!handling("watching only", 0, 0).contains("aheno setup"));
    }
}
