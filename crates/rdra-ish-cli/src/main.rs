/// The checker takes and gives back many small blocks on many threads, which mimalloc does in
/// less time than glibc's allocator. It reserves about 35 MB at the start. macOS keeps the
/// system's allocator (Cargo.toml says why).
#[cfg(not(any(feature = "perf", target_os = "macos")))]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// A `perf` build counts every allocation (`rdra_ish_core::perf`).
#[cfg(feature = "perf")]
#[global_allocator]
static COUNTING: rdra_ish_core::perf::Counting = rdra_ish_core::perf::Counting;

fn main() -> anyhow::Result<()> {
    rdra_ish_cli::panic_report::install();
    #[cfg(not(any(feature = "perf", target_os = "macos")))]
    rdra_ish_core::memory::when_filling(give_back_freed_memory);
    #[cfg(feature = "shadow")]
    shadow_report_at_exit();
    #[cfg(feature = "perf")]
    perf_pass_at_exit();
    rdra_ish_cli::main()
}

/// Has mimalloc give a freed page back to the system after 10 ms, from here on, in place of the
/// second it waits by default. In that second the checker frees up to as much as it holds: four
/// samples under `--memory 256MiB` peaked at 1.5 to 1.9 times the limit, and at 10 ms at 1.1 to
/// 1.4 times, for up to about 20% more CPU time (0 ms took up to 50% more). Only a run that
/// comes near its limit pays that (`when_filling`). A `MIMALLOC_PURGE_DELAY` in the
/// environment stands.
#[cfg(not(any(feature = "perf", target_os = "macos")))]
fn give_back_freed_memory() {
    use std::os::raw::{c_int, c_long};
    extern "C" {
        fn mi_option_set(option: c_int, value: c_long);
        fn mi_collect(force: bool);
    }
    /// `mi_option_purge_delay` of `mimalloc.h`, the same in versions 2 and 3; the
    /// `libmimalloc-sys` crate exports no constant for it.
    const PURGE_DELAY: c_int = 15;
    if std::env::var_os("MIMALLOC_PURGE_DELAY").is_some() {
        return;
    }
    // SAFETY: both are functions of the mimalloc this binary allocates with, declared as in
    // its header. `mi_option_set` stores one aligned word that other threads only read; one
    // that reads the old value gives its page back later. `mi_collect` may run on any thread.
    unsafe {
        mi_option_set(PURGE_DELAY, 10);
        mi_collect(true);
    }
}

/// Starts the `load` pass, and ends the last pass of a `perf` build however the process exits,
/// as `shadow_report_at_exit` prints the twins' counts.
#[cfg(feature = "perf")]
fn perf_pass_at_exit() {
    rdra_ish_core::perf::pass("load");
    extern "C" fn last() {
        rdra_ish_core::perf::pass("exit");
        rdra_ish_core::lifecycle::perf_evals_line();
    }
    extern "C" {
        fn atexit(f: extern "C" fn()) -> std::os::raw::c_int;
    }
    // SAFETY: `atexit` from the C library the standard library links; `last` takes no
    // argument and does not unwind past it, since it only prints.
    unsafe {
        atexit(last);
    }
}

/// Prints the twins' counts (`rdra_ish_core::shadow::report`) however the process exits:
/// `check` and `verify` end a failing run with `std::process::exit`, which runs `atexit`
/// handlers and no destructor.
#[cfg(feature = "shadow")]
fn shadow_report_at_exit() {
    extern "C" fn report() {
        rdra_ish_core::shadow::report();
    }
    extern "C" {
        fn atexit(f: extern "C" fn()) -> std::os::raw::c_int;
    }
    // SAFETY: `atexit` from the C library the standard library links; `report` takes no
    // argument and does not unwind past it, since it only prints.
    unsafe {
        atexit(report);
    }
}
