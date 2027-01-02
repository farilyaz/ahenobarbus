//! Opt in one agent at a time. A hook only waits. It never executes the
//! command it reads or changes the agent's permission decision.
use super::{free_percent, free_slot, slots_here, TOO_LITTLE};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr, thread,
    time::{Duration, Instant},
};

/// The longest wait for a turn, in seconds. The same as on a Mac in strict mode.
const LONGEST: u64 = 240;
/// A hook that an older version wrote has no `--wait`, and the agent stops it after 40 seconds.
const WITHOUT_A_NUMBER: u64 = 30;
/// Low memory alone is no reason to wait longer than this, the same as for `aheno run`.
const FOR_MEMORY: Duration = Duration::from_secs(60);
/// What the agent runs. Its own limit has to be longer than the wait: some agents block a
/// command when the hook runs out of time.
const HOOK: [&str; 3] = ["hook", "--wait", "240"];
const OLD_HOOK: [&str; 1] = ["hook"];
const TIMEOUT: u64 = 330;

fn group(agent: &str, program: &str, hook: &[&str]) -> io::Result<Value> {
    if agent == "claude" {
        return Ok(json!({"matcher": "Bash|PowerShell", "hooks": [
            {"type": "command", "command": program, "args": hook, "timeout": TIMEOUT}
        ]}));
    }
    // Codex accepts a command line. Avoid shell expansion inside double quotes.
    if program.contains(['"', '%', '$', '`', '!', '\n', '\r']) {
        return Err(io::Error::other("move aheno to a path without shell expansion characters"));
    }
    let command = format!("\"{}\" {}", program.replace('\\', "/"), hook.join(" "));
    if agent == "cursor" {
        return Ok(json!({"command": command, "timeout": TIMEOUT}));
    }
    Ok(json!({"matcher": "Bash", "hooks": [{"type": "command", "command": command, "timeout": TIMEOUT}]}))
}

fn settings(agent: &str) -> io::Result<PathBuf> {
    let (key, folder, file) = match agent {
        "codex" => ("CODEX_HOME", ".codex", "hooks.json"),
        "claude" => ("CLAUDE_CONFIG_DIR", ".claude", "settings.json"),
        "cursor" => ("USERPROFILE", ".cursor", "hooks.json"),
        _ => return Err(io::Error::other("choose claude, codex or cursor")),
    };
    let root = env::var_os(key)
        .filter(|_| agent != "cursor")
        .map(PathBuf::from)
        .or_else(|| env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(folder)))
        .filter(|p| p.is_absolute() && p.is_dir())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("cannot find the {agent} settings directory")))?;
    Ok(root.join(file))
}

/// Adds or removes our hook. One that an older version wrote is brought up to date, or removed too.
fn edit(doc: &mut Value, ours: Value, old: &Value, add: bool, cursor: bool) -> io::Result<bool> {
    let invalid = || io::Error::other("unexpected settings format, file left alone");
    let root = doc.as_object_mut().ok_or_else(invalid)?;
    let event = if cursor { "beforeShellExecution" } else { "PreToolUse" };
    if cursor && add && root.entry("version").or_insert(json!(1)) != &json!(1) {
        return Err(invalid());
    }
    if !add && root.get("hooks").and_then(|h| h.get(event)).is_none() {
        return Ok(false);
    }
    let events = root.entry("hooks").or_insert(json!({})).as_object_mut().ok_or_else(invalid)?;
    let groups = events.entry(event).or_insert(json!([])).as_array_mut().ok_or_else(invalid)?;
    let handler = |group: &Value| if cursor { group.clone() } else { group["hooks"][0].clone() };
    let (new, old) = (handler(&ours), handler(old));
    let (mut found, mut updated) = (false, false);
    let mut keep = |hook: &mut Value| {
        let is = |other: &Value| ["command", "type", "args"].iter().all(|key| hook[*key] == other[*key]);
        let outdated = is(&old);
        if !outdated && !is(&new) {
            return true;
        }
        found = true;
        if add && outdated {
            for key in ["command", "args", "timeout"] {
                if let Some(value) = new.get(key) {
                    hook[key] = value.clone();
                }
            }
            updated = true;
        }
        add
    };
    groups.retain_mut(|group| {
        if cursor {
            return keep(group);
        }
        let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
        let len = list.len();
        list.retain_mut(&mut keep);
        len == 0 || !list.is_empty()
    });
    if updated {
        return Ok(true);
    }
    if found == add {
        return Ok(false);
    }
    if add {
        groups.push(ours);
    } else if groups.is_empty() {
        events.shift_remove(event);
        if events.is_empty() {
            root.shift_remove("hooks");
        }
    }
    Ok(true)
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// MoveFileW never overwrites a file created by another writer.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    if unsafe { MoveFileW(wide(from).as_ptr(), wide(to).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

// Preserve access controls. Without a backup, error 1176 can lose the original.
fn replace(path: &Path, temp: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let backup = temp.with_extension("bak");
    if backup.try_exists()? || backup.is_symlink() {
        return Err(io::Error::other(format!("existing backup at {}", backup.display())));
    }
    let ok =
        unsafe { ReplaceFileW(wide(path).as_ptr(), wide(temp).as_ptr(), wide(&backup).as_ptr(), 0, ptr::null(), ptr::null()) };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(1177) && move_new(&backup, path).is_err() {
            return Err(io::Error::other(format!("could not restore settings from {}", backup.display())));
        }
        return Err(error);
    }
    if let Err(e) = fs::remove_file(&backup) {
        eprintln!("aheno: settings updated, backup left at {}: {e}", backup.display());
    }
    Ok(())
}

