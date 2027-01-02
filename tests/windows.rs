#![cfg(windows)]

use std::{
    fs,
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_aheno");

#[test]
fn shell_hook_replies_follow_the_agent_format() {
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("aheno hook {}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let free = dir.join("free");
    fs::write(&free, "85").unwrap();
    for (payload, reply) in [
        (r#"{"tool_name":"PowerShell","tool_input":{"command":"git status"}}"#, ""),
        (r#"{"tool_name":"Bash","tool_input":{"command":"echo ok"}}"#, ""),
        (r#"{"hook_event_name":"beforeShellExecution","command":"git status"}"#, r#"{"permission":"allow"}"#),
        ("not JSON", ""),
    ] {
        let mut child = Command::new(BIN)
            .arg("hook")
            .env_remove("AHENO_JOB")
            .env("AHENO_HOME", &dir)
            .env("AHENO_TEST_FREE", &free)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(payload.as_bytes()).unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), reply);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(debug_assertions)]
fn build_hook_waits_for_a_manual_slot_without_running_the_command() {
    use std::{
        io::Write,
        os::windows::fs::OpenOptionsExt,
        time::{Duration, Instant},
    };
    let dir = std::env::temp_dir().join(format!("aheno blocked hook {}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("free"), "90").unwrap();
    // More than any computer here has, so all are taken.
    let hold = |i| {
        let path = dir.join(format!("slot-{i}.lock"));
        fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(path).unwrap()
    };
    let hook = |args: &[&str]| {
        let mut child = Command::new(BIN)
            .arg("hook")
            .args(args)
            .current_dir(&dir)
            .env_remove("AHENO_JOB")
            .env("AHENO_HOME", &dir)
            .env("AHENO_TEST_FREE", dir.join("free"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(br#"{"tool_name":"PowerShell","tool_input":{"command":"cargo test; echo ran > marker"}}"#)
            .unwrap();
        child
    };
    for args in [&[][..], &["--wait", "240"], &["--wait", "many"]] {
        let slots: Vec<_> = (0..64).map(hold).collect();
        let mut child = hook(args);
        std::thread::sleep(Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none(), "{args:?}");
        drop(slots);
        assert!(child.wait().unwrap().success(), "{args:?}");
    }
    // It lets the command go when the time is over, although nothing got free.
    let slots: Vec<_> = (0..64).map(hold).collect();
    let began = Instant::now();
    assert!(hook(&["--wait", "1"]).wait().unwrap().success());
    assert!((1..20).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
    drop(slots);
    assert!(!dir.join("marker").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn heavy_jobs_take_turns() {
    let dir = std::env::temp_dir().join(format!("aheno queue {}", std::process::id()));
    let run = || {
        let mut c = Command::new(BIN);
        c.env("AHENO_HOME", &dir).env_remove("AHENO_JOB").args(["run", "--slots", "1"]);
        c
    };

    // The first job reads until we close its input.
    let mut first = run()
        .args(["cmd.exe", "/d", "/c", "echo ready & sort >nul"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(first.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready.trim(), "ready");
    assert!(!dir.join("windows.log").exists());

    let other = run().args(["--slots", "2", "--", "cmd.exe", "/d", "/c", "echo %AHENO_JOB%"]).output().unwrap();
    assert!(other.status.success());
    assert_eq!(String::from_utf8_lossy(&other.stdout).trim(), "1");

    let mut next = run().args(["--max-wait", "0", "cmd.exe", "/d", "/c", "exit 23"]).stderr(Stdio::piped()).spawn().unwrap();
    let mut notice = String::new();
    BufReader::new(next.stderr.take().unwrap()).read_line(&mut notice).unwrap();
    assert!(notice.starts_with("aheno: waiting"), "{notice}");
    assert!(next.try_wait().unwrap().is_none());
    // Rotate a full log when the waiting command takes its turn.
    fs::write(dir.join("windows.log"), "1  old wait\n".repeat(24_000)).unwrap();
    assert!(first.wait().unwrap().success());
    assert_eq!(next.wait().unwrap().code(), Some(23));
    let history = fs::read_to_string(dir.join("windows.log")).unwrap();
    assert!(history.contains(&format!("pid {}  waited", next.id())), "{history}");
    assert!(history.contains("queue") && !history.contains("exit 23"));
    assert!(!history.contains("old wait"));
    assert!(dir.join("windows.previous.log").is_file());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn log_keeps_the_last_thirty_events_across_rotation() {
    let dir = std::env::temp_dir().join(format!("aheno history {}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let previous = (1..=35).map(|n| format!("{n}  event {n}\n")).collect::<String>();
    fs::write(dir.join("windows.previous.log"), previous).unwrap();
    fs::write(dir.join("windows.log"), "36  event 36\npartial").unwrap();
    let out = Command::new(BIN).env("AHENO_HOME", &dir).arg("log").output().unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 30);
    for (line, n) in lines.iter().zip((7..=36).rev()) {
        assert!(line.ends_with(&format!("event {n}")), "{line}");
    }
}

#[test]
fn reports_bad_options_and_missing_programs() {
    let status = |args: &[&str]| Command::new(BIN).env("AHENO_JOB", "1").args(args).output().unwrap().status.code();
    assert_eq!(status(&["setup"]), Some(2));
    assert_eq!(status(&["run", "--slots", "many"]), Some(2));
    assert_eq!(status(&["run", "no-such-aheno-program.exe"]), Some(127));

    for command in ["status", "check", "hook"] {
        let out = Command::new(BIN).args([command, "--help"]).output().unwrap();
        assert!(out.status.success(), "{command}: {out:?}");
        assert!(String::from_utf8_lossy(&out.stdout).contains("aheno check [--json]"), "{command}: {out:?}");
    }

    let out = Command::new(BIN).args(["status", "extra"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("not supported"), "{out:?}");

    let out = Command::new(BIN).args(["check", "--wat"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("not supported"), "{out:?}");
}

#[test]
#[cfg(debug_assertions)]
fn check_answers_agents_and_a_job_waits_for_memory() {
    let dir = std::env::temp_dir().join(format!("aheno memory {}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let free = dir.join("free");
    let set = |percent: &str| fs::write(&free, percent).unwrap();
    let aheno = |args: &[&str]| {
        let mut c = Command::new(BIN);
        c.env("AHENO_HOME", &dir).env("AHENO_TEST_FREE", &free).env_remove("AHENO_JOB").args(args);
        c
    };
    for (percent, word, code) in [("80", "go", 0), ("20", "careful", 0), ("10", "wait", 75), ("?", "careful", 0)] {
        set(percent);
        let out = aheno(&["check"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(text.starts_with(&format!("{word}: ")) && text.contains("handling: "), "{text}");
        assert_eq!(out.status.code(), Some(code));
        let out = aheno(&["check", "--json"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(text.starts_with(&format!("{{\"answer\":\"{word}\"")) && text.trim_end().ends_with('}'), "{text}");
        assert_eq!(out.status.code(), Some(code));
    }

    set("10");
    let mut job = aheno(&["run", "cmd.exe", "/d", "/c", "exit 7"]).stderr(Stdio::piped()).spawn().unwrap();
    let mut notice = String::new();
    BufReader::new(job.stderr.take().unwrap()).read_line(&mut notice).unwrap();
    assert!(notice.contains("out of memory"), "{notice}");
    assert!(job.try_wait().unwrap().is_none());
    // Not in between, when the file is empty for a moment.
    fs::write(dir.join("more"), "60").unwrap();
    fs::rename(dir.join("more"), &free).unwrap();
    assert_eq!(job.wait().unwrap().code(), Some(7));
    let log = aheno(&["log"]).output().unwrap();
    assert!(String::from_utf8_lossy(&log.stdout).contains("low memory"));
    // Nobody waits forever.
    set("10");
    assert_eq!(aheno(&["run", "--max-wait", "0", "cmd.exe", "/d", "/c", "exit 8"]).status().unwrap().code(), Some(8));
    fs::remove_dir_all(dir).unwrap();
}

/// What Windows really says.
#[test]
fn the_real_memory_is_a_percentage() {
    let mut check = Command::new(BIN);
    check.env_remove("AHENO_TEST_FREE");
    if !cfg!(debug_assertions) {
        // Release builds must ignore the debug fixture, even if it cannot be read.
        check.env("AHENO_TEST_FREE", "");
    }
    let out = check.args(["check", "--json"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let free = text.split("\"memory_free_percent\":").nth(1).and_then(|t| t.split(',').next()).unwrap();
    assert!((1..=100).contains(&free.parse::<u32>().unwrap()), "{text}");
}

#[test]
fn finds_a_batch_file_on_path() {
    let dir = std::env::temp_dir().join(format!("aheno path {}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("aheno-example.cmd"), "@echo off\r\necho found\r\n\"%AHENO_TEST_EXE%\" version %*\r\nexit /b 19\r\n")
        .unwrap();
    let run = |ext: &str| {
        Command::new(BIN)
            .env("AHENO_TEST_EXE", BIN)
            .env("PATH", &dir)
            .env("PATHEXT", ext)
            .env("AHENO_JOB", "1")
            .args(["run", "aheno-example", "say \"hi\" now"])
            .output()
            .unwrap()
    };
    assert_eq!(run(".BAT").status.code(), Some(127));
    let out = run(".BAT;.CMD");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "found");
    assert_eq!(out.status.code(), Some(19), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("got say \"hi\" now."), "{out:?}");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn status_only_looks() {
    let out = Command::new(BIN).arg("status").output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("AGENT"), "{out:?}");
}
