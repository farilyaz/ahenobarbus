//! Everything we ask Linux: memory, swap, heat and processes, all from /proc and /sys. No root needed.
//!
//! Slowing a job means keeping it on part of the cores. Lowering its priority would be simpler,
//! but without root nobody can raise it again, and a job must always get its full speed back.
use crate::{
    os::{self, refresh, usage_of, Id, Proc},
    policy::Vitals,
};
use std::{
    collections::HashMap,
    env, fs, mem,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

/// Where slowed jobs go, and what they make room on.
pub const CORES: &str = "fewer cores";
pub const FAST: &str = "the cores";

fn read(path: impl AsRef<Path>) -> String {
    // File names and arguments need not be valid text.
    String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned()
}

fn number(path: impl AsRef<Path>) -> Option<u64> {
    read(path).trim().parse().ok()
}

/// The number after `name` in files such as /proc/meminfo.
fn field(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|l| l.strip_prefix(name)?.trim_start_matches(':').split_whitespace().next()?.parse().ok())
}

// Memory

/// Total and available bytes. In a container, those of the container.
fn memory() -> (u64, u64) {
    let info = read("/proc/meminfo");
    let kb = |name| field(&info, name).unwrap_or(0) << 10;
    let (total, available) = (kb("MemTotal"), kb("MemAvailable"));
    // These files are only here in a container. The system itself has no limit.
    let group = Path::new("/sys/fs/cgroup");
    let limits = number(group.join("memory.max")).zip(number(group.join("memory.current")));
    match limits.filter(|(max, _)| *max < total) {
        Some((max, used)) => {
            let files = field(&read(group.join("memory.stat")), "inactive_file").unwrap_or(0);
            (max, available.min(max.saturating_sub(used.saturating_sub(files))))
        }
        None => (total, available),
    }
}

pub fn ram() -> u64 {
    static RAM: OnceLock<u64> = OnceLock::new();
    *RAM.get_or_init(|| Some(memory().0).filter(|n| *n > 0).unwrap_or(8 << 30))
}

/// Percent of free memory where pausing starts. 15% of a big computer is a lot, so there it is about 3 GB.
pub fn pause_below() -> i32 {
    let most = crate::policy::PAUSE_BELOW;
    if env::var_os("AHENO_TEST_VITALS").is_some() {
        return most;
    }
    ((3u64 << 30) * 100 / ram()).clamp(5, most as u64) as i32
}

/// Percent of the last ten seconds in which every program had to wait for memory.
fn stalled(pressure: &str) -> f32 {
    let full = pressure.lines().find(|l| l.starts_with("full "));
    full.and_then(|l| l.split("avg10=").nth(1)?.split(' ').next()?.parse().ok()).unwrap_or(0.0)
}

/// As macOS counts: 1 normal, 2 warning, 4 critical.
fn level(stalled: f32) -> i32 {
    match stalled {
        s if s >= 20.0 => 4,
        s if s >= 5.0 => 2,
        _ => 1,
    }
}

/// Swap that is only compressed memory, as on Fedora, never touches the disk.
fn swap_is_compressed() -> bool {
    let all = read("/proc/swaps");
    let mut areas = all.lines().skip(1).peekable();
    areas.peek().is_some() && areas.all(|l| l.starts_with("/dev/zram"))
}

fn swap_traffic() -> u64 {
    let all = read("/proc/vmstat");
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    (field(&all, "pswpin ").unwrap_or(0) + field(&all, "pswpout ").unwrap_or(0)) * page
}

/// Bytes moved between memory and the disk since the start, both ways.
pub fn swapped() -> u64 {
    if swap_is_compressed() {
        0
    } else {
        swap_traffic()
    }
}

/// Bytes compressed to make room, or unpacked again.
pub fn squeezed() -> u64 {
    if swap_is_compressed() {
        swap_traffic()
    } else {
        0
    }
}

