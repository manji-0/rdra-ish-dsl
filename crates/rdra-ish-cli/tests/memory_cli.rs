//! `--memory` and `memory` in `rdra.toml`: a run whose process holds more ends at once as a
//! failure, one that stays under it goes as without one, and `verify` sizes and queues its TLC
//! runs to fit it. And what a cone stopped at the state cap leaves, on any number of threads.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/root.rs"]
mod root;
#[path = "common/scratch.rs"]
mod scratch;
use root::repo;
use scratch::scratch;

/// Runs `args`; a `verify` runs with `--no-prove`, since no test here is about the proof.
fn run(cwd: &Path, args: &[&str]) -> Output {
    run_env(cwd, &[], args)
}

/// `run` with `env` set.
fn run_env(cwd: &Path, env: &[(&str, &str)], args: &[&str]) -> Output {
    let (command, rest) = args.split_first().expect("a command");
    let no_prove: &[&str] = match *command {
        "verify" => &["--no-prove"],
        _ => &[],
    };
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(cwd)
        .env("TMPDIR", Path::new(env!("CARGO_TARGET_TMPDIR")))
        .envs(env.iter().copied())
        .arg(command)
        .args(no_prove)
        .args(rest)
        .output()
        .expect("rdra-ish runs")
}

const ORDER: &str = "samples/formal-verification/order.rdra";
const FLAGS: &str = "crates/rdra-ish-cli/tests/fixtures/memory/flags.rdra";

/// A project of its own: a repository root with `rdra.toml` and `order.rdra`.
fn project(test: &str, manifest: &str) -> PathBuf {
    let dir = scratch(test);
    std::fs::create_dir(dir.join(".git")).unwrap();
    std::fs::write(dir.join("rdra.toml"), manifest).unwrap();
    std::fs::copy(repo().join(ORDER), dir.join("order.rdra")).unwrap();
    dir
}

/// Asserts that `out` is a run that passed `limit`: exit code 1, no result on stdout, and an
/// error that names the limit and how to raise it.
fn assert_ended_at(out: &Output, limit: &str, raise: &str, what: &str) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{what}\n{stderr}");
    assert!(
        stderr.contains(&format!(
            "error: memory limit {limit} reached: the process holds "
        )),
        "{what}\n{stderr}"
    );
    assert!(
        stderr.contains(&format!(
            "MiB, so the run ended without a result; raise it with {raise}, or leave it out for no limit\n"
        )),
        "{what}\n{stderr}"
    );
    assert!(!stdout.contains("result: "), "{what}\n{stdout}");
    assert!(!stdout.contains("OK:"), "{what}\n{stdout}");
}

const CHECK_RAISE: &str = "--memory or `memory` under [check] in rdra.toml";
const VERIFY_RAISE: &str = "--memory or `memory` under [verify] in rdra.toml";

/// The process alone holds more than 1MiB, so every command ends there.
#[test]
fn a_run_past_the_memory_limit_ends_as_a_failure() {
    for (args, raise) in [
        (&["check", "--memory", "1MiB", ORDER][..], CHECK_RAISE),
        (&["states", "--memory", "1MiB", ORDER], CHECK_RAISE),
        (&["verify", "--memory", "1MiB", ORDER], VERIFY_RAISE),
    ] {
        let out = run(&repo(), args);
        assert_ended_at(&out, "1MiB", raise, &format!("{args:?}"));
        assert_eq!(
            args[0] == "verify",
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .any(|l| l == "result: tool_error"),
            "{args:?}"
        );
    }
}

/// A limit the run passes only while it explores: the process starts under 64MiB, and the
/// cones of `insurance-claim-ops` hold more with the symbolic engine off. Under 128MiB a run on
/// one thread, which holds less near its limit, stays within it and ends with its result.
#[test]
fn a_run_that_grows_past_the_memory_limit_ends_there() {
    let model = "samples/insurance-claim-ops";
    let explicit = [("RDRA_ISH_SYMBOLIC", "0")];
    let args = [
        "verify",
        "--instance-count",
        "2",
        "--memory",
        "64MiB",
        model,
    ];
    let out = run_env(&repo(), &explicit, &args);
    assert_ended_at(&out, "64MiB", VERIFY_RAISE, "verify");
}

