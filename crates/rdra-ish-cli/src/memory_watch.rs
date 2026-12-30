//! `--memory` as a hard limit: a thread reads what this process holds every `EVERY`, and once
//! that passes the limit it ends the process with an error. Nothing in a run reads the limit,
//! so a run that stays under it goes as it would without one.

use std::process::Child;
use std::sync::{Mutex, Once, PoisonError};
use std::time::Duration;

use rdra_ish_core::memory::MemorySize;

/// How often the watch reads the process's memory. A read takes some tens of microseconds, and
/// in 10 ms a run was seen to grow by at most a few tens of MB.
const EVERY: Duration = Duration::from_millis(10);

/// Ends the process with exit code 1 once it holds more than `limit`, after printing `over` of
/// the bytes it holds. The first read is made here, so a limit under what the process already
/// holds ends it at once. A second call in one process changes nothing.
pub(crate) fn watch(limit: MemorySize, over: impl Fn(u64) -> String + Send + 'static) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let look = move || match held() {
            Some(bytes) if bytes > limit.bytes() => end(&over(bytes)),
            read => read.is_some(),
        };
        if !look() {
            eprintln!(
                "warning: cannot read what this process holds, so the memory limit {limit} is not kept"
            );
            return;
        }
        std::thread::Builder::new()
            .name("memory-limit".into())
            .spawn(move || loop {
                std::thread::sleep(EVERY);
                look();
            })
            .expect("failed to spawn the memory watch");
    });
}

fn end(message: &str) -> ! {
    exit_with_children(1, || eprintln!("{message}"))
}

/// Kills the listed children, runs `last`, and ends the process with `code`.
pub(crate) fn exit_with_children(code: i32, last: impl FnOnce()) -> ! {
    // Held until the process is gone: a child started now waits in `Listed::of`.
    let children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
    for pid in children.iter() {
        kill(*pid);
    }
    last();
    std::process::exit(code)
}

/// The TLC processes that run now. One left behind would go on without its reader.
static CHILDREN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// A child killed when `exit_with_children` ends the process, until this is dropped.
pub(crate) struct Listed(u32);

impl Listed {
    pub(crate) fn of(child: &Child) -> Listed {
        let mut children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
        children.push(child.id());
        Listed(child.id())
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        let mut children = CHILDREN.lock().unwrap_or_else(PoisonError::into_inner);
        children.retain(|pid| *pid != self.0);
    }
}

#[cfg(unix)]
fn kill(pid: u32) {
    use std::os::raw::c_int;
    extern "C" {
        fn kill(pid: c_int, signal: c_int) -> c_int;
    }
    const SIGKILL: c_int = 9;
    if let Ok(pid) = c_int::try_from(pid) {
        // SAFETY: `kill` from the C library the standard library links; it takes two integers.
        unsafe {
            kill(pid, SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill(pid: u32) {
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .output();
}

/// The most memory this process has held (`VmHWM`, resident), so a peak between two reads
/// counts too.
#[cfg(target_os = "linux")]
fn held() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib << 10)
}

/// The memory this process holds now: its physical footprint, as Activity Monitor shows it.
#[cfg(target_os = "macos")]
fn held() -> Option<u64> {
    use std::os::raw::{c_int, c_void};
    /// `struct rusage_info_v0` of `sys/resource.h`.
    #[repr(C)]
    #[derive(Default)]
    struct Usage {
        uuid: [u8; 16],
        user_time: u64,
        system_time: u64,
        pkg_idle_wkups: u64,
        interrupt_wkups: u64,
        pageins: u64,
        wired_size: u64,
        resident_size: u64,
        phys_footprint: u64,
        proc_start_abstime: u64,
        proc_exit_abstime: u64,
    }
    extern "C" {
        fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    }
    const RUSAGE_INFO_V0: c_int = 0;
    let pid = c_int::try_from(std::process::id()).ok()?;
    let mut usage = Usage::default();
    // SAFETY: `proc_pid_rusage` of libSystem, which the standard library links, writes one
    // `rusage_info_v0` for this flavor, and `usage` is one.
    let failed = unsafe { proc_pid_rusage(pid, RUSAGE_INFO_V0, (&raw mut usage).cast()) };
    (failed == 0).then_some(usage.phys_footprint)
}

/// The most memory this process has held: its peak working set.
#[cfg(windows)]
fn held() -> Option<u64> {
    use std::ffi::c_void;
    /// `PROCESS_MEMORY_COUNTERS` of `psapi.h`.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(process: *mut c_void, counters: *mut Counters, cb: u32) -> i32;
    }
    let cb = u32::try_from(std::mem::size_of::<Counters>()).ok()?;
    let mut counters = Counters {
        cb,
        ..Counters::default()
    };
    // SAFETY: both are functions of kernel32, declared as in `psapi.h`; the second writes at
    // most `cb` bytes, the size of `counters`.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &raw mut counters, cb) };
    (ok != 0).then_some(counters.peak_working_set_size as u64)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn held() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    /// The reading follows what the process holds: 64 MiB written to are in it.
    #[test]
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    fn what_the_process_holds_counts_a_block_it_wrote_to() {
        let block = std::hint::black_box(vec![1u8; 64 << 20]);
        let held = super::held().expect("a reading");
        assert!(held >= block.len() as u64, "{held}");
        assert!(held < 1 << 40, "{held}");
    }
}