pub fn confirm(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO};
    let text: Vec<_> = text.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(ptr::null_mut(), text.as_ptr(), windows_sys::core::w!("aheno"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION)
            == IDYES
    }
}

pub fn configure(agent: &str, add: bool) -> io::Result<()> {
    let path = match settings(agent) {
        Err(e) if !add && e.kind() == io::ErrorKind::NotFound => return Ok(()),
        path => path?,
    };
    let exe = env::current_exe()?;
    let program = exe.to_str().ok_or_else(|| io::Error::other("invalid executable path"))?;
    let (ours, old) = (group(agent, program, &HOOK)?, group(agent, program, &OLD_HOOK)?);
    if path.is_symlink() {
        return Err(io::Error::other("settings file is a symlink, left alone"));
    }
    let before = read(&path)?;
    let mut doc = match &before {
        Some(bytes) => serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))?,
        None => json!({}),
    };
    if !edit(&mut doc, ours, &old, add, agent == "cursor")? {
        println!("No change to {}", path.display());
        return Ok(());
    }
    if add
        && !confirm(&format!(
            "Let aheno delay heavy {agent} commands for up to 4 minutes across your projects?\n\nProgram: {}\nSettings: {}",
            exe.display(),
            path.display()
        ))
    {
        return Err(io::Error::other("setup cancelled"));
    }
    // Write beside the original, then replace it in one step.
    let temp = path.with_extension(format!("aheno-{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&temp)?;
    let result = (|| {
        serde_json::to_writer_pretty(&mut f, &doc)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        drop(f);
        if read(&path)? != before {
            return Err(io::Error::other("settings changed during setup, try again"));
        }
        if before.is_some() {
            replace(&path, &temp)
        } else {
            move_new(&temp, &path)
        }
    })();
    if result.is_err() && (before.is_none() || path.is_file()) {
        let _ = fs::remove_file(temp);
    }
    result?;
    println!("Updated {}", path.display());
    if add && agent != "cursor" {
        println!("Start a new session and review the hook in /hooks.");
    }
    Ok(())
}

// Recognize common direct build commands without trying to evaluate shell code.
fn heavy(command: &str) -> bool {
    scan(&command.to_ascii_lowercase(), 2)
}

// Spaces in program paths and separators in echoed text are literal.
fn split_unquoted(line: &str, separator: fn(char) -> bool) -> impl Iterator<Item = &str> {
    let mut quote = None;
    line.split(move |c| {
        if quote == Some(c) {
            quote = None;
        } else if quote.is_none() {
            if !matches!(c, '"' | '\'') {
                return separator(c);
            }
            quote = Some(c);
        }
        false
    })
    .filter(|word| !word.is_empty())
}

fn scan(line: &str, shells_left: u8) -> bool {
    split_unquoted(line, |c| matches!(c, ';' | '|' | '&' | '\n')).any(|part| {
        let mut words = split_unquoted(part, char::is_whitespace);
        let name = words.next().unwrap_or("").trim_matches(['\'', '"']).rsplit(['/', '\\']).next().unwrap_or("");
        let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".cmd")).unwrap_or(name);
        if matches!(name, "cmd" | "powershell" | "pwsh" | "bash" | "sh") {
            if shells_left == 0 || !words.any(|w| matches!(w, "/c" | "-c" | "-lc" | "-command")) {
                return false;
            }
            let rest = words.collect::<Vec<_>>().join(" ");
            let inner = ['"', '\'']
                .into_iter()
                .find_map(|q| {
                    let inner = rest.strip_prefix(q)?.strip_suffix(q)?;
                    // cmd /c ""path with spaces" build" wraps the whole line.
                    // In /c "path with spaces" "build" the quotes belong to the arguments.
                    (inner.starts_with(q) || !inner.contains(q)).then_some(inner)
                })
                .unwrap_or(&rest);
            return scan(inner, shells_left - 1);
        }
        let mut sub = words.next().unwrap_or("").trim_matches(['"', '\'']);
        if sub == "run" && matches!(name, "npm" | "pnpm" | "yarn" | "bun") {
            sub = words.next().unwrap_or("").trim_matches(['"', '\'']);
        }
        match name {
            "cargo" => matches!(sub, "build" | "test" | "check" | "clippy" | "bench" | "run" | "b" | "t"),
            "dotnet" | "go" | "npm" | "pnpm" | "yarn" | "bun" => matches!(sub, "build" | "test" | "publish" | "lint"),
            "cmake" => sub == "--build",
            "python" | "py" => sub == "-m" && words.next() == Some("pytest"),
            "msbuild" | "ninja" | "make" | "rustc" | "pytest" | "tsc" => true,
            _ => false,
        }
    })
}

