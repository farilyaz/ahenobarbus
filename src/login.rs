//! Start at login, using a standard macOS LaunchAgent, or a systemd service of the user on Linux.
use std::{env, fs, io, path::PathBuf, process::Command};

#[cfg(target_os = "macos")]
pub const LABEL: &str = "io.github.farilyaz.ahenobarbus";
#[cfg(target_os = "linux")]
pub const LABEL: &str = "aheno.service";

#[cfg(target_os = "macos")]
fn file() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(format!("Library/LaunchAgents/{LABEL}.plist"))
}

/// Always this folder, whatever XDG_CONFIG_HOME says in one terminal and not in another.
#[cfg(target_os = "linux")]
fn file() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(format!(".config/systemd/user/{LABEL}"))
}

#[cfg(target_os = "macos")]
fn service(program: &str, flags: &[String]) -> String {
    let program = program.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let extra: String = flags.iter().map(|f| format!("<string>{f}</string>")).collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array><string>{program}</string><string>guard</string>{extra}</array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>30</integer>
  <key>ProcessType</key><string>Interactive</string>
</dict></plist>
"#
    )
}

#[cfg(target_os = "linux")]
fn service(program: &str, flags: &[String]) -> String {
    let program = program.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
    let extra: String = flags.iter().map(|f| format!(" {f}")).collect();
    format!(
        r#"[Unit]
Description=aheno, a load balancer for AI agents
Documentation=https://www.aheno.xyz

[Service]
ExecStart="{program}" guard{extra}
Environment=AHENO_SERVICE=1
Restart=on-failure
RestartSec=30
TimeoutStopSec=20

[Install]
WantedBy=default.target
"#
    )
}

/// Is it installed, and does it do more than watch?
pub fn acts() -> bool {
    fs::read_to_string(file()).is_ok_and(|text| text.contains("--enforce"))
}

/// Did the system start us, so that it also starts us again?
pub fn started_us() -> bool {
    if cfg!(target_os = "linux") {
        return env::var_os("AHENO_SERVICE").is_some();
    }
    env::var_os("XPC_SERVICE_NAME").is_some_and(|n| n.to_string_lossy().starts_with(LABEL))
}

/// Tests must never turn on a real guard. Only a debug build lets them pretend.
fn manager(real: &str) -> Command {
    let pretend = env::var("AHENO_TEST_LAUNCHCTL").ok().filter(|_| cfg!(debug_assertions));
    Command::new(pretend.as_deref().unwrap_or(real))
}

#[cfg(target_os = "macos")]
fn launchctl(args: &[&str]) -> bool {
    manager("/bin/launchctl").args(args).output().is_ok_and(|o| o.status.success())
}

#[cfg(target_os = "macos")]
fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}

/// Asks the systemd of this person.
#[cfg(target_os = "linux")]
pub fn systemctl(args: &[&str]) -> io::Result<std::process::Output> {
    let mut c = manager("systemctl");
    if env::var_os("XDG_RUNTIME_DIR").is_none() {
        // Missing after `su`, and in some agents.
        c.env("XDG_RUNTIME_DIR", format!("/run/user/{}", unsafe { libc::getuid() }));
    }
    c.arg("--user").args(args).output()
}

/// Where we are installed. A copy in a build folder may disappear at any time.
pub fn program() -> io::Result<PathBuf> {
    let program = crate::os::program()?;
    if program.components().any(|c| c.as_os_str() == "target") {
        return Err(io::Error::other("install the program first: cargo install --path ."));
    }
    Ok(program)
}

#[cfg(target_os = "macos")]
pub fn install(flags: &[String]) -> io::Result<()> {
    let program = program()?;
    let path = file();
    fs::create_dir_all(path.parent().expect("has a folder"))?;
    launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
    fs::write(&path, service(&program.to_string_lossy(), flags))?;
    if !launchctl(&["bootstrap", &domain(), &path.to_string_lossy()]) {
        fs::remove_file(&path)?;
        return Err(io::Error::other("macOS refused to start it. Is another guard already running?"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn install(flags: &[String]) -> io::Result<()> {
    let program = program()?;
    let path = file();
    let works = |args: &[&str]| systemctl(args).is_ok_and(|o| o.status.success());
    if !works(&["show-environment"]) {
        return Err(io::Error::other(
            "this needs systemd to run in the background, and that does not answer here. Without it, keep this running: aheno guard --enforce",
        ));
    }
    fs::create_dir_all(path.parent().expect("has a folder"))?;
    fs::write(&path, service(&program.to_string_lossy(), flags))?;
    if !(works(&["daemon-reload"]) && works(&["enable", LABEL]) && works(&["restart", LABEL])) {
        uninstall()?;
        return Err(io::Error::other("systemd refused to start it. Is another guard already running?"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn stop() {
    launchctl(&["bootout", &format!("{}/{LABEL}", domain())]);
}

#[cfg(target_os = "linux")]
fn stop() {
    if file().exists() {
        let _ = systemctl(&["disable", "--now", LABEL]);
    }
}

pub fn uninstall() -> io::Result<bool> {
    stop();
    match fs::remove_file(file()) {
        Ok(()) => {
            #[cfg(target_os = "linux")]
            let _ = systemctl(&["daemon-reload"]);
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_accepts_the_login_file() {
        let flags = ["--enforce".into(), "--cpu-cap".into(), "80".into()];
        let linux = cfg!(target_os = "linux");
        let path = std::env::temp_dir().join(format!("aheno-{}.{}", std::process::id(), if linux { "service" } else { "plist" }));
        // systemd also wants to find the program.
        let program = if linux { "/bin/sh" } else { "/a & b/<aheno>" };
        std::fs::write(&path, super::service(program, &flags)).unwrap();
        let mut check = std::process::Command::new(if linux { "systemd-analyze" } else { "plutil" });
        check.args(if linux { &["--user", "verify"][..] } else { &["-lint"][..] });
        let out = check.arg(&path).output();
        std::fs::remove_file(path).unwrap();
        // Not every Linux has systemd.
        if let Some(out) = out.ok().or_else(|| (!linux).then(|| panic!("plutil is always there"))) {
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
        if linux {
            assert!(super::service("/a 100%/$b", &[]).contains(r#"ExecStart="/a 100%%/$$b" guard"#));
        }
    }
}
