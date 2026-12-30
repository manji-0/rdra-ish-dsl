//! Labels a panic of the CLI as a tool bug: an integer overflow, a failed `expect`, a
//! `shadow:` twin that disagrees. The process still exits 101. A print to a reader that has
//! gone (`rdra-ish fmt m | head`) panics too, and is no bug: it ends the process quietly.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a panic has been reported. Only the first one of the process is: a worker's panic
/// that the caller resumes (`resume_unwind`) runs no hook again, but several workers can hit
/// the same fault at once, and a scope whose thread panicked panics again on the caller
/// (`a scoped thread panicked`), which says nothing new.
static REPORTED: AtomicBool = AtomicBool::new(false);

/// The exit code when the reader of stdout or stderr has gone: what a shell reports of a
/// program SIGPIPE ends. Not 0, since the run did not get to say what it found.
const READER_GONE: i32 = 141;

/// Whether `print!` or `eprint!` panicked on a pipe whose reader has gone. The standard
/// library gives the error as text alone: EPIPE, or on Windows ERROR_BROKEN_PIPE and
/// ERROR_NO_DATA.
fn reader_gone(info: &std::panic::PanicHookInfo) -> bool {
    let codes: &[i32] = if cfg!(windows) { &[109, 232] } else { &[32] };
    (info.payload().downcast_ref::<String>()).is_some_and(|message| {
        message.starts_with("failed printing to std")
            && (codes.iter()).any(|code| message.ends_with(&format!("(os error {code})")))
    })
}

/// Installs the hook. On the first panic it prints, to stderr, the label line and then what
/// Rust's default hook prints: the thread, the place and the message verbatim, and the
/// backtrace as `RUST_BACKTRACE` asks.
pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if reader_gone(info) {
            // Not by an unwind, which would wait for the TLC runs of an enclosing scope.
            crate::memory_watch::exit_with_children(READER_GONE, || {});
        }
        if REPORTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let at = info
            .location()
            .map_or_else(String::new, |l| format!(" at {l}"));
        // A failed write has nowhere to go; a hook must not panic.
        let _ = writeln!(
            std::io::stderr().lock(),
            "tool error: rdra-ish {} panicked{at} (a tool bug, not a finding about the model); please report it at {}/issues with the command and the model",
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_REPOSITORY"),
        );
        default(info);
    }));
}

/// Gives the LSP Rust's default hook back: it answers a request whose handler panicked and
/// keeps serving, and the editor logs each panic, so none is the last.
pub fn uninstall() {
    drop(std::panic::take_hook());
}

/// A panic planted by `RDRA_ISH_PLANT_PANIC`, for the CLI tests of the hook: `main` panics
/// on the CLI's thread (`crate::on_tool_stack`, named `main`), `workers` in every worker of an `rdra_ish_core::in_parallel` run, whose
/// scope then panics on the main thread too. Any other value, or none, plants nothing.
pub fn planted() {
    match std::env::var("RDRA_ISH_PLANT_PANIC").as_deref() {
        Ok("main") => panic!("a panic planted by RDRA_ISH_PLANT_PANIC"),
        Ok("workers") => {
            rdra_ish_core::in_parallel(vec![(); 4], 4, |()| {
                panic!("shadow: a panic planted in a worker by RDRA_ISH_PLANT_PANIC")
            });
        }
        _ => {}
    }
}
