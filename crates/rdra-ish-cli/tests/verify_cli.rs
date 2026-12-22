//! `verify` as users run it: the native checker decides every check with no TLC on PATH and
//! no jar, and `--with-tlc` runs TLC beside it. Without `-o` a `--with-tlc` run that fails
//! keeps its temp dir and names it; a relative `-o` resolves against the working directory,
//! not TLC's.
//!
//! Without `tlc` on PATH each `--with-tlc` test is skipped with a printed reason;
//! `RDRA_REQUIRE_TLC=1` turns the skip into a failure. Every run here passes `--no-prove`, so
//! it prints the same with z3 on PATH or not, except the runs of `verify_proving`, which
//! read what the proof leaves to BFS and are skipped without z3 (`RDRA_REQUIRE_Z3=1` turns
//! that skip into a failure); `prove_cli` tests the proof.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/tools.rs"]
mod tools;

fn repo() -> PathBuf {
    dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).expect("repo root")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn have_tlc() -> bool {
    let found = Command::new("which")
        .arg("tlc")
        .output()
        .is_ok_and(|o| o.status.success());
    if !found {
        let reason = "tlc not on PATH (run inside `nix develop`)";
        assert!(
            std::env::var("RDRA_REQUIRE_TLC").as_deref() != Ok("1"),
            "RDRA_REQUIRE_TLC=1 but {reason}"
        );
        println!("skipped: {reason}");
    }
    found
}

/// Runs `verify` with no `tlc` on PATH and no jar, so a run that passes or fails here
/// started no TLC.
fn verify(cwd: &Path, tmpdir: &Path, args: &[&str]) -> Output {
    let empty = tmpdir.join("no-tools");
    std::fs::create_dir_all(&empty).unwrap();
    verify_on_path(cwd, tmpdir, &empty, args)
}