/// How long the hook may wait. A number it cannot read must not end in an error: agents block
/// the command then.
pub fn longest_wait(number: Option<&str>) -> Duration {
    Duration::from_secs(number.and_then(|n| n.parse().ok()).unwrap_or(WITHOUT_A_NUMBER).min(LONGEST))
}

/// Whether to wait on, given how long a slot has been free, if one is.
fn no_room(slot_free_for: Option<Duration>, free_percent: Option<u32>) -> bool {
    slot_free_for.is_none_or(|time| time < FOR_MEMORY && free_percent.is_some_and(|n| n <= TOO_LITTLE))
}

pub fn hook(longest: Duration) {
    let Ok(input) = serde_json::from_reader::<_, Value>(io::stdin().lock().take(1 << 20)) else { return };
    let cursor = input["hook_event_name"] == "beforeShellExecution";
    let line = if cursor {
        &input["command"]
    } else if matches!(input["tool_name"].as_str(), Some("Bash" | "PowerShell")) && !input["cursor_version"].is_string() {
        &input["tool_input"]["command"]
    } else {
        return;
    };
    if env::var_os("AHENO_JOB").is_none() && line.as_str().is_some_and(heavy) {
        let (start, slots) = (Instant::now(), slots_here());
        let mut free_since = None;
        while start.elapsed() < longest {
            free_since = match free_slot(slots) {
                Ok(None) => None,
                _ => free_since.or_else(|| Some(Instant::now())),
            };
            if !no_room(free_since.map(|t| t.elapsed()), free_percent()) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    if cursor {
        println!("{}", json!({"permission":"allow"}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What we write now, and what an older version wrote.
    fn both(agent: &str, program: &str) -> (Value, Value) {
        (group(agent, program, &HOOK).unwrap(), group(agent, program, &OLD_HOOK).unwrap())
    }

    #[test]
    fn settings_round_trip() {
        for agent in ["codex", "cursor", "claude"] {
            let cursor = agent == "cursor";
            let before = json!({"version":1,"hooks":{"other":[1]}});
            let mut doc = before.clone();
            let (ours, old) = both(agent, r"C:\Program Files\aheno.exe");
            assert!(edit(&mut doc, ours.clone(), &old, true, cursor).unwrap());
            assert!(!edit(&mut doc, ours.clone(), &old, true, cursor).unwrap());
            assert!(edit(&mut doc, ours, &old, false, cursor).unwrap());
            assert_eq!(before, doc);
        }
    }

    #[test]
    fn setup_updates_a_hook_of_an_older_version_and_uninstall_removes_it() {
        for agent in ["codex", "cursor", "claude"] {
            let cursor = agent == "cursor";
            let (ours, old) = both(agent, r"C:\Tools\aheno.exe");
            let (another, _) = both(agent, r"C:\Other\aheno.exe");
            let event = if cursor { "beforeShellExecution" } else { "PreToolUse" };
            let settings = |mut group: Value, timeout: u64| {
                let hook = if cursor { &mut group } else { &mut group["hooks"][0] };
                hook["timeout"] = json!(timeout);
                hook["note"] = json!("mine");
                json!({"version": 1, "hooks": {event: [group, another.clone()]}})
            };
            // Also when somebody changed the time: 90 seconds are too short for the longer wait.
            for timeout in [40, 90] {
                let mut doc = settings(old.clone(), timeout);
                assert!(edit(&mut doc, ours.clone(), &old, true, cursor).unwrap());
                assert_eq!(doc, settings(ours.clone(), TIMEOUT), "{agent}");
                assert!(!edit(&mut doc, ours.clone(), &old, true, cursor).unwrap());

                let mut doc = settings(old.clone(), timeout);
                assert!(edit(&mut doc, ours.clone(), &old, false, cursor).unwrap());
                assert_eq!(doc, json!({"version": 1, "hooks": {event: [another.clone()]}}), "{agent}");
            }
        }
    }

    #[test]
    fn the_wait_has_a_default_and_a_limit() {
        let wait = |number| longest_wait(number).as_secs();
        assert_eq!(wait(None), 30, "older settings stop the hook after 40 seconds");
        assert_eq!(wait(Some("many")), 30);
        assert_eq!(wait(Some("-1")), 30);
        assert_eq!(wait(Some("5")), 5);
        assert_eq!(wait(Some("100000")), 240);
        assert_eq!(wait(HOOK.last().copied()), 240);
        for agent in ["codex", "cursor", "claude"] {
            let (ours, _) = both(agent, r"C:\Tools\aheno.exe");
            let hook = if agent == "cursor" { &ours } else { &ours["hooks"][0] };
            assert!(hook["timeout"].as_u64().unwrap() > LONGEST, "{agent} must not stop a hook that still waits");
        }
    }

    #[test]
    fn low_memory_alone_delays_a_command_by_a_minute_at_most() {
        let free_for = |seconds| Some(Duration::from_secs(seconds));
        for memory in [Some(90), Some(5), None] {
            assert!(no_room(None, memory), "every slot is busy");
        }
        assert!(!no_room(free_for(0), Some(90)));
        assert!(!no_room(free_for(0), None));
        assert!(no_room(free_for(59), Some(TOO_LITTLE)));
        assert!(!no_room(free_for(60), Some(TOO_LITTLE)));
    }

    #[test]
    fn changed_timeout_does_not_duplicate_or_strand_a_hook() {
        for agent in ["codex", "claude", "cursor"] {
            let cursor = agent == "cursor";
            let (ours, old) = both(agent, r"C:\Tools\aheno.exe");
            let (other, old_other) = both(agent, r"C:\Other\aheno.exe");
            let mut doc = json!({});
            edit(&mut doc, ours.clone(), &old, true, cursor).unwrap();
            if cursor {
                doc["hooks"]["beforeShellExecution"][0]["timeout"] = json!(90);
                doc["hooks"]["beforeShellExecution"].as_array_mut().unwrap().push(other.clone());
            } else {
                let handlers = doc["hooks"]["PreToolUse"][0]["hooks"].as_array_mut().unwrap();
                handlers[0]["timeout"] = json!(90);
                handlers.push(other["hooks"][0].clone());
            }
            assert!(!edit(&mut doc, ours.clone(), &old, true, cursor).unwrap());
            assert!(edit(&mut doc, ours, &old, false, cursor).unwrap());
            let mut expected = json!({});
            edit(&mut expected, other, &old_other, true, cursor).unwrap();
            assert_eq!(doc, expected);
        }
    }

    #[test]
    fn publishing_settings_never_overwrites_a_new_file_or_an_existing_backup() {
        let dir = env::temp_dir().join(format!("aheno publish {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let temp = dir.join("settings.tmp");
        let backup = temp.with_extension("bak");
        fs::write(&path, "original").unwrap();
        fs::write(&temp, "updated").unwrap();
        fs::write(&backup, "older").unwrap();
        assert!(move_new(&temp, &path).is_err());
        assert!(replace(&path, &temp).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(fs::read_to_string(&backup).unwrap(), "older");
        fs::remove_file(&backup).unwrap();
        replace(&path, &temp).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "updated");
        assert!(!backup.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recognizes_common_windows_commands() {
        for line in [
            r#"& "C:\Program Files\dotnet\dotnet.exe" build"#,
            r#"cmd /d /c ""C:\Program Files\nodejs\npm.cmd" run build""#,
            r#"cmd /c "C:\Program Files\dotnet.exe" "build""#,
            "bash -lc 'cargo test'",
            r#"powershell.exe -Command "cd app; cargo test""#,
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -c "& 'C:\Program Files\dotnet.exe' test""#,
            r#"cmd.exe /d /c "cargo test""#,
            "pwsh -Command dotnet build",
            r"C:\bin\cargo.exe test",
            "cd app && npm.cmd run build",
            "dotnet test",
            "MSBuild.exe a.sln",
            "py -m pytest",
        ] {
            assert!(heavy(line), "{line}");
        }
        for line in [
            r#"echo "status && cargo test""#,
            "Write-Output 'a; npm run build'",
            "echo cargo build",
            "git status",
            "cargo fmt",
            "npm --version",
            "aheno run cargo test",
        ] {
            assert!(!heavy(line), "{line}");
        }
    }
}