/// Nothing in a run reads the limit: under one it stays within, the output is the output
/// without one, stopped cones included.
#[test]
fn a_run_within_the_memory_limit_prints_what_it_prints_without_one() {
    for args in [
        &["check", FLAGS][..],
        &["check", "--max-states", "64", FLAGS],
        &["states", FLAGS],
        &["verify", FLAGS],
        &["verify", "--max-states", "64", FLAGS],
    ] {
        let without = run(&repo(), args);
        let (command, rest) = args.split_first().unwrap();
        let limited = [&[*command, "--memory", "4GiB"], rest].concat();
        let with = run(&repo(), &limited);
        assert_eq!(with, without, "{args:?}");
    }
}

/// `check` has no state cap, so the bounds line says so and `--max-states` still caps: the
/// cone of `flags.rdra` holds 257 states.
#[test]
fn check_has_no_cap_of_its_own() {
    let out = run(&repo(), &["check", FLAGS]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 1 instance per entity, Int 0..5; no state cap per cone;"),
        "{stderr}"
    );
    let out = run(&repo(), &["check", "--max-states", "257", FLAGS]);
    assert!(out.status.success());
    let out = run(&repo(), &["check", "--max-states", "256", FLAGS]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.starts_with("bounds: 1 instance per entity, Int 0..5; 256 states per cone;"),
        "{stderr}"
    );
    assert!(stderr.contains("error[StateCapReached_Task]"), "{stderr}");
}

/// `verify` releases an entity cone that stops at the state cap once its findings are read
/// (#284). The run is the same on one thread as on eight, and every pass after the entity pass
/// reads past the released cones: a reader of a released cone's graph panics. The symbolic engine, off here, leaves no cone to
/// stop.
#[test]
fn a_stopped_entity_cone_is_released_on_any_number_of_threads() {
    let dir = scratch("memory_cli_released_entity_cones");
    let run_on = |jobs: &str| {
        let spec = dir.join("spec");
        let _ = std::fs::remove_dir_all(&spec);
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(repo())
            .env("RDRA_JOBS", jobs)
            .env("RDRA_ISH_SYMBOLIC", "0")
            .args([
                "verify",
                "--no-prove",
                "--max-states",
                "2000",
                "samples/patent-ops",
                "-o",
            ])
            .arg(&spec)
            .output()
            .expect("rdra-ish runs");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!stderr.contains("panicked"), "{jobs} threads\n{stderr}");
        String::from_utf8_lossy(&out.stdout).into_owned() + &stderr
    };
    let one = run_on("1");
    assert!(
        one.contains("the OfficeAction cone stopped at the state cap"),
        "an entity cone stops\n{one}"
    );
    assert_eq!(run_on("8"), one, "eight threads");
}

/// Cones with equal sub-lifecycles share one quotient (#252). Under a state cap where cones
/// stop, the run is the same on one thread as on eight, and with the sharing off. The symbolic
/// engine, off here, leaves no cone to stop.
#[test]
fn shared_quotients_stop_no_cone_elsewhere_on_any_number_of_threads() {
    let dir = scratch("memory_cli_shared_quotients");
    let run_on = |jobs: &str, cap: &str, sharing: bool| {
        let spec = dir.join("spec");
        let _ = std::fs::remove_dir_all(&spec);
        let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        command
            .current_dir(repo())
            .env("RDRA_JOBS", jobs)
            .env("RDRA_ISH_SYMBOLIC", "0")
            .env("RDRA_ISH_TEST_QUOTIENT_HITS", "1")
            .args([
                "verify",
                "--no-prove",
                "--max-states",
                cap,
                "samples/patent-ops",
                "-o",
            ])
            .arg(&spec);
        if !sharing {
            command.env("RDRA_ISH_NO_QUOTIENT_CACHE", "1");
        }
        let out = command.output().expect("rdra-ish runs");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let hits = stderr
            .lines()
            .find_map(|l| l.strip_prefix("quotient-hits: "))
            .map_or(0, |h| h.parse::<usize>().unwrap());
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &stderr
                .lines()
                .filter(|l| !l.starts_with("quotient-hits: "))
                .collect::<Vec<_>>()
                .join("\n");
        (text, hits)
    };
    let cap = "2000";
    let (one, hits) = run_on("1", cap, true);
    assert!(one.contains("not decided"), "{cap}: some cone stops\n{one}");
    assert!(hits > 0, "{cap}: some cone takes a shared quotient");
    assert_eq!(run_on("8", cap, true).0, one, "{cap}: eight threads");
    assert_eq!(run_on("1", cap, false).0, one, "{cap}: no sharing");
}

