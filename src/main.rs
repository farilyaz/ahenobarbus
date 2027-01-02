#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
compile_error!("aheno supports macOS, Linux and Windows only.");

#[cfg(windows)]
mod windows;
#[cfg(windows)]
fn main() {
    windows::main();
}

#[cfg(unix)]
mod advice;
#[cfg(unix)]
mod agents;
#[cfg(unix)]
mod alert;
#[cfg(unix)]
mod balance;
#[cfg(unix)]
mod bars;
#[cfg(unix)]
mod byhand;
#[cfg(unix)]
mod check;
#[cfg(unix)]
mod complete;
#[cfg(unix)]
mod connect;
#[cfg(unix)]
mod consent;
#[cfg(unix)]
mod fair;
#[cfg(target_os = "macos")]
mod gpu;
#[cfg(unix)]
mod guard;
#[cfg(unix)]
mod handover;
#[cfg(unix)]
mod help;
#[cfg(unix)]
mod history;
#[cfg(unix)]
mod jobs;
#[cfg(unix)]
mod keeper;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(unix)]
mod lists;
#[cfg(unix)]
mod login;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(unix)]
mod mode;
#[cfg(unix)]
mod os;
#[cfg(unix)]
mod policy;
#[cfg(unix)]
mod queue;
#[cfg(unix)]
mod setup;
#[cfg(unix)]
mod sizes;
#[cfg(unix)]
mod turns;
#[cfg(unix)]
mod ui;
#[cfg(unix)]
mod update;
#[cfg(unix)]
mod volcano;

#[cfg(unix)]
use std::{env, path::PathBuf, time::Duration};

#[cfg(unix)]
pub fn home() -> PathBuf {
    env::var_os("AHENO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".aheno"))
}

#[cfg(unix)]
pub fn is_queued(p: &os::Proc) -> bool {
    p.name == "aheno" && os::args(p.id.pid).get(1).is_some_and(|a| a == "run")
}

#[cfg(unix)]
fn fail(msg: &str) -> ! {
    eprintln!("aheno: {msg}");
    std::process::exit(2)
}

/// The result, or the end with the reason.
#[cfg(unix)]
fn or_fail<T>(result: std::io::Result<T>) -> T {
    result.unwrap_or_else(|e| fail(&e.to_string()))
}

/// For commands whose only option is `--json`.
#[cfg(unix)]
fn json(command: &str, rest: &[String]) -> bool {
    let mut json = false;
    if let Some(extra) = options(rest, &["--json"], &mut |_, _| json = true).first() {
        fail(&format!("unexpected {extra}. Try: aheno {command}, or aheno {command} --json"));
    }
    json
}

/// `--slots` and `--max-wait`, and what comes after them.
#[cfg(unix)]
fn turns(rest: &[String], wait: u64) -> (usize, Duration, &[String]) {
    let (mut slots, mut wait) = (queue::default_slots(), wait);
    let left = options(rest, &["--slots", "--max-wait"], &mut |k, n| match k {
        "--slots" => slots = n.max(1) as usize,
        _ => wait = n,
    });
    (slots, Duration::from_secs(wait), left)
}

/// Takes `--name <number>` options from the front; returns what is left.
#[cfg(unix)]
fn options<'a>(mut a: &'a [String], known: &[&str], set: &mut dyn FnMut(&str, u64)) -> &'a [String] {
    while let Some(flag) = a.first().filter(|f| f.starts_with("--") && *f != "--") {
        if ["--enforce", "--watch", "--no-notify", "--json", "--agents-only", "--today", "--share"].contains(&flag.as_str())
            && known.contains(&flag.as_str())
        {
            set(flag, 1);
            a = &a[1..];
            continue;
        }
        if !known.contains(&flag.as_str()) {
            fail(&format!("unknown option {flag}"));
        }
        let Some(n) = a.get(1).and_then(|v| v.parse().ok()) else { fail(&format!("{flag} needs a number")) };
        set(flag, n);
        a = &a[2..];
    }
    a.strip_prefix(&["--".to_string()][..]).unwrap_or(a)
}

