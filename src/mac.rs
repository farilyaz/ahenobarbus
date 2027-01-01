//! Everything we ask macOS: memory, swap, heat and processes. No root needed.
use crate::{
    os::{refresh, text, usage_of, Id, Proc},
    policy::Vitals,
};
use std::{collections::HashMap, ffi::CString, mem, ptr, sync::OnceLock, time::SystemTime};

/// Where slowed jobs go, and what they make room on.
pub const CORES: &str = "the slower cores";
pub const FAST: &str = "the fast cores";

#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

extern "C" {
    fn notify_register_check(name: *const libc::c_char, token: *mut libc::c_int) -> u32;
    fn notify_get_state(token: libc::c_int, state: *mut u64) -> u32;
    static mach_task_self_: u32;
    fn mach_host_self() -> u32;
    fn host_processor_info(host: u32, flavor: libc::c_int, cpus: *mut u32, info: *mut *mut u32, count: *mut u32) -> libc::c_int;
    fn proc_pidfdinfo(pid: libc::c_int, fd: i32, flavor: libc::c_int, buf: *mut libc::c_void, size: libc::c_int) -> libc::c_int;
    fn vm_deallocate(task: u32, address: usize, size: usize) -> libc::c_int;
    #[link_name = "mach_timebase_info"]
    fn timebase_info(info: *mut Timebase) -> libc::c_int;
}

const SLOWED_FLAG: u32 = 0x10000; // PROC_FLAG_EXT_DARWINBG
const PRIO_DARWIN_PROCESS: libc::c_int = 4;
const PRIO_DARWIN_BG: libc::c_int = 0x1000;

fn sysctl<T: Copy>(name: &str) -> Option<T> {
    let name = CString::new(name).ok()?;
    let mut out = mem::MaybeUninit::<T>::zeroed();
    let mut len = mem::size_of::<T>();
    let rc = unsafe { libc::sysctlbyname(name.as_ptr(), out.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0) };
    (rc == 0 && len == mem::size_of::<T>()).then(|| unsafe { out.assume_init() })
}

/// Such as `Mac14,2`, or the version of macOS.
fn sysctl_text(name: &str) -> String {
    let Ok(name) = std::ffi::CString::new(name) else { return String::new() };
    let mut out = [0u8; 64];
    let mut len = out.len();
    let rc = unsafe { libc::sysctlbyname(name.as_ptr(), out.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0) };
    let bytes = if rc == 0 { &out[..len.min(out.len())] } else { &[] };
    bytes.iter().take_while(|b| **b != 0).map(|b| *b as char).collect()
}

pub fn ram() -> u64 {
    sysctl::<u64>("hw.memsize").unwrap_or(8 << 30)
}

/// 0 nominal, 1 moderate, 2 heavy, 3 trapping, 4 sleeping.
fn thermal() -> u64 {
    static TOKEN: OnceLock<Option<i32>> = OnceLock::new();
    let token = TOKEN.get_or_init(|| {
        let name = CString::new("com.apple.system.thermalpressurelevel").unwrap();
        let mut t = 0;
        (unsafe { notify_register_check(name.as_ptr(), &mut t) } == 0).then_some(t)
    });
    let mut state = 0;
    match token {
        Some(t) if unsafe { notify_get_state(*t, &mut state) } == 0 => state,
        _ => 0,
    }
}

/// Free space where macOS keeps its swap files. If we cannot tell, assume enough.
fn disk_mb() -> u64 {
    let mut s: libc::statfs = unsafe { mem::zeroed() };
    let ok = unsafe { libc::statfs(c"/System/Volumes/VM".as_ptr(), &mut s) } == 0;
    if ok {
        (s.f_bavail * s.f_bsize as u64) >> 20
    } else {
        99_999
    }
}

pub fn vitals() -> Vitals {
    Vitals {
        level: sysctl::<i32>("kern.memorystatus_vm_pressure_level").unwrap_or(1),
        free_pct: sysctl::<i32>("kern.memorystatus_level").unwrap_or(100),
        swap_used: sysctl::<libc::xsw_usage>("vm.swapusage").map_or(0, |s| s.xsu_used),
        thermal: thermal(),
        disk_mb: disk_mb(),
    }
}

/// Percent of free memory where pausing starts.
pub fn pause_below() -> i32 {
    crate::policy::PAUSE_BELOW
}

/// Which system and computer this is, for reports.
pub fn about() -> String {
    format!("macOS {}, {}", sysctl_text("kern.osproductversion"), sysctl_text("hw.model"))
}

/// Time the graphics chip has worked for each process.
pub fn graphics() -> HashMap<i32, u64> {
    crate::gpu::times()
}

/// macOS lists the efficient cores first.
pub fn is_fast(core: usize, all: usize) -> bool {
    core >= all.saturating_sub(fast_cores())
}