#[test]
fn the_flag_overrides_rdra_toml() {
    let dir = project(
        "memory_cli_precedence",
        "[model]\nname = \"order\"\n\n[check]\nmemory = \"1MiB\"\n",
    );
    for command in ["check", "states"] {
        let out = run(&dir, &[command, "order.rdra"]);
        assert_ended_at(&out, "1MiB", CHECK_RAISE, command);
        let flag = run(&dir, &[command, "--memory", "4GiB", "order.rdra"]);
        assert!(
            flag.status.success(),
            "{}",
            String::from_utf8_lossy(&flag.stderr)
        );
    }

    // `[check]` does not bound `verify`, which reads `[verify]`.
    let verify = run(&dir, &["verify", "order.rdra"]);
    let stderr = String::from_utf8_lossy(&verify.stderr);
    assert!(!stderr.contains("memory limit"), "{stderr}");
    let dir = project(
        "memory_cli_verify_section",
        "[model]\nname = \"order\"\n\n[verify]\nmemory = \"1MiB\"\n",
    );
    let verify = run(&dir, &["verify", "order.rdra"]);
    assert_ended_at(&verify, "1MiB", VERIFY_RAISE, "verify");
    let check = run(&dir, &["check", "order.rdra"]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}

const WIDE: &str = "crates/rdra-ish-cli/tests/fixtures/memory/wide.rdra";

/// The generators explore at the caps `check` runs at by default: a cone past 65,536 states
/// that `check` finishes, the generators finish too.
#[test]
fn the_generators_finish_a_cone_check_finishes() {
    for args in [
        &["check", WIDE][..],
        &["codegen", "--lang", "ts", WIDE],
        &["diagram", "--kind", "state", WIDE],
    ] {
        let out = run(&repo(), args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}\n{stderr}");
        assert!(!stderr.contains("StateCapReached"), "{args:?}\n{stderr}");
    }
    // The cone is past the 65,536 states the generators used to stop at.
    let out = run(&repo(), &["check", "--max-states", "65536", WIDE]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[StateCapReached_Task]"), "{stderr}");
}

/// The generators take `memory` under `[check]`, and write nothing past it.
#[test]
fn the_generators_end_at_the_check_memory_limit() {
    let dir = project(
        "memory_cli_generators",
        "[model]\nname = \"order\"\n\n[check]\nmemory = \"1MiB\"\n",
    );
    for args in [
        &["codegen", "--lang", "ts", "order.rdra"][..],
        &["diagram", "--kind", "state", "order.rdra"],
    ] {
        let out = run(&dir, args);
        let raise = "`memory` under [check] in rdra.toml";
        assert_ended_at(&out, "1MiB", raise, &format!("{args:?}"));
        assert!(out.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_bad_memory_value_is_a_manifest_error_with_its_line() {
    let dir = project(
        "memory_cli_bad_manifest",
        "[model]\nname = \"order\"\n\n[verify]\nmemory = \"16\"\n",
    );
    let out = run(&dir, &["check", "order.rdra"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_ne!(out.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("rdra.toml:5:"), "{stderr}");
    assert!(
        stderr.contains("invalid memory size \"16\": write a whole number and a unit"),
        "{stderr}"
    );

    let flag = run(&repo(), &["check", "--memory", "16", ORDER]);
    assert_eq!(flag.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&flag.stderr).contains("invalid memory size \"16\""));
}

/// Under `--with-tlc` the TLC runs take their share first, so 64MiB leaves this process none.
#[test]
fn a_limit_with_no_room_beside_tlc_is_refused() {
    let args = ["verify", "--with-tlc", "--memory", "64MiB", FLAGS];
    let too_small = run(&repo(), &args);
    assert!(String::from_utf8_lossy(&too_small.stderr)
        .contains("--memory 64MiB is too small for verify: a TLC run takes 64MiB"));
}

/// Three entities, one rule each: three TLC cones that could run side by side.
#[cfg(unix)]
const THREE_CONES: &str = r#"
entity A "A" { id: Int @pk  status: Enum(x, y) @default(x) }
entity B "B" { id: Int @pk  status: Enum(x, y) @default(x) }
entity C "C" { id: Int @pk  status: Enum(x, y) @default(x) }
usecase MakeA "A"
usecase MakeB "B"
usecase MakeC "C"
creates(MakeA, A)
creates(MakeB, B)
creates(MakeC, C)
forbidden(A, status == y)
forbidden(B, status == y)
forbidden(C, status == y)
"#;

/// A `tlc` that records the `JAVA_TOOL_OPTIONS` and arguments of each run, and when it starts
/// and ends.
/// With `oom_at`, a run whose options hold that `-Xmx` prints TLC's out-of-memory error and
/// exits 255, and any other run passes.
#[cfg(unix)]
fn fake_tlc(dir: &Path, oom_at: Option<&str>) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let tlc = bin.join("tlc");
    let outcome = match oom_at {
        Some(xmx) => format!(
            "case \"$JAVA_TOOL_OPTIONS \" in\n\
             *\"-Xmx{xmx} \"*)\n\
               echo 'Error: Java ran out of memory.  Running Java with a larger maximum heap size may allow the model checker to complete.'\n\
               echo end >> \"$RDRA_TEST_RECORD\"\n\
               exit 255;;\n\
             esac\n\
             echo '4 states generated, 2 distinct states found, 0 states left on queue.'\n\
             echo 'Model checking completed. No error has been found.'\n"
        ),
        None => String::new(),
    };
    std::fs::write(
        &tlc,
        format!(
            "#!/bin/sh\necho \"start $JAVA_TOOL_OPTIONS -- $*\" >> \"$RDRA_TEST_RECORD\"\nsleep 1\n{outcome}echo end >> \"$RDRA_TEST_RECORD\"\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&tlc, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// What `verify --with-tlc` did with the TLC runs of `THREE_CONES` at `memory`.
#[cfg(unix)]
struct TlcRuns {
    /// The `-Xmx` of every run, in start order.
    heaps: Vec<String>,
    /// The `-workers` of every run, in start order.
    workers: Vec<String>,
    /// The most runs that were going at once.
    most: usize,
    /// Each start at which the runs going held more than the cone runs' share of `memory`,
    /// counting each JVM at its `-Xmx` and 256 MiB, with more than one run going.
    over: Vec<String>,
    stdout: String,
    stderr: String,
}

/// `-Xmx` as bytes: `1g`, `512m`.
#[cfg(unix)]
fn xmx_bytes(xmx: &str) -> u64 {
    let (digits, unit) = xmx.split_at(xmx.len() - 1);
    let n: u64 = digits.parse().expect("an -Xmx size");
    match unit {
        "g" => n << 30,
        "m" => n << 20,
        other => panic!("unit {other}"),
    }
}

#[cfg(unix)]
fn tlc_runs(test: &str, memory: &str, env: &[(&str, &str)], oom_at: Option<&str>) -> TlcRuns {
    let dir = scratch(test);
    let model = dir.join("m.rdra");
    std::fs::write(&model, THREE_CONES).unwrap();
    let record = dir.join("record");
    let path = format!(
        "{}:{}",
        fake_tlc(&dir, oom_at).display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    command
        .env("PATH", path)
        .env("RDRA_TEST_RECORD", &record)
        .env("TMPDIR", &dir)
        .env_remove("RDRA_TLC_HEAP")
        .env_remove("RDRA_TLC_JAR")
        .env_remove("JAVA_TOOL_OPTIONS")
        .args([
            "verify",
            "--no-prove",
            "--with-tlc",
            "--memory",
            memory,
            model.to_str().unwrap(),
        ]);
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().expect("rdra-ish runs");
    // BFS on these cones ends within the first run, and from then on the cone runs may hold
    // all of --memory (#384); the half they hold while BFS runs is `schedule::pick`'s to test.
    let share: u64 = memory.trim_end_matches("GiB").parse::<u64>().expect("GiB") << 30;
    let text = std::fs::read_to_string(&record).expect("tlc ran");
    let mut runs = TlcRuns {
        heaps: Vec::new(),
        workers: Vec::new(),
        most: 0,
        over: Vec::new(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    };
    // The fake runs do not say which run ends, so the run that ends is charged the largest
    // heap going: what is left going is then the least it can be.
    let mut going: Vec<u64> = Vec::new();
    for line in text.lines() {
        if let Some(opts) = line.strip_prefix("start ") {
            let xmx = opts
                .split_whitespace()
                .find_map(|o| o.strip_prefix("-Xmx"))
                .expect("an -Xmx");
            runs.heaps.push(format!("-Xmx{xmx}"));
            let args: Vec<&str> = opts.split_whitespace().collect();
            let at = args
                .iter()
                .position(|a| *a == "-workers")
                .expect("-workers");
            runs.workers.push(args[at + 1].to_string());
            going.push(xmx_bytes(xmx) + (256 << 20));
            runs.most = runs.most.max(going.len());
            let held: u64 = going.iter().sum();
            if going.len() > 1 && held > share {
                runs.over
                    .push(format!("{} runs hold {held} of {share}", going.len()));
            }
        } else {
            let largest = (0..going.len()).max_by_key(|i| going[*i]).expect("a run");
            going.remove(largest);
        }
    }
    runs
}

#[cfg(unix)]
#[test]
fn verify_sizes_and_queues_tlc_runs_to_fit_the_memory() {
    // 16GiB: TLC's share holds six runs of 1g and 256MiB each, so the three cones go side by
    // side.
    let runs = tlc_runs("memory_cli_tlc_default", "16GiB", &[], None);
    assert!(runs.heaps.iter().all(|h| h == "-Xmx1g"), "{:?}", runs.heaps);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    assert!(
        runs.most >= 2.min(cores),
        "{} at once on {cores} cores",
        runs.most
    );
    assert!(runs.over.is_empty(), "{:?}", runs.over);

    // 2GiB: neither TLC's half nor, once BFS has ended, all of it holds two runs of 1g and
    // the 256MiB each JVM holds beside it.
    let runs = tlc_runs("memory_cli_tlc_charged", "2GiB", &[], None);
    assert!(runs.heaps.iter().all(|h| h == "-Xmx1g"), "{:?}", runs.heaps);
    assert_eq!(runs.most, 1);

    // 1GiB: TLC's half is less than one default heap, so the heap shrinks to it, and stays so
    // once BFS has ended: a heap is sized by the half whenever its run starts.
    let runs = tlc_runs("memory_cli_tlc_shrunk", "1GiB", &[], None);
    assert!(
        runs.heaps.iter().all(|h| h == "-Xmx512m"),
        "{:?}",
        runs.heaps
    );
    assert_eq!(runs.most, 1);

    // A heap the user names is kept, and the runs queue to fit it: two of 4g and 256MiB
    // each are past all of 8GiB.
    let runs = tlc_runs(
        "memory_cli_tlc_user_heap",
        "8GiB",
        &[("RDRA_TLC_HEAP", "4g")],
        None,
    );
    assert!(runs.heaps.iter().all(|h| h == "-Xmx4g"), "{:?}", runs.heaps);
    assert_eq!(runs.most, 1);
}

/// `--tlc-workers` gives every run its workers, and `RDRA_TLC_JOBS` bounds the runs at once
/// below what the memory allows; a value that is not a whole number above 0 is refused (#384).
#[cfg(unix)]
#[test]
fn the_tlc_knobs_fix_the_workers_and_the_runs_at_once() {
    // The fake passes every run that does not ask for 99g, so no cone reruns on one worker.
    let runs = tlc_runs(
        "memory_cli_tlc_knobs",
        "16GiB",
        &[("RDRA_TLC_WORKERS", "3"), ("RDRA_TLC_JOBS", "1")],
        Some("99g"),
    );
    assert_eq!(
        runs.workers,
        ["3", "3", "3"],
        "{}{}",
        runs.stdout,
        runs.stderr
    );
    assert_eq!(runs.most, 1);
    assert!(runs.stdout.contains(", 3 workers)"), "{}", runs.stdout);

    // `RDRA_TLC_HEAP=states` names no heap: a cone of a few states keeps the module's 1g.
    let runs = tlc_runs(
        "memory_cli_tlc_heap_states",
        "16GiB",
        &[("RDRA_TLC_HEAP", "states")],
        Some("99g"),
    );
    assert!(runs.heaps.iter().all(|h| h == "-Xmx1g"), "{:?}", runs.heaps);
    assert!(runs.stdout.contains("\ntlc_result: ok"), "{}", runs.stdout);

    let dir = scratch("memory_cli_tlc_bad_jobs");
    let model = dir.join("m.rdra");
    std::fs::write(&model, THREE_CONES).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env("RDRA_TLC_JOBS", "0")
        .args([
            "verify",
            "--no-prove",
            "--with-tlc",
            model.to_str().unwrap(),
        ])
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("RDRA_TLC_JOBS must be a whole number above 0, not `0`"),
        "{stderr}"
    );
}

/// A run that runs out of memory is run once more at twice the heap when TLC's share holds
/// that, and its line says so; when the share does not, it is a tool error with the hint.
/// It is not run again on one worker first, as a run that fails otherwise is (#309).
#[cfg(unix)]
#[test]
fn a_run_out_of_memory_reruns_once_at_twice_the_heap_within_the_share() {
    let runs = tlc_runs("memory_cli_tlc_oom_retry", "16GiB", &[], Some("1g"));
    assert_eq!(
        runs.heaps.iter().filter(|h| *h == "-Xmx1g").count(),
        3,
        "{:?}",
        runs.heaps
    );
    assert_eq!(
        runs.heaps.iter().filter(|h| *h == "-Xmx2g").count(),
        3,
        "{:?}",
        runs.heaps
    );
    assert!(runs.over.is_empty(), "{:?}", runs.over);
    // The line ends with what both launches cost (#384): the fake TLC sleeps a second in
    // each, the heap is the rerun's, and the workers the first launch's.
    let rerun = "(2 states, rerun at -Xmx2g after -Xmx1g ran out of memory, ";
    let reruns: Vec<&str> = runs.stdout.lines().filter(|l| l.contains(rerun)).collect();
    assert_eq!(reruns.len(), 3, "{}", runs.stdout);
    for line in reruns {
        let cost = line.split_once(rerun).unwrap().1;
        let (secs, rest) = cost.split_once(" s, ").expect("seconds");
        assert!(secs.parse::<f64>().unwrap() >= 2.0, "{line}");
        assert!(rest.starts_with("-Xmx2g, "), "{line}");
        assert!(
            rest.ends_with(" workers)") || rest.ends_with(" worker)"),
            "{line}"
        );
    }
    assert!(
        runs.stdout.contains("\ntlc_result: ok"),
        "{}{}",
        runs.stdout,
        runs.stderr
    );

    // 2GiB: TLC's half is 1GiB, which holds no 2g rerun.
    let runs = tlc_runs("memory_cli_tlc_oom_no_room", "2GiB", &[], Some("1g"));
    assert!(runs.heaps.iter().all(|h| h == "-Xmx1g"), "{:?}", runs.heaps);
    assert_eq!(runs.heaps.len(), 3, "{:?}", runs.heaps);
    assert!(
        runs.stderr
            .contains("hint: TLC ran out of memory; set the heap with RDRA_TLC_HEAP=4g"),
        "{}",
        runs.stderr
    );
    assert!(
        runs.stderr.contains("\ntlc_result: tool_error\n"),
        "{}",
        runs.stderr
    );
}

/// A run that passes the limit while TLC goes kills it: the fake `tlc` writes its pid and
/// becomes a sleep of a minute, and the engine-off cones of `insurance-claim-ops` pass this
/// process's half of the limit meanwhile, seconds after the first TLC run starts.
#[cfg(unix)]
#[test]
fn a_run_past_the_memory_limit_leaves_no_tlc_behind() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("memory_cli_tlc_killed");
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let tlc = bin.join("tlc");
    std::fs::write(
        &tlc,
        "#!/bin/sh\necho $$ >> \"$RDRA_TEST_RECORD\"\nexec sleep 60\n",
    )
    .unwrap();
    std::fs::set_permissions(&tlc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let record = dir.join("record");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(&dir)
        .env("PATH", path)
        .env("RDRA_TEST_RECORD", &record)
        .env("RDRA_ISH_SYMBOLIC", "0")
        .env("TMPDIR", &dir)
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_TLC_HEAP")
        .env_remove("JAVA_TOOL_OPTIONS")
        .args(["verify", "--no-prove", "--with-tlc"])
        .args(["--instance-count", "2", "--memory", "700MiB"])
        .arg(repo().join("samples/insurance-claim-ops"))
        .output()
        .expect("rdra-ish runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "error: memory limit 700MiB reached (350MiB of it for this process, the rest for TLC)"
        ),
        "{stderr}"
    );
    let pids = std::fs::read_to_string(&record).expect("tlc ran");
    for pid in pids.lines() {
        // A killed process nobody has reaped yet still has its pid: `ps` shows it as `Z`.
        let out = Command::new("ps").args(["-o", "stat=", "-p", pid]).output();
        let state = String::from_utf8_lossy(&out.unwrap().stdout).into_owned();
        let state = state.trim();
        assert!(
            state.is_empty() || state.starts_with('Z'),
            "tlc {pid} goes on: {state}"
        );
    }
}