/// Free space where you work. If we cannot tell, assume enough.
fn disk_mb() -> u64 {
    let home = std::ffi::CString::new(env::var("HOME").unwrap_or("/".into())).unwrap_or_default();
    let mut s: libc::statvfs = unsafe { mem::zeroed() };
    if unsafe { libc::statvfs(home.as_ptr(), &mut s) } != 0 {
        return 99_999;
    }
    #[allow(clippy::unnecessary_cast)] // Narrower on some chips.
    let free = s.f_bavail as u64 * s.f_frsize as u64;
    free >> 20
}

// Heat

/// A sensor of the processor: its file, and from how many degrees on it is warm and hot.
struct Sensor {
    file: PathBuf,
    warm: f32,
    hot: f32,
}

fn degrees(file: &Path) -> Option<f32> {
    read(file).trim().parse::<f32>().ok().map(|n| n / 1000.0).filter(|n| (1.0..150.0).contains(n))
}

/// Each maker draws the line elsewhere. `limit`: where the chip says that it gets dangerous.
fn limits(chip: &str, limit: Option<f32>) -> (f32, f32) {
    match chip {
        // Made to work at 95 degrees, and it says no limit.
        "k10temp" | "zenpower" => (96.0, 100.0),
        // Small boards slow down long before the limit that they name.
        "cpu_thermal" | "soc_thermal" => (78.0, 84.0),
        _ => {
            let limit = limit.filter(|l| (70.0..=110.0).contains(l)).unwrap_or(100.0);
            (limit - 8.0, limit - 2.0)
        }
    }
}

fn sensors() -> &'static [Sensor] {
    static SENSORS: OnceLock<Vec<Sensor>> = OnceLock::new();
    SENSORS.get_or_init(|| {
        let mut out = vec![];
        for chip in fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten().map(|d| d.path()) {
            let name = read(chip.join("name")).trim().to_string();
            if ["coretemp", "k10temp", "zenpower", "cpu_thermal", "soc_thermal"].contains(&name.as_str()) {
                // The first is the whole processor. The others are single cores, hot for a moment all the time.
                let (warm, hot) = limits(&name, degrees(&chip.join("temp1_crit")));
                out.push(Sensor { file: chip.join("temp1_input"), warm, hot });
            }
        }
        if out.is_empty() {
            for zone in fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten().map(|d| d.path()) {
                let kind = read(zone.join("type")).trim().to_lowercase();
                if kind == "x86_pkg_temp" || kind.starts_with("cpu") {
                    let (warm, hot) = limits(if kind == "x86_pkg_temp" { "" } else { "cpu_thermal" }, None);
                    out.push(Sensor { file: zone.join("temp"), warm, hot });
                }
            }
        }
        out
    })
}

/// 0 fine, 1 warm, 2 hot, 3 far too hot. Many virtual machines have no sensor, and then it is always 0.
fn thermal() -> u64 {
    // A chip jumps up and down by 20 degrees within a second. What counts is how warm it stays.
    static SMOOTH: Mutex<Option<(Instant, Vec<f32>)>> = Mutex::new(None);
    let sensors = sensors();
    if sensors.is_empty() {
        return 0;
    }
    let now: Vec<f32> = sensors.iter().map(|s| degrees(&s.file).unwrap_or(0.0)).collect();
    let mut last = SMOOTH.lock().unwrap_or_else(|e| e.into_inner());
    let smooth = match last.take() {
        Some((at, was)) => {
            let part = 1.0 - (-at.elapsed().as_secs_f32() / 8.0).exp();
            was.iter().zip(&now).map(|(was, now)| was + (now - was) * part).collect()
        }
        None => now,
    };
    let worst = sensors.iter().zip(&smooth).map(|(s, t)| heat(*t, s.warm, s.hot)).max().unwrap_or(0);
    *last = Some((Instant::now(), smooth));
    worst
}

fn heat(degrees: f32, warm: f32, hot: f32) -> u64 {
    match degrees {
        t if t >= hot + 8.0 => 3,
        t if t >= hot => 2,
        t if t >= warm => 1,
        _ => 0,
    }
}