fn host() -> u32 {
    static HOST: OnceLock<u32> = OnceLock::new();
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

fn memory() -> Option<(libc::vm_statistics64, u64)> {
    const HOST_VM_INFO64: libc::c_int = 4;
    let mut s: libc::vm_statistics64 = unsafe { mem::zeroed() };
    let mut count = (mem::size_of_val(&s) / 4) as u32;
    let rc =
        unsafe { libc::host_statistics64(host(), HOST_VM_INFO64, (&mut s as *mut libc::vm_statistics64).cast(), &mut count) };
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    (rc == 0).then_some((s, page))
}

/// Bytes moved between memory and the disk since the Mac started, both ways.
pub fn swapped() -> u64 {
    memory().map_or(0, |(s, page)| (s.swapins + s.swapouts) * page)
}

/// Bytes that macOS has compressed to make room, or unpacked again. The CPU does that work,
/// and it counts for no program.
pub fn squeezed() -> u64 {
    memory().map_or(0, |(s, page)| (s.compressions + s.decompressions) * page)
}

/// Seconds since someone last used the keyboard, mouse or trackpad. It says when, not what.
pub fn untouched() -> f64 {
    type Since = unsafe extern "C" fn(i32, u32) -> f64;
    static SINCE: OnceLock<Option<Since>> = OnceLock::new();
    // Loaded only here, as every other command would start slower with it.
    let since = SINCE.get_or_init(|| unsafe {
        let lib = libc::dlopen(c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics".as_ptr(), libc::RTLD_LAZY);
        if lib.is_null() {
            return None;
        }
        let f = libc::dlsym(lib, c"CGEventSourceSecondsSinceLastEventType".as_ptr());
        (!f.is_null()).then(|| mem::transmute::<*mut libc::c_void, Since>(f))
    });
    const HARDWARE: i32 = 1;
    const ANY: u32 = u32::MAX;
    since.map_or(f64::MAX, |f| unsafe { f(HARDWARE, ANY) })
}

/// CPU time of each core since the Mac started: user, system, idle, nice.
pub fn core_ticks() -> Vec<[u32; 4]> {
    const PROCESSOR_CPU_LOAD_INFO: libc::c_int = 2;
    let (mut cpus, mut info, mut count) = (0, ptr::null_mut(), 0);
    unsafe {
        if host_processor_info(host(), PROCESSOR_CPU_LOAD_INFO, &mut cpus, &mut info, &mut count) != 0 {
            return vec![];
        }
        let all = std::slice::from_raw_parts(info, count as usize).chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        vm_deallocate(mach_task_self_, info as usize, count as usize * 4);
        all
    }
}

/// Apple chips have slower cores that make very little heat. Intel Macs do not.
pub fn has_cool_cores() -> bool {
    static LEVELS: OnceLock<i32> = OnceLock::new();
    *LEVELS.get_or_init(|| sysctl("hw.nperflevels").unwrap_or(1)) > 1
}

/// Percent of the fast cores, between two readings. Intel Macs have only fast ones.
/// On Intel all of them are.
pub fn fast_cores() -> usize {
    static FAST: OnceLock<usize> = OnceLock::new();
    *FAST.get_or_init(|| sysctl::<i32>("hw.perflevel0.logicalcpu").unwrap_or(i32::MAX) as usize)
}

fn bsdinfo(pid: i32) -> Option<libc::proc_bsdinfo> {
    let mut info = mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = mem::size_of::<libc::proc_bsdinfo>() as i32;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    (n == size).then(|| unsafe { info.assume_init() })
}

fn start_of(b: &libc::proc_bsdinfo) -> u64 {
    b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec
}

pub fn id_of(pid: i32) -> Option<Id> {
    // macOS can fail to answer for a moment. Taking that for "gone" could leave
    // a job paused, so ask again while the process still exists.
    for _ in 0..5 {
        if let Some(b) = bsdinfo(pid) {
            return Some(Id { pid, start: start_of(&b) });
        }
        if unsafe { libc::kill(pid, 0) } != 0 {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

pub fn usage(pid: i32) -> (u64, u64, u64, u64) {
    static SCALE: OnceLock<(u64, u64)> = OnceLock::new();
    let (numer, denom) = *SCALE.get_or_init(|| {
        let mut t = Timebase { numer: 1, denom: 1 };
        unsafe { timebase_info(&mut t) };
        (t.numer as u64, t.denom.max(1) as u64)
    });
    let mut r = mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    let rc = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, r.as_mut_ptr().cast()) };
    if rc != 0 {
        return (0, 0, 0, 0);
    }
    let r = unsafe { r.assume_init() };
    // Finished children count too, or a job made of many short commands looks idle.
    let own = r.ri_user_time + r.ri_system_time;
    let all = own + r.ri_child_user_time + r.ri_child_system_time;
    let away = r.ri_phys_footprint.saturating_sub(r.ri_resident_size);
    (r.ri_phys_footprint, away, all * numer / denom, own * numer / denom)
}

/// Processes start on the clock that people use.
pub fn wall(at: u64) -> u64 {
    at
}

/// Microseconds, on the same clock as the start of a process.
pub fn now() -> u64 {
    SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default().as_micros() as u64
}

pub fn processes() -> HashMap<i32, Proc> {
    let mut pids = vec![0i32; 16384];
    let bytes = (pids.len() * 4) as i32;
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(n.max(0) as usize);
    let me = unsafe { libc::getuid() };
    let mut out = HashMap::with_capacity(pids.len());
    for pid in pids.into_iter().filter(|p| *p > 0) {
        let Some(b) = bsdinfo(pid) else { continue };
        let mut name = text(&b.pbi_name);
        if name.is_empty() {
            name = text(&b.pbi_comm);
        }
        // macOS does not tell this about programs of other users.
        let (mem, away, cpu_ns, own_ns) = if b.pbi_uid == me { usage_of(pid, start_of(&b)) } else { (0, 0, 0, 0) };
        out.insert(
            pid,
            Proc {
                id: Id { pid, start: start_of(&b) },
                ppid: b.pbi_ppid as i32,
                uid: b.pbi_uid,
                name,
                stopped: b.pbi_status == libc::SSTOP,
                slowed: b.pbi_flags & SLOWED_FLAG != 0,
                tty: b.e_tdev != u32::MAX && b.e_tdev != 0,
                mem,
                away,
                cpu_ns,
                own_ns,
            },
        );
    }
    refresh(&out);
    out
}

/// The folder a process works in.
pub fn folder(pid: i32) -> Option<std::path::PathBuf> {
    let mut info = mem::MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let size = mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, info.as_mut_ptr().cast(), size) };
    let info = (n == size).then(|| unsafe { info.assume_init() })?;
    let path = text(&info.pvi_cdir.vip_path.concat());
    (!path.is_empty()).then(|| path.into())
}

/// Paths of the files a process has open.
pub fn open_files(pid: i32) -> Vec<String> {
    const LIST: libc::c_int = 1; // PROC_PIDLISTFDS
    const PATH: libc::c_int = 2; // PROC_PIDFDVNODEPATHINFO
    const PATH_AT: usize = 176; // where the path starts in vnode_fdinfowithpath
    let mut fds = vec![[0u32; 2]; 4096]; // (number, type)
    let n = unsafe { libc::proc_pidinfo(pid, LIST, 0, fds.as_mut_ptr().cast(), (fds.len() * 8) as i32) };
    fds.truncate(n.max(0) as usize / 8);
    let path = |fd: u32| {
        let mut buf = [0u8; 1200];
        let n = unsafe { proc_pidfdinfo(pid, fd as i32, PATH, buf.as_mut_ptr().cast(), buf.len() as i32) };
        let bytes = buf.get(PATH_AT..n.max(0) as usize)?;
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
    };
    fds.into_iter().filter(|f| f[1] == 1).filter_map(|f| path(f[0])).collect()
}

/// The program of the app in front, which you are probably using right now.
pub fn front_app() -> Option<i32> {
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("/usr/bin/lsappinfo").args(args).output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let front = ask(&["front"])?;
    ask(&["info", "-only", "pid", &front])?.rsplit('=').next()?.trim().parse().ok()
}

pub fn is_stopped(pid: i32) -> bool {
    bsdinfo(pid).is_some_and(|b| b.pbi_status == libc::SSTOP)
}

/// How many arguments a process has, and then those and its environment, each ending in a zero.
pub fn started_with(pid: i32) -> (usize, Vec<u8>) {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut buf = vec![0u8; 256 * 1024];
    let mut len = buf.len();
    let rc = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut len, ptr::null_mut(), 0) };
    if rc != 0 || len < 4 {
        return (0, vec![]);
    }
    let argc = i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]).max(0) as usize;
    let rest = &buf[4..len];
    let path_end = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
    let args_at = rest[path_end..].iter().position(|b| *b != 0).map_or(rest.len(), |i| path_end + i);
    (argc, rest[args_at..].to_vec())
}

pub fn ask_path(pid: i32) -> String {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned()
}

/// Running background services: pid and launchd label.
pub fn services() -> HashMap<i32, String> {
    let out = std::process::Command::new("/bin/launchctl").arg("list").output();
    String::from_utf8_lossy(&out.map(|o| o.stdout).unwrap_or_default())
        .lines()
        .filter_map(|l| {
            let mut cols = l.split('\t');
            Some((cols.next()?.parse().ok()?, cols.nth(1)?.to_string()))
        })
        .collect()
}

/// Moves a process to the slower, cooler cores, or back. Processes it starts
/// afterwards inherit this.
pub fn set_slow(id: Id, slow: bool) -> bool {
    let value = if slow { PRIO_DARWIN_BG } else { 0 };
    id_of(id.pid) == Some(id) && unsafe { libc::setpriority(PRIO_DARWIN_PROCESS, id.pid as libc::id_t, value) } == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_this_mac() {
        assert!(sysctl_text("kern.osproductversion").contains('.') && !sysctl_text("hw.model").is_empty());
        assert_eq!(sysctl_text("no.such.name"), "");
    }
}
