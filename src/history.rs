//! `aheno log`: what the guard and the hook did, or a summary of today.
use crate::{os, ui};
use serde_json::{json, Value};
use std::fs;

/// What the lines of one day add up to.
#[derive(Debug, Default, PartialEq)]
struct Day {
    waited: u64,
    seconds: u64,
    slowed: u64,
    /// To the slower cores, for a minute or more.
    moved: u64,
    paused: u64,
    refused: u64,
    /// Seconds.
    warm: u64,
    /// How often the Mac got into trouble.
    trouble: u64,
}

/// Before version 0.5 it said "the Mac".
fn was_warm(text: &str) -> Option<&str> {
    text.strip_prefix("the computer was warm for ").or_else(|| text.strip_prefix("the Mac was warm for "))
}

fn moved(text: &str) -> Option<(&str, &str)> {
    let split = |where_: &str| text.rsplit_once(&format!(" ran on {where_} for "));
    split("the slower cores").or_else(|| split("fewer cores"))
}

fn add_up<'a>(lines: impl Iterator<Item = &'a str>) -> Day {
    let mut d = Day::default();
    for text in lines.filter_map(|l| l.split_once("  ").map(|(_, text)| text)) {
        // `cargo test waited 12 s, other heavy jobs were already running`
        let waited = text.split_once(" waited ").and_then(|(_, r)| r.split(' ').next()?.parse::<u64>().ok());
        if let Some(seconds) = waited {
            (d.waited, d.seconds) = (d.waited + 1, d.seconds.saturating_add(seconds));
        } else if let Some(rest) = was_warm(text) {
            d.warm = d.warm.saturating_add(rest.split(' ').next().and_then(|n| n.parse::<u64>().ok()).unwrap_or(0));
        } else if text.starts_with("slowed ") || text.starts_with("easing off ") {
            d.slowed += 1;
        } else if moved(text).is_some() {
            d.moved += 1;
        } else if text.starts_with("paused ") {
            d.paused += 1;
        } else if text.starts_with("refused ") || text.starts_with("did not start ") {
            d.refused += 1;
        } else if text.contains("% of memory free)") || text.contains("% memory free)") {
            d.trouble += 1;
        }
    }
    d
}

fn times(n: u64) -> String {
    match n {
        1 => "once".into(),
        n => format!("{n} times"),
    }
}

fn long(seconds: u64) -> String {
    match seconds {
        s if s < 120 => format!("{s} seconds"),
        s if s < 7200 => format!("{} minutes", s / 60),
        s => format!("{:.1} hours", s as f64 / 3600.0),
    }
}

fn sentences(d: &Day) -> Vec<String> {
    let mut out = vec![];
    let commands = |n: u64| format!("{n} heavy command{}", if n == 1 { "" } else { "s" });
    if d.trouble > 0 {
        out.push(format!("Your computer ran into trouble {}.", times(d.trouble)));
    }
    if d.warm > 0 {
        out.push(format!("It was warm for {} in all.", long(d.warm)));
    }
    if d.waited > 0 {
        out.push(format!("{} waited for room, {} in all.", commands(d.waited), long(d.seconds)));
    }
    if d.slowed > 0 {
        out.push(format!("Jobs were slowed {}.", times(d.slowed)));
    }
    if d.moved > 0 {
        out.push(format!("Jobs ran on {} {}, for a minute or more.", os::CORES, times(d.moved)));
    }
    if d.paused > 0 {
        out.push(format!("Jobs were paused {}, and nothing was lost.", times(d.paused)));
    }
    if d.refused > 0 {
        out.push(format!("Something new was turned away {}, for lack of room.", times(d.refused)));
    }
    out
}

fn days_logged<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
    lines.filter_map(|l| l.get(..10)).filter(|d| d.starts_with("20")).collect::<std::collections::BTreeSet<_>>().len()
}

/// A separate list of counters for sharing. Never serialize the log entries here.
fn totals(d: Day) -> Value {
    json!({
        "waited": d.waited, "wait_seconds": d.seconds, "slowed": d.slowed, "moved": d.moved,
        "paused": d.paused, "refused": d.refused, "warm_seconds": d.warm, "trouble": d.trouble,
    })
}