pub fn vitals() -> Vitals {
    let ((total, available), info) = (memory(), read("/proc/meminfo"));
    let kb = |name| field(&info, name).unwrap_or(0) << 10;
    Vitals {
        level: level(stalled(&read("/proc/pressure/memory"))),
        free_pct: if total == 0 { 100 } else { (available as u128 * 100 / total as u128) as i32 },
        swap_used: kb("SwapTotal").saturating_sub(kb("SwapFree")),
        thermal: thermal(),
        disk_mb: disk_mb(),
    }
}

/// Seconds since something was last typed in a terminal of yours. Linux has no common way to ask
/// about the whole desktop.
pub fn untouched() -> f64 {
    let uid = unsafe { libc::getuid() };
    let files = ["/dev/pts", "/dev"].iter().flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten());
    let typed = files
        .filter(|f| {
            let (path, name) = (f.path(), f.file_name());
            let name = name.to_string_lossy();
            path.starts_with("/dev/pts") || name.strip_prefix("tty").is_some_and(|n| n.parse::<u8>().is_ok())
        })
        .filter_map(|f| f.metadata().ok())
        .filter(|m| m.uid() == uid)
        .filter_map(|m| m.accessed().ok());
    typed.max().map_or(f64::MAX, |at| SystemTime::now().duration_since(at).unwrap_or_default().as_secs_f64())
}

// Cores

/// CPU time of each core since the start: user, system, idle, nice.
pub fn core_ticks() -> Vec<[u32; 4]> {
    cores_in(&read("/proc/stat"))
}

fn cores_in(stat: &str) -> Vec<[u32; 4]> {
    let one = |l: &str| {
        let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|n| n.parse().ok()).collect();
        let at = |i: usize| n.get(i).copied().unwrap_or(0);
        // Waiting for the disk is idle too.
        [at(0), at(2) + at(5) + at(6), at(3) + at(4), at(1)].map(|n| n as u32)
    };
    stat.lines().filter(|l| l.starts_with("cpu") && !l.starts_with("cpu ")).map(one).collect()
}

/// `0-3,8` is 0, 1, 2, 3 and 8.
fn list(text: &str) -> Vec<usize> {
    let part = |p: &str| {
        let (from, to) = p.split_once('-').unwrap_or((p, p));
        Some(from.trim().parse().ok()?..=to.trim().parse().ok()?)
    };
    text.trim().split(',').filter_map(part).flatten().collect()
}

struct Cores {
    all: Vec<usize>,
    /// Where slowed jobs go.
    slow: Vec<usize>,
    /// Those really are slower and cooler, as in many newer laptops.
    cool: bool,
}

/// `strength`: how fast each core is, if they differ. `twins`: cores that share their hardware.
fn divide(all: &[usize], strength: impl Fn(usize) -> u64, twins: impl Fn(usize) -> Vec<usize>) -> Cores {
    let most = all.iter().map(|c| strength(*c)).max().unwrap_or(0);
    let weak: Vec<usize> = all.iter().copied().filter(|c| strength(*c) < most).collect();
    if !weak.is_empty() {
        return Cores { all: all.to_vec(), slow: weak, cool: true };
    }
    // Twins stay together: a job on one of them slows the other down.
    let mut groups: Vec<Vec<usize>> = vec![];
    for c in all {
        if !groups.iter().any(|g| g.contains(c)) {
            let mut group: Vec<usize> = twins(*c).into_iter().filter(|t| all.contains(t)).collect();
            if !group.contains(c) {
                group = vec![*c];
            }
            groups.push(group);
        }
    }
    let keep = groups.len().div_ceil(2);
    let mut slow = if groups.len() > 1 { groups[keep..].concat() } else { all.to_vec() };
    slow.sort();
    Cores { all: all.to_vec(), slow, cool: false }
}

fn cores() -> &'static Cores {
    static CORES: OnceLock<Cores> = OnceLock::new();
    CORES.get_or_init(|| {
        // What the first process may use, as we may be slowed ourselves.
        let all = allowed(1).or_else(|| allowed(0)).unwrap_or_default();
        let small = list(&read("/sys/devices/cpu_atom/cpus"));
        let cpu = |c: usize| PathBuf::from(format!("/sys/devices/system/cpu/cpu{c}"));
        let strength = |c: usize| if small.contains(&c) { 1 } else { number(cpu(c).join("cpu_capacity")).unwrap_or(1024) };
        divide(&all, strength, |c| list(&read(cpu(c).join("topology/thread_siblings_list"))))
    })
}

