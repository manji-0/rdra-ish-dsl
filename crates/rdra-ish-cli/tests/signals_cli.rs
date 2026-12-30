//! A signal to `verify --with-tlc` alone ends its TLC runs too, and leaves no directory.
//! SIGINT goes the same way; it has no test, since a shell that runs the tests in the
//! background has them ignore it, and `verify` keeps that.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[path = "common/scratch.rs"]
mod scratch;
use scratch::scratch;

const SAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../samples/formal-verification/check_met.rdra"
);

/// Waits until `done` gives something.
fn until<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(t) = done() {
            return t;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn runs(pid: &str) -> bool {
    let out = Command::new("ps").args(["-p", pid, "-o", "stat="]).output();
    let out = out.expect("ps runs").stdout;
    let stat = String::from_utf8_lossy(&out);
    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
}

fn signalled(name: &str, number: i32) {
    let dir = scratch(&format!("signals_cli_{name}"));
    let (bin, tmp) = (dir.join("bin"), dir.join("tmp"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    // A TLC that never ends. It names itself by a rename, so a reader sees the whole pid.
    let (pid, tlc) = (dir.join("pid"), bin.join("tlc"));
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in *-help*) exit 0;; esac\necho $$ > '{0}.new' && mv '{0}.new' '{0}'\nexec sleep 600\n",
        pid.display()
    );
    std::fs::write(&tlc, script).unwrap();
    std::fs::set_permissions(&tlc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    let mut run = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args([
            "verify",
            "--no-prove",
            "--with-tlc",
            "--tlc-jobs",
            "1",
            SAMPLE,
        ])
        .env("PATH", path)
        .env("TMPDIR", &tmp)
        .env_remove("RDRA_TLC_JAR")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("rdra-ish runs");
    let tlc = until("TLC to start", || std::fs::read_to_string(&pid).ok());
    let tlc = tlc.trim();
    assert!(runs(tlc));

    let id = run.id().to_string();
    let sent = Command::new("kill")
        .args([&format!("-{name}"), &id])
        .status();
    assert!(sent.expect("kill runs").success());

    let status = until("verify to end", || run.try_wait().unwrap());
    assert_eq!(status.signal(), Some(number), "{status}");
    until("TLC to end", || (!runs(tlc)).then_some(()));
    let left: Vec<_> = std::fs::read_dir(Path::new(&tmp)).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn sigterm_ends_the_tlc_runs() {
    signalled("TERM", 15);
}

#[test]
fn sighup_ends_the_tlc_runs() {
    signalled("HUP", 1);
}