/// `aheno apps`, `aheno apps allow Firefox`, `aheno apps forbid Firefox`
#[cfg(unix)]
fn apps(rest: &[String]) {
    let mut allowed = guard::allowed_apps();
    let sizes = guard::app_sizes(&os::processes());
    match rest {
        [] => {
            println!("\n  Apps by memory. None is ever paused unless you allow it.\n");
            for (app, mem) in sizes.iter().filter(|(app, mem)| *mem >> 20 >= 100 || allowed.contains(app)).take(12) {
                let note = if allowed.contains(app) { "may be paused" } else { "" };
                println!("  {:>6} MB  {}", mem >> 20, format!("{app:<28} {note}").trim_end());
            }
            return println!("\n  aheno apps allow <name>     let it be paused when memory runs out\n  aheno apps forbid <name>    take that back\n");
        }
        [verb, name @ ..] if !name.is_empty() && (verb == "allow" || verb == "forbid") => {
            let name = name.join(" ");
            // Pausing these would hide the desktop, or the agents and their windows.
            const NEVER: &[&str] = &[
                "Finder",
                "Dock",
                "loginwindow",
                "SystemUIServer",
                "Terminal",
                "iTerm",
                "Claude",
                "Claude Code",
                "ChatGPT",
                "Codex",
            ];
            if verb == "forbid" {
                allowed.retain(|a| !a.eq_ignore_ascii_case(&name));
            } else {
                or_fail(consent::need(
                    &format!("apps allow {name}"),
                    &format!("may {name} be paused when this computer runs out of memory? It goes on by itself afterwards."),
                    "Allow",
                ));
                if NEVER.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                    fail(&format!("{name} is never paused, because you need it to fix things"));
                }
                let Some((app, _)) = sizes.iter().find(|(a, _)| a.eq_ignore_ascii_case(&name)) else {
                    fail(&format!("{name} is not running. Open it first, then try again"))
                };
                if !allowed.contains(app) {
                    allowed.push(app.clone());
                }
            }
            let text: String = allowed.iter().map(|a| format!("{a}\n")).collect();
            or_fail(std::fs::create_dir_all(home()).and_then(|_| std::fs::write(home().join("apps"), text)));
        }
        _ => fail("try: aheno apps, aheno apps allow <name>, or aheno apps forbid <name>"),
    }
    println!(
        "{}",
        if allowed.is_empty() { "No app may be paused.".into() } else { format!("May be paused: {}", allowed.join(", ")) }
    );
}

#[cfg(unix)]
fn leftovers() {
    let table = os::processes();
    let uid = unsafe { libc::getuid() };
    let services = os::services();
    let user_home = env::var("HOME").unwrap_or_default();
    // Something you or an agent built or ran, rather than an installed app.
    let homemade = |pid: i32| {
        let mut path = os::path(pid);
        if path.is_empty() {
            // The program was rebuilt or deleted while this old copy kept running.
            path = os::args(pid).into_iter().next().unwrap_or_default();
            if path.contains('/') && !path.starts_with('/') {
                return true;
            }
        }
        path.starts_with(&user_home) && !path.starts_with(&format!("{user_home}/Library/")) && !path.contains(".app/")
    };
    let now = os::now();
    let kids = jobs::children(&table);
    let row = |p: &os::Proc, name: &str| {
        let mem: u64 = jobs::tree(p.id.pid, &kids).iter().filter_map(|k| table.get(k)).map(|k| k.mem).sum();
        let hours = now.saturating_sub(p.id.start) / 3_600_000_000;
        let age = if hours >= 48 { format!("{} days", hours / 24) } else { format!("{hours} h") };
        println!("  {:>8}  {:>5} MB  {name} (pid {})", age, mem >> 20, p.id.pid);
    };
    let mut mine: Vec<_> = table.values().filter(|p| p.ppid == 1 && p.uid == uid).collect();
    mine.sort_by_key(|p| p.id.start);

    let installed: Vec<_> =
        mine.iter().filter_map(|p| services.get(&p.id.pid).filter(|l| jobs::is_agent_service(l)).map(|l| (p, l))).collect();
    let lost: Vec<_> = mine
        .iter()
        .filter(|p| !services.contains_key(&p.id.pid) && now.saturating_sub(p.id.start) >= 3_600_000_000)
        .filter(|p| jobs::is_agent(p) || jobs::is_dev_tool(p) || homemade(p.id.pid))
        .collect();
    if installed.is_empty() && lost.is_empty() {
        return println!("Nothing left over.");
    }
    if !lost.is_empty() {
        println!("Lost the program that started them. Check before closing any.\n");
        lost.iter().for_each(|p| row(p, &p.name));
    }
    if !installed.is_empty() {
        println!(
            "{}Background services an agent installed. They can restart by themselves.\n",
            if lost.is_empty() { "" } else { "\n" }
        );
        installed.iter().for_each(|(p, label)| row(p, label));
    }
}