/// Some chips have slower cores that make little heat.
pub fn has_cool_cores() -> bool {
    cores().cool
}

pub fn fast_cores() -> usize {
    match cores() {
        c if c.cool => c.all.len() - c.slow.len(),
        _ => i32::MAX as usize,
    }
}

pub fn is_fast(core: usize, _: usize) -> bool {
    !cores().cool || !cores().slow.contains(&core)
}

/// The cores a process or thread may use.
fn allowed(pid: i32) -> Option<Vec<usize>> {
    let mut set: libc::cpu_set_t = unsafe { mem::zeroed() };
    let ok = unsafe { libc::sched_getaffinity(pid, mem::size_of_val(&set), &mut set) } == 0;
    ok.then(|| (0..libc::CPU_SETSIZE as usize).filter(|c| unsafe { libc::CPU_ISSET(*c, &set) }).collect())
}

fn allow(pid: i32, cores: &[usize]) -> bool {
    let mut set: libc::cpu_set_t = unsafe { mem::zeroed() };
    cores.iter().for_each(|c| unsafe { libc::CPU_SET(*c, &mut set) });
    unsafe { libc::sched_setaffinity(pid, mem::size_of_val(&set), &set) == 0 }
}

fn is_slow(pid: i32) -> bool {
    let c = cores();
    c.slow.len() < c.all.len() && allowed(pid).as_ref() == Some(&c.slow)
}

/// Keeps a process on part of the cores, or lets it use all of them again. What it starts
/// afterwards inherits this. Threads that chose their cores themselves are left alone.
pub fn set_slow(id: Id, slow: bool) -> bool {
    let cores = cores();
    if cores.slow.len() == cores.all.len() || id_of(id.pid) != Some(id) {
        return false;
    }
    let (from, to) = if slow { (&cores.all, &cores.slow) } else { (&cores.slow, &cores.all) };
    // Again, for threads that started meanwhile.
    for _ in 0..3 {
        let threads = fs::read_dir(format!("/proc/{}/task", id.pid)).into_iter().flatten().flatten();
        let threads = threads.filter_map(|t| t.file_name().to_str()?.parse::<i32>().ok());
        let moved = threads.filter(|t| allowed(*t).as_ref() == Some(from) && allow(*t, to)).count();
        if moved == 0 {
            break;
        }
    }
    true
}

// Processes

/// What /proc/<pid>/stat says. The name may hold spaces and brackets.
struct Stat {
    name: String,
    state: char,
    ppid: i32,
    tty: bool,
    own: u64,
    children: u64,
    start: u64,
}

fn per_second() -> u64 {
    static HZ: OnceLock<u64> = OnceLock::new();
    *HZ.get_or_init(|| unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64)
}

fn parse(text: &str, hz: u64) -> Option<Stat> {
    let (from, to) = (text.find('(')?, text.rfind(')')?);
    let rest: Vec<&str> = text.get(to + 1..)?.split_whitespace().collect();
    let n = |i: usize| rest.get(i).and_then(|n| n.parse::<i64>().ok());
    let ns = |ticks: i64| ticks.max(0) as u64 * (1_000_000_000 / hz);
    Some(Stat {
        name: text.get(from + 1..to)?.into(),
        state: rest.first()?.chars().next()?,
        ppid: n(1)? as i32,
        tty: n(4)? != 0,
        own: ns(n(11)? + n(12)?),
        children: ns(n(13)? + n(14)?),
        start: ns(n(19)?) / 1000,
    })
}

fn stat(pid: i32) -> Option<Stat> {
    parse(&read(format!("/proc/{pid}/stat")), per_second())
}

pub fn id_of(pid: i32) -> Option<Id> {
    stat(pid).filter(|s| s.state != 'Z' && s.state != 'X').map(|s| Id { pid, start: s.start })
}

pub fn is_stopped(pid: i32) -> bool {
    stat(pid).is_some_and(|s| s.state == 'T')
}