fn entry(line: &str) -> Option<Value> {
    let (stamp, text) = line.split_once("  ")?;
    let time = os::log_time(stamp)?;
    let mut row = json!({"time": time, "event": "other", "message": text});
    // Keep a valid timestamp and message even when a newer writer changes the wording.
    if details(text, &mut row).is_none() {
        return Some(json!({"time": time, "event": "other", "message": text}));
    }
    Some(row)
}

fn details(text: &str, row: &mut Value) -> Option<()> {
    if let Some((command, rest)) = text.rsplit_once(" waited ") {
        let (seconds, reason) = rest.split_once(" s, ")?;
        row["event"] = json!("waited");
        row["command"] = json!(command);
        row["seconds"] = json!(seconds.parse::<u64>().ok()?);
        row["reason"] = json!(reason);
    } else if let Some(rest) = text.strip_prefix("did not start ") {
        let (command, rest) = rest.rsplit_once(" after ")?;
        let (seconds, reason) = rest.split_once(" s: ")?;
        row["event"] = json!("refused");
        row["command"] = json!(command);
        row["seconds"] = json!(seconds.parse::<u64>().ok()?);
        row["reason"] = json!(reason);
    } else if let Some(rest) = text.strip_prefix("refused ") {
        let (job, reason) = rest.split_once(": ")?;
        row["event"] = json!("refused");
        row["job"] = json!(job);
        row["reason"] = json!(reason);
    } else if let Some((job, duration)) = moved(text) {
        row["event"] = json!("moved");
        row["job"] = json!(job);
        row["seconds"] = json!(duration.strip_suffix(" s")?.parse::<u64>().ok()?);
    } else if let Some(duration) = was_warm(text) {
        row["event"] = json!("warm");
        row["seconds"] = json!(duration.split_once(" s")?.0.parse::<u64>().ok()?);
    } else if text.contains("% of memory free)") || text.contains("% memory free)") {
        row["event"] = json!("trouble");
        row["reason"] = json!(text);
    } else {
        for (prefix, event) in [
            ("paused ", "paused"),
            ("resumed ", "resumed"),
            ("slowed ", "slowed"),
            ("full speed again: ", "restored"),
            ("easing off before it gets warm, starting with ", "slowed"),
        ] {
            let Some(rest) = text.strip_prefix(prefix) else { continue };
            row["event"] = json!(event);
            if let Some((job, details)) = rest.rsplit_once(" (pid ") {
                let (pid, details) = details.split_once(", ")?;
                let (_, tail) = details.split_once(')')?;
                row["job"] = json!(job);
                row["pid"] = json!(pid.parse::<u32>().ok()?);
                if let Some(duration) = tail.strip_prefix(" after ").and_then(|s| s.strip_suffix('s')) {
                    row["seconds"] = json!(duration.parse::<u64>().ok()?);
                } else if !tail.is_empty() {
                    row["reason"] = json!(tail.trim_start_matches([':', ',', '.', ' ']));
                }
            } else {
                row["job"] = json!(rest);
            }
            break;
        }
    }
    Some(())
}

pub fn json(today: bool, share: bool) {
    let read = |name| fs::read_to_string(crate::home().join(name)).unwrap_or_default();
    let new = read("history.log");
    if share || today {
        let old = read("history.old");
        let lines = old.lines().chain(new.lines());
        if share {
            let mut out = totals(add_up(lines.clone()));
            out["days"] = json!(days_logged(lines));
            println!("{out}");
        } else {
            let day = os::clock().chars().take(10).collect::<String>();
            println!("{}", totals(add_up(lines.filter(|l| l.starts_with(&day)))));
        }
    } else {
        let entries: Vec<_> = new.lines().rev().filter_map(entry).take(30).collect();
        println!("{}", Value::Array(entries));
    }
}

/// Only numbers and what kind of Mac it is: no names of jobs, files, apps or people.
fn report<'a>(mac: &str, lines: impl Iterator<Item = &'a str> + Clone) -> String {
    let days = days_logged(lines.clone());
    let all = sentences(&add_up(lines));
    let what = if all.is_empty() { "Nothing had to be held back.".into() } else { all.join("\n") };
    let days = match days {
        1 => "1 day".into(),
        n => format!("{n} days"),
    };
    format!("{mac}\nIn {days} with something in the log:\n{what}")
}

