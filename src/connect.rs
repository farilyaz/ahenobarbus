//! Adds `aheno hook` to the settings of Claude Code, Codex and Cursor, and takes it out again.
use serde_json::{json, Map, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Settings files of the agents that are installed here.
pub fn files(home: &Path) -> Vec<PathBuf> {
    [(".claude", "settings.json"), (".codex", "hooks.json"), (".cursor", "hooks.json")]
        .iter()
        .filter(|(folder, _)| home.join(folder).is_dir())
        .map(|(folder, file)| home.join(folder).join(file))
        .collect()
}

/// Cursor has a format of its own: https://cursor.com/docs/hooks
fn is_cursor(path: &Path) -> bool {
    path.parent().is_some_and(|folder| folder.ends_with(".cursor"))
}

fn ours(hook: &Value) -> bool {
    hook["command"].as_str().is_some_and(|c| c.contains("aheno") && c.ends_with(" hook"))
}

fn without(mut settings: Value, cursor: bool) -> Value {
    let Some(events) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return settings };
    let event = if cursor { "beforeShellExecution" } else { "PreToolUse" };
    let Some(groups) = events.get_mut(event).and_then(Value::as_array_mut) else { return settings };
    let before = groups.len();
    groups.retain_mut(|g| {
        if cursor {
            return !g["command"].as_str().is_some_and(|c| c.starts_with('\'') && c.ends_with("/aheno' hook"));
        }
        let Some(hooks) = g.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
        let had = hooks.len();
        hooks.retain(|h| !ours(h));
        hooks.len() == had || !hooks.is_empty()
    });
    // Clean up only what we emptied ourselves.
    if groups.is_empty() && before > 0 {
        events.shift_remove(event);
        if events.is_empty() {
            settings.as_object_mut().map(|s| s.shift_remove("hooks"));
        }
    }
    settings
}

fn with(settings: Value, program: &str, cursor: bool) -> Option<Value> {
    let mut settings = without(settings, cursor);
    let all = settings.as_object_mut()?;
    if cursor && *all.entry("version").or_insert(json!(1)) != 1 {
        return None;
    }
    let events = all.entry("hooks").or_insert_with(|| json!({})).as_object_mut()?;
    let event = if cursor { "beforeShellExecution" } else { "PreToolUse" };
    let groups = events.entry(event).or_insert_with(|| json!([])).as_array_mut()?;
    let command = format!("'{}' hook", program.replace('\'', r"'\''"));
    if cursor {
        groups.push(json!({ "command": command, "timeout": 330 }));
        return Some(settings);
    }
    let hook =
        json!({ "type": "command", "command": command, "timeout": 330, "statusMessage": "Checking for room on this computer" });
    groups.push(json!({ "matcher": "Bash|Agent|Task|spawn_agent", "hooks": [hook] }));
    Some(settings)
}

/// Nothing is left but what every file of this kind starts with.
fn is_blank(settings: &Value, cursor: bool) -> bool {
    settings.as_object().is_some_and(Map::is_empty) || (cursor && *settings == json!({ "version": 1 }))
}

fn read(path: &Path) -> io::Result<Value> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Value::Object(Map::new())),
        Err(e) => Err(e),
        Ok(text) if text.trim().is_empty() => Ok(Value::Object(Map::new())),
        Ok(text) => serde_json::from_str(&text).map_err(|e| odd(path, &e.to_string())),
    }
}

fn odd(path: &Path, why: &str) -> io::Error {
    io::Error::other(format!("left {} alone, it has an unexpected format: {why}", path.display()))
}

/// Replaces the file in one step, so a crash cannot leave half of it.
fn write(path: &Path, settings: &Value) -> io::Result<()> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let new = real.with_extension("aheno-new");
    fs::write(&new, serde_json::to_string_pretty(settings)? + "\n")?;
    if let Ok(old) = fs::metadata(&real) {
        fs::set_permissions(&new, old.permissions())?;
    }
    fs::rename(new, real)
}

pub fn add(path: &Path, program: &str) -> io::Result<()> {
    let new = with(read(path)?, program, is_cursor(path)).ok_or_else(|| odd(path, "unexpected hooks or version"))?;
    write(path, &new)
}

/// Returns whether there was something to take out.
pub fn remove(path: &Path) -> io::Result<bool> {
    let old = read(path)?;
    let new = without(old.clone(), is_cursor(path));
    if new == old {
        return Ok(false);
    }
    if is_blank(&new, is_cursor(path)) {
        fs::remove_file(path)?;
    } else {
        write(path, &new)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_settings_survive_and_ours_leave_no_trace() {
        let theirs = json!({ "matcher": "Bash", "hooks": [{ "type": "command", "command": "their-check hook" }] });
        for old in [
            json!({}),
            json!({ "model": "opus", "hooks": { "Stop": [] } }),
            json!({ "z": 1, "hooks": { "PreToolUse": [theirs] }, "a": 2 }),
            json!({ "hooks": { "PreToolUse": [] } }),
        ] {
            let new = with(old.clone(), "/a b/aheno", false).unwrap();
            assert_eq!(new["hooks"]["PreToolUse"].as_array().unwrap().iter().filter(|g| ours(&g["hooks"][0])).count(), 1);
            assert_eq!(with(new.clone(), "/a b/aheno", false).unwrap(), new, "adding twice changes nothing");
            let back = without(new, false);
            if old["hooks"]["PreToolUse"] != json!([]) {
                assert_eq!(back.to_string(), old.to_string());
            }
        }
        assert!(with(json!({ "hooks": "?" }), "x", false).is_none() && with(json!([]), "x", false).is_none());
    }
    #[test]
    fn cursor_gets_its_own_format() {
        assert!(is_cursor(Path::new("/me/.cursor/hooks.json")) && !is_cursor(Path::new("/me/.codex/hooks.json")));
        let new = with(json!({}), "/a b/aheno", true).unwrap();
        let hook = json!({ "command": "'/a b/aheno' hook", "timeout": 330 });
        assert_eq!(new, json!({ "version": 1, "hooks": { "beforeShellExecution": [hook] } }));
        assert_eq!(with(new.clone(), "/a b/aheno", true).unwrap(), new, "adding twice changes nothing");
        assert!(is_blank(&without(new, true), true), "a file that only we wrote goes away");

        let theirs = json!({ "command": "./hooks/check.sh", "matcher": "Shell" });
        for old in [
            json!({ "version": 1, "hooks": { "beforeShellExecution": [theirs], "stop": [{ "command": "./audit.sh" }] } }),
            json!({ "version": 1, "hooks": { "preToolUse": [theirs], "beforeShellExecution": [{"command":"my-aheno hook"}] } }),
        ] {
            let back = without(with(old.clone(), "/a b/aheno", true).unwrap(), true);
            assert_eq!(back.to_string(), old.to_string());
            assert!(!is_blank(&back, true));
        }
        for odd in [
            json!({"version":2}),
            json!([]),
            json!({ "version": 1, "hooks": [] }),
            json!({ "version": 1, "hooks": { "beforeShellExecution": {} } }),
        ] {
            assert!(with(odd, "x", true).is_none());
        }
    }
}
