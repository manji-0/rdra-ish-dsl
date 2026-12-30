//! The TLC processes of a run, and ending the run together with them: over `--memory`, on a
//! signal, or once nobody reads the output. One left behind would go on without its reader.

use std::io;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Mutex, PoisonError};

/// What a run that ends early must not leave.
struct Running {
    pids: Vec<u32>,
    /// The directory the TLC runs work in, when it is the run's own.
    dir: Option<PathBuf>,
}

static RUNNING: Mutex<Running> = Mutex::new(Running {
    pids: Vec::new(),
    dir: None,
});

/// Kills the listed children, removes the directory they work in, runs `last`, and ends the
/// process with `code`.
pub(crate) fn exit_with_children(code: i32, last: impl FnOnce()) -> ! {
    // Held until the process is gone: no child starts from here on.
    let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    for pid in &running.pids {
        kill(*pid);
    }
    if let Some(dir) = &running.dir {
        // A killed child can still add a file for a moment.
        for _ in 0..20 {
            if !dir.exists() || std::fs::remove_dir_all(dir).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    last();
    std::process::exit(code)
}

/// A child killed when `exit_with_children` ends the process, until this is dropped.
pub(crate) struct Listed(u32);

impl Listed {
    /// Starts `command`. It is listed before anything can end the process.
    pub(crate) fn spawn(command: &mut Command) -> io::Result<(Child, Listed)> {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        let child = command.spawn()?;
        running.pids.push(child.id());
        let listed = Listed(child.id());
        Ok((child, listed))
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        running.pids.retain(|pid| *pid != self.0);
    }
}

/// Names the run's own directory, which goes with the children.
pub(crate) fn work_in(dir: PathBuf) {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner).dir = Some(dir);
}

#[cfg(unix)]
pub(crate) use unix::end_on_signals;
#[cfg(unix)]
use unix::kill;

#[cfg(unix)]
mod unix {
    use std::os::raw::c_int;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::Once;
    use std::time::Duration;

    extern "C" {
        #[link_name = "kill"]
        fn send(pid: c_int, signal: c_int) -> c_int;
        fn signal(signal: c_int, handler: usize) -> usize;
    }
    const SIGHUP: c_int = 1;
    const SIGINT: c_int = 2;
    const SIGKILL: c_int = 9;
    const SIGTERM: c_int = 15;
    const SIG_DFL: usize = 0;
    const SIG_IGN: usize = 1;

    /// The signal that came, or 0.
    static CAME: AtomicI32 = AtomicI32::new(0);

    extern "C" fn note(signal: c_int) {
        CAME.store(signal, Ordering::Relaxed);
    }

    /// From here on SIGTERM, SIGHUP and SIGINT end the process as they would have, but with
    /// its children. A signal the caller had it ignore, as `nohup` does, stays ignored. A
    /// handler may do next to nothing, so a thread looks for the signal it notes.
    pub(crate) fn end_on_signals() {
        static STARTED: Once = Once::new();
        STARTED.call_once(|| {
            for s in [SIGTERM, SIGHUP, SIGINT] {
                // SAFETY: `signal` from the C library the standard library links; `note` is a
                // handler of its type and only stores to an atomic.
                unsafe {
                    if signal(s, note as extern "C" fn(c_int) as usize) == SIG_IGN {
                        signal(s, SIG_IGN);
                    }
                }
            }
            std::thread::Builder::new()
                .name("signals".into())
                .spawn(|| loop {
                    std::thread::sleep(Duration::from_millis(50));
                    match CAME.load(Ordering::Relaxed) {
                        0 => {}
                        came => super::exit_with_children(128 + came, || {
                            // The caller sees the signal, not an exit code.
                            // SAFETY: as above; `kill` takes two integers.
                            unsafe {
                                signal(came, SIG_DFL);
                            }
                            send_to(std::process::id(), came);
                            // It can take a moment to arrive, and the exit must not come first.
                            std::thread::sleep(Duration::from_secs(1));
                        }),
                    }
                })
                .expect("failed to spawn the signal watch");
        });
    }

    pub(super) fn kill(pid: u32) {
        send_to(pid, SIGKILL);
    }

    fn send_to(pid: u32, signal: c_int) {
        if let Ok(pid) = c_int::try_from(pid) {
            // SAFETY: `kill` from the C library the standard library links; it takes two
            // integers.
            unsafe {
                send(pid, signal);
            }
        }
    }
}

/// On Windows the console ends every process of its group.
#[cfg(not(unix))]
pub(crate) fn end_on_signals() {}

#[cfg(not(unix))]
fn kill(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .output();
}