/// Memory, how much of it is in swap, CPU time with ended children, and without.
pub fn usage(pid: i32) -> (u64, u64, u64, u64) {
    let (Some(s), status) = (stat(pid), read(format!("/proc/{pid}/status"))) else { return (0, 0, 0, 0) };
    let kb = |name| field(&status, name).unwrap_or(0) << 10;
    // Without files, which many programs share and which cost nothing to drop.
    let away = kb("VmSwap");
    (kb("RssAnon") + kb("RssShmem") + away, away, s.own + s.children, s.own)
}

const INTERPRETERS: &[&str] = &["node", "nodejs", "bun", "deno", "python", "ruby", "perl"];

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Linux calls a script by its file, and newer versions of Node call themselves `MainThread`. As on a
/// Mac we want the program that runs it, except for agents, many of which are scripts.
fn name_of(short: String, path: &str, args: impl Fn() -> Vec<String>) -> String {
    let program = file_name(path);
    if crate::jobs::is_agent_name(&short) || program.is_empty() {
        return short;
    }
    if INTERPRETERS.iter().any(|i| program.starts_with(i)) {
        let script = args().get(1).map(|s| file_name(s).trim_end_matches(".js").to_string());
        return script.filter(|s| crate::jobs::is_agent_name(s)).unwrap_or(if program == "nodejs" {
            "node".into()
        } else {
            program.into()
        });
    }
    // Cut off after 15 letters.
    if short.len() == 15 && program.starts_with(&short) {
        return program.into();
    }
    short
}

pub fn processes() -> HashMap<i32, Proc> {
    let me = unsafe { libc::getuid() };
    let mut out = HashMap::new();
    let pids = fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|d| {
        let pid = d.file_name().to_str()?.parse::<i32>().ok()?;
        Some((pid, d.metadata().ok()?.uid()))
    });
    for (pid, uid) in pids {
        let Some(s) = stat(pid).filter(|s| s.state != 'Z' && s.state != 'X') else { continue };
        let mine = uid == me;
        let (mem, away, cpu_ns, own_ns) = if mine { usage_of(pid, s.start) } else { (0, 0, 0, 0) };
        let name = if mine { name_of(s.name, &os::path(pid), || os::args(pid)) } else { s.name };
        let stopped = s.state == 'T';
        let id = Id { pid, start: s.start };
        out.insert(
            pid,
            Proc { id, ppid: s.ppid, uid, name, stopped, slowed: mine && is_slow(pid), tty: s.tty, mem, away, cpu_ns, own_ns },
        );
    }
    // Whatever loses its parent goes to the first process, or to a helper of it.
    let helpers: Vec<i32> = out.values().filter(|p| adopts(&p.name)).map(|p| p.id.pid).collect();
    out.values_mut().filter(|p| helpers.contains(&p.ppid)).for_each(|p| p.ppid = 1);
    refresh(&out);
    out
}

fn adopts(name: &str) -> bool {
    // The last two are in Windows, where Linux runs inside WSL.
    ["systemd", "init"].contains(&name) || name.starts_with("Relay(") || name.starts_with("SessionLeader")
}

/// Jobs that left the one that started them, but still use only part of the cores.
pub fn still_slow(all: &HashMap<i32, Proc>, since: u64) -> Vec<Id> {
    all.values().filter(|p| p.slowed && p.ppid == 1 && p.id.start >= since).map(|p| p.id).collect()
}