/// Runs `verify` with no TLC or Z3 on PATH and `env` set.
fn verify_env(cwd: &Path, tmpdir: &Path, env: &[(&str, &str)], args: &[&str]) -> Output {
    let empty = tmpdir.join("no-tools");
    std::fs::create_dir_all(&empty).unwrap();
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(cwd)
        .env("TMPDIR", tmpdir)
        .env("PATH", &empty)
        .env_remove("RDRA_TLC_JAR")
        .envs(env.iter().copied())
        .args(["verify", "--no-prove"])
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// Runs `verify` with `path` as PATH and no jar.
fn verify_on_path(cwd: &Path, tmpdir: &Path, path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(cwd)
        .env("TMPDIR", tmpdir)
        .env("PATH", path)
        .env_remove("RDRA_TLC_JAR")
        .args(["verify", "--no-prove"])
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// Runs `verify --with-tlc` with the caller's PATH, which `have_tlc` has found `tlc` on.
fn verify_with_tlc(cwd: &Path, tmpdir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(cwd)
        .env("TMPDIR", tmpdir)
        .args(["verify", "--no-prove"])
        .arg("--with-tlc")
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// The `tlc:` lines of `stdout`, each without what its TLC runs cost (`<secs> s, -Xmx<h>,
/// <n> workers` at the end of its parentheses, #384), so it reads as the native line does.
/// Every run line of a job TLC launched ends with the cost.
fn tlc_lines_without_cost(stdout: &str) -> Vec<String> {
    let cost = |notes: &[&str]| {
        let [secs, heap, workers] = notes else {
            return false;
        };
        secs.strip_suffix(" s")
            .is_some_and(|s| s.parse::<f64>().is_ok())
            && heap.starts_with("-Xmx")
            && (workers.ends_with(" worker") || workers.ends_with(" workers"))
    };
    stdout
        .lines()
        .filter(|l| l.starts_with("tlc: "))
        .map(|line| {
            let Some((head, inside)) = line.strip_suffix(')').and_then(|l| l.rsplit_once(" ("))
            else {
                return line.to_string();
            };
            let notes: Vec<&str> = inside.split(", ").collect();
            let keep = notes.len().saturating_sub(3);
            match cost(&notes[keep..]) {
                true if keep == 0 => head.to_string(),
                true => format!("{head} ({})", notes[..keep].join(", ")),
                false => line.to_string(),
            }
        })
        .collect()
}

/// `order_stability.rdra`: BFS decides `stable`, `unchanged`, and `precedes` on each one's
/// cone, with no TLC run, and prints the shortest trace to the step or state that breaks each
/// failing one. `check` evaluates none of them (#166).
#[test]
fn verify_decides_order_and_stability_by_bfs_and_check_does_not() {
    let tmp = scratch("verify_cli_order_stability");
    let sample = repo().join("samples/formal-verification/order_stability.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("\norder and stability properties: 6, each decided by BFS on its cone\n"),
        "{stdout}"
    );
    for (name, verdict) in [
        ("ShippedStaysShipped", "ok"),
        ("CancelledStaysCancelled", "violated"),
        ("AmountKeptOnceApproved", "ok"),
        ("AmountKeptOnceDecided", "violated"),
        ("ShippedAfterPaid", "ok"),
        ("ShippedAfterInvoiced", "violated"),
    ] {
        assert!(
            stdout.contains(&format!("property {name} (BFS on its cone): {verdict}\n")),
            "{name}\n{stdout}"
        );
    }
    let stable = "error[CancelledStaysCancelled]: property CancelledStaysCancelled is violated: its stable condition holds for Order#1 before step 3 and is false after it";
    assert!(stderr.contains(stable), "{stderr}");
    assert!(
        stderr.contains("counterexample (3 steps):\n    1. Place [Order#1]"),
        "{stderr}"
    );
    assert!(stderr.contains("    3. Reopen [Order#1]"), "{stderr}");
    assert!(
        stderr.contains("error[AmountKeptOnceDecided]: property AmountKeptOnceDecided is violated: step 4 changes a column unchanged(..) keeps for Order#1 while its when condition holds"),
        "{stderr}"
    );
    assert!(
        stderr.contains("error[ShippedAfterInvoiced]: property ShippedAfterInvoiced is violated: its second condition holds for Order#1 after step 4"),
        "{stderr}"
    );
    assert!(!stderr.contains("then nothing changes forever"), "{stderr}");
    assert!(
        stderr.contains("verification failed: 3 property violation(s)"),
        "{stderr}"
    );

    let check = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("check")
        .arg(&sample)
        .output()
        .expect("rdra-ish runs");
    let out = format!(
        "{}{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert_eq!(check.status.code(), Some(0), "{out}");
    for name in [
        "CancelledStaysCancelled",
        "AmountKeptOnceDecided",
        "ShippedAfterInvoiced",
    ] {
        assert!(!out.contains(name), "check reports {name}\n{out}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn failed_verify_without_out_keeps_and_names_its_specs() {
    if !have_tlc() {
        return;
    }
    let tmp = scratch("verify_cli_kept_specs");
    let sample = repo().join("samples/formal-verification-fail/order.rdra");
    let output = verify_with_tlc(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    let line = stderr
        .lines()
        .find_map(|l| l.strip_prefix("specs: "))
        .unwrap_or_else(|| panic!("no specs: line\n{stderr}"));
    let dir = line
        .strip_suffix(" (kept because a check failed)")
        .unwrap_or_else(|| panic!("specs: line does not say it was kept: {line}"));
    let dir = Path::new(dir);
    assert!(
        dir.join("cones.txt").is_file(),
        "{} is not kept",
        dir.display()
    );
    assert!(dir.join("Cone_Inv_Order_0.tla").is_file());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A native run without `-o` writes no spec, failing or not; a passing `--with-tlc` run
/// removes the temp dir it wrote.
#[test]
fn passing_verify_without_out_removes_its_specs() {
    let tmp = scratch("verify_cli_removed_specs");
    let left = |tmp: &Path| -> usize {
        std::fs::read_dir(tmp)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("rdra-ish-tlc-"))
            .count()
    };
    for sample in ["check_met.rdra", "check_unmet.rdra"] {
        let sample = repo().join("samples/formal-verification").join(sample);
        let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
        assert!(output.status.code().is_some(), "{output:?}");
        assert_eq!(left(&tmp), 0, "a native run wrote specs");
    }
    if have_tlc() {
        let sample = repo().join("samples/formal-verification/check_met.rdra");
        let output = verify_with_tlc(&repo(), &tmp, &[sample.to_str().unwrap()]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(left(&tmp), 0, "a passing run left its specs");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn relative_out_is_relative_to_the_working_directory() {
    let cwd = scratch("verify_cli_relative_out");
    let sample = repo().join("samples/formal-verification/check_met.rdra");
    let output = verify(&cwd, &cwd, &[sample.to_str().unwrap(), "-o", "specs"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let index = std::fs::read_to_string(cwd.join("specs/cones.txt")).expect("specs/cones.txt");
    assert!(index.contains("Check_CartLine_qty_0"), "{index}");
    let _ = std::fs::remove_dir_all(&cwd);
}

/// A counterexample prints in model terms, through the renderer `check` uses. Natively it
/// is BFS's shortest trace; under `--with-tlc` TLC's prints too, before TLC's own error line.
#[test]
fn a_counterexample_prints_in_model_terms() {
    let tmp = scratch("verify_cli_model_terms");
    let sample = repo().join("samples/formal-verification/cross_order_payment_split.rdra");
    let in_order = |stderr: &str, lines: &[&str]| {
        let mut rest = stderr;
        for expected in lines {
            let at = rest
                .find(expected)
                .unwrap_or_else(|| panic!("{expected:?} missing or out of order\n{stderr}"));
            rest = &rest[at + expected.len()..];
        }
    };
    let trace = [
        "error[MultiForbidden_Order_0]: invariant MultiForbidden_Order_0 is violated: ",
        "  rule: ",
        "cross_order_payment_split.rdra:44:1",
        "  counterexample (3 steps):",
        "    1. Place [Order#1, Payment#1]",
        "    2. Pay_1, transaction 1 of Pay [Payment#1]",
        "         Payment#1.status: pending -> captured",
        "    3. Cancel [Order#1]",
    ];
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    in_order(&stderr, &trace);
    assert!(!stderr.contains("from TLC"), "{stderr}");
    assert!(!stderr.contains("violated: Error:"), "{stderr}");
    assert!(stderr.contains("\nresult: counterexample\n"), "{stderr}");
    if have_tlc() {
        let output = verify_with_tlc(&repo(), &tmp, &[sample.to_str().unwrap()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        in_order(&stderr, &trace);
        in_order(
            &stderr,
            &[
                "tlc: Cone_MultiForbidden_Order_0 (",
                "  counterexample (3 steps, from TLC):",
                "violated: Error: Invariant MultiForbidden_Order_0 is violated.",
                "\nresult: counterexample\ntlc_result: counterexample\n",
            ],
        );
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Two rules that fail in exactly the same states (#64): the cross-entity rule, listed after
/// the forbidden state, still prints. TLC reports one violated check per state, so `verify`
/// reruns the cone without the forbidden state to find it.
const SAME_STATE_RULES: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, paid) @default(pending) }
entity Parcel "荷物" { id: Int @pk  state: Enum(packed, sent) @default(packed) }
relate(Parcel, Order, N:1)
usecase Place "注文"
usecase Pack "梱包"
usecase Send "発送"
creates(Place, Order)
creates(Pack, Parcel)
transitions(Send, Parcel.state, packed -> sent)
forbidden(Parcel, state == sent)
invariant(Order, Parcel).along(Parcel, Order).when(Parcel.state == sent).then(Order.status == paid)
"#;

#[test]
fn verify_reports_every_rule_that_fails_in_the_same_state() {
    let tmp = scratch("verify_cli_same_state");
    let model = tmp.join("m.rdra");
    std::fs::write(&model, SAME_STATE_RULES).unwrap();
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    for name in ["Forbidden_Parcel_0", "MultiInv_Order_0"] {
        assert!(
            stderr.contains(&format!("error[{name}]: invariant {name} is violated: ")),
            "{name} missing\n{stderr}"
        );
    }
    if !have_tlc() {
        return;
    }
    let output = verify_with_tlc(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    let cone = stderr
        .split("\ntlc: Cone_")
        .find(|block| block.starts_with("MultiInv_Order_0 ("))
        .unwrap_or_else(|| panic!("no block for the cross-entity cone\n{stderr}"));
    for name in ["Forbidden_Parcel_0", "MultiInv_Order_0"] {
        assert!(
            cone.contains(&format!("error[{name}]: invariant {name} is violated: ")),
            "{name} missing\n{stderr}"
        );
        assert!(
            cone.contains(&format!("violated: Error: Invariant {name} is violated.")),
            "{name}'s TLC line missing\n{stderr}"
        );
    }
    assert!(!stderr.contains("BFS and TLC disagree"), "{stderr}");
    assert!(!stderr.contains("EngineDisagreement"), "{stderr}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Each temporal property is decided on its own cone and its counterexample prints in model
/// terms, named after the property, with no TLC on PATH: a leads_to that an endless cancel and
/// reopen breaks loops back. `-o` still writes a module per run.
#[test]
fn a_temporal_counterexample_prints_its_lasso_in_model_terms() {
    let tmp = scratch("verify_cli_temporal");
    let sample = repo().join("samples/formal-verification/temporal_unmet.rdra");
    let out = tmp.join("M.tla");
    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "-o", out.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    // The always needs one cone run; the leads_to's counterexample is confirmed by the `_WF`
    // run, the same cone with `WF_vars(Next)`.
    assert!(
        stdout.contains("\nCone_NeverShipped [NeverShipped]: counterexample (31 states)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nCone_PendingLeadsToDelivered [PendingLeadsToDelivered]: counterexample (31 states, Cone_PendingLeadsToDelivered_WF: counterexample)\n"),
        "{stdout}"
    );
    for (module, property, wf_next) in [
        ("Cone_NeverShipped", "NeverShipped", false),
        (
            "Cone_PendingLeadsToDelivered",
            "PendingLeadsToDelivered",
            false,
        ),
        (
            "Cone_PendingLeadsToDelivered_WF",
            "PendingLeadsToDelivered",
            true,
        ),
    ] {
        let cfg = std::fs::read_to_string(tmp.join(format!("{module}.cfg"))).unwrap();
        assert_eq!(cfg.matches("PROPERTY ").count(), 1, "{cfg}");
        assert!(cfg.contains(&format!("PROPERTY {property}\n")), "{cfg}");
        let tla = std::fs::read_to_string(tmp.join(format!("{module}.tla"))).unwrap();
        assert_eq!(tla.contains("WF_vars(Next)"), wf_next, "{module}");
    }
    assert!(!tmp.join("Cone_NeverShipped_WF.tla").exists());
    let whole = std::fs::read_to_string(tmp.join("M.cfg")).expect("the whole-model cfg");
    assert_eq!(whole.matches("PROPERTY ").count(), 2, "{whole}");
    let index = std::fs::read_to_string(tmp.join("cones.txt")).unwrap();
    assert_eq!(
        index,
        "Cone_NeverShipped.tla: NeverShipped\n\
         Cone_PendingLeadsToDelivered.tla: PendingLeadsToDelivered\n\
         Cone_PendingLeadsToDelivered_WF.tla: PendingLeadsToDelivered\n"
    );

    let block = |name: &str| -> &str {
        let head = format!("error[{name}]: property {name} is violated: ");
        let at = stderr
            .find(&head)
            .unwrap_or_else(|| panic!("no {head:?}\n{stderr}"));
        let rest = &stderr[at..];
        let end = ["\nerror[", "\nresult: "]
            .iter()
            .filter_map(|m| rest[1..].find(m).map(|k| k + 1))
            .min()
            .unwrap_or(rest.len());
        &rest[..end]
    };
    // An always fails at a state: BFS's shortest trace to it, with no loop.
    let always = block("NeverShipped");
    assert!(
        always.contains("its always condition is false for Order#1 after step 3"),
        "{always}"
    );
    assert!(always.contains("  counterexample (3 steps):"), "{always}");
    assert!(!always.contains("then "), "{always}");
    let leads_to = block("PendingLeadsToDelivered");
    assert!(
        leads_to.contains("its leads_to trigger holds for Order#"),
        "{leads_to}"
    );
    assert!(leads_to.contains("ReopenOrder [Order#"), "{leads_to}");
    assert!(
        leads_to.contains("\n    then loops back to step "),
        "{leads_to}"
    );
    assert!(!stderr.contains("BFS and TLC disagree"), "{stderr}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `.fair(Register, Dismiss)` rules out the run where another application amends forever: the
/// fair property holds, the same claim without it fails with a lasso, and verify names the
/// assumption the passing verdict rests on.
#[test]
fn a_fair_property_holds_where_the_unfair_one_loops() {
    let tmp = scratch("verify_cli_fair");
    let sample = repo().join("samples/formal-verification/temporal_fair.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("\n  GrantEnds assumes weak fairness per instance on Register, Dismiss\n"),
        "{stdout}"
    );
    assert!(stdout.contains("[GrantEnds]: ok"), "{stdout}");
    assert!(
        stdout.contains("[GrantEndsUnfair]: counterexample"),
        "{stdout}"
    );
    assert!(!stderr.contains("error[GrantEnds]:"), "{stderr}");
    assert!(stderr.contains("error[GrantEndsUnfair]:"), "{stderr}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `temporal_along.rdra`: the property with `.along(Payment, Order)` holds on its cone, which
/// keeps the owner link, and the same formula without it fails on a captured payment beside
/// an order it does not belong to (#165).
#[test]
fn a_property_along_reads_only_linked_rows() {
    let tmp = scratch("verify_cli_along");
    let sample = repo().join("samples/formal-verification/temporal_along.rdra");
    let out = tmp.join("M.tla");
    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "-o", out.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("[CapturedPaid]: ok"), "{stdout}");
    assert!(
        stdout.contains("[CapturedPaidAnyOrder]: counterexample"),
        "{stdout}"
    );
    assert!(!stderr.contains("error[CapturedPaid]:"), "{stderr}");
    assert!(
        stderr.contains("error[CapturedPaidAnyOrder]: property CapturedPaidAnyOrder is violated"),
        "{stderr}"
    );
    let tla = std::fs::read_to_string(tmp.join("Cone_CapturedPaid.tla")).unwrap();
    assert!(
        tla.contains("Payment_exists[b0] = \"present\" /\\ Order_exists[b1] = \"present\" /\\ Payment_owner_Order[b0] = b1) =>"),
        "{tla}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A property without `.fair` rests on the whole model's `WF_vars(Next)`, which the cone
/// does not keep: the cone's two runs leave it undecided, and the whole-model run decides it
/// under the budget. With a budget of 0 s the whole-model run is stopped, the property is
/// listed as not decided, and the run still ends in `OK:` as a BFS cone at its cap does.
#[test]
fn a_property_the_cone_cannot_decide_runs_on_the_whole_model_under_the_budget() {
    let tmp = scratch("verify_cli_whole_model");
    let sample = repo().join("samples/formal-verification/order.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("\ntemporal properties: 2, each checked on its cone, and on the whole model only when the cone does not decide it (budget 300 s)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nCone_PaidLeadsToShipped [PaidLeadsToShipped]: not decided (31 states, Cone_PaidLeadsToShipped_WF: ok, needs the whole model's WF_vars(Next))\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nRdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: ok (31 states)\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("not checked:"), "{stdout}");

    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--temporal-budget", "0"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains("\nRdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: not decided (stopped at the time budget of 0 s)\n")
            || stdout.contains("\nRdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: not decided (31 states, stopped at the time budget of 0 s)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nnot checked: 2 temporal properties not decided\n  PaidLeadsToShipped: the whole-model run stopped at the time budget of 0 s"),
        "{stdout}"
    );
    assert!(
        stdout.contains("; raise --temporal-budget, or name the use cases the property relies on with .fair(UseCase, ...)"),
        "{stdout}"
    );
    // Exit 0, but something is undecided: `result:` is not `ok`.
    assert!(!stdout.contains("result: ok"), "{stdout}");
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
    assert!(!stdout.contains("tlc_result"), "{stdout}");
    assert!(
        stdout.ends_with("OK: no errors within 2 instances per entity, Int 0..5\n"),
        "{stdout}"
    );
    assert!(
        stderr.contains("warning: 2 temporal properties the budget left undecided; the OK line holds only for what was decided (--deny-undecided fails the run)\n"),
        "{stderr}"
    );

    let output = verify(
        &repo(),
        &tmp,
        &[
            sample.to_str().unwrap(),
            "--temporal-budget",
            "0",
            "--deny-undecided",
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("verification incomplete: 2 temporal properties the budget left undecided (--deny-undecided)"),
        "{stderr}"
    );
    assert!(!stdout.contains("OK:"), "{stdout}");
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
    assert!(!stdout.contains("result: ok"), "{stdout}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `verify` states the bounds first, and a passing run ends with them in its `OK:` line.
#[test]
fn verify_prints_the_bounds_line_and_an_ok_line_that_repeats_them() {
    let tmp = scratch("verify_cli_bounds");
    let sample = repo().join("samples/formal-verification/check_met.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(
        stdout.lines().any(|l| l
            == "bounds: 2 instances per entity, Int 0..5 (TLA+ InstanceCount=2, IntRange=0..5); no state cap per BFS cone, memory 20GiB; entities a check does not read are unbounded"),
        "{stdout}"
    );
    assert_eq!(
        stdout.lines().last(),
        Some("OK: no errors within 2 instances per entity, Int 0..5"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `--max-states` is the state cap of every BFS run: a cone `order.rdra` decides in 31 states
/// is not decided at 10, and decided at 31; the header names the cap in force.
#[test]
fn max_states_raises_the_cap_of_each_cone() {
    let tmp = scratch("verify_cli_max_states_cone");
    let sample = repo().join("samples/formal-verification/order.rdra");
    let sample = sample.to_str().unwrap();
    let small = verify(&repo(), &tmp, &[sample, "--max-states", "10"]);
    let stdout = String::from_utf8_lossy(&small.stdout);
    assert!(
        stdout.contains("; 10 states per BFS cone;"),
        "the header names the cap in force: {stdout}"
    );
    assert!(
        stdout.contains("Cone_Forbidden_Order_0 [Forbidden_Order_0, Inv_Order_0, AfterAssert_DeliverOrder_0]: not decided (10 states, stopped at the state cap (--max-states) or the memory limit)"),
        "{stdout}"
    );
    let stderr = String::from_utf8_lossy(&small.stderr);
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );

    let large = verify(&repo(), &tmp, &[sample, "--max-states", "31"]);
    let stdout = String::from_utf8_lossy(&large.stdout);
    assert!(stdout.contains("; 31 states per BFS cone;"), "{stdout}");
    assert!(
        stdout.contains("\nCone_Forbidden_Order_0 [Forbidden_Order_0, Inv_Order_0, AfterAssert_DeliverOrder_0]: ok (31 states)\n"),
        "{stdout}"
    );
    assert!(stdout.contains("\nresult: ok\n"), "{stdout}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The whole-model run takes the same `--max-states`: with a second entity the whole model
/// has 403 states, though each cone has 31. At 100 the run is stopped and the hint names the
/// flag; at 403 it decides. Without the flag it stays under 2^21 and decides.
#[test]
fn max_states_raises_the_cap_of_the_whole_model_run() {
    let tmp = scratch("verify_cli_max_states_whole");
    let mut src =
        std::fs::read_to_string(repo().join("samples/formal-verification/order.rdra")).unwrap();
    src.push_str(
        r#"
entity Parcel "Parcel" {
  id: Int @pk
  status: Enum(packed, sent, received) @default(packed)
}
usecase PackParcel "Pack"
usecase SendParcel "Send"
usecase ReceiveParcel "Receive"
buc BucParcel "Parcel"
contains(BucParcel, PackParcel)
contains(BucParcel, SendParcel)
contains(BucParcel, ReceiveParcel)
creates(PackParcel, Parcel)
updates(SendParcel, Parcel)
updates(ReceiveParcel, Parcel)
transitions(SendParcel, Parcel.status, packed -> sent)
transitions(ReceiveParcel, Parcel.status, sent -> received)
"#,
    );
    let model = tmp.join("m.rdra");
    std::fs::write(&model, src).unwrap();
    let model = model.to_str().unwrap();

    let small = verify(&repo(), &tmp, &[model, "--max-states", "100"]);
    let stdout = String::from_utf8_lossy(&small.stdout);
    assert!(
        stdout.contains("\nRdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: not decided (100 states, stopped at the state cap of 100 states)\n"),
        "{stdout}"
    );
    assert!(stdout.contains("so raise --max-states ("), "{stdout}");

    for args in [&["--max-states", "403"][..], &[]] {
        let large = verify(&repo(), &tmp, &[&[model][..], args].concat());
        let stdout = String::from_utf8_lossy(&large.stdout);
        assert!(
            stdout
                .contains("\nRdraSpec_PaidLeadsToShipped [PaidLeadsToShipped]: ok (403 states)\n"),
            "{args:?}: {stdout}"
        );
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `--max-patterns` caps a run that builds an entity view (#251, #296), and no run of
/// `verify` builds one: `order.rdra`'s Order has five patterns, and a cap of 3 stops nothing,
/// so `verify` decides what it decides at the default. `check` builds the views, and the
/// cap stops it there (`check_cli`'s `PatternCapReached` test).
#[test]
fn max_patterns_stops_no_run_of_verify() {
    let tmp = scratch("verify_cli_max_patterns");
    let sample = repo().join("samples/formal-verification/order.rdra");
    let sample = sample.to_str().unwrap();
    let capped = verify(&repo(), &tmp, &[sample, "--max-patterns", "3"]);
    let default = verify(&repo(), &tmp, &[sample]);
    let stdout = String::from_utf8_lossy(&capped.stdout);
    assert!(!stdout.contains("pattern cap ("), "{stdout}");
    assert!(stdout.contains("\nresult: ok\n"), "{stdout}");
    assert_eq!(capped.stdout, default.stdout);
    assert_eq!(capped.status.code(), default.status.code());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A state no use case reaches fails `verify` from BFS on the entity cones, though no
/// invariant or property is violated: `result: counterexample` and exit 1.
#[test]
fn an_unwitnessed_state_fails_verify_while_the_checks_pass() {
    let tmp = scratch("verify_cli_unwitnessed");
    let sample = repo().join("samples/formal-verification/unwitnessed_state.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(!stdout.contains("result: ok"), "{stdout}");
    assert!(
        stderr.lines().any(|l| l == "result: counterexample"),
        "{stderr}"
    );
    assert!(!stdout.contains("OK: no errors"), "{stdout}");
    assert!(
        stderr.contains(
            "error[Witness_Order_status_refunded]: state Order.status = refunded has no reachability witness: no sequence of use cases from the start reaches it\n  state model: Order.status, entered by Refund (shipped -> refunded)"
        ),
        "{stderr}"
    );
    assert!(stderr.contains("unwitnessed_state.rdra:31:1"), "{stderr}");
    assert!(
        stderr.contains("\nwarning[Runs_Refund]: use case Refund can never run: each of its guards holds in some reachable state, but never all of them in one\n"),
        "{stderr}"
    );
    assert!(
        stdout.lines().any(|l| l
            == "state models (BFS on 1 entity cone): 1 state model, 3 states witnessed, 1 deadlock, 1 use case that never runs"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// An instance that can never leave a state fails `verify` from BFS on the entity cones, though
/// no invariant or property is violated; the summary line counts it.
#[test]
fn a_deadlock_fails_verify_while_the_checks_pass() {
    let tmp = scratch("verify_cli_deadlock");
    let sample = repo().join("samples/formal-verification/deadlock.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(!stdout.contains("result: ok"), "{stdout}");
    assert!(
        stderr.lines().any(|l| l == "result: counterexample"),
        "{stderr}"
    );
    assert!(!stdout.contains("OK: no errors"), "{stdout}");
    assert!(
        stderr.contains(
            "error[Deadlock_Order_status_paid]: deadlock: Order#1 stays at status = paid forever, and paid is not an end state\n  leaves paid: Ship (paid -> shipped)"
        ),
        "{stderr}"
    );
    assert!(stderr.contains("deadlock.rdra:29:1"), "{stderr}");
    assert!(
        stdout.lines().any(|l| l
            == "state models (BFS on 1 entity cone): 1 state model, 3 states witnessed, 1 deadlock, 1 use case that never runs"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `verify` decides a `can_reach` by BFS at its bounds and says so; TLC could not check it.
/// At two instances the trap is the same, and the passing model passes.
#[test]
fn verify_decides_a_can_reach_natively() {
    let tmp = scratch("verify_cli_can_reach");
    let sample = repo().join("samples/formal-verification/can_reach_unmet.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.lines().any(|l| l
            == "can_reach properties: 1, decided natively by BFS on each one's cone (TLC cannot check AG EF)"),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l == "can_reach (BFS on 1 cone): 1 checked, 1 violated"),
        "{stdout}"
    );
    assert!(!stdout.contains("not checked"), "{stdout}");
    assert!(
        stderr.contains(
            "error[OrderCanFinish]: property OrderCanFinish is violated: from the counterexample's last state no path reaches its goal for Order#1"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("  confined: from there Order#1 stays within 34 reachable states, where its goal never holds:\n    status = pending\n    status = on_hold\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Error: verification failed: 1 can_reach error(s) from BFS on their cones"),
        "{stderr}"
    );
    let met = repo().join("samples/formal-verification/can_reach_met.rdra");
    let output = verify(&repo(), &tmp, &[met.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(
        stdout
            .lines()
            .any(|l| l == "can_reach (BFS on 1 cone): 1 checked, 0 violated"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A `can_reach` cone explicit BFS cannot finish (here past one state,
/// `RDRA_ISH_SYMBOLIC_BFS_CAP`) is decided on the symbolic engine's set and prints, to the byte,
/// what explicit BFS prints: a violation with its trace and what the instance is confined to,
/// and one that holds. A work budget the set fits in and the reader does not leaves it not
/// decided, and names the budget.
#[test]
fn the_symbolic_engine_decides_a_can_reach_bfs_cannot_finish() {
    let dir = scratch("verify_cli_can_reach_engine");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let of = |rel: &str| repo().join(rel);
    for (model, traced) in [
        (of("samples/formal-verification/can_reach_unmet.rdra"), 1),
        (of("samples/formal-verification/can_reach_met.rdra"), 0),
        (
            of("crates/rdra-ish-cli/tests/fixtures/reach/two_queues.rdra"),
            1,
        ),
    ] {
        let name = model.display();
        let explicit = verify_engine(&dir, &model, &[], true);
        let (stdout, stderr) = verify_engine_bfs_cap(&dir, &model, &[], false, Some("1"));
        let decided = (stderr.lines())
            .filter(|l| l.starts_with("symbolic: decided "))
            .filter(|l| l.contains(&format!(" traced={traced} ")));
        assert!(decided.count() >= 1, "{name}: {stderr}");
        assert!(!stderr.contains("fallback="), "{name}: {stderr}");
        assert_eq!(
            without_engine_lines((stdout, stderr)),
            without_engine_lines(explicit),
            "{name}"
        );
    }
    let model = of("samples/formal-verification/can_reach_unmet.rdra");
    let args = ["--work", "1000"];
    let (stdout, stderr) = verify_engine_bfs_cap(&dir, &model, &args, false, Some("1"));
    assert!(
        stderr.contains("symbolic: decided count=273 ")
            && stderr.contains("symbolic: fallback=gave_up_nodes "),
        "the entity cone's set fits the budget: {stderr}"
    );
    assert!(
        stdout.contains(
            "can_reach OrderCanFinish is not decided: on the OrderCanFinish cone the symbolic \
             engine stopped at its work budget (1000 units; raise it with --work"
        ),
        "{stdout}"
    );
    assert!(
        (stdout.lines())
            .any(|l| l == "can_reach (BFS on 1 cone): 1 checked, 0 violated, 1 not decided"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The cones of `stable`, `unchanged`, `precedes` and `always` explicit BFS cannot finish (here
/// past one state, `RDRA_ISH_SYMBOLIC_BFS_CAP`) are decided on the symbolic engine's set with
/// explicit BFS's verdicts and vacuous premises, and each violation with a trace as long as
/// its shortest. A work budget the sets do not fit in leaves them not decided.
#[test]
fn the_symbolic_engine_decides_the_safety_properties_bfs_cannot_finish() {
    let dir = scratch("verify_cli_properties_engine");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    // What a run says of the properties, and the length of each counterexample.
    let said = |(stdout, stderr): &(String, String)| -> Vec<String> {
        let all = stdout.lines().chain(stderr.lines());
        all.filter(|l| {
            l.starts_with("property ")
                || l.starts_with("error[")
                || l.starts_with("warning[Vacuous")
                || l.starts_with("  counterexample (")
                || l.starts_with("result:")
        })
        .map(str::to_string)
        .collect()
    };
    let corpus = "crates/rdra-ish-cli/tests/engine_corpus";
    for rel in [
        "samples/formal-verification/order_stability.rdra".to_string(),
        "samples/formal-verification/temporal_along.rdra".to_string(),
        format!("{corpus}/safety_vacuity.rdra"),
        format!("{corpus}/safety_precedes_latch.rdra"),
        format!("{corpus}/safety_stable_across_delete.rdra"),
        format!("{corpus}/safety_stable_frees_slots.rdra"),
    ] {
        let model = repo().join(&rel);
        let explicit = verify_engine(&dir, &model, &[], true);
        let engine = verify_engine_bfs_cap(&dir, &model, &[], false, Some("1"));
        assert!(!said(&explicit).is_empty(), "{rel}: {}", explicit.0);
        assert_eq!(said(&engine), said(&explicit), "{rel}");
        assert!(
            !engine.1.contains("symbolic: fallback=found_property"),
            "{rel}: {}",
            engine.1
        );
    }
    let model = repo().join("samples/formal-verification/order_stability.rdra");
    let small = verify_engine_bfs_cap(&dir, &model, &["--work", "150"], false, Some("1"));
    let undecided =
        "(BFS on its cone): not decided: the symbolic engine stopped at its work budget \
                     (150 units; raise it with --work";
    let named = small.0.lines().filter(|l| l.contains(undecided)).count();
    assert_eq!(named, 6, "{}", small.0);
    assert!(!small
        .0
        .contains("property ShippedStaysShipped (BFS on its cone): ok"));
    assert!(
        small.1.contains("work budget"),
        "the closing warning names it: {}",
        small.1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `two_queues.rdra`: each entity cone finishes under `--max-states 40`, while the cone of the
/// `can_reach`, the product of both, stops at it. That `can_reach` is not decided: it is listed
/// under `not checked:` with the cap, the `result:` line says `not decided`, and
/// `--deny-undecided` fails the run. Run to the end, its cone breaks it (#246).
#[test]
fn a_can_reach_whose_cone_stops_at_the_state_cap_is_not_decided() {
    let tmp = scratch("verify_cli_can_reach_capped");
    let fixture = repo().join("crates/rdra-ish-cli/tests/fixtures/reach/two_queues.rdra");
    let fixture = fixture.to_str().unwrap();

    let whole = verify(&repo(), &tmp, &[fixture]);
    let stdout = String::from_utf8_lossy(&whole.stdout);
    assert_eq!(whole.status.code(), Some(1), "{stdout}");
    assert!(
        stdout
            .lines()
            .any(|l| l == "can_reach (BFS on 1 cone): 1 checked, 1 violated"),
        "{stdout}"
    );

    let capped = verify(&repo(), &tmp, &[fixture, "--max-states", "40"]);
    let stdout = String::from_utf8_lossy(&capped.stdout);
    let stderr = String::from_utf8_lossy(&capped.stderr);
    assert_eq!(capped.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "\nnot checked: 1 finding not decided\n  can_reach BothCanFinish is not decided: the \
             BothCanFinish cone stopped at the state cap (40 states)\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l == "can_reach (BFS on 1 cone): 1 checked, 0 violated, 1 not decided"),
        "{stdout}"
    );
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "warning: 1 finding a cone stopped at the state cap or the memory limit left undecided"
        ),
        "{stderr}"
    );

    let denied = verify(
        &repo(),
        &tmp,
        &[fixture, "--max-states", "40", "--deny-undecided"],
    );
    let stdout = String::from_utf8_lossy(&denied.stdout);
    let stderr = String::from_utf8_lossy(&denied.stderr);
    assert_eq!(denied.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
    assert!(!stdout.contains("OK:"), "{stdout}");
    assert!(
        stderr.contains(
            "verification incomplete: 1 finding a cone stopped at the state cap or the memory \
             limit left undecided (--deny-undecided)"
        ),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `verify --entity Order` defers Audit's build error, decides Order's invariant cone, and
/// passes in the selected scope; the whole run stops at the build gate.
#[test]
fn an_entity_scope_verifies_part_of_a_model() {
    let tmp = scratch("verify_cli_partial_scope");
    let sample = repo().join("samples/formal-verification/partial_scope.rdra");
    let sample = sample.to_str().unwrap();
    let whole = verify(&repo(), &tmp, &[sample]);
    let stderr = String::from_utf8_lossy(&whole.stderr);
    assert_eq!(whole.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("no TLA+ written"), "{stderr}");

    let scoped = verify(&repo(), &tmp, &[sample, "--entity", "Order"]);
    let stdout = String::from_utf8_lossy(&scoped.stdout);
    let stderr = String::from_utf8_lossy(&scoped.stderr);
    assert_eq!(scoped.status.code(), Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines[1], "scope: --entity Order", "{stdout}");
    assert!(
        stdout.contains(
            "\nnot checked: 1 entity view (Audit), 1 invariant (Forbidden_Audit_1), 0 after-asserts; 1 build error deferred; 1 finding not decided\n  deferred error[DerivedColumnRead_Audit_score]: Audit: Audit.score is derived by arithmetic"
        ),
        "{stdout}"
    );
    assert!(
        lines.contains(&"Cone_Forbidden_Order_0 [Forbidden_Order_0]: ok (7 states)"),
        "{stdout}"
    );
    assert!(lines.contains(&"result: ok"), "{stdout}");
    assert_eq!(
        lines.last(),
        Some(&"OK: no errors in the selected scope, within 2 instances per entity, Int 0..5"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `verify --buc` runs the BFS pass on the scoped system, lists what it cannot decide and the
/// temporal properties it skips under `not checked:`, and passes in the selected scope.
#[test]
fn a_buc_scope_skips_temporal_properties_and_leaves_progress_undecided() {
    let tmp = scratch("verify_cli_buc_scope");
    let sample = repo().join("samples/formal-verification/order.rdra");
    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--buc", "BucOrderLifecycle"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines[1].starts_with("scope: --buc BucOrderLifecycle ("),
        "{stdout}"
    );
    assert!(
        lines.contains(&"temporal properties: 2, not checked: a scoped run checks none"),
        "{stdout}"
    );
    assert!(
        lines.contains(&"not checked: 2 temporal properties"),
        "{stdout}"
    );
    assert_eq!(
        lines.last(),
        Some(&"OK: no errors in the selected scope, within 2 instances per entity, Int 0..5"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A condition on the use case that creates a row reads a column the creation leaves at its
/// default, so the guard reads a successor only `UNCHANGED` binds: the invariant's cone, the
/// property's cone, and the whole model all decide.
#[test]
fn a_creation_guard_on_an_unassigned_column_is_decided() {
    let tmp = scratch("verify_cli_guard_on_unassigned");
    let model = tmp.join("m.rdra");
    std::fs::write(
        &model,
        r#"entity E "E" { id: Int @pk  status: Enum(a, b) @default(a)  seen: Bool @default(false) }
usecase Make "作成"
usecase Flip "切替"
creates(Make, E)
transitions(Flip, E.status, a -> b)
sets(Flip, E.seen == true)
condition Fresh "新規"
holds(Fresh, E.status == a)
applies_to(Fresh, Make)
forbidden(E, status == b, seen == false)
property P eventually(E.status == b)
"#,
    )
    .unwrap();
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines.contains(&"Cone_Forbidden_E_0 [Forbidden_E_0]: ok (7 states)"),
        "{stdout}"
    );
    assert!(lines.contains(&"RdraSpec_P [P]: ok (7 states)"), "{stdout}");
    assert!(lines.contains(&"result: ok"), "{stdout}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Runs `verify` on `src` with `-o <tmp>/<out>`; returns stdout, stderr, the exit code, and
/// the out dir.
fn verify_model(test: &str, src: &str, out: &str) -> (String, String, Option<i32>, PathBuf) {
    verify_model_with(test, src, out, false)
}

/// `verify_model`, under `--with-tlc` when `tlc`.
fn verify_model_with(
    test: &str,
    src: &str,
    out: &str,
    tlc: bool,
) -> (String, String, Option<i32>, PathBuf) {
    let tmp = scratch(test);
    let model = tmp.join("m.rdra");
    std::fs::write(&model, src).unwrap();
    let dir = tmp.join("out");
    let target = dir.join(out);
    let args = [model.to_str().unwrap(), "-o", target.to_str().unwrap()];
    let output = match tlc {
        true => verify_with_tlc(&repo(), &tmp, &args),
        false => verify(&repo(), &tmp, &args),
    };
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code(),
        dir,
    )
}

/// A leads_to `P` fails only on the cone with `WF_vars(Next)`, module `Cone_P_WF`.
const WF_NAMED: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, delivered, cancelled) @default(pending)  delivered_at: DateTime @null }
usecase Place "注文"
usecase Deliver "配達"
usecase Cancel "取消"
usecase Reopen "再開"
creates(Place, Order)
transitions(Deliver, Order.status, pending -> delivered)
sets(Deliver, Order.delivered_at == present)
transitions(Cancel, Order.status, pending -> cancelled)
transitions(Reopen, Order.status, cancelled -> pending)
property P "注文はいずれ届く"
  leads_to(Order.status == pending, Order.status == delivered)
property P_WF "届いた注文には日時がある"
  always(Order.status != delivered or Order.delivered_at == present)
"#;

/// `Q`'s cone reduces the gate and the key behind it, so its counterexample is read on the
/// unreduced cone, module `Cone_Q_Full`. The key is what the reduction folds: the gate's states
/// alone are each a class (#101).
const FULL_NAMED: &str = r#"
entity Key "鍵" { id: Int @pk  status: Enum(locked, unlocked) @default(locked) }
usecase Unlock "解錠"
transitions(Unlock, Key.status, locked -> unlocked)
condition KeyOpen "鍵が開いている"
holds(KeyOpen, Key.status == unlocked)
applies_to(KeyOpen, Swing)
entity Gate "門" { id: Int @pk  status: Enum(shut, open) @default(shut)  latch: Bool @default(false) }
entity Job "作業" { id: Int @pk  status: Enum(waiting, running) @default(waiting) }
relate(Job, Gate, N:1)
usecase BuildGate "設置"
usecase Swing "開く"
usecase Unlatch "掛け金を外す"
usecase Submit "投入"
usecase Start "開始"
creates(BuildGate, Gate)
transitions(Swing, Gate.status, shut -> open)
sets(Unlatch, Gate.latch == true)
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
condition GateOpen "門が開いている"
holds(GateOpen, Gate.status == open)
applies_to(GateOpen, Start)
property Q "作業は待つ"
  always(Job.status == waiting)
property Q_Full "作業はまだ待つ"
  always(Job.status == waiting)
"#;

/// A property named like another property's `_WF` or `_Full` module keeps `Cone_<name>`, and
/// the other module takes `_2`; the two shared one file, so the first property's second run
/// read the wrong spec and ended in `tool_error`.
#[test]
fn a_property_named_like_another_property_module_keeps_its_own_spec() {
    let (stdout, stderr, code, dir) = verify_model("verify_cli_wf_named", WF_NAMED, "M.tla");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Cone_P [P]: counterexample (")
                && l.ends_with(", Cone_P_WF_2: counterexample)")),
        "{stdout}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Cone_P_WF [P_WF]: ok (")),
        "{stdout}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("cones.txt")).unwrap(),
        "Cone_P.tla: P\nCone_P_WF_2.tla: P\nCone_P_WF.tla: P_WF\n"
    );
    assert!(
        stderr.contains("error[P]: property P is violated: "),
        "{stderr}"
    );
    assert!(!stderr.contains("error[P_WF]"), "{stderr}");

    let (stdout, stderr, code, dir) = verify_model("verify_cli_full_named", FULL_NAMED, "M.tla");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    for (module, property, full) in [
        ("Cone_Q", "Q", "Cone_Q_Full_2"),
        ("Cone_Q_Full", "Q_Full", "Cone_Q_Full_Full"),
    ] {
        assert!(
            stdout.lines().any(|l| l
                .starts_with(&format!("{module} [{property}]: counterexample ("))
                && l.ends_with(&format!(", {full}: counterexample)"))),
            "{stdout}"
        );
        assert!(
            stderr.contains(&format!(
                "error[{property}]: property {property} is violated: "
            )),
            "{stderr}"
        );
    }
    assert!(dir.join("Cone_Q_Full_2.tla").exists());
    assert!(!stdout.contains("tool_error"), "{stdout}");
}

/// A cone reruns without the check it has reported, from `Cone_MultiInv_Order_0_rest1.cfg`,
/// the cfg of the property `MultiInv_Order_0_rest1`; the rerun takes `_rest1_2.cfg`, and the
/// property's cfg still names the property.
#[test]
fn a_rerun_cfg_named_like_a_property_module_leaves_that_cfg() {
    if !have_tlc() {
        return;
    }
    let src = format!(
        "{SAME_STATE_RULES}property MultiInv_Order_0_rest1 \"注文は払われない\"\n  always(Order.status == pending)\n"
    );
    let (stdout, stderr, code, dir) =
        verify_model_with("verify_cli_rest_named", &src, "M.tla", true);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("error[MultiInv_Order_0]: invariant MultiInv_Order_0 is violated: "),
        "{stderr}"
    );
    let cfg = |name: &str| std::fs::read_to_string(dir.join(format!("{name}.cfg"))).unwrap();
    assert!(
        cfg("Cone_MultiInv_Order_0_rest1").contains("PROPERTY MultiInv_Order_0_rest1\n"),
        "{}",
        cfg("Cone_MultiInv_Order_0_rest1")
    );
    let rest = cfg("Cone_MultiInv_Order_0_rest1_2");
    assert!(rest.contains("INVARIANT MultiInv_Order_0\n"), "{rest}");
    assert!(!rest.contains("Forbidden_Parcel_0"), "{rest}");
}

/// `-o Cone.tla` names the whole-model module `Cone`, so the whole-model run of `P` is
/// `Cone_P`, the name of `P`'s cone: the whole-model spec takes `Cone_P_2`, and the cone's
/// spec is left as it ran.
#[test]
fn a_whole_model_run_named_like_a_cone_leaves_the_cone_spec() {
    let src = r#"entity E "E" { id: Int @pk  status: Enum(a, b) @default(a)  seen: Bool @default(false) }
usecase Make "作成"
usecase Flip "切替"
creates(Make, E)
transitions(Flip, E.status, a -> b)
sets(Flip, E.seen == true)
condition Fresh "新規"
holds(Fresh, E.status == a)
applies_to(Fresh, Make)
property P eventually(E.status == b)
"#;
    let (stdout, stderr, code, dir) = verify_model("verify_cli_whole_named", src, "Cone.tla");
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Cone_P [P]: not decided (")),
        "{stdout}"
    );
    assert!(
        lines.iter().any(|l| l.starts_with("Cone_P_2 [P]: ok (")),
        "{stdout}"
    );
    let cone = std::fs::read_to_string(dir.join("Cone_P.tla")).unwrap();
    assert!(cone.starts_with("---- MODULE Cone_P ----\n"), "{cone}");
    assert!(!cone.contains("WF_vars(Next)"), "the cone's spec: {cone}");
    let whole = std::fs::read_to_string(dir.join("Cone_P_2.tla")).unwrap();
    assert!(
        whole.contains("WF_vars(Next)"),
        "the whole-model spec: {whole}"
    );
    assert!(dir.join("Cone.tla").exists());
}

/// `property Ready` and `property ready` wrote `Cone_Ready.tla` and `Cone_ready.tla`, one file
/// where the file system folds case (macOS, Windows), so a run read the other's spec and
/// ended in `tool_error`. The later module takes `_2`; each property keeps its name.
#[test]
fn properties_whose_names_differ_in_case_write_two_files() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running, done) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
usecase Finish "完了"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
transitions(Finish, Job.status, running -> done)
property Ready "x"
  always(Job.status != running)
property ready "y"
  always(Job.status != done)
"#;
    let (stdout, stderr, code, dir) = verify_model("verify_cli_case_named", src, "M.tla");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(
        std::fs::read_to_string(dir.join("cones.txt")).unwrap(),
        "Cone_Ready.tla: Ready\nCone_ready_2.tla: ready\n"
    );
    for (module, property) in [("Cone_Ready", "Ready"), ("Cone_ready_2", "ready")] {
        assert!(
            stdout
                .lines()
                .any(|l| l.starts_with(&format!("{module} [{property}]: counterexample ("))),
            "{stdout}"
        );
        assert!(
            stderr.contains(&format!(
                "error[{property}]: property {property} is violated: "
            )),
            "{stderr}"
        );
    }
    assert!(!stdout.contains("tool_error"), "{stdout}");
}

/// A property named like a var (`Job_status`, the column `Job.status`) keeps its name in
/// `verify`'s labels and findings; the var takes `_2`.
#[test]
fn a_property_named_like_a_var_keeps_its_name() {
    let src = r#"
entity Job "作業" { id: Int @pk  status: Enum(waiting, running, done) @default(waiting) }
usecase Submit "投入"
usecase Start "開始"
creates(Submit, Job)
transitions(Start, Job.status, waiting -> running)
property Job_status "never running"
  always(Job.status != running)
"#;
    let (stdout, stderr, code, _dir) = verify_model("verify_cli_property_var", src, "M.tla");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("Cone_Job_status [Job_status]: counterexample (")),
        "{stdout}"
    );
    assert!(
        stderr.contains("error[Job_status]: property Job_status is violated: "),
        "{stderr}"
    );
    if have_tlc() {
        let (_, stderr, code, _) =
            verify_model_with("verify_cli_property_var_tlc", src, "M.tla", true);
        assert_eq!(code, Some(1), "{stderr}");
        assert!(stderr.contains("Job_status_2[1] = "), "{stderr}");
    }
}

/// `--tlc-jar` names the jar TLC runs from under `--with-tlc`, so a missing jar is an error
/// that names it, with or without `tlc` on PATH.
#[test]
fn a_missing_tlc_jar_is_named_in_the_error() {
    let tmp = scratch("missing_tlc_jar");
    let jar = tmp.join("absent.jar");
    let output = verify(
        &repo(),
        &tmp,
        &[
            "samples/formal-verification/check_met.rdra",
            "--with-tlc",
            "--tlc-jar",
            jar.to_str().unwrap(),
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("tla2tools.jar not found at {}", jar.display())),
        "{stderr}"
    );
}

/// The check on `qty` reads one column; the forbidden pair reads `qty` and `flagged`, so its
/// cone holds the check's cone and its module the check too.
const NESTED_CONES: &str = r#"
entity Order "注文" { id: Int @pk  qty: Int @default("1") @check(qty >= 1)  flagged: Bool @default(false) }
usecase Place "注文"
usecase Bump "増量"
usecase Flag "印"
creates(Place, Order)
sets(Bump, Order.qty == 2)
sets(Flag, Order.flagged == true)
"#;

/// A cone whose checks another cone's module holds is not run when that cone passes: its line
/// names the cone that checked it. When that cone fails, the smaller one runs as before, so
/// its line carries its own state count and the counterexample is the larger cone's alone.
#[test]
fn a_cone_another_cone_covers_runs_only_when_that_cone_fails() {
    let line = |stdout: &str| {
        stdout
            .lines()
            .find(|l| l.starts_with("Cone_Check_Order_qty_0 "))
            .unwrap_or_else(|| panic!("no line for the check's cone\n{stdout}"))
            .to_string()
    };
    // No order has qty 0, so the pair is never reached and the larger cone passes.
    let passing = format!("{NESTED_CONES}forbidden(Order, qty == 0, flagged == true)\n");
    let (stdout, stderr, code, dir) = verify_model("verify_cli_covered_cone", &passing, "specs");
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    let covered = line(&stdout);
    assert!(
        covered.ends_with(": ok (checked in Cone_Forbidden_Order_0)"),
        "{covered}"
    );
    // The covered cone's spec is still written, for a run by hand.
    assert!(dir.join("specs/Cone_Check_Order_qty_0.tla").is_file());

    // Bump then Flag reaches the pair: the larger cone fails, so the check's cone runs.
    let failing = format!("{NESTED_CONES}forbidden(Order, qty == 2, flagged == true)\n");
    let (stdout, stderr, code, _) = verify_model("verify_cli_uncovered_cone", &failing, "specs");
    assert_eq!(code, Some(1), "{stdout}\n{stderr}");
    let ran = line(&stdout);
    assert!(ran.contains(": ok (") && ran.contains(" states)"), "{ran}");
    assert!(!stdout.contains("checked in"), "{stdout}");
    assert!(stderr.contains("Forbidden_Order_0"), "{stderr}");
    assert!(
        !stderr.contains("Check_Order_qty_0 is violated"),
        "{stderr}"
    );
}

/// Mark writes `a` and `b` and must leave an open row. The forbidden pair reads `status` and
/// `a`, so its cone holds the assert's reads and its module the assert, but not `b`: there a
/// Mark that only sets `b` is a stutter, on which the assert passes. Make, Close, Mark is a
/// real run that breaks the assert, and only the assert's own cone, which holds everything
/// Mark writes, shows it.
const ASSERT_BEYOND_THE_LARGER_MODULE: &str = r#"
entity E "e" { id: Int @pk  status: Enum(open, closed) @default(open)  a: Bool @default(false)  b: Bool @default(false) }
usecase Make "make"
usecase Mark "mark"
usecase Close "close"
creates(Make, E)
updates(Mark, E)
updates(Close, E)
sets(Make, E.a == true)
sets(Mark, E.a == true)
sets(Mark, E.b == true)
transitions(Close, E.status, open -> closed)
after(Mark).assert(E.status == open)
forbidden(E, status == closed, a == false)
"#;

/// Handle runs only on an event that Raise raises, and Raise never runs. The cone of
/// `v == true` alone leaves the event's mark out, so Handle runs freely there and the rule
/// fails there, in no run of the model; the cone of the pair holds `status`, and with it the mark, so Handle never runs and
/// both rules pass there. The larger cone holds Handle back where the smaller lets it run.
const GUARD_ONLY_THE_LARGER_CONE_KEEPS: &str = r#"
entity E "e" { id: Int @pk  status: Enum(open, ready, raised) @default(open)  v: Bool @default(false) }
usecase Make "make"
usecase Raise "raise"
usecase Handle "handle"
event Ev "ev"
creates(Make, E)
updates(Raise, E)
updates(Handle, E)
transitions(Raise, E.status, ready -> raised)
sets(Handle, E.v == true)
raises(Raise, Ev)
triggers(Ev, Handle)
forbidden(E, v == true)
forbidden(E, v == true, status == raised)
"#;

/// A module that holds a cone's checks does not cover the cone when it takes fewer steps
/// than the cone does: it lacks a var the cone's use case writes, or it keeps a guard the
/// cone drops. Each cone runs. The assert's cone reports its counterexample; the rule's cone
/// finds one that runs Handle without its event, which the rule's exact cone, holding Raise,
/// rules out (claims A2, A6 of docs/theory/claims.md), so the line reads `ok` and says why.
#[test]
fn a_cone_that_takes_steps_the_larger_module_does_not_still_runs() {
    for (test, src, failing, verdict) in [
        (
            "verify_cli_assert_cone",
            ASSERT_BEYOND_THE_LARGER_MODULE,
            "Cone_AfterAssert_Mark_0 ",
            ": counterexample (",
        ),
        (
            "verify_cli_dropped_guard_cone",
            GUARD_ONLY_THE_LARGER_CONE_KEEPS,
            "Cone_Forbidden_E_0 ",
            ": ok (",
        ),
    ] {
        let (stdout, stderr, code, _) = verify_model(test, src, "specs");
        assert_eq!(code, Some(1), "{test}\n{stdout}\n{stderr}");
        assert!(!stdout.contains("checked in"), "{test}\n{stdout}");
        let line = stdout
            .lines()
            .find(|l| l.starts_with(failing))
            .unwrap_or_else(|| panic!("{test}: no line for {failing}\n{stdout}"));
        assert!(line.contains(verdict), "{test}: {line}");
        if verdict == ": ok (" {
            assert!(
                stdout.contains(&format!("{line}\n  note: Forbidden_E_0: the cone's counterexample is a candidate only, since it runs a use case without its event having been raised; on the cone refined with the event's raisers: ok\n")),
                "{stdout}"
            );
            assert!(!stderr.contains("error[Forbidden_E_0]"), "{stderr}");
        }
    }
}

/// No order is ever held, so the rule about held orders says nothing; Ship needs a held
/// order, so it never runs and its assertion says nothing; and the trigger of the leads_to
/// never holds. TLC passes all three.
const VACUOUS_CHECKS: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(open, paid) @default(open)  held: Bool @default(false)  flagged: Bool @default(false) }
usecase Place "注文"
usecase Pay "支払"
usecase Ship "出荷"
creates(Place, Order)
transitions(Pay, Order.status, open -> paid)
updates(Ship, Order)
sets(Ship, Order.flagged == true)
condition Held "保留"
holds(Held, Order.held == true)
applies_to(Held, Ship)
invariant(Order).when(held == true).then(flagged == true)
after(Ship).assert(Order.flagged == true)
property HeldFlags "保留は印"
  leads_to(Order.held == true, Order.flagged == true)
"#;

/// `verify` explores each cone it decides and warns of a check that holds vacuously: a rule,
/// an `after` assertion, and a `leads_to`. The run still passes, and at two instances
/// the warning carries no note about one instance.
#[test]
fn verify_warns_of_checks_that_hold_vacuously() {
    let (stdout, stderr, code, _) = verify_model("verify_cli_vacuous", VACUOUS_CHECKS, "specs");
    assert_eq!(code, Some(0), "{stdout}\n{stderr}");
    assert!(stdout.contains("\nresult: ok\n"), "{stdout}");
    for warning in [
        "warning[Vacuous_Inv_Order_0]: Inv_Order_0 holds vacuously: no reachable state has a row of Order with held=true\n",
        "warning[Vacuous_AfterAssert_Ship_0]: AfterAssert_Ship_0 holds vacuously: Ship never runs to its last step\n",
        "warning[Vacuous_HeldFlags]: HeldFlags holds vacuously: its leads_to trigger holds in no reachable state\n",
    ] {
        assert!(stderr.contains(warning), "missing {warning}\n{stderr}");
    }
}

/// The names of the `error[<name>]:` findings, sorted.
fn error_names(stderr: &str) -> Vec<String> {
    let mut names: Vec<String> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("error[")?.split_once("]:"))
        .map(|(name, _)| name.to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Capture moves a payment without paying its order, and nothing sets `paid_at`: the rule on
/// shipped orders, the assertion after Pay, and both `always` properties fail, the one with
/// `.along` on a payment beside its own order.
const SAFETY_VIOLATED: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(draft, paid, shipped) @default(draft)  paid_at: DateTime @null }
entity Payment "支払" { id: Int @pk  status: Enum(pending, captured) @default(pending) }
relate(Payment, Order, N:1)
usecase Pay "支払"
usecase Ship "出荷"
usecase Capture "支払確定"
transitions(Pay, Order.status, draft -> paid)
transitions(Ship, Order.status, paid -> shipped)
transitions(Capture, Payment.status, pending -> captured)
invariant(Order).when(status == shipped).then(paid_at == present)
after(Pay).assert(Order.paid_at == present)
property CapturedPaid always((not (Payment.status == captured)) or (Order.status != draft)).along(Payment, Order)
property CapturedPaidAnyOrder always((not (Payment.status == captured)) or (Order.status != draft))
"#;

/// `SAFETY_VIOLATED` with Pay capturing the payment of the order it pays and setting
/// `paid_at`, and a way out of draft and pending for the rows Pay leaves: every check holds.
const SAFETY_HELD: &str = r#"
entity Order "注文" { id: Int @pk  status: Enum(draft, paid, shipped, cancelled) @default(draft)  paid_at: DateTime @null }
entity Payment "支払" { id: Int @pk  status: Enum(pending, captured, voided) @default(pending) }
relate(Payment, Order, N:1)
usecase Pay "支払"
usecase Ship "出荷"
usecase Cancel "取消"
usecase Void "無効"
transitions(Cancel, Order.status, draft -> cancelled)
transitions(Void, Payment.status, pending -> voided)
transitions(Pay, Order.status, draft -> paid)
transitions(Pay, Payment.status, pending -> captured)
sets(Pay, Order.paid_at == present)
transitions(Ship, Order.status, paid -> shipped)
invariant(Order).when(status == shipped).then(paid_at == present)
after(Pay).assert(Order.paid_at == present)
property CapturedPaid always((not (Payment.status == captured)) or (Order.status != draft)).along(Payment, Order)
"#;

/// The native checker decides a rule, an `after` assertion, and `always` with and without
/// `.along`, with no TLC on PATH: the run fails with the error names TLC reports beside it,
/// each with BFS's trace, and passes where they hold.
#[test]
fn a_native_verify_decides_the_safety_checks_without_tlc() {
    let tmp = scratch("verify_cli_native_safety");
    let model = tmp.join("violated.rdra");
    std::fs::write(&model, SAFETY_VIOLATED).unwrap();
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    let names = error_names(&stderr);
    for name in [
        "Inv_Order_0",
        "AfterAssert_Pay_0",
        "CapturedPaid",
        "CapturedPaidAnyOrder",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "{name}: {names:?}\n{stderr}"
        );
    }
    assert!(!stdout.contains("tlc_result:"), "{stdout}");
    assert!(!stderr.contains("from TLC"), "{stderr}");
    assert!(
        stdout.lines().any(|l| l.starts_with("Cone_Inv_Order_0 [")
            && l.contains("]: counterexample (")
            && l.ends_with(" states)")),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("Cone_CapturedPaid [CapturedPaid]: counterexample (")),
        "{stdout}"
    );
    // The shortest trace: Capture moves the payment of a draft order in one step.
    assert!(
        stderr.contains("error[CapturedPaid]: property CapturedPaid is violated: its always condition is false for Payment#1, Order#1 after step 1\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("verification failed: 2 invariant or after-assert violation(s) and 2 property violation(s)"),
        "{stderr}"
    );
    if have_tlc() {
        let tlc = verify_with_tlc(&repo(), &tmp, &[model.to_str().unwrap()]);
        let tlc_stderr = String::from_utf8_lossy(&tlc.stderr);
        assert_eq!(tlc.status.code(), Some(1), "{tlc_stderr}");
        assert_eq!(error_names(&tlc_stderr), names, "{tlc_stderr}");
        assert!(
            tlc_stderr.contains("\ntlc_result: counterexample\n"),
            "{tlc_stderr}"
        );
    }

    let model = tmp.join("held.rdra");
    std::fs::write(&model, SAFETY_HELD).unwrap();
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert_eq!(error_names(&stderr), Vec::<String>::new(), "{stderr}");
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("Cone_Inv_Order_0 [") && l.contains("]: ok (")),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nCone_CapturedPaid [CapturedPaid]: ok ("),
        "{stdout}"
    );
    if have_tlc() {
        let tlc = verify_with_tlc(&repo(), &tmp, &[model.to_str().unwrap()]);
        let tlc_stdout = String::from_utf8_lossy(&tlc.stdout);
        assert_eq!(
            tlc.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&tlc.stderr)
        );
        assert!(
            tlc_stdout.contains("\nresult: ok\ntlc_result: ok\n"),
            "{tlc_stdout}"
        );
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A `.lemma()` rule only helps `--prove`, so the run explores no cone for it,
/// and still decides the other rule's cone. That cone's system holds the lemma, so it is
/// checked there, as TLC checks every rule of the module it runs.
#[test]
fn a_native_verify_runs_no_cone_for_a_lemma() {
    let tmp = scratch("verify_cli_native_lemma");
    let model = tmp.join("m.rdra");
    std::fs::write(
        &model,
        r#"entity Order "注文" {
  id: Int @pk
  status: Enum(placed, shipped) @default(placed)
}

entity Shipment "出荷" {
  id: Int @pk
}

usecase Place "注文確定"
usecase Ship "出荷"

creates(Place, Order)
creates(Ship, Shipment)
updates(Ship, Order)
transitions(Ship, Order.status, placed -> shipped)
relate(Shipment, Order, 1:1)

invariant(Order).when(status == placed).none(Shipment).label("no shipment yet").lemma()
"#,
    )
    .unwrap();
    let specs = tmp.join("specs");
    let output = verify(
        &repo(),
        &tmp,
        &[model.to_str().unwrap(), "-o", specs.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(stdout.contains("\ncones: 1 for 2 invariant(s)"), "{stdout}");
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("Cone_Unique_Shipment_Order [") && l.contains("]: ok (")),
        "{stdout}"
    );
    assert!(!stdout.contains("Cone_Quantifier_Order_0"), "{stdout}");
    let cones = std::fs::read_to_string(specs.join("cones.txt")).unwrap();
    assert!(!cones.contains("Cone_Quantifier_Order_0"), "{cones}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A TLC counterexample that does not replay through BFS's step relation is a disagreement
/// between the engines: the run prints `error[EngineDisagreement]` and ends `tool_error`. A
/// `tlc` on PATH that runs the real one and turns every `"cancelled"` in its output into a
/// value no Order has makes every trace that reaches a cancelled Order leave the cone
/// (`--entity Order` keeps the run short); each such trace is a disagreement (claim T2).
#[cfg(unix)]
#[test]
fn a_tlc_counterexample_that_does_not_replay_fails_the_run_as_a_tool_bug() {
    use std::os::unix::fs::PermissionsExt;
    if !have_tlc() {
        return;
    }
    let tmp = scratch("verify_cli_unreplayed_tlc_trace");
    let real = Command::new("which").arg("tlc").output().unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    let bin = tmp.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("tlc");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\n'{real}' \"$@\" | sed 's/\"cancelled\"/\"lost\"/g'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let sample = repo().join("samples/formal-verification/cross_order_payment_split.rdra");
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env("TMPDIR", &tmp)
        .env("PATH", path)
        .args([
            "verify",
            "--no-prove",
            "--with-tlc",
            "--entity",
            "Order",
            sample.to_str().unwrap(),
        ])
        .output()
        .expect("rdra-ish runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(
            "error[EngineDisagreement]: Cone_MultiForbidden_Order_0 [MultiForbidden_Order_0]: "
        ) && stderr.contains("do not replay through BFS's step relation"),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.contains("\nresult: tool_error\n"),
        "{stdout}{stderr}"
    );
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A native property run stopped at `--max-states` decides nothing, so TLC's counterexample on
/// the same run is no disagreement (agreement rule 1; claim N15): the run-by-run comparison
/// does not read the stopped run as `ok`.
#[test]
fn a_property_run_stopped_at_the_cap_is_no_disagreement_with_tlc() {
    if !have_tlc() {
        return;
    }
    let tmp = scratch("verify_cli_capped_property_vs_tlc");
    let sample = repo().join("samples/formal-verification/temporal_unmet.rdra");
    let output = verify_with_tlc(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--max-states", "3"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("EngineDisagreement"),
        "a stopped run disagrees with TLC:\n{stdout}{stderr}"
    );
    assert!(
        stderr.contains("\nresult: not decided\n"),
        "{stdout}{stderr}"
    );
    assert!(
        stderr.contains("\ntlc_result: counterexample\n"),
        "{stdout}{stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The native `WF_vars(Next)` run on a reduced cone decides a system TLC runs no module of,
/// so its line names it apart, not as TLC's `Cone_P_WF` on the unreduced cone, and neither the
/// run-by-run comparison nor the corpus harness pairs it with TLC's `Cone_P_WF` (claim T3).
#[test]
fn a_wf_run_on_the_reduced_cone_is_named_native_only() {
    let tmp = scratch("verify_cli_reduced_wf_native_only");
    let case =
        repo().join("crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_loop_fair_enabled.rdra");
    let args = [case.to_str().unwrap(), "--instance-count", "1"];
    let expected = "Cone_JobStarts [JobStarts]: ok (8 states, WF_vars(Next) on the reduced cone (native only): ok)";
    let output = verify(&repo(), &tmp, &args);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.lines().any(|l| l == expected), "{stdout}");
    if have_tlc() {
        let output = verify_with_tlc(&repo(), &tmp, &args);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stdout}{stderr}");
        assert!(!stderr.contains("EngineDisagreement"), "{stdout}{stderr}");
        assert!(stdout.lines().any(|l| l == expected), "{stdout}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `eventually` and `leads_to` are decided natively, with no TLC on PATH: on the cone with
/// `Fair_P` alone, again with `WF_vars(Next)`, and on the whole model when the cone leaves
/// them open. `--with-tlc` runs TLC's ladder beside it, and the two agree run by run.
#[test]
fn liveness_is_decided_without_tlc_and_tlc_agrees() {
    let tmp = scratch("verify_cli_native_liveness");
    for (sample, code, lines) in [
        (
            "temporal_unmet.rdra",
            1,
            &["Cone_PendingLeadsToDelivered [PendingLeadsToDelivered]: counterexample (31 states, Cone_PendingLeadsToDelivered_WF: counterexample)"][..],
        ),
        (
            "temporal_fair.rdra",
            1,
            &["Cone_GrantEnds [GrantEnds]: ok (43 states)"][..],
        ),
        (
            "order.rdra",
            0,
            &[
                "Cone_EventuallyTerminal [EventuallyTerminal]: not decided (31 states, Cone_EventuallyTerminal_WF: ok, needs the whole model's WF_vars(Next))",
                "RdraSpec_EventuallyTerminal [EventuallyTerminal]: ok (31 states)",
            ][..],
        ),
    ] {
        let sample = repo().join("samples/formal-verification").join(sample);
        let output = verify(&repo(), &tmp, &[sample.to_str().unwrap()]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "{stdout}{stderr}");
        for line in lines {
            assert!(stdout.lines().any(|l| l == *line), "{line}\n{stdout}");
        }
        let result = match code {
            0 => stdout.lines().any(|l| l == "result: ok"),
            _ => stderr.lines().any(|l| l == "result: counterexample"),
        };
        assert!(result, "{stdout}{stderr}");
        if !have_tlc() {
            continue;
        }
        let tlc = verify_with_tlc(&repo(), &tmp, &[sample.to_str().unwrap()]);
        let tlc_stdout = String::from_utf8_lossy(&tlc.stdout);
        let tlc_stderr = String::from_utf8_lossy(&tlc.stderr);
        assert_eq!(tlc.status.code(), Some(code), "{tlc_stdout}{tlc_stderr}");
        assert!(!tlc_stderr.contains("EngineDisagreement"), "{tlc_stderr}");
        let tlc_lines = tlc_lines_without_cost(&tlc_stdout);
        for line in lines {
            assert!(
                tlc_lines.contains(&format!("tlc: {line}")),
                "tlc: {line}\n{tlc_stdout}"
            );
        }
        assert_eq!(error_names(&tlc_stderr), error_names(&stderr), "{tlc_stderr}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A `tlc` on PATH that passes every module whatever it holds: a stand-in for a TLC that
/// disagrees with the native checker.
#[cfg(unix)]
fn fake_tlc(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let bin = dir.join("fake-tlc");
    std::fs::create_dir_all(&bin).unwrap();
    let tlc = bin.join("tlc");
    std::fs::write(
        &tlc,
        "#!/bin/sh\necho '7 states generated, 7 distinct states found, 0 states left on queue.'\necho 'Model checking completed. No error has been found.'\n",
    )
    .unwrap();
    std::fs::set_permissions(&tlc, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// When the engines decide a check differently, neither verdict is the result: the run prints
/// the engine-disagreement line with both, reports `tool_error`, keeps its specs, and exits 1.
#[cfg(unix)]
#[test]
fn an_engine_disagreement_fails_the_run_and_keeps_the_specs() {
    let tmp = scratch("verify_cli_disagreement");
    let path = fake_tlc(&tmp);
    let sample = repo().join("samples/formal-verification/check_unmet.rdra");
    let output = verify_on_path(
        &repo(),
        &tmp,
        &path,
        &[sample.to_str().unwrap(), "--with-tlc"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("\nerror[EngineDisagreement]: Cone_Check_CartLine_qty_0 [Check_CartLine_qty_0]: native counterexample, TLC ok; one engine is wrong (a tool bug, not a finding about the model)\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("\nresult: tool_error\ntlc_result: tool_error\n"),
        "{stderr}"
    );
    let dir = stderr
        .lines()
        .find_map(|l| l.strip_prefix("specs: "))
        .and_then(|l| l.strip_suffix(" (kept because the engines disagree)"))
        .unwrap_or_else(|| panic!("no kept specs: line\n{stderr}"));
    assert!(Path::new(dir)
        .join("Cone_Check_CartLine_qty_0.tla")
        .is_file());
    assert!(
        stderr.contains("1 check(s) the native checker and TLC decide differently (a tool bug)"),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The `JAVA_TOOL_OPTIONS` and the module of each TLC run of `verify --with-tlc order.rdra`,
/// under a `tlc` that records them. With `refuse`, its `-help` prints what a JVM prints when
/// it does not take a flag.
#[cfg(unix)]
fn jvm_options_per_run(test: &str, refuse: bool) -> Vec<(String, String)> {
    use std::os::unix::fs::PermissionsExt;
    let tmp = scratch(test);
    let bin = tmp.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let record = tmp.join("record");
    let help = match refuse {
        true => "echo \"Unrecognized VM option 'TieredStopAtLevel=1'\"\necho 'Error: Could not create the Java Virtual Machine.'\n",
        false => "echo 'TLC - provides model checking'\n",
    };
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = -help ]; then\n{help}exit 1\nfi\nfor a; do last=$a; done\necho \"$last|$JAVA_TOOL_OPTIONS\" >> '{}'\n",
        record.display()
    );
    std::fs::write(bin.join("tlc"), script).unwrap();
    std::fs::set_permissions(bin.join("tlc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let sample = repo().join("samples/formal-verification/order.rdra");
    verify_on_path(
        &repo(),
        &tmp,
        &bin,
        &[sample.to_str().unwrap(), "--with-tlc"],
    );
    let runs = std::fs::read_to_string(&record).expect("tlc ran");
    let _ = std::fs::remove_dir_all(&tmp);
    runs.lines()
        .map(|l| {
            let (module, opts) = l.split_once('|').expect("module|options");
            (module.to_string(), opts.to_string())
        })
        .collect()
}

/// A state-model run of at most 10,000 states by BFS compiles with C1 only, which saves CPU
/// on a run that ends within a second; a cone run, whose size is not known when it starts,
/// keeps the default JIT (#309). A JVM that does not take the flag gets none.
#[cfg(unix)]
#[test]
fn only_a_small_state_model_run_compiles_with_c1_and_only_where_the_jvm_takes_it() {
    const C1: &str = "-XX:TieredStopAtLevel=1";
    let runs = jvm_options_per_run("verify_cli_jit", false);
    let (models, cones): (Vec<_>, Vec<_>) =
        runs.iter().partition(|(m, _)| m.starts_with("StateModel_"));
    assert!(!models.is_empty() && !cones.is_empty(), "{runs:?}");
    assert!(models.iter().all(|(_, o)| o.contains(C1)), "{runs:?}");
    assert!(cones.iter().all(|(_, o)| !o.contains(C1)), "{runs:?}");

    let runs = jvm_options_per_run("verify_cli_jit_refused", true);
    assert!(
        runs.iter().any(|(m, _)| m.starts_with("StateModel_")),
        "{runs:?}"
    );
    assert!(runs.iter().all(|(_, o)| !o.contains(C1)), "{runs:?}");
}

/// `verify` on `order.rdra` with a fake `tlc` that prints TLC 1.7.4's banner on Java `java`
/// and, when `crash`, ends as TLC 1.7.x does on JDK 21 when it fails reading a trace back
/// (#314). Returns stdout and stderr together.
#[cfg(unix)]
fn verify_on_banner(test: &str, java: &str, crash: bool) -> String {
    use std::os::unix::fs::PermissionsExt;
    let tmp = scratch(test);
    let bin = tmp.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let end = match crash {
        true => "echo 'Error: Invariant Forbidden_0 is violated.'\necho 'arraycopy: length -1536 is negative'\necho 'Error: TLC threw an unexpected exception.'\necho 'The exception was a java.lang.RuntimeException'\necho ': java.lang.ArrayIndexOutOfBoundsException: arraycopy: length -1536 is negative'\necho '53565 states generated, 10179 distinct states found, 1356 states left on queue.'\nexit 75\n",
        false => "echo '7 states generated, 7 distinct states found, 0 states left on queue.'\necho 'Model checking completed. No error has been found.'\n",
    };
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = -help ]; then\necho 'TLC - provides model checking'\nexit 1\nfi\n\
         echo 'TLC2 Version 2.19 of 08 August 2024 (rev: 5a47802)'\n\
         echo 'Running breadth-first search Model-Checking with fp 6 and seed -1 with 1 worker on 4 cores with 1024MB heap and 64MB offheap memory [pid: 1] (Linux 6.8 amd64, Eclipse Adoptium {java} amd64, MSBDiskFPSet, DiskStateQueue).'\n{end}"
    );
    std::fs::write(bin.join("tlc"), script).unwrap();
    std::fs::set_permissions(bin.join("tlc"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let sample = repo().join("samples/formal-verification/order.rdra");
    let out = verify_on_path(
        &repo(),
        &tmp,
        &bin,
        &[sample.to_str().unwrap(), "--with-tlc"],
    );
    let _ = std::fs::remove_dir_all(&tmp);
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// TLC 1.7.x fails reading a trace back on JDK 21 and later (#314): `verify` warns once when
/// a run's banner shows that pair, and a run that stopped on the failure is a `tool_error`
/// whose hint names the cause and says to use TLC 1.8.0 or JDK 17 or earlier. On JDK 17
/// neither appears.
#[cfg(unix)]
#[test]
fn tlc_1_7_on_jdk_21_warns_once_and_its_read_back_failure_names_the_fix() {
    const WARNING: &str = "warning: TLC 2.19 (TLC 1.7.x) runs on Java 21.0.11";
    const HINT: &str =
        "hint: TLC stopped with an ArrayIndexOutOfBoundsException while it read a trace back";
    let out = verify_on_banner("verify_cli_readback_21", "21.0.11", true);
    assert_eq!(out.matches(WARNING).count(), 1, "{out}");
    assert!(out.contains("run TLC 1.7.x on JDK 17 or earlier"), "{out}");
    assert!(out.contains(HINT), "{out}");
    assert!(out.contains("tool_error"), "{out}");

    let out = verify_on_banner("verify_cli_readback_17", "17.0.19", false);
    assert!(!out.contains("warning: TLC"), "{out}");
    assert!(!out.contains(HINT), "{out}");
}

/// `--backend tlc`, deprecated in v3.0.0, is removed: it is a usage error (exit 2) that names
/// `--with-tlc`, and it starts nothing.
#[test]
fn backend_tlc_is_a_usage_error_that_names_with_tlc() {
    let tmp = scratch("verify_cli_backend_tlc");
    let sample = repo().join("samples/formal-verification/check_met.rdra");
    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--backend", "tlc"],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stdout}{stderr}");
    assert!(stdout.is_empty(), "{stdout}");
    assert!(
        stderr.contains("`--backend tlc` is no longer supported")
            && stderr.contains("`--with-tlc`"),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `--with-tlc` without `tlc` on PATH is an error; without the flag a `--tlc-jar` that names
/// nothing starts no TLC and only warns.
#[test]
fn with_tlc_needs_tlc_and_tlc_jar_needs_with_tlc() {
    let tmp = scratch("verify_cli_needs_tlc");
    let sample = repo().join("samples/formal-verification/check_met.rdra");
    let output = verify(&repo(), &tmp, &[sample.to_str().unwrap(), "--with-tlc"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("TLC not found on PATH"), "{stderr}");

    let jar = tmp.join("absent.jar");
    let output = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--tlc-jar", jar.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        stderr.contains("warning: --tlc-jar applies only with --with-tlc; this run starts no TLC"),
        "{stderr}"
    );
    assert!(!stdout.contains("tlc_result"), "{stdout}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A safety cone whose system is an entity cone's is explored once, by the entity pass, with
/// every check (#209): the run goes to the end for the entity's findings, so the failing
/// cone's line counts the whole cone, 65,793 states, where a run of its own stops after 3
/// (`a_safety_cone_stops_once_every_check_on_it_has_failed`). The counterexample is the one
/// BFS finds first either way.
#[test]
fn a_safety_cone_shared_with_an_entity_cone_counts_the_whole_cone() {
    let tmp = scratch("verify_cli_shared_cone");
    let model = repo().join("crates/rdra-ish-cli/tests/fixtures/early_stop/flags_fail.rdra");
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains(
            "\nCone_Forbidden_Task_0 [Forbidden_Task_0]: counterexample (65793 states)\n"
        ),
        "{stdout}"
    );
    assert!(
        stderr.contains("error[Forbidden_Task_0]: invariant Forbidden_Task_0 is violated"),
        "{stderr}"
    );
    assert!(stderr.contains("  counterexample (2 steps):"), "{stderr}");
    // `--symmetry always` keeps the entity pass's plain result (#212): the line is
    // `never`'s. Forced up to symmetry (`RDRA_ISH_FORCE_ORBITS`), the cone shares nothing,
    // runs on its own and stops once its check has failed.
    let args = [model.to_str().unwrap(), "--symmetry", "always"];
    let always = verify(&repo(), &tmp, &args);
    assert_eq!(always.stdout, output.stdout);
    let output = verify_env(&repo(), &tmp, &[("RDRA_ISH_FORCE_ORBITS", "1")], &args);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains(
            "\nCone_Forbidden_Task_0 [Forbidden_Task_0]: counterexample (about 3 states)\n"
        ),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A safety cone stops once every check on it has failed (#213): the flags rule's cone has
/// 65,793 states at two instances, and BFS stops after 3 with the 2-step counterexample and
/// no cap note. TLC, which explores the whole module, gives the same verdict. Task's entity
/// cone also holds `note`, which the rule does not read, so the two cones are apart.
#[test]
fn a_safety_cone_stops_once_every_check_on_it_has_failed() {
    let tmp = scratch("verify_cli_early_stop");
    let model = repo().join("crates/rdra-ish-cli/tests/fixtures/early_stop/flags_fail_apart.rdra");
    let output = verify(&repo(), &tmp, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stdout.contains("\nCone_Forbidden_Task_0 [Forbidden_Task_0]: counterexample (3 states)\n"),
        "{stdout}"
    );
    assert!(
        stderr.contains("error[Forbidden_Task_0]: invariant Forbidden_Task_0 is violated"),
        "{stderr}"
    );
    assert!(stderr.contains("  counterexample (2 steps):"), "{stderr}");
    if have_tlc() {
        let output = verify_with_tlc(&repo(), &tmp, &[model.to_str().unwrap()]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            tlc_lines_without_cost(&stdout).contains(
                &"tlc: Cone_Forbidden_Task_0 [Forbidden_Task_0]: counterexample (65793 states)"
                    .to_string()
            ),
            "{stdout}"
        );
        assert!(!stderr.contains("EngineDisagreement"), "{stderr}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Under `--memory`, `never` leaves the cone undecided, and `always` runs it up to instance
/// symmetry, which decides it (#212). The pool is tight enough that runs side by side meet
/// the limit, and the output is the same at every `RDRA_JOBS`: whether the cone runs up to
/// symmetry follows from what its plain runs give alone, not from which finishes first.
#[test]
fn symmetry_always_decides_a_cone_the_memory_limit_stopped_at_any_jobs() {
    let tmp = scratch("verify_cli_symmetry_memory");
    let case = repo().join("crates/rdra-ish-cli/tests/engine_corpus/sym_owner_coupled.rdra");
    let run = |mode: &str, jobs: &str| {
        let out = verify_env(
            &repo(),
            &tmp,
            &[("RDRA_JOBS", jobs)],
            &[
                case.to_str().unwrap(),
                "--instance-count",
                "3",
                "--memory",
                "96KiB",
                "--symmetry",
                mode,
            ],
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let line = "Cone_MultiForbidden_Order_0 [MultiForbidden_Order_0]: ";
    let never = run("never", "1");
    assert!(
        never.contains(&format!("{line}not decided (4096 states, stopped")),
        "{never}"
    );
    let always = run("always", "1");
    assert!(
        always.contains(&format!("{line}ok (about 4.7K states)\n")),
        "{always}"
    );
    for jobs in ["4", "8"] {
        assert_eq!(run("always", jobs), always, "RDRA_JOBS={jobs}");
    }
}

/// Under `--memory`, an entity cone whose plain run stops runs again up to instance symmetry
/// under `always`, and its state models are decided on that run (#212 phase 4): fewer
/// findings stay open than under `never`, and every error `never` reports is reported.
/// Thread equality of a symmetry decision under the memory limit is
/// `symmetry_always_decides_a_cone_the_memory_limit_stopped_at_any_jobs`, and of the BFS
/// itself `a_run_up_to_symmetry_is_the_same_on_any_number_of_threads_shard_0` to `_shard_5`.
/// The symbolic engine is off (`RDRA_ISH_SYMBOLIC=0`): it keeps its verdicts at any
/// `--memory` (#767), and with it on no clinic-ops cone is left open at `4MiB`.
#[test]
fn symmetry_always_decides_entity_cones_the_memory_limit_stopped_at_any_jobs() {
    let tmp = scratch("verify_cli_symmetry_entity_memory");
    let run = |mode: &str, jobs: &str| {
        let out = verify_env(
            &repo(),
            &tmp,
            &[("RDRA_JOBS", jobs), ("RDRA_ISH_SYMBOLIC", "0")],
            &["samples/clinic-ops", "--memory", "4MiB", "--symmetry", mode],
        );
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!stderr.contains("panicked"), "{stderr}");
        String::from_utf8_lossy(&out.stdout).into_owned() + &stderr
    };
    let open = |out: &str| -> usize {
        out.lines()
            .find_map(|l| l.strip_prefix("not checked: "))
            .and_then(|l| l.split(' ').next())
            .map_or(0, |n| n.parse().unwrap())
    };
    let errors = |out: &str| -> Vec<String> {
        let mut names: Vec<String> = (out.lines())
            .filter_map(|l| l.strip_prefix("error["))
            .filter_map(|l| l.split(']').next())
            .map(str::to_string)
            .collect();
        names.sort();
        names
    };
    let never = run("never", "1");
    let always = run("always", "1");
    assert!(
        open(&always) < open(&never),
        "always leaves {} open, never {}\n{always}",
        open(&always),
        open(&never)
    );
    assert_eq!(errors(&always), errors(&never), "the same errors");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A counterexample found up to instance symmetry may name other rows than a plain run's,
/// but the same ones in every run and at every `RDRA_JOBS` (docs/design/instance-symmetry.md,
/// "Always by default", 8): on an unreduced cone (`sym_lift_compose`) and on a reduced one
/// whose `G_T` moves rows (`gate_reduced`), both forced up to symmetry, and a liveness lasso
/// whose loop is an orbit self-edge, repeated until it closes (`sym_relink_loop`, #212 phase
/// 4). Each trace replays through the step relation before the #74 lift, or the run panics,
/// which the exit code would show; that every lifted path of the gate's cone is a path of the unreduced cone is
/// `a_reduced_cone_up_to_g_t_stores_fewer_states_and_lifts_its_trace`'s.
#[test]
fn symmetry_counterexamples_are_the_same_in_every_run() {
    let tmp = scratch("verify_cli_symmetry_same");
    let lift = repo().join("crates/rdra-ish-cli/tests/engine_corpus/sym_lift_compose.rdra");
    let gate = repo().join("crates/rdra-ish-cli/tests/fixtures/symmetry/gate_reduced.rdra");
    let relink = repo().join("crates/rdra-ish-cli/tests/engine_corpus/sym_relink_loop.rdra");
    for args in [
        vec![lift.to_str().unwrap(), "--instances", "Queue=1"],
        vec![gate.to_str().unwrap()],
        vec![relink.to_str().unwrap(), "--instances", "Ticket=1"],
    ] {
        let args: Vec<&str> = args.into_iter().chain(["--symmetry", "always"]).collect();
        let run = |jobs: &str| {
            let out = verify_env(
                &repo(),
                &tmp,
                &[("RDRA_JOBS", jobs), ("RDRA_ISH_FORCE_ORBITS", "1")],
                &args,
            );
            assert_eq!(out.status.code(), Some(1), "{args:?}");
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        };
        let first = run("1");
        assert!(first.contains("counterexample ("), "{first}");
        assert!(first.contains("about "), "{first}");
        for jobs in ["1", "4", "8", "8"] {
            assert_eq!(run(jobs), first, "{args:?} at RDRA_JOBS={jobs}");
        }
    }
}

/// A counterexample found up to instance symmetry names concrete rows: the stored path,
/// whose forms the canonicalizer sorted at several steps, is lifted back and replayed.
#[test]
fn symmetry_lifts_a_counterexample_to_the_rows_it_names() {
    let tmp = scratch("verify_cli_symmetry_lift");
    let case = repo().join("crates/rdra-ish-cli/tests/engine_corpus/sym_lift_compose.rdra");
    let out = verify_env(
        &repo(),
        &tmp,
        &[("RDRA_ISH_FORCE_ORBITS", "1")],
        &[
            case.to_str().unwrap(),
            "--instances",
            "Queue=1",
            "--symmetry",
            "always",
        ],
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let line = "Cone_Quantifier_Queue_0 [Quantifier_Queue_0]: counterexample (about 13 states)";
    assert!(text.contains(line), "{text}");
    let steps: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim_start().split_once(". "))
        .filter(|(n, _)| n.parse::<u32>().is_ok())
        .map(|(_, rest)| rest.split("  ").next().unwrap_or(rest))
        .collect();
    assert_eq!(
        steps,
        [
            "Add [Job#1, Queue#1]",
            "Start [Job#1]",
            "Finish [Job#1]",
            "Add [Job#2, Queue#1]",
            "Start [Job#2]",
            "Finish [Job#2]",
        ],
        "{text}"
    );
}

/// `--with-tlc --plan` writes the TLC launches as JSON and starts no TLC, so it needs none on
/// PATH; without `-o` it is refused (#384).
#[test]
fn a_plan_lists_the_tlc_launches_and_starts_no_tlc() {
    let tmp = scratch("verify_cli_plan");
    let sample = repo().join("samples/formal-verification/cross_order_payment_split.rdra");
    let plan = tmp.join("plan.json");
    let specs = tmp.join("specs");
    let output = verify(
        &repo(),
        &tmp,
        &[
            sample.to_str().unwrap(),
            "--with-tlc",
            "--tlc-workers",
            "2",
            "--plan",
            plan.to_str().unwrap(),
            "-o",
            specs.to_str().unwrap(),
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains("TLC launches; no TLC ran)"), "{stdout}");
    assert!(!stdout.contains("\ntlc: Cone_"), "{stdout}");
    assert!(!stderr.contains("tlc_result:"), "{stderr}");
    assert!(stderr.contains("\nresult: counterexample\n"), "{stderr}");
    let plan: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&plan).expect("a plan")).unwrap();
    assert_eq!(plan["version"], 1);
    let launches = plan["launches"].as_array().unwrap();
    let cone = launches
        .iter()
        .find(|l| l["module"] == "Cone_MultiForbidden_Order_0")
        .unwrap_or_else(|| panic!("{plan:#}"));
    assert_eq!(cone["kind"], "cone");
    assert_eq!(cone["bfs"]["verdict"], "counterexample");
    assert_eq!(cone["workers"], 2);
    assert_eq!(
        cone["args"],
        serde_json::json!([
            "-workers",
            "2",
            "-continue",
            "-config",
            "Cone_MultiForbidden_Order_0.cfg",
            "Cone_MultiForbidden_Order_0.tla"
        ])
    );
    assert!(specs.join("Cone_MultiForbidden_Order_0.tla").is_file());

    let refused = verify(
        &repo(),
        &tmp,
        &[sample.to_str().unwrap(), "--with-tlc", "--plan", "p.json"],
    );
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("--plan needs --with-tlc and -o <DIR>"),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A state of more than 65,535 bits (claim N2): 255 rows of 34 Int columns at Int 0..255. The
/// verdicts are the ones a narrow bound gives: a row with `c32 = 2` is a counterexample, and
/// a rule no reachable row breaks is `ok`. When the packed store placed every cell past bit
/// 65,535 at one offset, the first printed `ok` and the second a counterexample whose rows
/// the model cannot reach.
#[test]
fn a_state_past_bit_65535_keeps_its_verdicts() {
    let dir = scratch("verify_wide_state");
    let fixtures = repo().join("crates/rdra-ish-cli/tests/fixtures/wide_state");
    let flags = [
        "--instance-count",
        "255",
        "--int-range-max",
        "255",
        "--memory",
        "16MiB",
    ];
    for (model, line) in [
        (
            "two_creates",
            "Cone_Forbidden_Row_0 [Forbidden_Row_0]: counterexample",
        ),
        ("one_create", "Cone_Forbidden_Row_0 [Forbidden_Row_0]: ok"),
    ] {
        let path = fixtures.join(format!("{model}.rdra"));
        let mut args = vec![path.to_str().unwrap()];
        args.extend(flags);
        let out = verify(&dir, &dir, &args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.lines().any(|l| l.starts_with(line)),
            "{model}: {line}\n{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// `--certify` compares the built system and its exact cones with the semantic reference and
/// says so on one line, which leaves the verdict to the checks; a model outside the
/// reference's subset says why it was not compared.
#[test]
fn certify_compares_the_system_and_its_cones_with_the_reference() {
    let tmp = scratch("verify_cli_certify");
    let run = |sample: &str| {
        let path = repo().join(sample);
        let output = verify(&repo(), &tmp, &["--certify", path.to_str().unwrap()]);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.code(), stdout, stderr)
    };
    let (code, stdout, stderr) = run("samples/formal-verification-fail/order.rdra");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(
        stdout.lines().any(|l| l
            == "certify: 2 of 2 systems (the whole system and its cones) equal the semantic reference (14 states, 16 edges)"),
        "{stdout}"
    );
    assert!(
        stderr.lines().any(|l| l == "result: counterexample"),
        "{stderr}"
    );
    assert!(!stderr.contains("ReferenceFault"), "{stderr}");
    // Keys, a child and its parent in one step, and a cone that frees slots.
    let (_, stdout, stderr) = run("samples/formal-verification/one_to_one_shared.rdra");
    assert!(
        stdout.lines().any(|l| l
            == "certify: 3 of 4 systems (the whole system and its cones) equal the semantic reference (60 states, 79 edges); not compared: 1 not an exact cone"),
        "{stdout}"
    );
    assert!(!stderr.contains("ReferenceFault"), "{stderr}");
    let (_, stdout, _) = run("samples/formal-verification/cross_order_payment.rdra");
    assert!(
        stdout.lines().any(|l| l
            == "certify: not compared with the semantic reference: outside the subset: a multi-entity forbidden"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Claim S3 of docs/theory/syntax.md, second half: a syntax error refuses the run. The rule
/// below is missing its closing parenthesis. The parser recovers and keeps the other
/// declarations, so a run that went on would decide the model without the rule and print `ok`;
/// `verify` must print the syntax error, refuse, and print no verdict.
#[test]
fn a_syntax_error_refuses_the_run_and_prints_no_verdict() {
    let dir = scratch("syntax_error_refuses");
    let model = dir.join("model.rdra");
    std::fs::write(
        &model,
        "entity Order \"注文\" { id: Int @pk  status: Enum(open, paid) @default(open) }\n\
         usecase Pay \"支払\"\n\
         transitions(Pay, Order.status, open -> paid)\n\
         forbidden(Order, Order.status == paid\n\
         usecase Ship \"出荷\"\n",
    )
    .unwrap();
    let out = verify(&dir, &dir, &[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "a model with a syntax error passed:\n{stdout}\n{stderr}"
    );
    assert!(
        stderr.contains("model has errors; refusing to continue"),
        "{stderr}"
    );
    assert!(
        !stdout.contains("result:") && !stdout.contains("OK:"),
        "a verdict was printed:\n{stdout}"
    );
}

/// Runs `verify --no-prove` on `model` with the symbolic engine on, as by default, or off
/// (`RDRA_ISH_SYMBOLIC=0`), with its lines asked for (`RDRA_ISH_SYMBOLIC_STATS`) either way,
/// and none of the twins' counts.
fn verify_symbolic(dir: &Path, model: &Path, on: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.current_dir(dir)
        .env("TMPDIR", dir)
        .env("PATH", dir.join("no-tools"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env("RDRA_ISH_SYMBOLIC_STATS", "1")
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .args(["verify", "--no-prove"])
        .arg(model);
    if !on {
        cmd.env("RDRA_ISH_SYMBOLIC", "0");
    }
    cmd.output().expect("rdra-ish runs")
}

/// The symbolic engine (docs/design/symbolic-engine.md, stages 1.1 to 1.3) changes nothing
/// `verify` prints: with the engine on, as by default, a model that passes and models with
/// findings print what they print with it off (`RDRA_ISH_SYMBOLIC=0`), to the byte, and exit
/// alike; off, the engine prints no line, so the opt-out leaves every cone to explicit BFS. The
/// engine decides min_card_unmet's two entity cones from its set, with no BFS; a later pass reads
/// counting_rules' cones and deadlock's cone have findings no trace shows (or a later pass
/// reads the run), so those run explicitly; a finding the engine traces may print another
/// trace (docs/design/symbolic-engine.md, stage 4), which these models do not reach. The last two
/// models have two plain cones and two reduced cones, whose class a T step and the class moves
/// move: the engine decides the plain cones and one reduced cone; a later pass reads the other,
/// which runs explicitly with the engine beside it.
#[test]
fn the_symbolic_engine_changes_nothing_verify_prints() {
    let dir = scratch("symbolic_engine_changes_nothing");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    for (name, decided) in [
        ("samples/formal-verification/counting_rules.rdra", 0),
        ("samples/formal-verification/deadlock.rdra", 0),
        ("samples/formal-verification/min_card_unmet.rdra", 2),
        (
            "crates/rdra-ish-cli/tests/engine_corpus/cone_rise_param_on_a_stub.rdra",
            3,
        ),
        (
            "crates/rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra",
            3,
        ),
    ] {
        let model = repo().join(name);
        let off = verify_symbolic(&dir, &model, false);
        let on = verify_symbolic(&dir, &model, true);
        assert_eq!(on.status.code(), off.status.code(), "{name}");
        assert_eq!(
            String::from_utf8_lossy(&on.stdout),
            String::from_utf8_lossy(&off.stdout),
            "{name}: stdout"
        );
        let on_stderr = String::from_utf8_lossy(&on.stderr);
        let (engine, rest): (Vec<&str>, Vec<&str>) =
            on_stderr.lines().partition(|l| l.starts_with("symbolic: "));
        let off_stderr = String::from_utf8_lossy(&off.stderr);
        assert!(
            !off_stderr.lines().any(|l| l.starts_with("symbolic: ")),
            "{name}: the engine ran under RDRA_ISH_SYMBOLIC=0: {off_stderr}"
        );
        assert_eq!(
            rest,
            off_stderr.lines().collect::<Vec<_>>(),
            "{name}: stderr"
        );
        let got = (engine.iter())
            .filter(|l| l.starts_with("symbolic: decided"))
            .count();
        assert_eq!(got, decided, "{name}: {engine:?}");
    }
}

/// A Panel with a status and `k` Bool columns, each set and cleared by its own use case, and
/// set only once the one before it is: every column is in the Panel's cone, and each step reads
/// at most two cells of its row. A Panel row reaches `2^(k+1)` values, and Place creates the
/// rows in slot order, so the cone at two instances has `1 + 2^(k+1) + 2^(2(k+1))` states.
fn toggle_panel(k: usize) -> String {
    let mut out = String::from("entity Panel \"パネル\" {\n  id: Int @pk\n");
    out += "  status: Enum(open, done) @default(open)\n";
    for i in 0..k {
        out += &format!("  b{i}: Bool @default(false)\n");
    }
    out += "}\n\nusecase Place \"設置\"\nusecase Finish \"完了\"\nusecase Reopen \"再開\"\n";
    out += "buc BucPanel \"Panel\"\ncreates(Place, Panel)\n";
    for uc in ["Place", "Finish", "Reopen"] {
        out += &format!("contains(BucPanel, {uc})\n");
    }
    out += "updates(Finish, Panel)\nupdates(Reopen, Panel)\n";
    out += "transitions(Finish, Panel.status, open -> done)\n";
    out += "transitions(Reopen, Panel.status, done -> open)\n";
    for i in 0..k {
        out += &format!(
            "usecase On{i} \"入{i}\"\nusecase Off{i} \"切{i}\"\n\
             contains(BucPanel, On{i})\ncontains(BucPanel, Off{i})\n\
             updates(On{i}, Panel)\nupdates(Off{i}, Panel)\n\
             sets(On{i}, Panel.b{i} == true)\nsets(Off{i}, Panel.b{i} == false)\n"
        );
        let next = match i + 1 < k {
            true => format!("On{}", i + 1),
            false => "Finish".to_string(),
        };
        out += &format!(
            "condition Ready{i} \"準備{i}\"\nholds(Ready{i}, Panel.b{i} == true)\n\
             applies_to(Ready{i}, {next})\n"
        );
    }
    out
}

/// `toggle_panel(k)`'s cone at two instances: no row, the first, or both.
fn toggle_panel_states(k: u32) -> u128 {
    let row = 1u128 << (k + 1);
    1 + row + row * row
}

/// `verify --no-prove` of `model` with `args`, the engine's lines asked for, and the engine on
/// unless `off` (`RDRA_ISH_SYMBOLIC=0`).
fn verify_engine(dir: &Path, model: &Path, args: &[&str], off: bool) -> (String, String) {
    verify_engine_bfs_cap(dir, model, args, off, None)
}

/// `verify_engine`, with the states up to which the engine leaves a cone it could decide to
/// explicit BFS at `bfs_cap` when given (`RDRA_ISH_SYMBOLIC_BFS_CAP`).
fn verify_engine_bfs_cap(
    dir: &Path,
    model: &Path,
    args: &[&str],
    off: bool,
    bfs_cap: Option<&str>,
) -> (String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.current_dir(dir)
        .env("TMPDIR", dir)
        .env("PATH", dir.join("no-tools"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env_remove("RDRA_ISH_SYMBOLIC_BFS_CAP")
        .env("RDRA_ISH_SYMBOLIC_STATS", "1")
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .args(["verify", "--no-prove"])
        .args(args)
        .arg(model);
    if off {
        cmd.env("RDRA_ISH_SYMBOLIC", "0");
    }
    if let Some(cap) = bfs_cap {
        cmd.env("RDRA_ISH_SYMBOLIC_BFS_CAP", cap);
    }
    let out = cmd.output().expect("rdra-ish runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `verify --no-prove` at one instance of `model` with `args`, under `env`: the exit code,
/// stdout and stderr.
fn verify_work(
    dir: &Path,
    model: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> (Option<i32>, String, String) {
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .env("TMPDIR", dir)
        .env("PATH", dir.join("no-tools"))
        .env("RDRA_JOBS", "1")
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env_remove("RDRA_ISH_SYMBOLIC_WORK")
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .envs(env.iter().copied())
        .args(["verify", "--no-prove", "--instance-count", "1"])
        .args(args)
        .arg(model)
        .output()
        .expect("rdra-ish runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// What a finding left open by the work budget of `units` and the memory limit `memory` says.
fn over_work(units: u64, memory: &str) -> String {
    format!(
        "the symbolic engine stopped at its work budget ({units} units; raise it with --work or \
         `work` under [verify] in rdra.toml), and explicit BFS at the memory limit ({memory}; \
         raise it with --memory or `memory` under [verify] in rdra.toml)"
    )
}

/// A cone the symbolic engine leaves at its work budget, and explicit BFS does not finish, says
/// that the budget is why and how to raise it, beside the memory limit: in the entity findings,
/// the safety cone's line, the warning, `--deny-undecided`'s error, and the JSON report. A cone
/// decided all the same says nothing of it, and one `--max-states` stopped keeps its own reason:
/// it holds more states than the cap, whatever the budget.
#[test]
fn a_cone_left_at_the_work_budget_says_how_to_raise_it() {
    let dir = scratch("work_budget_message");
    let model = dir.join("standalone11.rdra");
    std::fs::write(&model, standalone_panel(11, false)).unwrap();
    let low = ["--work", "100", "--memory", "16KiB"];
    let why = over_work(100, "16KiB");
    let (code, stdout, stderr) = verify_work(&dir, &model, &low, &[]);
    assert_eq!(code, Some(0), "{stderr}");
    let entity = format!("whether Finish can run is not decided: on the Panel cone {why}");
    assert!(stdout.lines().any(|l| l.trim() == entity), "{stdout}");
    let line = cone_line(&stdout);
    assert!(
        line.contains("not decided (") && line.ends_with(&format!(" states, {why})")),
        "{line}"
    );
    let named = "stopped at the symbolic engine's work budget (--work), the state cap or the memory limit left undecided";
    assert!(stderr.contains(named), "{stderr}");
    let deny: Vec<&str> = low.into_iter().chain(["--deny-undecided"]).collect();
    let (code, _, stderr) = verify_work(&dir, &model, &deny, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!("{named} (--deny-undecided)")),
        "{stderr}"
    );

    let json: Vec<&str> = low.into_iter().chain(["--format", "json"]).collect();
    let (_, stdout, _) = verify_work(&dir, &model, &json, &[]);
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("a JSON report");
    let open: Vec<&str> = (report["undecided"].as_array().unwrap().iter())
        .map(|u| u.as_str().unwrap())
        .collect();
    assert!(open.contains(&entity.as_str()), "{open:?}");
    let rule = format!("Forbidden_Panel_0: not decided on Cone_Forbidden_Panel_0: {why}");
    assert!(open.contains(&rule.as_str()), "{open:?}");

    // Decided by the engine under a larger budget, or by explicit BFS in more memory.
    for args in [
        ["--work", "100000", "--memory", "1MiB"],
        ["--work", "100", "--memory", "1GiB"],
    ] {
        let (_, stdout, stderr) = verify_work(&dir, &model, &args, &[]);
        assert!(stdout.contains("result: ok"), "{args:?}: {stderr}");
        assert!(
            !format!("{stdout}{stderr}").contains("work budget"),
            "{args:?}: {stdout}"
        );
    }
    let capped: Vec<&str> = low.into_iter().chain(["--max-states", "50"]).collect();
    let (_, stdout, stderr) = verify_work(&dir, &model, &capped, &[]);
    assert!(
        stdout.contains("the Panel cone stopped at the state cap (50 states)"),
        "{stdout}"
    );
    assert!(
        cone_line(&stdout).contains("stopped at the state cap (--max-states) or the memory limit"),
        "{stdout}"
    );
    assert!(
        !format!("{stdout}{stderr}").contains("work budget"),
        "{stdout}{stderr}"
    );
}

/// The work budget is `--work`, else `work` under `[verify]` in rdra.toml, else what
/// `RDRA_ISH_SYMBOLIC_WORK` names. A value that is no whole number above 0 is an error, and
/// `work` under `[check]` is not read, with a warning.
#[test]
fn the_work_budget_is_the_flag_then_the_manifest_then_the_variable() {
    let dir = scratch("work_budget_setting");
    let model = dir.join("toggle14.rdra");
    std::fs::write(&model, toggle_panel(14)).unwrap();
    let manifest = |body: &str| {
        let text = format!("[model]\nname = \"panel\"\n{body}");
        std::fs::write(dir.join("rdra.toml"), text).unwrap();
    };
    let budget = |work: &[&str], env: &[(&str, &str)]| {
        let args: Vec<&str> = ["--memory", "64KiB"].iter().chain(work).copied().collect();
        let (_, stdout, _) = verify_work(&dir, &model, &args, env);
        let units = stdout.split("work budget (").nth(1)?.split(' ').next()?;
        Some(units.to_string())
    };
    let env = [("RDRA_ISH_SYMBOLIC_WORK", "103")];
    manifest("[verify]\nwork = 102\n");
    assert_eq!(budget(&["--work", "101"], &env).as_deref(), Some("101"));
    assert_eq!(budget(&[], &env).as_deref(), Some("102"));
    manifest("");
    assert_eq!(budget(&[], &env).as_deref(), Some("103"));

    for bad in ["0", "-3", "1e9", "lots"] {
        let flag = format!("--work={bad}");
        let (code, _, stderr) = verify_work(&dir, &model, &[&flag], &[]);
        assert_eq!(code, Some(2), "{bad}: {stderr}");
        let says = format!("`{bad}` is not a work budget: a whole number of units above 0");
        assert!(stderr.contains(&says), "{bad}: {stderr}");
    }
    manifest("[verify]\nwork = 0\n");
    let (code, _, stderr) = verify_work(&dir, &model, &[], &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("`0` is not a work budget"), "{stderr}");
    manifest("[check]\nwork = 102\n");
    let (_, _, stderr) = verify_work(&dir, &model, &["--memory", "64KiB"], &[]);
    assert!(
        stderr.contains("`work` under [check] in rdra.toml is not read"),
        "{stderr}"
    );
}

/// A cone that runs unreduced because the engine stopped at its work budget on its S, and whose
/// explicit run of S stopped too, says so when it is not decided: the property's cone, which
/// the engine never runs on itself.
#[test]
fn a_cone_left_unreduced_at_the_work_budget_says_so() {
    let dir = scratch("work_budget_of_s");
    let model =
        repo().join("crates/rdra-ish-cli/tests/engine_corpus/cone_reduced_class_loops.rdra");
    let env = [("RDRA_ISH_SYMBOLIC_PARTITION_ABOVE", "0")];
    let args = ["--instance-count", "2", "--memory", "3KiB", "--work", "1"];
    let run = |args: &[&str]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        cmd.current_dir(&dir)
            .env_remove("RDRA_ISH_SYMBOLIC")
            .envs(env)
            .args(["verify", "--no-prove"])
            .args(args)
            .arg(&model);
        String::from_utf8_lossy(&cmd.output().expect("rdra-ish runs").stdout).into_owned()
    };
    let stdout = run(&args);
    let line = |name: &str| {
        (stdout.lines().find(|l| l.starts_with(name))).unwrap_or_else(|| panic!("{name}: {stdout}"))
    };
    let why = over_work(1, "3KiB");
    for name in ["Cone_JobWaits ", "Cone_JobStarts "] {
        let line = line(name);
        assert!(
            line.contains(": not decided (") && line.contains(&why),
            "{line}"
        );
    }
}

/// What a finding left open says when the work budget of `units` stopped the engine and explicit
/// BFS stopped after `states`, as it cannot finish the cone.
fn over_work_capped(units: u64, states: usize) -> String {
    format!(
        "the symbolic engine stopped at its work budget ({units} units; raise it with --work or \
         `work` under [verify] in rdra.toml), and explicit BFS at {states} states, as it cannot \
         finish the cone"
    )
}

/// The explicit runs the symbolic engine's caps bounded, by their `capped` lines: the states each
/// reached and whether the caps stopped it.
fn capped_runs(stderr: &str) -> Vec<(usize, bool)> {
    (stderr.lines())
        .filter(|l| l.starts_with("symbolic: capped "))
        .map(|l| {
            let field = |name: &str| {
                (l.split_whitespace())
                    .find_map(|w| w.strip_prefix(name))
                    .unwrap_or_else(|| panic!("{name} in {l}"))
            };
            (field("ran=").parse().unwrap(), field("past=") == "true")
        })
        .collect()
}

/// A cone the engine counted past what explicit BFS can finish (here 400 states) before it
/// stopped at the work budget runs explicitly up to the cost cap (300), not to the memory limit,
/// and is left undecided for the budget. The run that stops there still reports the violation it
/// met of a rule, beside one it did not decide. A cone the engine counted no further than BFS
/// can finish runs to its end as before, and `--max-states` keeps its own reason.
#[test]
fn a_cone_past_what_bfs_finishes_runs_capped_after_the_work_budget() {
    let dir = scratch("work_budget_capped");
    let env = [
        ("RDRA_ISH_SYMBOLIC_STATS", "1"),
        ("RDRA_ISH_SYMBOLIC_BFS_CAP", "400"),
        ("RDRA_ISH_SYMBOLIC_COST_CAP", "300"),
    ];
    let why = over_work_capped(1000, 300);
    let states = 3073;
    let second = "forbidden(Panel, status == open, b10 == false)\n";
    for (name, model_of) in [
        ("shared", guarded_panel(11, false)),
        ("alone", standalone_panel(11, false)),
    ] {
        let model = dir.join(format!("{name}.rdra"));
        std::fs::write(&model, &model_of).unwrap();
        let (code, stdout, stderr) = verify_work(&dir, &model, &["--work", "1000"], &env);
        assert_eq!(code, Some(0), "{name}: {stderr}");
        assert_eq!(
            capped_runs(&stderr),
            [(300, true), (300, true)],
            "{name}: {stderr}"
        );
        let entity = format!("whether Finish can run is not decided: on the Panel cone {why}");
        assert!(
            stdout.lines().any(|l| l.trim() == entity),
            "{name}: {stdout}"
        );
        let end = format!("]: not decided (300 states, {why})");
        assert!(cone_line(&stdout).ends_with(&end), "{name}: {stdout}");

        // Counted within 400 states: run to its end.
        let (code, stdout, stderr) = verify_work(&dir, &model, &["--work", "300"], &env);
        assert_eq!(code, Some(0), "{name}: {stderr}");
        assert_eq!(capped_runs(&stderr), [], "{name}: {stderr}");
        let ok = format!("]: ok ({states} states)");
        assert!(cone_line(&stdout).ends_with(&ok), "{name}: {stdout}");

        // Stopped by the state cap, not the budget.
        let capped = ["--work", "1000", "--max-states", "200"];
        let (_, stdout, stderr) = verify_work(&dir, &model, &capped, &env);
        assert!(
            stdout.contains("cone stopped at the state cap (200 states)"),
            "{name}: {stdout}"
        );
        assert!(!stdout.contains("work budget"), "{name}: {stdout}");
        assert!(!stderr.contains("work budget"), "{name}: {stderr}");

        // The first rule holds and keeps the run going; the initial state breaks the second.
        std::fs::write(&model, model_of + second).unwrap();
        let (code, stdout, stderr) = verify_work(&dir, &model, &["--work", "1000"], &env);
        assert_eq!(code, Some(1), "{name}: {stderr}");
        assert_eq!(
            capped_runs(&stderr),
            [(300, true), (300, true)],
            "{name}: {stderr}"
        );
        assert!(
            stderr.contains("error[Forbidden_Panel_1]: invariant Forbidden_Panel_1 is violated"),
            "{name}: {stderr}"
        );
        assert!(
            !stderr.contains("error[Forbidden_Panel_0]"),
            "{name}: {stderr}"
        );
        let line = cone_line(&stdout);
        let ran = format!("]: counterexample (300 states, {why})");
        assert!(line.ends_with(&ran), "{name}: {line}");
    }
}

/// A cone the engine left at the memory limit runs explicitly up to the states explicit BFS
/// finishes a run at (here 200), though the limit holds more, and is then left undecided for
/// memory, which `--memory` raises. The run still reports a violation it met before. A cone
/// within those states runs to its end, and so does one under the default count.
#[test]
fn a_cone_left_at_the_memory_limit_runs_no_further_than_bfs_finishes() {
    let dir = scratch("engine_memory_stop_capped");
    let model = dir.join("finish8.rdra");
    let late = finish_panel(8, 0) + "forbidden(Panel, status == done, b0 == false)\n";
    std::fs::write(&model, &late).unwrap();
    // Too little for the engine on either cone, and enough for explicit BFS of the entity's.
    let args = ["--memory", "36KiB"];
    let env = |cap: &'static str| {
        [
            ("RDRA_ISH_SYMBOLIC_STATS", "1"),
            ("RDRA_ISH_SYMBOLIC_BFS_CAP", cap),
        ]
    };
    let (code, stdout, stderr) = verify_work(&dir, &model, &args, &env("200"));
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stderr.contains("symbolic: fallback=gave_up_memory"),
        "{stderr}"
    );
    let entity = "whether Finish can run is not decided: the Panel cone stopped at the memory \
                  limit (36KiB; raise it with --memory or `memory` under [verify] in rdra.toml)";
    assert!(stdout.lines().any(|l| l.trim() == entity), "{stdout}");
    let line = cone_line(&stdout);
    assert!(line.contains("]: not decided (200 states, "), "{line}");

    // The rule breaks at the 259th state, and the entity's cone ends within the limit.
    let (code, stdout, stderr) = verify_work(&dir, &model, &args, &env("100000"));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("symbolic: fallback=gave_up_memory"),
        "{stderr}"
    );
    assert!(!stdout.contains("whether Finish can run"), "{stdout}");
    let line = cone_line(&stdout);
    assert!(line.ends_with("]: counterexample (259 states)"), "{line}");

    // A second rule the first row breaks: reported by the run that stops.
    let early = late + "forbidden(Panel, status == open, b1 == false)\n";
    std::fs::write(&model, early).unwrap();
    let (code, stdout, stderr) = verify_work(&dir, &model, &args, &env("200"));
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stdout.contains("counterexample (200 states"), "{stdout}");
    assert!(stderr.contains("error[Forbidden_Panel_1]"), "{stderr}");
    assert!(!stderr.contains("error[Forbidden_Panel_0]"), "{stderr}");
}

/// `check` has no work budget to raise and reports a stopped run as an error, so a rule's cone
/// the engine left at the budget runs there under its own caps, as it did before `verify` capped
/// such a run: no state cap the user did not set is named.
#[test]
fn check_does_not_cap_a_cone_after_the_work_budget() {
    let dir = scratch("work_budget_check");
    let model = dir.join("guarded7.rdra");
    std::fs::write(&model, guarded_panel(7, false)).unwrap();
    let check = |work: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .env("RDRA_JOBS", "1")
            .env_remove("RDRA_ISH_SYMBOLIC")
            .env("RDRA_ISH_SYMBOLIC_WORK", work)
            .env("RDRA_ISH_SYMBOLIC_BFS_CAP", "40")
            .env("RDRA_ISH_SYMBOLIC_COST_CAP", "30")
            .env("RDRA_ISH_SYMBOLIC_STATS", "1")
            .args(["check", "--instance-count", "1"])
            .arg(&model)
            .output()
            .expect("rdra-ish runs");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (code, stdout, stderr) = check("500");
    assert!(
        stderr.contains("symbolic: fallback=gave_up_nodes"),
        "{stderr}"
    );
    assert_eq!(capped_runs(&stderr), [], "{stderr}");
    assert!(!stderr.contains("StateCapReached"), "{stderr}");
    let (decided, out, stderr) = check("100000");
    assert!(stderr.contains("symbolic: decided count=193 "), "{stderr}");
    assert_eq!((code, stdout), (decided, out));
}

/// A cone the cost guard stopped, then the caps of its explicit run, then the work budget of the
/// engine without the guard, runs explicitly no further than those caps, though explicit BFS could
/// hold what the engine counted: microblog-oidc's AppSession cone of 4,489 states in the entity
/// pass, and `Cone_AfterAssert_PublishPost_2` of 235,952 at three instances in the safety pass,
/// past a cost cap of 1,000.
#[test]
fn a_cone_past_its_cost_cap_runs_no_further_after_the_work_budget() {
    let dir = scratch("work_budget_after_cost_cap");
    let model = repo().join("samples/microblog-oidc");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let why = over_work_capped(20000, 1000);
    let entity = ["--work", "20000", "--entity", "AppSession"];
    let (_, stdout, stderr) = verify_cost_cap(&dir, &model, &entity, Some("1000"), false);
    let finding = format!(
        "whether some AppSession can get stuck at status = anonymous is not decided: on the \
         AppSession cone {why}"
    );
    assert!(stdout.lines().any(|l| l.trim() == finding), "{stdout}");
    let runs = capped_runs(&stderr);
    assert_eq!(runs[..2], [(1000, true), (1000, true)], "{stderr}");

    let why = over_work_capped(14000, 1000);
    let bucs = [
        "--work",
        "14000",
        "--instance-count",
        "3",
        "--buc",
        "BucSignIn",
        "--buc",
        "BucSignOut",
        "--buc",
        "BucPosts",
    ];
    let (_, stdout, stderr) = verify_cost_cap(&dir, &model, &bucs, Some("1000"), false);
    let end = format!("]: not decided (1000 states, {why})");
    assert!(
        (stdout.lines())
            .any(|l| l.starts_with("Cone_AfterAssert_PublishPost_2 [") && l.ends_with(&end)),
        "{stdout}"
    );
    let runs = capped_runs(&stderr);
    assert!(runs.iter().all(|r| *r == (1000, true)), "{runs:?}");
}

/// A cone the symbolic engine decides keeps its verdict at a memory limit explicit BFS stops
/// at: the Panel cone of 65,793 states fits the engine at `1MiB`, where its explicit store does
/// not. With the engine off the cone stops at the limit and its findings are not decided.
#[test]
fn the_symbolic_engine_keeps_a_cone_explicit_bfs_stops_on_at_the_memory_limit() {
    let dir = scratch("symbolic_engine_keeps_past_memory");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = dir.join("panel7.rdra");
    std::fs::write(&model, toggle_panel(7)).unwrap();
    let n = toggle_panel_states(7);
    assert_eq!(n, 65_793);
    let memory = ["--memory", "1MiB"];
    let (stdout, stderr) = verify_engine(&dir, &model, &memory, false);
    let engine: Vec<&str> = (stderr.lines())
        .filter(|l| l.starts_with("symbolic: "))
        .collect();
    assert_eq!(engine.len(), 1, "{stderr}");
    assert!(
        engine[0].starts_with(&format!("symbolic: decided count={n} ")),
        "{stderr}"
    );
    assert!(stdout.contains("result: ok"), "{stdout}");
    let (stdout, stderr) = verify_engine(&dir, &model, &memory, true);
    assert!(
        stdout.contains("the Panel cone stopped at the memory limit (1MiB;"),
        "{stdout}"
    );
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
}

/// `verify --no-prove` of `model` with `args` at one job, which keeps the symbolic engine's
/// lines in cone order: the exit code, stdout and stderr. The engine's lines are asked for, the
/// most states explicit BFS runs a cone the cost guard stopped to is `cap` when given
/// (`RDRA_ISH_SYMBOLIC_COST_CAP`), and the engine is on unless `off`.
fn verify_cost_cap(
    dir: &Path,
    model: &Path,
    args: &[&str],
    cap: Option<&str>,
    off: bool,
) -> (Option<i32>, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.current_dir(dir)
        .env("TMPDIR", dir)
        .env("PATH", dir.join("no-tools"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env_remove("RDRA_ISH_SYMBOLIC_COST_CAP")
        .env("RDRA_ISH_SYMBOLIC_STATS", "1")
        .env("RDRA_JOBS", "1")
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .args(["verify", "--no-prove"])
        .args(args)
        .arg(model);
    if let Some(cap) = cap {
        cmd.env("RDRA_ISH_SYMBOLIC_COST_CAP", cap);
    }
    if off {
        cmd.env("RDRA_ISH_SYMBOLIC", "0");
    }
    let out = cmd.output().expect("rdra-ish runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The symbolic engine's lines of `stderr`.
fn engine_lines(stderr: &str) -> Vec<String> {
    (stderr.lines())
        .filter(|l| l.starts_with("symbolic: "))
        .map(String::from)
        .collect()
}

/// A cone the symbolic engine's cost guard stops runs explicitly up to the cost cap, where
/// explicit BFS can finish it; past that the engine decides the cone without the guard.
/// microblog-oidc's AppSession cone of 4,489 states, which the guard stops, ends within the
/// cost cap and runs explicitly. When the cost cap is 1,000 states
/// (`RDRA_ISH_SYMBOLIC_COST_CAP`) the explicit run stops there and the engine decides the
/// cone from its set. Each prints what the
/// engine-off run prints, to the byte.
#[test]
fn the_symbolic_engine_decides_a_cone_past_its_cost_cap_without_the_guard() {
    let dir = scratch("symbolic_engine_cost_cap");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = repo().join("samples/microblog-oidc");
    let args = ["--entity", "AppSession"];
    let run = |cap, off| verify_cost_cap(&dir, &model, &args, cap, off);
    let off = run(None, true);
    let within = run(None, false);
    let past = run(Some("1000"), false);
    for (name, got) in [("default cap", &within), ("cap 1000", &past)] {
        assert_eq!((got.0, &got.1), (off.0, &off.1), "{name}: {}", got.2);
    }
    let within = engine_lines(&within.2);
    assert!(
        within
            .iter()
            .any(|l| l.starts_with("symbolic: capped states=8000000 ")
                && l.ends_with(" ran=4489 past=false")),
        "{within:?}"
    );
    let past = engine_lines(&past.2);
    let at = (past.iter())
        .position(|l| {
            l.starts_with("symbolic: capped states=1000 ") && l.ends_with(" ran=1000 past=true")
        })
        .unwrap_or_else(|| panic!("{past:?}"));
    assert!(
        past[at + 1].starts_with("symbolic: decided count=4489 ")
            && past[at + 1].contains(" guard=off"),
        "{past:?}"
    );
}

/// A safety cone the safety pass runs alone takes the same rule as a cone the entity pass
/// runs. microblog-oidc's sign-in, sign-out and posts use cases leave
/// `Cone_AfterAssert_PublishPost_2`, a reduced cone of 1,864 states that the cost guard stops,
/// to the safety pass. It ends within the cost cap and runs explicitly. When the cost cap is
/// 1,000 states the explicit run stops there, and the engine decides the cone
/// from its set without the guard. Each prints what the engine-off run prints, to the byte.
#[test]
fn the_symbolic_engine_decides_a_standalone_safety_cone_past_its_cost_cap_without_the_guard() {
    let dir = scratch("symbolic_engine_standalone_cost_cap");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = repo().join("samples/microblog-oidc");
    let args = [
        "--buc",
        "BucSignIn",
        "--buc",
        "BucSignOut",
        "--buc",
        "BucPosts",
    ];
    let run = |cap, off| verify_cost_cap(&dir, &model, &args, cap, off);
    let off = run(None, true);
    let within = run(None, false);
    let past = run(Some("1000"), false);
    for (name, got) in [("default cap", &within), ("cap 1000", &past)] {
        assert_eq!((got.0, &got.1), (off.0, &off.1), "{name}: {}", got.2);
    }
    assert!(
        (off.1.lines()).any(|l| l.starts_with("Cone_AfterAssert_PublishPost_2 [")
            && l.ends_with("]: ok (1864 states)")),
        "{}",
        off.1
    );
    let within = engine_lines(&within.2);
    assert!(
        within
            .iter()
            .any(|l| l.starts_with("symbolic: capped states=8000000 ")
                && l.ends_with(" ran=1864 past=false")),
        "{within:?}"
    );
    let past = engine_lines(&past.2);
    let decided = past.windows(2).any(|w| {
        w[0].starts_with("symbolic: capped states=1000 ")
            && w[0].ends_with(" ran=1000 past=true")
            && w[1].starts_with("symbolic: decided count=1864 ")
            && w[1].contains(" guard=off")
    });
    assert!(decided, "{past:?}");
}

/// A Panel of `read + free` Bool columns, each set and cleared by a use case of its own, that
/// Finish closes only with the first `read` set: Finish reads every one of them, so the engine
/// asks it one projection per value of those columns, `2^(read+1)` with the status, while a
/// row reaches `2^(read+free+1)` values.
fn finish_panel(read: usize, free: usize) -> String {
    let k = read + free;
    let mut out = String::from("entity Panel \"パネル\" {\n  id: Int @pk\n");
    out += "  status: Enum(open, done) @default(open)\n";
    for i in 0..k {
        out += &format!("  b{i}: Bool @default(false)\n");
    }
    out += "}\n\nusecase Place \"設置\"\nusecase Finish \"完了\"\nusecase Reopen \"再開\"\n";
    out += "buc BucPanel \"Panel\"\ncreates(Place, Panel)\n";
    for uc in ["Place", "Finish", "Reopen"] {
        out += &format!("contains(BucPanel, {uc})\n");
    }
    out += "updates(Finish, Panel)\nupdates(Reopen, Panel)\n";
    out += "transitions(Finish, Panel.status, open -> done)\n";
    out += "transitions(Reopen, Panel.status, done -> open)\n";
    for i in 0..k {
        out += &format!(
            "usecase On{i} \"入{i}\"\nusecase Off{i} \"切{i}\"\n\
             contains(BucPanel, On{i})\ncontains(BucPanel, Off{i})\n\
             updates(On{i}, Panel)\nupdates(Off{i}, Panel)\n\
             sets(On{i}, Panel.b{i} == true)\nsets(Off{i}, Panel.b{i} == false)\n"
        );
    }
    for i in 0..read {
        out += &format!(
            "condition Ready{i} \"準備{i}\"\nholds(Ready{i}, Panel.b{i} == true)\n\
             applies_to(Ready{i}, Finish)\n"
        );
    }
    out
}

/// The symbolic engine asks as many projections as a cone needs, within its work budget, while
/// its cost guard holds: it does not give up on a cone after a fixed number of them. Finish
/// in `finish_panel(16, 2)` asks one projection per value of the 17 cells it reads, over
/// 65,536, on a cone of 524,289 states at one instance, which the engine decides from its
/// set; it gave up at 50,000 projections, and the cone ran explicitly. It prints what the
/// engine-off run prints, to the byte.
#[test]
fn the_symbolic_engine_asks_past_fifty_thousand_projections_within_its_cost_guard() {
    let dir = scratch("symbolic_engine_many_projections");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = dir.join("finish16.rdra");
    std::fs::write(&model, finish_panel(16, 2)).unwrap();
    let args = ["--instance-count", "1"];
    let run = |off| verify_cost_cap(&dir, &model, &args, None, off);
    let off = run(true);
    let on = run(false);
    assert_eq!((on.0, &on.1), (off.0, &off.1), "{}", on.2);
    assert!(
        (off.1.lines()).any(|l| l == "state models (BFS on 1 entity cone): 1 state model, 2 states witnessed, 0 deadlocks, 0 use cases that never run"),
        "{}",
        off.1
    );
    let lines = engine_lines(&on.2);
    assert!(
        (lines.iter()).any(|l| l.starts_with("symbolic: decided count=524289 ")),
        "{lines:?}"
    );
}

/// The symbolic engine's work budget counts, so it stops a cone at the same point at any
/// number of jobs (`RDRA_ISH_SYMBOLIC_WORK`). `finish_panel(12, 2)`'s cone, which the engine
/// decides within the default budget, takes over 8,192 units for its 4,096 projections of
/// Finish alone: under a budget of 1,000, below the cost guard's slack, the engine gives up
/// (`fallback=gave_up_budget`), with the same figures at one job and at four, and the cone
/// prints what the engine-off run prints, to the byte.
#[test]
fn the_symbolic_engine_stops_at_its_work_budget_at_any_number_of_jobs() {
    let dir = scratch("symbolic_engine_work_budget");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = dir.join("finish12.rdra");
    std::fs::write(&model, finish_panel(12, 2)).unwrap();
    let run = |work: Option<&str>, jobs: &str, off: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        cmd.current_dir(&dir)
            .env("TMPDIR", &dir)
            .env("PATH", dir.join("no-tools"))
            .env_remove("RDRA_TLC_JAR")
            .env_remove("RDRA_ISH_SYMBOLIC")
            .env_remove("RDRA_ISH_SYMBOLIC_WORK")
            .env("RDRA_ISH_SYMBOLIC_STATS", "1")
            .env("RDRA_JOBS", jobs)
            .env_remove("RDRA_ISH_SHADOW_STATS")
            .args(["verify", "--no-prove", "--instance-count", "1"])
            .arg(&model);
        if let Some(work) = work {
            cmd.env("RDRA_ISH_SYMBOLIC_WORK", work);
        }
        if off {
            cmd.env("RDRA_ISH_SYMBOLIC", "0");
        }
        let out = cmd.output().expect("rdra-ish runs");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        // The engine's lines but the times, in order: cones run side by side at four jobs.
        let timed = |w: &&str| w.starts_with("engine_ms=") || w.starts_with("explicit_ms=");
        let mut lines: Vec<String> = (engine_lines(&stderr).iter())
            .map(|l| {
                (l.split(' '))
                    .filter(|w| !timed(w))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        lines.sort();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        (out.status.code(), stdout, lines)
    };
    let off = run(None, "1", true);
    let one = run(Some("1000"), "1", false);
    let four = run(Some("1000"), "4", false);
    assert_eq!((one.0, &one.1), (off.0, &off.1), "{:?}", one.2);
    assert_eq!((four.0, &four.1), (off.0, &off.1), "{:?}", four.2);
    assert!(
        (one.2.iter()).any(|l| l.starts_with("symbolic: fallback=gave_up_budget ")),
        "{:?}",
        one.2
    );
    assert_eq!(one.2, four.2);
    let whole = run(None, "1", false);
    assert!(
        (whole.2.iter()).any(|l| l.starts_with("symbolic: decided count=32769 ")),
        "{:?}",
        whole.2
    );
}

/// `finish_panel(read, free)` with a third status, closed, that Finish enters from done when
/// column `b{read}` is clear (`.when(Late)`): an arm the arms reader reads on the projection
/// onto Finish's reads, `3 * 2^(read+1)` rows, while a row reaches `3 * 2^(read+free)` values.
fn late_panel(read: usize, free: usize) -> String {
    let out = finish_panel(read, free).replace("Enum(open, done)", "Enum(open, done, closed)");
    out + &format!(
        "condition Late \"遅れ\"\nholds(Late, Panel.b{read} == false)\n\
         transitions(Finish, Panel.status, done -> closed).when(Late)\n\
         transitions(Reopen, Panel.status, closed -> open)\n"
    )
}

/// A reader's projection is bounded by `--memory`, as the engine's other structures are, not
/// by a count of rows. The arms reader reads `late_panel(18, 4)` on about 1.57 M rows, past
/// `ROW_CAP` (1,048,576), and the engine decides its cone of 12,582,913 states; the cone went
/// to explicit BFS at the row cap. Under `--memory 100MiB` the set fits, the rows pass the
/// pool, and the engine gives up for memory: the most it held is what the pool covered
/// (`held_mib`), and what the pool refused is told apart (`refused_mib`).
#[test]
fn a_readers_rows_are_bounded_by_the_memory_limit() {
    let dir = scratch("symbolic_engine_rows_by_memory");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = dir.join("late18.rdra");
    std::fs::write(&model, late_panel(18, 4)).unwrap();
    let one = ["--instance-count", "1"];
    let (stdout, stderr) = verify_engine(&dir, &model, &one, false);
    assert!(
        stderr.contains("symbolic: decided count=12582913 "),
        "{stderr}"
    );
    assert!(
        stdout.contains("state models (BFS on 1 entity cone): 1 state model, 3 states witnessed, 0 deadlocks, 0 use cases that never run"),
        "{stdout}"
    );
    assert!(stdout.contains("result: ok"), "{stdout}");
    let small = ["--instance-count", "1", "--memory", "100MiB"];
    let (_, stderr) = verify_engine(&dir, &model, &small, false);
    let line = (stderr.lines())
        .find(|l| l.starts_with("symbolic: fallback=gave_up_memory "))
        .unwrap_or_else(|| panic!("{stderr}"));
    let mib = |field: &str| -> f64 {
        let at = line.find(&format!(" {field}=")).expect(field) + field.len() + 2;
        line[at..].split(' ').next().unwrap().parse().unwrap()
    };
    assert!(mib("held_mib") <= 100.0, "{line}");
    assert!(mib("refused_mib") > 100.0, "{line}");
}

/// The symbolic engine's structures are charged to `--memory`, as explicit BFS's store is: the
/// cone of 4,295,032,833 states it decides in about 1 MiB at `256MiB`, it gives up on for
/// memory at `64KiB`, and the cone runs explicitly, which stops at the limit.
#[test]
fn the_symbolic_engine_gives_up_at_the_memory_limit() {
    let dir = scratch("symbolic_engine_memory");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let large = dir.join("panel15.rdra");
    std::fs::write(&large, toggle_panel(15)).unwrap();
    let (stdout, stderr) = verify_engine(&dir, &large, &["--memory", "64KiB"], false);
    assert!(
        stderr.contains("symbolic: fallback=gave_up_memory "),
        "{stderr}"
    );
    assert!(
        stdout.contains("the Panel cone stopped at the memory limit (64KiB;"),
        "{stdout}"
    );
    assert!(
        stderr.lines().any(|l| l == "result: not decided"),
        "{stderr}"
    );
}

/// The symbolic engine decides a cone past the 4,294,967,295 states explicit BFS numbers
/// (`MOST_STATES`) and prints its whole count. The count's closed form is held to explicit BFS
/// at three columns, where a state cap one under it stops the run and one at it does not; at
/// fifteen columns the cone has 4,295,032,833 states, which the engine decides under a memory
/// limit far under explicit BFS's store for them, with or without a `--max-states` of that
/// count. A `--max-states` under the count leaves the cone to explicit BFS, which stops there.
/// The limit also stops explicit BFS within seconds should the engine fall back.
#[test]
fn the_symbolic_engine_decides_a_cone_past_the_states_bfs_numbers() {
    let dir = scratch("symbolic_engine_past_u32");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let small = dir.join("panel3.rdra");
    std::fs::write(&small, toggle_panel(3)).unwrap();
    let n = toggle_panel_states(3);
    assert_eq!(n, 273);
    let under = (n - 1).to_string();
    let (stdout, _) = verify_engine(&dir, &small, &["--max-states", &under], true);
    assert!(
        stdout.contains(&format!("stopped at the state cap ({under} states)")),
        "{stdout}"
    );
    let (stdout, _) = verify_engine(&dir, &small, &["--max-states", &n.to_string()], true);
    assert!(stdout.contains("result: ok"), "{stdout}");
    let (_, stderr) = verify_engine(&dir, &small, &[], false);
    assert!(
        stderr.contains(&format!("symbolic: decided count={n} ")),
        "{stderr}"
    );

    let large = dir.join("panel15.rdra");
    std::fs::write(&large, toggle_panel(15)).unwrap();
    let n = toggle_panel_states(15);
    assert_eq!(n, 4_295_032_833);
    assert!(n > u128::from(u32::MAX));
    let memory = ["--memory", "256MiB"];
    let capped = ["--memory", "256MiB", "--max-states", &n.to_string()];
    for args in [&memory[..], &capped[..]] {
        let (stdout, stderr) = verify_engine(&dir, &large, args, false);
        let engine: Vec<&str> = (stderr.lines())
            .filter(|l| l.starts_with("symbolic: "))
            .collect();
        assert_eq!(engine.len(), 1, "{args:?}: {stderr}");
        assert!(
            engine[0].starts_with(&format!("symbolic: decided count={n} ")),
            "{args:?}: {stderr}"
        );
        assert!(stdout.contains("result: ok"), "{args:?}: {stdout}");
    }

    // Past the states a `u64` counts.
    let huge = dir.join("panel32.rdra");
    std::fs::write(&huge, toggle_panel(32)).unwrap();
    let n = toggle_panel_states(32);
    assert!(n > u128::from(u64::MAX));
    let (stdout, stderr) = verify_engine(&dir, &huge, &memory, false);
    let decided = format!("symbolic: decided count={n} ");
    assert!(stderr.contains(&decided), "{stderr}");
    assert!(stdout.contains("result: ok"), "{stdout}");

    let under = ["--memory", "256MiB", "--max-states", "100"];
    let (stdout, stderr) = verify_engine(&dir, &large, &under, false);
    assert!(stderr.contains("symbolic: fallback=state_cap "), "{stderr}");
    assert!(
        stdout.contains("stopped at the state cap (100 states)"),
        "{stdout}"
    );
}

/// `toggle_panel(k)` with Off of the last column allowed on an open Panel alone, and a rule
/// that a done Panel has that column set, which then holds: done is reached with it set only,
/// so a row reaches `3 * 2^(k-1)` values. The entity cone of Panel is the rule's safety cone,
/// so the entity pass runs it for the safety pass too (`Shared`). Under `vacuous` the status
/// has a value nothing reaches, and a second rule on that value holds vacuously.
fn guarded_panel(k: usize, vacuous: bool) -> String {
    let mut out = toggle_panel(k);
    out += &format!(
        "condition Open \"開\"\nholds(Open, Panel.status == open)\napplies_to(Open, Off{})\n",
        k - 1
    );
    out += &format!("forbidden(Panel, status == done, b{} == false)\n", k - 1);
    if vacuous {
        out = out.replace("Enum(open, done)", "Enum(open, done, void)");
        out += "forbidden(Panel, status == void, b0 == true)\n";
    }
    out
}

/// `guarded_panel(k, _)`'s cone at two instances: no row, the first, or both.
fn guarded_panel_states(k: u32) -> u64 {
    let row = 3u64 << (k - 1);
    1 + row + row * row
}

/// A cone the entity pass runs for a later pass (`Shared`) and the symbolic engine counts past
/// the 4,294,967,295 states explicit BFS numbers is decided from the set, and so is the safety
/// cone the later pass reads off it: none of its checks is vacuous. Up to `symbolic::bfs_cap`
/// states the cone runs explicitly, as the later pass reads its graph, with the verdict the engine-off run
/// prints. A vacuous rule in such a cone is decided too: the engine reads every check's vacuity
/// and prints the warning a complete explicit run would, where explicit BFS stops at the memory
/// limit.
#[test]
fn the_symbolic_engine_decides_a_shared_cone_past_the_states_bfs_numbers() {
    let dir = scratch("symbolic_engine_shared_past_u32");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let small = dir.join("guarded3.rdra");
    std::fs::write(&small, guarded_panel(3, false)).unwrap();
    let n = guarded_panel_states(3);
    assert_eq!(n, 157);
    let line = format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: ok ({n} states)");
    for off in [true, false] {
        let (stdout, stderr) = verify_engine(&dir, &small, &[], off);
        assert!(stdout.contains(&line), "off {off}: {stdout}");
        assert!(
            off || stderr.contains("symbolic: fallback=shared "),
            "{stderr}"
        );
    }

    let large = dir.join("guarded16.rdra");
    std::fs::write(&large, guarded_panel(16, false)).unwrap();
    let n = guarded_panel_states(16);
    assert_eq!(n, 9_663_774_721);
    let (stdout, stderr) = verify_engine(&dir, &large, &["--memory", "256MiB"], false);
    assert!(
        stderr.contains(&format!("symbolic: decided count={n} ")),
        "{stderr}"
    );
    assert!(
        stdout.contains(&format!(
            "Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: ok ({n} states)"
        )),
        "{stdout}"
    );
    assert!(stdout.contains("result: ok"), "{stdout}");

    let vacuous = dir.join("vacuous16.rdra");
    std::fs::write(&vacuous, guarded_panel(16, true)).unwrap();
    let (stdout, stderr) = verify_engine(&dir, &vacuous, &["--memory", "256MiB"], false);
    assert!(
        stderr.contains(&format!("symbolic: decided count={n} traced=0 ")),
        "{stderr}"
    );
    assert!(
        stdout.contains(&format!(
            "Cone_Forbidden_Panel_0 [Forbidden_Panel_0, Forbidden_Panel_1]: ok ({n} states)\n"
        )),
        "{stdout}"
    );
    assert!(
        stderr.contains("warning[Vacuous_Forbidden_Panel_1]: Forbidden_Panel_1 holds vacuously"),
        "{stderr}"
    );
    assert!(!stderr.contains("not decided"), "{stderr}");
    assert!(stdout.contains("result: ok"), "{stdout}");
}

/// The engine leaves a shared cone to explicit BFS only up to the states that BFS runs within
/// minutes (`symbolic::bfs_cap`, `RDRA_ISH_SYMBOLIC_BFS_CAP`): past them it decides the cone
/// from its set, a vacuous rule included, where a larger cap leaves the cone to BFS. The
/// verdict and the count are the engine-off run's either way.
#[test]
fn the_symbolic_engine_decides_a_shared_cone_past_its_bfs_cap() {
    let dir = scratch("symbolic_engine_shared_past_bfs_cap");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let model = dir.join("vacuous3.rdra");
    std::fs::write(&model, guarded_panel(3, true)).unwrap();
    let n = guarded_panel_states(3);
    assert_eq!(n, 157);
    let line =
        format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0, Forbidden_Panel_1]: ok ({n} states)\n");
    let warning = "warning[Vacuous_Forbidden_Panel_1]: Forbidden_Panel_1 holds vacuously";
    for (cap, engine) in [
        (None, "symbolic: fallback=shared "),
        (Some("157"), "symbolic: fallback=shared "),
        (Some("156"), "symbolic: decided count=157 traced=0 "),
    ] {
        let (stdout, stderr) = verify_engine_bfs_cap(&dir, &model, &[], false, cap);
        assert!(stderr.contains(engine), "{cap:?}: {stderr}");
        assert!(stdout.contains(&line), "{cap:?}: {stdout}");
        assert!(stderr.contains(warning), "{cap:?}: {stderr}");
        assert!(stdout.contains("result: ok"), "{cap:?}: {stdout}");
    }
    let (stdout, stderr) = verify_engine(&dir, &model, &[], true);
    assert!(stdout.contains(&line), "off: {stdout}");
    assert!(stderr.contains(warning), "off: {stderr}");
}

/// `guarded_panel(k, false)` with two liveness properties on its whole cone. `Closes` fails: the
/// other switches may turn on and off forever, so `Finish` is never enabled for good.
/// `Reopens` holds: `Reopen` stays enabled until it runs.
fn live_panel(k: usize) -> String {
    with_live_properties(guarded_panel(k, false))
}

/// `panel` with the two properties of `live_panel`.
fn with_live_properties(panel: String) -> String {
    panel
        + "property Closes leads_to(Panel.status == open, Panel.status == done).fair(Finish)\n"
        + "property Reopens leads_to(Panel.status == done, Panel.status == open).fair(Reopen)\n"
}

/// A `leads_to` whose cone explicit BFS cannot finish is decided on the symbolic engine's set,
/// past the 4,294,967,295 states explicit BFS numbers, with a lasso for the one that fails. On
/// a cone explicit BFS finishes, the set gives the verdict and the count the engine-off run
/// gives; without a cap the shared explicit run answers both, and only the run after the
/// violation asks for a set.
#[test]
fn a_liveness_property_is_decided_on_the_symbolic_engines_set() {
    let dir = scratch("symbolic_engine_liveness");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let holds = |stdout: &str, n: u64| {
        for line in [
            format!("Cone_Closes [Closes]: counterexample ({n} states, Cone_Closes_WF: counterexample)\n"),
            format!("Cone_Reopens [Reopens]: ok ({n} states)\n"),
        ] {
            assert!(stdout.contains(&line), "{line}: {stdout}");
        }
    };
    let small = dir.join("live3.rdra");
    std::fs::write(&small, live_panel(3)).unwrap();
    let n = guarded_panel_states(3);
    for (off, cap, sets) in [(true, None, 0), (false, None, 1), (false, Some("156"), 3)] {
        let (stdout, stderr) = verify_engine_bfs_cap(&dir, &small, &[], off, cap);
        holds(&stdout, n);
        let on_set = format!("symbolic: liveness count={n} ");
        assert_eq!(
            stderr.matches(&on_set).count(),
            sets,
            "{off} {cap:?}: {stderr}"
        );
    }

    let large = dir.join("live16.rdra");
    std::fs::write(&large, live_panel(16)).unwrap();
    let (stdout, stderr) = verify_engine(&dir, &large, &["--memory", "256MiB"], false);
    holds(&stdout, guarded_panel_states(16));
    assert!(stderr.contains("then loops back to step 2"), "{stderr}");
}

/// A `leads_to` on a cone of its own is decided on the symbolic engine's set where explicit BFS
/// can finish the cone too: one that holds needs no explicit run, and one that fails gets
/// explicit BFS's lasso. The output is the engine-off run's.
#[test]
fn a_liveness_property_explicit_bfs_can_finish_is_decided_on_the_set_first() {
    let dir = scratch("symbolic_engine_liveness_first");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    // A column no property reads, so the entity's cone is not the properties', and no rule, whose
    // cone would be.
    let model = with_live_properties(toggle_panel(3)).replacen(
        "  b0: Bool",
        "  mark: Enum(m0, m1) @default(m0)\n  b0: Bool",
        1,
    ) + "usecase Mark \"印\"\ncontains(BucPanel, Mark)\nupdates(Mark, Panel)\n"
        + "transitions(Mark, Panel.mark, m0 -> m1)\n";
    let path = dir.join("live3_marked.rdra");
    std::fs::write(&path, model).unwrap();
    let off = verify_engine(&dir, &path, &[], true);
    let on = verify_engine(&dir, &path, &[], false);
    assert!(off.0.contains("Cone_Reopens [Reopens]: ok ("), "{}", off.0);
    assert!(off.1.contains("error[Closes]"), "{}", off.1);
    for what in ["holds", "fails"] {
        assert!(
            (on.1).contains(&format!("symbolic: liveness {what} fits=true\n")),
            "{what}: {}",
            on.1
        );
    }
    let off = without_engine_lines(off);
    assert_eq!(without_engine_lines(on), off);
    // A search past its nodes leaves the cone to explicit BFS too.
    let short = verify_engine(&dir, &path, &["--work", "1000"], false);
    assert!(
        (short.1).contains("symbolic: liveness stopped fits=true\n"),
        "{}",
        short.1
    );
    assert_eq!(without_engine_lines(short), off);
}

/// The run with `WF_vars(Next)` on a reduced cone, with the classes that can loop as stops, is
/// decided on the symbolic engine's set where explicit BFS cannot finish the reduced cone (here
/// past one state), with the verdict line explicit BFS gives. Where explicit BFS can finish it,
/// a property that holds there needs no explicit run.
#[test]
fn a_reduced_cones_wf_next_run_is_decided_on_the_symbolic_engines_set() {
    let dir = scratch("symbolic_engine_reduced_wf");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let lines = |(stdout, _): &(String, String)| -> Vec<String> {
        (stdout.lines())
            .filter(|l| l.starts_with("Cone_"))
            .map(str::to_string)
            .collect()
    };
    let corpus = repo().join("crates/rdra-ish-cli/tests/engine_corpus");
    for (case, what) in [
        ("cone_reduced_no_loop_capped", "holds"),
        ("cone_reduced_loop_fair_enabled", "fails"),
        ("cone_reduced_loop_unreached", "fails"),
        ("cone_reduced_class_loops", "fails"),
        ("cone_reduced_inner_class_loops", "fails"),
    ] {
        let model = corpus.join(format!("{case}.rdra"));
        let off = verify_engine(&dir, &model, &[], true);
        let on = verify_engine_bfs_cap(&dir, &model, &[], false, Some("1"));
        let note = "WF_vars(Next) on the reduced cone (native only)";
        assert!(off.0.contains(note), "{case}: {}", off.0);
        assert_eq!(lines(&on), lines(&off), "{case}");
        let looping = format!("symbolic: liveness {what} fits=false rule=looping\n");
        assert!(on.1.contains(&looping), "{case}: {}", on.1);
    }
    // A column no property reads, so the entity's cone is not the property's.
    let model = std::fs::read_to_string(corpus.join("cone_reduced_no_loop_capped.rdra")).unwrap();
    let model = model.replacen(
        "@default(waiting) }",
        "@default(waiting)  mark: Enum(m0, m1) @default(m0) }",
        1,
    ) + "usecase Mark \"印\"\ntransitions(Mark, Job.mark, m0 -> m1)\n";
    let path = dir.join("marked.rdra");
    std::fs::write(&path, model).unwrap();
    let on = verify_engine(&dir, &path, &[], false);
    assert!(
        (on.1).contains("symbolic: liveness holds fits=true rule=looping\n"),
        "{}",
        on.1
    );
    let off = verify_engine(&dir, &path, &[], true);
    assert_eq!(without_engine_lines(on), without_engine_lines(off));
}

/// The whole-model run is decided on the symbolic engine's set where explicit BFS cannot finish
/// it: here past one state, with the verdict lines explicit BFS gives, and past the states
/// explicit BFS numbers. Without a second of budget the engine makes no set either.
#[test]
fn the_whole_model_run_is_decided_on_the_symbolic_engines_set() {
    let dir = scratch("symbolic_engine_whole");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let said = |(stdout, stderr): &(String, String)| -> Vec<String> {
        (stdout.lines().filter(|l| l.starts_with("RdraSpec_")))
            .chain(stderr.lines().filter(|l| l.starts_with("error[")))
            .map(|l| l.split(" is violated").next().unwrap().to_string())
            .collect()
    };
    let corpus = repo().join("crates/rdra-ish-cli/tests/engine_corpus");
    for (case, what) in [
        ("cone_outside_monotone", "holds"),
        ("cone_independent_loop", "fails"),
        // An `always` its cone cannot decide, and one the whole model breaks.
        ("cone_always_frees_slots", "count=11 "),
        ("cone_always_long_way_round", "count=55 "),
    ] {
        let model = corpus.join(format!("{case}.rdra"));
        let off = verify_engine(&dir, &model, &[], true);
        let on = verify_engine_bfs_cap(&dir, &model, &[], false, Some("1"));
        assert!(off.0.contains("\nRdraSpec_"), "{case}: {}", off.0);
        assert_eq!(said(&on), said(&off), "{case}");
        let on_set = format!("symbolic: liveness {what}");
        assert!(on.1.contains(&on_set), "{case}: {}", on.1);
    }
    // 13 flags, each set once in any order, and a column no property reads.
    let mut model = std::fs::read_to_string(corpus.join("cone_reduced_no_loop_capped.rdra"))
        .unwrap()
        .replacen(
            "@default(waiting) }",
            &format!(
                "@default(waiting)  mark: Enum(m0, m1) @default(m0){} }}",
                (0..13)
                    .map(|i| format!("  b{i}: Bool @default(false)"))
                    .collect::<String>()
            ),
            1,
        );
    model += "usecase Mark \"印\"\ntransitions(Mark, Job.mark, m0 -> m1)\n";
    for i in 0..13 {
        model += &format!(
            "usecase On{i} \"入{i}\"\nsets(On{i}, Job.b{i} == true)\n\
             condition Off{i} \"未{i}\"\nholds(Off{i}, Job.b{i} == false)\napplies_to(Off{i}, On{i})\n\
             condition Set{i} \"済{i}\"\nholds(Set{i}, Job.b{i} == true)\napplies_to(Set{i}, Start)\n"
        );
    }
    let path = dir.join("wide13.rdra");
    std::fs::write(&path, model).unwrap();
    let (stdout, stderr) = verify_engine(&dir, &path, &[], false);
    assert!(
        stdout.contains("\nRdraSpec_JobStarts [JobStarts]: ok (38657458292 states)\n"),
        "{stdout}{stderr}"
    );

    let order = repo().join("samples/formal-verification/order.rdra");
    let (stdout, stderr) = verify_engine(&dir, &order, &["--temporal-budget", "0"], false);
    assert!(
        stdout.contains("stopped at the time budget of 0 s"),
        "{stdout}{stderr}"
    );
}

/// A shared cone past the 4,294,967,295 states explicit BFS numbers with a broken rule is
/// decided from the set too: the engine prints the violation with its trace, and the rule that
/// holds is decided at the full count. Explicit BFS would stop such a cone at the memory limit
/// and leave the rule that holds undecided.
#[test]
fn the_symbolic_engine_traces_a_violation_in_a_shared_cone_past_the_states_bfs_numbers() {
    let dir = scratch("symbolic_engine_shared_past_u32_broken");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let broken = dir.join("broken16.rdra");
    // Reachable: On0..On15 in turn set b0..b15, and Finish then reaches done with b0 set.
    let model = guarded_panel(16, false) + "forbidden(Panel, status == done, b0 == true)\n";
    std::fs::write(&broken, model).unwrap();
    let n = guarded_panel_states(16);
    let (stdout, stderr) = verify_engine(&dir, &broken, &["--memory", "256MiB"], false);
    assert!(
        stderr.contains(&format!("symbolic: decided count={n} traced=1 ")),
        "{stderr}"
    );
    assert!(
        stdout.contains(&format!(
            "Cone_Forbidden_Panel_0 [Forbidden_Panel_0, Forbidden_Panel_1]: counterexample ({n} states)\n"
        )),
        "{stdout}"
    );
    assert!(stderr.contains("error[Forbidden_Panel_1]"), "{stderr}");
    assert!(!stderr.contains("error[Forbidden_Panel_0]"), "{stderr}");
    assert!(stderr.contains("result: counterexample"), "{stderr}");
}

/// Under `--with-tlc`, a safety cone the native checker counts past TLC's limit gets no TLC run:
/// its `tlc:` line says why, and `tlc_result:` is that of the runs TLC made. A cone at the limit
/// runs. `RDRA_TLC_CONE_STATES` lowers the limit, so a cone of 601 states shows both in a run
/// of its own, within a pull request's 10 s; the cone past 4,294,967,295 states, and a cone
/// checked in one past the limit, are in the test after this one, on main.
#[test]
fn tlc_leaves_a_cone_past_its_limit_to_the_native_checker() {
    if !have_tlc() {
        return;
    }
    let dir = scratch("tlc_past_limit");
    let small = dir.join("guarded4.rdra");
    std::fs::write(&small, guarded_panel(4, false)).unwrap();
    let n = guarded_panel_states(4);
    assert_eq!(n, 601);
    let small = small.to_str().unwrap();
    for (limit, decided) in [(n - 1, false), (n, true)] {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .env("TMPDIR", &dir)
            .env("RDRA_TLC_CONE_STATES", limit.to_string())
            .args(["verify", "--no-prove", "--with-tlc", small])
            .output()
            .expect("rdra-ish runs");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{limit}: {stdout}");
        let lines = tlc_lines_without_cost(&stdout);
        let want = match decided {
            true => format!("tlc: Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: ok ({n} states)"),
            false => format!("tlc: Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: not decided (not run: the native checker counted {n} states, over TLC's limit of {limit} for a cone)"),
        };
        assert!(lines.contains(&want), "{limit}: {lines:?}");
        assert!(stdout.lines().any(|l| l == "tlc_result: ok"), "{stdout}");
    }
}

/// The cone of 9,663,774,721 states the symbolic engine decides gets no TLC run at the default
/// limit, and a cone checked in one past the limit does not run either. On main only
/// (.config/nextest.toml): TLC starts on each cone before the native checker counts it, so
/// both runs keep the cores busy until the count comes, 244 s on the 4-core runner beside the
/// other tests, where the whole test takes about 4 s here.
#[test]
fn tlc_leaves_a_cone_past_the_states_bfs_numbers_to_the_native_checker() {
    if !have_tlc() {
        return;
    }
    let dir = scratch("tlc_past_u32");
    let large = dir.join("guarded16.rdra");
    std::fs::write(&large, guarded_panel(16, false)).unwrap();
    let n = guarded_panel_states(16);
    let large = large.to_str().unwrap();
    let out = verify_with_tlc(&dir, &dir, &["--memory", "256MiB", large]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    let line = format!(
        "tlc: Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: not decided (not run: the native checker counted {n} states, over TLC's limit of 4294967295 for a cone)"
    );
    assert!(stdout.lines().any(|l| l == line), "{stdout}");
    assert!(stdout.lines().any(|l| l == "tlc_result: ok"), "{stdout}");

    // A cone checked in one past the limit has no count of its own, and does not run either.
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env("TMPDIR", &dir)
        .env("RDRA_TLC_CONE_STATES", "100000")
        .args(["verify", "--no-prove", "--with-tlc", "samples/patent-ops"])
        .output()
        .expect("rdra-ish runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    let lines = tlc_lines_without_cost(&stdout);
    for want in [
        "tlc: Cone_Forbidden_Patent_4 [Forbidden_DraftingOrder_0, Forbidden_Patent_4, Inv_Patent_0, Inv_PatentApplication_2, Inv_Patent_4]: not decided (not run: the native checker counted 202569 states, over TLC's limit of 100000 for a cone)",
        "tlc: Cone_Inv_Patent_0 [Forbidden_DraftingOrder_0, Inv_Patent_0, Inv_PatentApplication_2]: not decided (not run: checked in Cone_Forbidden_Patent_4, whose 202569 states the native checker counted are over TLC's limit of 100000 for a cone)",
        "tlc: Cone_Forbidden_PatentApplication_1 [Forbidden_DraftingOrder_0, Forbidden_PatentApplication_1, Inv_PatentApplication_1, Inv_PatentApplication_2]: ok (47593 states)",
        "tlc_result: ok",
    ] {
        assert!(lines.iter().any(|l| l == want) || stdout.lines().any(|l| l == want), "{want}: {lines:?}");
    }
}

/// A reduction's S whose set passes the 4,294,967,295 states explicit BFS numbers, whether the
/// engine counts it to its end (`over_cap`) or stops on it (`past_bfs`), is not run explicitly:
/// the cone runs unreduced, as it does once that explicit run stops. Oidc-auth's Interaction cone at three instances has two such S, of more than 10^14
/// states each, and so does its value-classes rewrite, which the cone, undecided at the state
/// cap, is retried on (rule Q1): four in all. The symbolic route is forced on them, and the
/// state cap keeps the unreduced cones short. Its output is the engine-off run's.
#[test]
fn an_s_past_the_states_bfs_numbers_leaves_its_cone_unreduced() {
    let dir = scratch("symbolic_s_past_u32");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let sample = repo().join("samples/oidc-auth");
    let run = |off: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        cmd.current_dir(&dir)
            .env("TMPDIR", &dir)
            .env("PATH", dir.join("no-tools"))
            .env_remove("RDRA_TLC_JAR")
            .env("RDRA_ISH_SYMBOLIC", if off { "0" } else { "1" })
            .env("RDRA_ISH_SYMBOLIC_STATS", "1")
            .env("RDRA_ISH_SYMBOLIC_PARTITION_ABOVE", "0")
            .args(["verify", "--no-prove", "--entity", "Interaction"])
            .args(["--instance-count", "3", "--max-states", "100"])
            // Within the default budget the engine closes each S.
            .args(["--work", "2000000"])
            .arg(&sample);
        let out = cmd.output().expect("rdra-ish runs");
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (on, stderr) = run(false);
    let past = (stderr.lines())
        .filter_map(|l| l.strip_prefix("symbolic-partition: no route why="))
        .filter_map(|l| l.split_once(" states="))
        .filter(|(why, _)| ["over_cap", "past_bfs"].contains(why))
        .filter_map(|(_, rest)| rest.split(' ').next()?.parse::<u128>().ok())
        .filter(|&states| states > u128::from(u32::MAX));
    assert_eq!(past.count(), 4, "{stderr}");
    assert!(on.contains("not decided (100 states"), "{on}");
    let (off, _) = run(true);
    assert_eq!(on, off);
}

/// `guarded_panel(k, vacuous)` with a column `note` that a use case sets and no rule reads: the
/// rule's safety cone leaves it out, so no entity cone runs the rule's system, and the safety
/// pass runs that cone itself.
fn standalone_panel(k: usize, vacuous: bool) -> String {
    let out = guarded_panel(k, vacuous).replacen(
        "  status:",
        "  note: Bool @default(false)\n  status:",
        1,
    );
    out + "usecase Mark \"印\"\ncontains(BucPanel, Mark)\nupdates(Mark, Panel)\n\
           sets(Mark, Panel.note == true)\n"
}

/// The cone line of `stdout`.
fn cone_line(stdout: &str) -> &str {
    (stdout.lines())
        .find(|l| l.starts_with("Cone_"))
        .unwrap_or_else(|| panic!("a cone line: {stdout}"))
}

/// A safety cone no entity cone shares, which the symbolic engine counts past the
/// 4,294,967,295 states explicit BFS numbers, is decided from the set in the safety pass: every
/// check holds, none is vacuous, and its line prints the count. Up to `symbolic::bfs_cap`
/// states it runs explicitly, with the line the engine-off run prints. A vacuous rule is
/// decided too, with the warning a complete explicit run would print, where explicit BFS stops
/// at the memory limit.
/// A cone that may run up to symmetry, or with a havoc split, runs as with the engine off.
#[test]
fn the_symbolic_engine_decides_a_standalone_safety_cone_past_the_states_bfs_numbers() {
    let dir = scratch("symbolic_engine_standalone_past_u32");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let small = dir.join("standalone3.rdra");
    std::fs::write(&small, standalone_panel(3, false)).unwrap();
    let n = guarded_panel_states(3);
    let line = format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: ok ({n} states)");
    for off in [true, false] {
        let (stdout, stderr) = verify_engine(&dir, &small, &[], off);
        assert_eq!(cone_line(&stdout), line, "off {off}: {stdout}");
        // The entity cone, which holds `note`, counts more states than the rule's cone.
        assert!(
            off || stderr.contains("symbolic: decided count=601 "),
            "{stderr}"
        );
        assert!(
            off || stderr.contains("symbolic: fallback=shared "),
            "{stderr}"
        );
    }

    let large = dir.join("standalone16.rdra");
    std::fs::write(&large, standalone_panel(16, false)).unwrap();
    let n = guarded_panel_states(16);
    let (stdout, stderr) = verify_engine(&dir, &large, &["--memory", "256MiB"], false);
    assert!(
        stderr.contains(&format!("symbolic: decided count={n} ")),
        "{stderr}"
    );
    assert_eq!(
        cone_line(&stdout),
        format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: ok ({n} states)"),
        "{stdout}"
    );
    assert!(stdout.contains("result: ok"), "{stdout}");

    // The lines the engine-off runs print, written out to keep the test short in debug. The
    // engine runs on the entity cone alone: the safety pass does not ask it.
    let cases = [
        (
            &["--symmetry", "always", "--max-states", "1000"][..],
            "not decided (about 1.6K states, stopped at the state cap (--max-states) or the memory limit)",
        ),
        (
            &["--havoc-split", "--memory", "1MiB"][..],
            "ok (13 states, decided on its havoc split: 1 system of the cone's 18 vars: 3 vars (writer cut))",
        ),
    ];
    for (args, verdict) in cases {
        let (on, stderr) = verify_engine(&dir, &large, args, false);
        assert_eq!(
            cone_line(&on),
            format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0]: {verdict}"),
            "{args:?}"
        );
        let asked = stderr
            .lines()
            .filter(|l| l.starts_with("symbolic: "))
            .count();
        assert_eq!(asked, 1, "{args:?}: {stderr}");
    }

    let vacuous = dir.join("vacuous16.rdra");
    std::fs::write(&vacuous, standalone_panel(16, true)).unwrap();
    let (stdout, stderr) = verify_engine(&dir, &vacuous, &["--memory", "1MiB"], false);
    assert_eq!(
        cone_line(&stdout),
        format!("Cone_Forbidden_Panel_0 [Forbidden_Panel_0, Forbidden_Panel_1]: ok ({n} states)"),
        "{stdout}"
    );
    assert!(
        stderr.contains("warning[Vacuous_Forbidden_Panel_1]: Forbidden_Panel_1 holds vacuously"),
        "{stderr}"
    );
}

/// `verify_engine_bfs_cap`'s output without the symbolic engine's lines, which name the route.
fn without_engine_lines((stdout, stderr): (String, String)) -> (String, String) {
    let stderr = (stderr.lines())
        .filter(|l| !l.starts_with("symbolic: "))
        .map(|l| format!("{l}\n"))
        .collect();
    (stdout, stderr)
}

/// `verify_engine` at `jobs` jobs, with `envs` set.
fn verify_engine_jobs(
    dir: &Path,
    model: &Path,
    args: &[&str],
    jobs: &str,
    envs: &[(&str, &str)],
) -> (String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
    cmd.envs(envs.iter().copied())
        .current_dir(dir)
        .env("TMPDIR", dir)
        .env("PATH", dir.join("no-tools"))
        .env_remove("RDRA_TLC_JAR")
        .env_remove("RDRA_ISH_SYMBOLIC")
        .env_remove("RDRA_ISH_SYMBOLIC_BFS_CAP")
        .env("RDRA_ISH_SYMBOLIC_STATS", "1")
        .env("RDRA_JOBS", jobs)
        .env_remove("RDRA_ISH_SHADOW_STATS")
        .args(["verify", "--no-prove"])
        .args(args)
        .arg(model);
    let out = cmd.output().expect("rdra-ish runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The engine leaves a cone it could decide to explicit BFS only where explicit BFS can finish
/// it: within the states it checks in minutes, and with a store within half of what
/// `--memory` leaves it (`symbolic::Room`). A cone that fits runs explicitly; the same cone
/// under a memory limit its store would not fit goes to the engine at once, with no explicit run
/// first and no stop at the memory limit (owner decision 10), and prints, to the byte, what it
/// prints when explicit BFS gets a state less than it holds (`RDRA_ISH_SYMBOLIC_BFS_CAP`), at one
/// job and at four. With the engine off the cone stops at the limit and is not decided. When the
/// rule takes the room to be 1 TiB (`RDRA_ISH_SYMBOLIC_BFS_BYTES`), as a wrong estimate of the
/// store would, the cone runs explicitly, stops at the limit, and the engine decides it then
/// (`guard=off at=memory_limit`), with the same output.
///
/// - `guarded_panel(6, false)`'s Panel cone of 9,313 states, which the entity pass runs for the
///   safety pass (`fallback=shared`), at `512KiB`.
/// - `standalone_panel(6, true)`'s rule cone of 9,313 states with a vacuous rule, which the
///   safety pass runs alone (`fallback=shared` in `decide_past_bfs`), at `192KiB`, with the
///   vacuous rule's warning. The entity cone, which holds `note`, stops at the limit either
///   way: the engine's own structures pass it.
/// - `toggle_panel(5)` with a status `void` that nothing enters, a state no state holds
///   (`fallback=found_witness`), at `256KiB`.
#[test]
fn the_symbolic_engine_decides_a_cone_explicit_bfs_cannot_fit_in_memory_without_running_it() {
    let dir = scratch("symbolic_engine_room");
    std::fs::create_dir_all(dir.join("no-tools")).unwrap();
    let void = toggle_panel(5).replacen("Enum(open, done)", "Enum(open, done, void)", 1)
        + "transitions(Reopen, Panel.status, void -> open)\n";
    let cases = [
        (
            "guarded6",
            guarded_panel(6, false),
            "512KiB",
            9_313,
            "shared",
        ),
        (
            "standalone6",
            standalone_panel(6, true),
            "192KiB",
            9_313,
            "shared",
        ),
        ("void5", void, "256KiB", 4_161, "found_witness"),
    ];
    for (name, text, memory, n, fallback) in cases {
        let model = dir.join(format!("{name}.rdra"));
        std::fs::write(&model, text).unwrap();
        // With the default memory the cone fits, and runs explicitly.
        let (_, stderr) = verify_engine(&dir, &model, &[], false);
        assert!(
            stderr.contains(&format!("symbolic: fallback={fallback} ")),
            "{name}: {stderr}"
        );
        let args = ["--memory", memory];
        let (stdout, stderr) = verify_engine_jobs(&dir, &model, &args, "1", &[]);
        let at = format!("symbolic: decided count={n} ");
        assert!(
            (stderr.lines()).any(|l| l.starts_with(&at) && !l.contains(" guard=off")),
            "{name}: {stderr}"
        );
        assert!(!stderr.contains("at=memory_limit"), "{name}: {stderr}");
        assert!(
            !stderr.contains(&format!("symbolic: fallback={fallback} ")),
            "{name}: {stderr}"
        );
        // One state short of this cone: the entity cone `standalone6` leaves to explicit BFS at the
        // memory limit, which the same count bounds, still stops at the limit.
        let short = (n - 1).to_string();
        let past = verify_engine_bfs_cap(&dir, &model, &args, false, Some(&short));
        let on = without_engine_lines((stdout, stderr));
        assert_eq!(on, without_engine_lines(past), "{name}");
        let four = verify_engine_jobs(&dir, &model, &args, "4", &[]);
        assert_eq!(on, without_engine_lines(four), "{name}: four jobs");
        let wrong = [("RDRA_ISH_SYMBOLIC_BFS_BYTES", "1099511627776")];
        let wrong = verify_engine_jobs(&dir, &model, &args, "1", &wrong);
        assert!(
            (wrong.1.lines())
                .any(|l| l.starts_with(&at) && l.contains(" guard=off at=memory_limit ")),
            "{name}: {}",
            wrong.1
        );
        assert_eq!(on, without_engine_lines(wrong), "{name}: past the limit");
        let (off, stderr) = verify_engine(&dir, &model, &args, true);
        assert!(
            stderr.lines().any(|l| l == "result: not decided"),
            "{name}: {stderr}"
        );
        assert_ne!(off, on.0, "{name}");
    }
}

/// Runs `verify` with the proof, z3 from the caller's PATH, no certificate cache and no TLC jar.
fn verify_proving(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env_remove("RDRA_Z3")
        .env_remove("RDRA_TLC_JAR")
        .env("RDRA_ISH_NO_PROOF_CACHE", "1")
        .arg("verify")
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// `verify --format json` on `args`, with the exit code it should end with.
fn verify_proving_json(args: &[&str], code: i32) -> serde_json::Value {
    let out = verify_proving(&[args, &["--format", "json"]].concat());
    assert_eq!(
        out.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// A model whose only rule is a `.lemma()` that reads a raised mark: z3 leaves it unproved
/// (not inductive) and at two instances it is false, but `verify` runs no cone for it.
const LATCH_LEMMA: &str = r#"entity Order "注文" { id: Int @pk  status: Enum(new, paid, done, closed) @default(new) }
usecase Place "注文"
usecase Pay "支払"
usecase Handle "処理"
usecase Final "完了"
event EvA "支払済"
event EvB "処理済"
creates(Place, Order)
transitions(Pay, Order.status, new -> paid)
raises(Pay, EvA)
triggers(EvA, Handle)
creates(Handle, Order)
sets(Handle, Order.status == done)
raises(Handle, EvB)
triggers(EvB, Final)
transitions(Final, Order.status, done -> closed)
forbidden(Order, Order.raised(EvB)).lemma()
"#;

const LATCH_LINE: &str = "\nlemma MultiForbidden_Order_0: not decided (no cone of a selected rule reads everything it reads, and the proof left it unproved)\nnote: run `check` to check it, drop .lemma() to give it a cone of its own, or add the lemma the proof needs to prove it\n";

/// A lemma the proof leaves unproved and no cone of the run holds is decided by nothing in
/// `verify`: its line says `not decided`, and so does the run's result, in text and in JSON;
/// `--deny-undecided` fails the run.
#[test]
fn a_lemma_neither_proved_nor_in_a_cone_is_not_decided() {
    if !tools::tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let tmp = scratch("verify_cli_unchecked_lemma");
    let model = tmp.join("m.rdra");
    std::fs::write(&model, LATCH_LEMMA).unwrap();
    let model = model.to_str().unwrap();
    let out = verify_proving(&["--instance-count", "2", model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}{stderr}");
    assert!(stdout.contains("\ncones: 0 for 1 invariant(s)"), "{stdout}");
    assert!(
        stdout.contains("proof: your lemmas: 0 proved, 1 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(stdout.contains(LATCH_LINE), "{stdout}");
    assert!(!stdout.contains("nothing to check"), "{stdout}");
    assert!(!stdout.contains("result: ok"), "{stdout}");
    assert!(stderr.contains("result: not decided\n"), "{stderr}");
    assert!(
        stderr.contains("warning: 1 lemma no cone checked and the proof left undecided;"),
        "{stderr}"
    );

    let denied = verify_proving(&["--instance-count", "2", "--deny-undecided", model]);
    assert_eq!(denied.status.code(), Some(1));

    let json = verify_proving_json(&["--instance-count", "2", model], 0);
    assert_eq!(json["result"], "not_decided", "{json}");
    assert_eq!(
        json["checks"],
        serde_json::json!([{
            "name": "MultiForbidden_Order_0",
            "kind": "invariant",
            "verdict": "not_decided",
            "cone": null,
            "states": null,
            "proof": "unproved",
            "transferred_from": null,
        }])
    );
    assert_eq!(
        json["proof"]["unchecked_lemmas"],
        serde_json::json!(["MultiForbidden_Order_0"])
    );
    assert_eq!(
        json["undecided"],
        serde_json::json!([LATCH_LINE.lines().nth(1).unwrap()])
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A lemma z3 proves needs no BFS: the run is `ok`.
#[test]
fn a_proved_lemma_without_a_cone_leaves_the_run_ok() {
    if !tools::tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let tmp = scratch("verify_cli_proved_lemma");
    let model = tmp.join("m.rdra");
    std::fs::write(
        &model,
        r#"entity Order "注文" { id: Int @pk  status: Enum(new, paid, closed) @default(new) }
usecase Place "注文"
usecase Pay "支払"
creates(Place, Order)
transitions(Pay, Order.status, new -> paid)
forbidden(Order, Order.status == closed).lemma()
"#,
    )
    .unwrap();
    let model = model.to_str().unwrap();
    let out = verify_proving(&[model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.contains("proof: your lemmas: 1 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(!stdout.contains(": not decided"), "{stdout}");
    assert!(stdout.contains("\nresult: ok\n"), "{stdout}");
    let json = verify_proving_json(&[model], 0);
    assert_eq!(json["result"], "ok", "{json}");
    assert_eq!(json["checks"], serde_json::json!([]));
    assert_eq!(json["proof"]["unchecked_lemmas"], serde_json::json!([]));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A lemma the proof leaves unproved is checked by the cone of another selected rule that
/// reads everything it reads: it takes that cone's verdict, here `not decided` at
/// `--max-states` and `counterexample` without it, and adds no line of its own.
#[test]
fn an_unproved_lemma_another_cone_holds_takes_that_cones_verdict() {
    if !tools::tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let tmp = scratch("verify_cli_lemma_in_a_cone");
    let case = std::fs::read_to_string(
        repo().join("crates/rdra-ish-cli/tests/engine_corpus/z3_lemma.rdra"),
    )
    .unwrap();
    let true_lemma =
        "forbidden(Light, Door, Light.state == off, Door.state == ajar).global().lemma()";
    assert!(case.contains(true_lemma));
    let model = tmp.join("m.rdra");
    std::fs::write(
        &model,
        case.replace(true_lemma, "forbidden(Door, Door.state == ajar).lemma()"),
    )
    .unwrap();
    let model = model.to_str().unwrap();
    let cone = "Cone_MultiForbidden_Light_0 [Forbidden_Door_0, MultiForbidden_Light_0]: ";

    let out = verify_proving(&["--max-states", "2", model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stdout.contains("proof: your lemmas: 0 proved, 1 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "\n{cone}not decided (2 states, stopped at the state cap"
        )),
        "{stdout}"
    );
    assert!(
        !stdout.contains("lemma Forbidden_Door_0: not decided"),
        "{stdout}"
    );
    assert!(!stderr.contains("no cone checked"), "{stderr}");
    let json = verify_proving_json(&["--max-states", "2", model], 0);
    assert_eq!(json["result"], "not_decided", "{json}");
    assert_eq!(json["proof"]["unchecked_lemmas"], serde_json::json!([]));
    // `checks` lists a cone's own rules; a lemma the cone holds is not one of them.
    let lemma =
        (json["checks"].as_array().unwrap().iter()).any(|c| c["name"] == "Forbidden_Door_0");
    assert!(!lemma, "{json}");
    let undecided = json["undecided"].to_string();
    assert!(!undecided.contains("Forbidden_Door_0"), "{json}");

    let out = verify_proving(&[model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains(&format!("\n{cone}counterexample (")),
        "{stdout}"
    );
    assert!(
        !stdout.contains("lemma Forbidden_Door_0: not decided"),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// A lemma nothing in the run decides does not hide a violation found elsewhere: the run is
/// `counterexample`.
#[test]
fn an_unchecked_lemma_beside_a_violated_rule_is_a_counterexample() {
    if !tools::tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let tmp = scratch("verify_cli_unchecked_lemma_violated");
    let model = tmp.join("m.rdra");
    std::fs::write(
        &model,
        format!(
            r#"{LATCH_LEMMA}entity Item "品目" {{ id: Int @pk  state: Enum(fresh, used) @default(fresh) }}
usecase Stock "入荷"
usecase Use "使用"
creates(Stock, Item)
transitions(Use, Item.state, fresh -> used)
forbidden(Item, Item.state == used)
"#
        ),
    )
    .unwrap();
    let model = model.to_str().unwrap();
    let out = verify_proving(&["--instance-count", "2", model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stdout.contains(LATCH_LINE), "{stdout}");
    assert!(stderr.contains("result: counterexample\n"), "{stderr}");
    let json = verify_proving_json(&["--instance-count", "2", model], 1);
    assert_eq!(json["result"], "counterexample", "{json}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The line and note of `MultiForbidden_Order_0` of `LATCH_LEMMA` when the proof did not run.
const LATCH_LINE_NO_PROOF: &str = "\nlemma MultiForbidden_Order_0: not decided (no cone of a selected rule reads everything it reads, and the proof did not run)\nnote: run `check` to check it, drop .lemma() to give it a cone of its own, or let the proof try it (z3 on PATH, without --no-prove)\n";

/// Runs `verify` on `LATCH_LEMMA` at two instances with `args` and no z3 or TLC on PATH, and
/// checks that the lemma, which no cone holds and no proof tried, leaves the run not decided.
fn latch_lemma_without_the_proof(test: &str, args: &[&str]) {
    let tmp = scratch(test);
    let model = tmp.join("m.rdra");
    std::fs::write(&model, LATCH_LEMMA).unwrap();
    let model = model.to_str().unwrap();
    let empty = tmp.join("no-tools");
    std::fs::create_dir_all(&empty).unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(repo())
            .env("PATH", &empty)
            .env_remove("RDRA_Z3")
            .env_remove("RDRA_TLC_JAR")
            .arg("verify")
            .args(args)
            .args(["--instance-count", "2", model])
            .args(extra)
            .output()
            .expect("rdra-ish runs")
    };
    let out = run(&[]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stdout}{stderr}");
    assert!(!stdout.contains("proof:"), "{stdout}");
    assert!(stdout.contains(LATCH_LINE_NO_PROOF), "{stdout}");
    assert!(!stdout.contains("nothing to check"), "{stdout}");
    assert!(stderr.contains("result: not decided\n"), "{stderr}");
    assert!(
        stderr.contains("warning: 1 lemma no cone checked and the proof left undecided;"),
        "{stderr}"
    );
    assert_eq!(run(&["--deny-undecided"]).status.code(), Some(1));

    let out = run(&["--format", "json"]);
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["result"], "not_decided", "{json}");
    assert_eq!(json["proof"], serde_json::Value::Null, "{json}");
    assert_eq!(
        json["checks"],
        serde_json::json!([{
            "name": "MultiForbidden_Order_0",
            "kind": "invariant",
            "verdict": "not_decided",
            "cone": null,
            "states": null,
            "proof": null,
            "transferred_from": null,
        }])
    );
    assert_eq!(
        json["undecided"],
        serde_json::json!([LATCH_LINE_NO_PROOF.lines().nth(1).unwrap()])
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Under `--no-prove` a lemma no cone holds is decided by nothing: not decided.
#[test]
fn a_lemma_no_cone_holds_is_not_decided_under_no_prove() {
    latch_lemma_without_the_proof("verify_cli_unchecked_lemma_no_prove", &["--no-prove"]);
}

/// Without z3 the proof is skipped with a note; a lemma no cone holds is then not decided.
#[test]
fn a_lemma_no_cone_holds_is_not_decided_without_z3() {
    latch_lemma_without_the_proof("verify_cli_unchecked_lemma_no_z3", &[]);
}