#[cfg(unix)]
fn main() {
    let a: Vec<String> = env::args().skip(1).collect();
    let rest = a.get(1..).unwrap_or(&[]);
    // `aheno uninstall --help` must explain, and never uninstall.
    if let Some(command) = a.first().filter(|_| matches!(rest.first().map(String::as_str), Some("--help" | "-h"))) {
        return print!("{}", help::about(command).unwrap_or(help::HELP.into()));
    }
    // An option nobody reads looks as if it worked.
    let alone = ["top", "demo", "leftovers", "setup", "uninstall", "resume", "notify", "update", "version", "--version", "-V"];
    if let (Some(command), Some(extra)) = (a.first().filter(|c| alone.contains(&c.as_str())), rest.first()) {
        fail(&format!("{command} takes nothing after it, but got {extra}. Try: aheno help"));
    }
    match a.first().map(String::as_str) {
        // Scripts and agents get one answer, not a screen that never ends.
        None if !ui::can_be_live() => ui::status(),
        Some("status") if json("status", rest) => ui::status_json(),
        Some("status") => ui::status(),
        view @ (None | Some("top" | "demo")) => or_fail(ui::top(view == Some("demo"), false)),
        Some("volcano") => match rest {
            [] => or_fail(ui::top(false, true)),
            [demo] if demo == "demo" => or_fail(ui::top(true, true)),
            _ => fail("try: aheno volcano, or aheno volcano demo"),
        },
        Some("notify") => alert::test(),
        Some("update") => or_fail(update::run()),
        Some("leftovers") => leftovers(),
        Some("apps") => apps(rest),
        Some("mode") => {
            let strict = match rest {
                [] => mode::strict(),
                [m] if m == "safe" || m == "strict" => {
                    let what = format!("switch to {m} mode?\n\n{}", setup::explain(m == "strict").replace('\n', " "));
                    or_fail(consent::need(&format!("mode {m}"), &what, "Switch").and_then(|_| mode::set(m == "strict")));
                    m == "strict"
                }
                _ => fail("try: aheno mode safe, or aheno mode strict"),
            };
            println!("{}", setup::explain(strict));
            println!("{}", guard::learned());
            if ui::guard_mode() != "on" {
                println!("Protection itself is off. Turn it on with: aheno setup");
            }
        }
        Some("log") => {
            let (mut today, mut share, mut json) = (false, false, false);
            let extra = options(rest, &["--today", "--share", "--json"], &mut |flag, _| match flag {
                "--share" => share = true,
                "--json" => json = true,
                _ => today = true,
            });
            if let Some(extra) = extra.first() {
                fail(&format!("unexpected {extra}. Try: aheno log, or aheno log --today"));
            }
            if json {
                return history::json(today, share);
            }
            if share {
                return history::share();
            }
            history::show(today);
        }
        Some("check") => {
            let mut json = false;
            let command = options(rest, &["--json"], &mut |_, _| json = true);
            std::process::exit(check::run(json, command))
        }
        Some("setup") => or_fail(setup::run()),
        Some("install") => {
            let (mut enforce, mut flags) = (true, vec![]);
            options(rest, &["--watch", "--no-notify", "--cpu-cap", "--max-agents", "--agents-only"], &mut |k, n| match k {
                "--watch" => enforce = false,
                "--no-notify" | "--agents-only" => flags.push(k.to_string()),
                "--max-agents" => flags.extend([k.to_string(), n.max(1).to_string()]),
                _ => flags.extend(["--cpu-cap".to_string(), n.clamp(1, 100).to_string()]),
            });
            if enforce {
                flags.push("--enforce".into());
            }
            let command = [&["install".to_string()], rest].concat().join(" ");
            let what =
                format!("turn on protection for this computer?\n\n{}\n\nUndo it with: aheno uninstall", setup::ABOUT_GUARD);
            or_fail(login::program().and_then(|_| consent::need(&command, &what, "Turn on")));
            or_fail(login::install(&flags));
            println!(
                "{}",
                match enforce {
                    true => "aheno is on, and starts at login. You can close this window: it works in the background.",
                    false => "aheno is watching, and will start at login. It writes a log, but does not act.",
                }
            );
        }
        Some("uninstall") => {
            byhand::clear();
            let notes = or_fail(setup::forget());
            match or_fail(login::uninstall()) || notes > 0 {
                true => println!("aheno is off, and will no longer start at login."),
                false => println!("It was not installed."),
            }
        }
        Some("completions") => match rest {
            [shell] if complete::script(shell).is_some() => print!("{}", complete::script(shell).unwrap_or_default()),
            _ => fail("try: aheno completions zsh, bash or fish"),
        },
        Some("resume") => println!("resumed {} process(es)", keeper::resume_all()),
        Some("run") => {
            let (slots, wait, cmd) = turns(rest, 60);
            if cmd.is_empty() {
                fail("run needs a command, for example: aheno run cargo test");
            }
            std::process::exit(or_fail(queue::run(slots, wait, cmd)))
        }
        Some("hook") => {
            let (slots, wait, _) = turns(rest, 240);
            balance::hook(slots, wait);
        }
        Some("guard") => {
            let mut o = guard::Options {
                enforce: false,
                notify: true,
                cpu_cap: ui::CPU_CAP,
                only: None,
                pause_below: os::pause_below(),
                min_mb: 200,
                min_cpu: 50,
                max_pause: Duration::from_secs(90),
                max_agents: agents::default_max(),
                locals: true,
            };
            let known = [
                "--enforce",
                "--no-notify",
                "--cpu-cap",
                "--only",
                "--pause-below",
                "--min-mb",
                "--min-cpu",
                "--max-pause",
                "--max-agents",
                "--agents-only",
            ];
            let extra = options(rest, &known, &mut |k, n| match k {
                "--enforce" => o.enforce = true,
                "--no-notify" => o.notify = false,
                "--cpu-cap" => o.cpu_cap = n.clamp(1, 100) as u32,
                "--only" => o.only = Some(n as i32),
                "--pause-below" => o.pause_below = n.min(60) as i32,
                "--max-agents" => o.max_agents = n.max(1) as usize,
                "--agents-only" => o.locals = false,
                "--min-mb" => o.min_mb = n,
                "--min-cpu" => o.min_cpu = n,
                _ => o.max_pause = Duration::from_secs(n),
            });
            if !extra.is_empty() {
                fail(&format!("unexpected {}", extra[0]));
            }
            or_fail(guard::run(o));
        }
        Some("__keeper") => keeper::main(),
        Some("version" | "--version" | "-V") => println!("aheno {}", env!("CARGO_PKG_VERSION")),
        Some("help") if rest.first().is_some_and(|a| a == "agents") => print!("{}", setup::AGENTS),
        Some("help") if rest.first().is_some_and(|a| a == "all") => print!("{}", help::ALL),
        Some("help") if rest.first().is_some_and(|a| a == "options") => print!("{}", help::OPTIONS),
        Some("help" | "--help" | "-h") => match rest.first() {
            None => print!("{}", help::HELP),
            Some(command) => match help::about(command) {
                Some(text) => print!("{text}"),
                None => fail(&help::unknown(command)),
            },
        },
        Some(other) => fail(&help::unknown(other)),
    }
}