/// `aheno log --share`: nothing is sent, it is only printed.
pub fn share() {
    let read = |name| fs::read_to_string(crate::home().join(name)).unwrap_or_default();
    let (old, new) = (read("history.old"), read("history.log"));
    let mac = format!(
        "aheno {}, {}, {} GB of memory, protection {}",
        env!("CARGO_PKG_VERSION"),
        os::about(),
        os::ram() >> 30,
        ui::guard_mode()
    );
    println!("{}", report(&mac, old.lines().chain(new.lines())));
    if ui::can_be_live() {
        println!("\nNothing was sent. If you like, copy this and add how your computer feels now:\nhttps://github.com/farilyaz/ahenobarbus/issues/new?template=how-it-went.yml");
    }
}

pub fn show(today: bool) {
    let text = fs::read_to_string(crate::home().join("history.log")).unwrap_or_default();
    if today {
        let day = os::clock().chars().take(10).collect::<String>();
        let old = fs::read_to_string(crate::home().join("history.old")).unwrap_or_default();
        let all = sentences(&add_up(old.lines().chain(text.lines()).filter(|l| l.starts_with(&day))));
        println!("{}", if all.is_empty() { "A quiet day so far. Nothing had to be held back.".into() } else { all.join("\n") });
        let big = crate::sizes::biggest(3);
        if !big.is_empty() {
            println!("These usually need the most memory: {}.", big.join(", "));
        }
    } else {
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            println!("Nothing has happened yet.");
        }
        lines[lines.len().saturating_sub(30)..].iter().for_each(|l| println!("{l}"));
    }
    if ui::guard_mode() == "off" {
        println!("Protection is off, so nothing is watched. Turn it on with: aheno setup");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_and_unrecognized_log_lines() {
        let parse = |text| entry(&format!("2026-01-01 12:30:00  {text}")).unwrap();
        assert!(entry("2026-02-31 12:30:00  bad date").is_none());
        assert_eq!(parse("did not start cargo test after 45 s: busy")["command"], "cargo test");
        assert_eq!(parse("cargo test ran on the slower cores for 240 s")["seconds"], 240);
        assert_eq!(parse("the Mac was warm for 600 s, and is cool again")["seconds"], 600);
        assert_eq!(parse("paused make (pid 4, 900 MB), as you asked")["reason"], "as you asked");
        assert_eq!(parse("memory is running out (9% memory free)")["event"], "trouble");
        assert_eq!(parse("a process waited for something")["event"], "other");
        assert_eq!(parse("changed format")["message"], "changed format");
    }

    #[test]
    fn a_report_has_no_names() {
        let log = "2026-12-24 01:00:01  paused secret.py (pid 4, 900 MB): memory is running out
2026-12-25 01:01:00  make secret waited 100 s, other heavy jobs were already running
2026-12-25 01:02:00  notified you: too much is running. Secret uses 2.0 GB.";
        let text = report("aheno 1, Mac14,2", log.lines());
        assert!(text.contains("In 2 days") && text.contains("paused once") && text.contains("1 heavy command waited"), "{text}");
        assert!(!text.to_lowercase().contains("secret"), "{text}");
    }
    #[test]
    fn a_day_adds_up() {
        let log = "2026-12-24 01:00:00  memory is running out (9% of memory free)
2026-12-24 01:00:01  paused make (pid 4, 900 MB): memory is running out
2026-12-24 01:00:09  resumed make (pid 4, 900 MB) after 8s
2026-12-24 01:01:00  cargo test waited 100 s, other heavy jobs were already running
2026-12-24 01:02:00  pytest waited 80 s, memory was almost out
2026-12-24 01:03:00  slowed kaggle (pid 5, 39 MB): memory is getting tight
2026-12-24 01:03:20  cargo test ran on the slower cores for 240 s
2026-12-24 01:03:30  the Mac was warm for 600 s, and is cool again
2026-12-24 01:04:00  refused one more agent: memory is running out";
        let d = add_up(log.lines());
        assert_eq!(d, Day { waited: 2, seconds: 180, slowed: 1, moved: 1, paused: 1, refused: 1, warm: 600, trouble: 1 });
        assert_eq!(sentences(&d)[1], "It was warm for 10 minutes in all.");
        assert_eq!(sentences(&d)[2], "2 heavy commands waited for room, 3 minutes in all.");
        assert!(sentences(&Day::default()).is_empty());
    }
}