pub fn folder(pid: i32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

/// Paths of the files a process has open.
pub fn open_files(pid: i32) -> Vec<String> {
    let all = fs::read_dir(format!("/proc/{pid}/fd")).into_iter().flatten().flatten();
    all.filter_map(|f| Some(fs::read_link(f.path()).ok()?.to_string_lossy().into_owned()))
        .filter(|f| f.starts_with('/'))
        .collect()
}

/// There is no common way to ask.
pub fn front_app() -> Option<i32> {
    None
}

/// How many arguments a process has, and then those and its environment, each ending in a zero.
pub fn started_with(pid: i32) -> (usize, Vec<u8>) {
    let mut all = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    if all.last().is_some_and(|b| *b != 0) {
        all.push(0);
    }
    let n = all.iter().filter(|b| **b == 0).count();
    all.extend(fs::read(format!("/proc/{pid}/environ")).unwrap_or_default());
    (n, all)
}

pub fn ask_path(pid: i32) -> String {
    let path = fs::read_link(format!("/proc/{pid}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    path.strip_suffix(" (deleted)").unwrap_or(&path).into()
}

/// Services of this person: pid and name.
pub fn services() -> HashMap<i32, String> {
    let ask = ["show", "*", "--type=service", "--state=running", "--property=MainPID,Id"];
    services_in(&crate::login::systemctl(&ask).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}

fn services_in(text: &str) -> HashMap<i32, String> {
    let one = |block: &str| {
        let value = |key: &str| block.lines().find_map(|l| l.strip_prefix(key));
        let pid = value("MainPID=")?.parse().ok().filter(|p| *p > 0)?;
        Some((pid, value("Id=")?.trim_end_matches(".service").to_string()))
    };
    text.split("\n\n").filter_map(one).collect()
}

/// Processes start on a clock that begins with the computer, as nobody can set that one.
pub fn wall(at: u64) -> u64 {
    let real = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_micros() as u64;
    (real + at).saturating_sub(now())
}

/// Microseconds, on the same clock as the start of a process.
pub fn now() -> u64 {
    let mut t: libc::timespec = unsafe { mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.max(0) as u32).as_micros() as u64
}

/// Which system and computer this is, for reports.
pub fn about() -> String {
    let release = read("/etc/os-release");
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"');
    format!("{name}, {}, {} cores", env::consts::ARCH, cores().all.len())
}

/// Drivers each say it in their own way, or not at all.
pub fn graphics() -> HashMap<i32, u64> {
    HashMap::new()
}

/// Apps that people have open next to their agents, by their program.
pub fn app_name(path: &str) -> Option<&'static str> {
    const APPS: &[(&str, &str)] = &[
        ("firefox", "Firefox"),
        ("firefox-bin", "Firefox"),
        ("chrome", "Chrome"),
        ("chromium", "Chromium"),
        ("brave", "Brave"),
        ("code", "VS Code"),
        ("codium", "VSCodium"),
        ("cursor", "Cursor"),
        ("zed-editor", "Zed"),
        ("slack", "Slack"),
        ("Discord", "Discord"),
        ("spotify", "Spotify"),
        ("thunderbird", "Thunderbird"),
        ("thunderbird-bin", "Thunderbird"),
        ("soffice.bin", "LibreOffice"),
        ("gimp", "GIMP"),
        ("blender", "Blender"),
        ("obs", "OBS"),
    ];
    APPS.iter().find(|(program, _)| *program == file_name(path)).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_process_whatever_its_name() {
        let line = "42 (a (b) c) T 7 42 42 34816 42 4194304 100 0 0 0 150 50 30 20 20 0 1 0 12345 1000 200";
        let s = parse(line, 100).unwrap();
        assert_eq!((s.name.as_str(), s.state, s.ppid, s.tty), ("a (b) c", 'T', 7, true));
        assert_eq!((s.own, s.children, s.start), (2_000_000_000, 500_000_000, 123_450_000));
        assert!(parse("", 100).is_none() && parse("1 (x) S 1", 100).is_none());
    }
    #[test]
    fn scripts_are_called_by_the_program_that_runs_them() {
        let name =
            |short: &str, path: &str, args: &[&str]| name_of(short.into(), path, || args.iter().map(|a| a.to_string()).collect());
        assert_eq!(name("vite", "/usr/bin/node", &["node", "/x/bin/vite"]), "node");
        assert_eq!(name("MainThread", "/usr/bin/nodejs", &["node", "/x/server.js"]), "node");
        assert_eq!(name("MainThread", "/usr/bin/node", &["node", "/usr/bin/gemini"]), "gemini");
        assert_eq!(name("claude", "/usr/bin/node", &[]), "claude");
        assert_eq!(name("pytest", "/usr/bin/python3.12", &["python3", "/usr/bin/pytest"]), "python3.12");
        assert_eq!(name("a-very-long-nam", "/opt/a-very-long-name", &[]), "a-very-long-name");
        assert_eq!(name("sh", "/usr/bin/busybox", &[]), "sh");
    }
    #[test]
    fn divides_the_cores() {
        let alone = |c: usize| vec![c];
        let four = divide(&[0, 1, 2, 3], |_| 1024, alone);
        assert_eq!((four.slow, four.cool), (vec![2, 3], false));
        // 0 and 4 are the same core.
        let twins = divide(&[0, 1, 2, 3, 4, 5, 6, 7], |_| 1024, |c| vec![c % 4, c % 4 + 4]);
        assert_eq!(twins.slow, [2, 3, 6, 7]);
        let mixed = divide(&[0, 1, 2, 3], |c| if c > 0 { 400 } else { 1024 }, alone);
        assert_eq!((mixed.slow, mixed.cool), (vec![1, 2, 3], true));
        assert_eq!(divide(&[0], |_| 1, alone).slow, [0], "one core cannot be divided");
        assert_eq!(divide(&[0, 1], |_| 1, |_| vec![0, 1]).slow, [0, 1]);
        assert_eq!(list("0-2,5\n"), [0, 1, 2, 5]);
        assert!(list("").is_empty());
    }
    #[test]
    fn a_slowed_job_gets_all_its_cores_back() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let id = id_of(child.id() as i32).unwrap();
        let c = cores();
        let before = allowed(id.pid).unwrap();
        if before == c.all && c.slow != c.all {
            assert!(set_slow(id, true));
            assert_eq!(allowed(id.pid).unwrap(), c.slow);
            assert!(set_slow(id, false));
            assert_eq!(allowed(id.pid).unwrap(), c.all);
            // What you chose yourself stays.
            assert!(allow(id.pid, &c.all[..1]));
            set_slow(id, true);
            set_slow(id, false);
            assert_eq!(allowed(id.pid).unwrap(), c.all[..1]);
        }
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(id_of(id.pid).is_none());
    }
    #[test]
    fn knows_this_computer() {
        let v = vitals();
        assert!((1..=100).contains(&v.free_pct) && ram() > 256 << 20 && v.disk_mb > 0, "{v:?}");
        assert!(!core_ticks().is_empty() && (5..=15).contains(&pause_below()) && about().contains("cores"));
        let me = std::process::id() as i32;
        let all = processes();
        assert!(all[&me].mem > 0 && !os::args(me).is_empty() && folder(me).is_some());
        assert!(now() >= all[&me].id.start && now() - all[&me].id.start < 600_000_000);
    }
    #[test]
    fn understands_pressure_and_heat() {
        let text = "some avg10=31.00 avg60=2 avg300=0 total=9\nfull avg10=21.50 avg60=1 avg300=0 total=5\n";
        assert_eq!((stalled(text), level(21.5), level(6.0), level(0.0)), (21.5, 4, 2, 1));
        assert_eq!(stalled(""), 0.0, "older systems do not say");
        let (warm, hot) = limits("coretemp", Some(100.0));
        assert_eq!([70.0, 93.0, 99.0, 110.0].map(|t| heat(t, warm, hot)), [0, 1, 2, 3]);
        assert_eq!(heat(95.0, limits("k10temp", None).0, limits("k10temp", None).1), 0, "normal for this one");
    }
    #[test]
    fn reads_services_and_cores() {
        let text = "MainPID=812\nId=local.codex.search.service\n\nId=x.service\nMainPID=0\n\nId=y.service\nMainPID=9\n";
        let all = services_in(text);
        assert_eq!((all.len(), all[&812].as_str(), all[&9].as_str()), (2, "local.codex.search", "y"));
        let stat = "cpu  9 9 9 9\ncpu0 10 1 5 100 7 2 1 0 0 0\ncpu1 1 2 3 4 5 6 7\nintr 5\n";
        assert_eq!(cores_in(stat), [[10, 8, 107, 1], [1, 16, 9, 2]]);
    }
}
