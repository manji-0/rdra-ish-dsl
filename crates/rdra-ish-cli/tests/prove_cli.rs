//! The proof `verify` runs unless `--no-prove`: one line per state rule, proved or unproved
//! with a counterexample to induction, printed before TLC runs, so these tests read it with
//! or without TLC. Most pass `--prove`, which makes a missing z3 an error rather than a
//! note that the proof was skipped.
//!
//! Without `z3` on PATH each test that needs it is skipped with a printed reason;
//! `RDRA_REQUIRE_Z3=1` turns the skip into a failure.

use std::path::Path;
use std::process::{Command, Output};

#[path = "common/root.rs"]
mod root;
use root::repo;

#[path = "common/tools.rs"]
mod tools;
use tools::tool;

/// `verify` with no certificate cache: every proof runs its Houdini rounds. Every `verify` here
/// also holds each proof's encoding to 1,000,000 native moves at one instance
/// (`CHECK_LEMMAS_ENV`), where users' runs stop at 20,000.
fn verify(args: &[&str]) -> Output {
    verify_env(args, &[])
}

/// `verify` with `env` set.
fn verify_env(args: &[&str], env: &[(&str, &str)]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .envs(env.iter().copied())
        .env(rdra_ish_core::lifecycle::prove::CHECK_LEMMAS_ENV, "1")
        .current_dir(repo())
        .env_remove("RDRA_Z3")
        .env("RDRA_ISH_NO_PROOF_CACHE", "1")
        .arg("verify")
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// `verify`, with the proof's certificates kept under `cache` (`XDG_CACHE_HOME`).
fn verify_cached(args: &[&str], cache: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .env(rdra_ish_core::lifecycle::prove::CHECK_LEMMAS_ENV, "1")
        .current_dir(repo())
        .env_remove("RDRA_Z3")
        .env_remove("RDRA_ISH_NO_PROOF_CACHE")
        .env("XDG_CACHE_HOME", cache)
        .arg("verify")
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// What a run printed, and how it exited.
fn printed(out: Output) -> (Option<i32>, Vec<u8>, Vec<u8>) {
    (out.status.code(), out.stdout, out.stderr)
}

/// The proof keeps its certificate under the user's cache directory and offers it to the next
/// run, which re-checks it: the run prints the same, byte for byte, with no cache, a fresh
/// one, its own certificate, a damaged file, and another model's certificate.
/// `RDRA_ISH_NO_PROOF_CACHE` writes none.
#[test]
fn a_cached_certificate_changes_nothing_a_run_prints() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_certificate");
    let proofs = dir.join("rdra-ish").join("proofs");
    let files = || -> Vec<std::path::PathBuf> {
        match std::fs::read_dir(&proofs) {
            Ok(entries) => entries.map(|e| e.unwrap().path()).collect(),
            Err(_) => Vec::new(),
        }
    };
    let mut certificates = Vec::new();
    for name in ["check_met", "check_unmet"] {
        let _ = std::fs::remove_dir_all(&dir);
        let args = ["--prove", &sample(name)];
        let off = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .env(rdra_ish_core::lifecycle::prove::CHECK_LEMMAS_ENV, "1")
            .current_dir(repo())
            .env_remove("RDRA_Z3")
            .env("RDRA_ISH_NO_PROOF_CACHE", "1")
            .env("XDG_CACHE_HOME", &dir)
            .arg("verify")
            .args(args)
            .output()
            .expect("rdra-ish runs");
        assert!(files().is_empty(), "{name}: {:?}", files());
        let expected = printed(off);
        assert_eq!(
            printed(verify_cached(&args, &dir)),
            expected,
            "{name}: fresh"
        );
        let written = files();
        assert_eq!(written.len(), 1, "{name}: {written:?}");
        let file = &written[0];
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.starts_with("rdra-ish proof certificate 1\n"), "{text}");
        assert_eq!(
            printed(verify_cached(&args, &dir)),
            expected,
            "{name}: reused"
        );
        assert_eq!(std::fs::read_to_string(file).unwrap(), text, "{name}");
        // Damaged: a kept index past the candidates, a check line that does not match, or
        // not a certificate at all. Each is refused and written over.
        let damaged = [
            text.replacen("kept", "kept 999999", 1),
            text.replacen("check ", "check 0", 1),
            "\u{0}garbage".to_string(),
        ];
        for damaged in damaged.into_iter().chain(certificates.pop()) {
            std::fs::write(file, &damaged).unwrap();
            assert_eq!(
                printed(verify_cached(&args, &dir)),
                expected,
                "{name}: {damaged}"
            );
            assert_eq!(std::fs::read_to_string(file).unwrap(), text, "{name}");
        }
        certificates.push(text);
    }
}

fn sample(name: &str) -> String {
    format!("samples/formal-verification/{name}.rdra")
}

#[test]
fn a_rule_that_holds_for_any_number_of_rows_is_proved() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &sample("check_met")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("proved: Forbidden_CartLine_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proved: Check_CartLine_qty_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proof: 2 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
}

#[test]
fn a_rule_that_breaks_at_two_rows_is_unproved_with_its_step() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // `check` passes at one instance; Ship and Reship link two Shipments to one Order. At
    // one instance BFS finds no violation, so the proof tries the rule.
    let out = verify(&[
        "--prove",
        "--instance-count",
        "1",
        &sample("one_to_one_shared"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout
        .lines()
        .find(|l| l.starts_with("unproved: Unique_Shipment_Order: not inductive;"))
        .unwrap_or_else(|| panic!("no unproved line\n{stdout}"));
    // The state before holds what `prove::assume` asserts: every kept candidate, which is
    // every proved rule and every kept lemma, not the proved rules alone.
    assert!(
        line.ends_with(
            " breaks it from a state where it, every proved rule, and every kept lemma hold (not necessarily reachable)"
        ),
        "{line}"
    );
    assert!(
        stdout.lines().any(|l| l.starts_with("  Shipment#")),
        "the CTI names its rows\n{stdout}"
    );
}

#[test]
fn a_rule_bfs_refutes_is_not_tried_and_the_others_are() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // At two instances BFS violates the rule, so the proof prints no CTI for it.
    let out = verify(&["--prove", &sample("one_to_one_shared")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nrefuted: Unique_Shipment_Order (BFS counterexample at 2 instances)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nproof: 0 proved, 0 unproved, 0 out of scope, 1 refuted\n"),
        "{stdout}"
    );
    assert!(!stdout.contains("not inductive"), "{stdout}");
    // Forbidden_Order_1 is a real violation and Forbidden_Order_0 is inductive: the one is
    // refuted, the other still proved, and --deny-unproved counts neither.
    let out = verify(&["--prove", "--deny-unproved", &corpus("z3_inductive")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stdout.contains("\nproved: Forbidden_Order_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nrefuted: Forbidden_Order_1 (BFS counterexample at 2 instances)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nproof: 1 proved, 0 unproved, 0 out of scope, 1 refuted\n"),
        "{stdout}"
    );
    assert!(stderr.contains("error[Forbidden_Order_1]"), "{stderr}");
    assert!(!stderr.contains("unproved"), "{stderr}");
}

/// `model` written under the test's temporary directory as `<name>.rdra`.
fn model_file(name: &str, model: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_models");
    std::fs::create_dir_all(&dir).expect("a directory");
    let path = dir.join(format!("{name}.rdra"));
    std::fs::write(&path, model).expect("the model is written");
    path.to_string_lossy().into_owned()
}

/// Claims A2, A6 of docs/theory/claims.md: the rule's cone leaves out Review, the only raiser
/// of the event that triggers Finalize, so it runs Finalize unordered and breaks the rule;
/// Review never runs (no use case enters phase b), so no run of the model does. The
/// counterexample is decided again on the rule's exact cone, which passes: the cone reads `ok`,
/// the proof is not told the rule was refuted, and proves it. Properties on such a cone go to
/// the whole model.
#[test]
fn a_counterexample_that_runs_a_handler_without_its_event_is_no_refutation() {
    let model = model_file(
        "handler_without_event",
        r#"
entity Doc "文書" { id: Int @pk  status: Enum(draft, final) @default(draft)  phase: Enum(a, b, c) @default(a) }
usecase Write "作成"
usecase Review "確認"
usecase Finalize "確定"
event EvReviewed "確認済"
creates(Write, Doc)
transitions(Review, Doc.phase, b -> c)
raises(Review, EvReviewed)
triggers(EvReviewed, Finalize)
transitions(Finalize, Doc.status, draft -> final)
forbidden(Doc, status == final)
"#,
    );
    let out = verify(&["--no-prove", &model]);
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        stdout.contains("Cone_Forbidden_Doc_0 [Forbidden_Doc_0]: ok (3 states)\n  note: Forbidden_Doc_0: the cone's counterexample is a candidate only, since it runs a use case without its event having been raised; on the cone refined with the event's raisers: ok\n"),
        "{stdout}"
    );
    assert!(!stderr.contains("error[Forbidden_Doc_0]"), "{stderr}");
    // A property on such a cone is decided again on the whole model.
    let text = std::fs::read_to_string(&model).expect("the model");
    let properties = model_file(
        "handler_without_event_properties",
        &format!("{text}property NeverFinal \"never final\"\n  always(Doc.status == draft)\nproperty DraftStays \"draft stays\"\n  stable(Doc.status == draft)\n"),
    );
    let out = verify(&["--no-prove", &properties]);
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        stdout.contains("property DraftStays (BFS on its cone): ok\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Cone_NeverFinal [NeverFinal]: not decided (7 states, its counterexample is a candidate: it may run a use case without its event having been raised)\n"),
        "{stdout}"
    );
    assert!(stdout.contains("[NeverFinal]: ok ("), "{stdout}");
    assert!(!stderr.contains("error[NeverFinal]"), "{stderr}");
    assert!(!stderr.contains("error[DraftStays]"), "{stderr}");
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nproved: Forbidden_Doc_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(!stdout.contains("refuted"), "{stdout}");
}

/// Claim A25: the rule's cone does not count Payment slots, and at two instances its counterexample
/// takes four Payments (one per Place and per Retry), which two or three instances do not
/// have. Escalation decides it again on the exact cone, which counts them: no counterexample
/// at 2 instances.
#[test]
fn escalation_reports_no_counterexample_past_the_bound_it_prints() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let model = model_file(
        "escalation_past_the_bound",
        r#"
entity Customer "顧客" { id: Int @pk }
entity Order "注文" { id: Int @pk  status: Enum(pending, retried) @default(pending) }
entity Payment "決済" { id: Int @pk }
usecase Join "入会"
usecase Place "注文"
usecase Retry "再試行"
creates(Join, Customer)
creates(Place, Order)
updates(Place, Customer)
creates(Place, Payment)
creates(Retry, Payment)
updates(Retry, Order)
transitions(Retry, Order.status, pending -> retried)
relate(Order, Customer, N:1)
relate(Payment, Order, N:1)
invariant(Customer).at_most(1, Order.status == retried)
"#,
    );
    let out = verify(&["--prove", "--instance-count", "1", &model]);
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        stdout.contains("escalated: Quantifier_Customer_0: ok at 2 instances"),
        "{stdout}"
    );
    assert!(!stderr.contains("error[Quantifier_Customer_0]"), "{stderr}");
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    // The rule's cone does not count Payment slots either, and its counterexample at one
    // instance creates two Payments (Place, then Retry): the refutation names Payment=2, and
    // Order=1 beside it.
    let model = model_file(
        "refuted_past_the_bound",
        r#"
entity Order "注文" { id: Int @pk  status: Enum(pending, retried) @default(pending) }
entity Payment "決済" { id: Int @pk }
usecase Place "注文"
usecase Retry "再試行"
creates(Place, Order)
creates(Place, Payment)
creates(Retry, Payment)
updates(Retry, Order)
transitions(Retry, Order.status, pending -> retried)
relate(Payment, Order, N:1)
forbidden(Order, status == retried)
"#,
    );
    let out = verify(&["--prove", "--instance-count", "1", &model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(
            "refuted: Forbidden_Order_0 (BFS counterexample at Order=1 Payment=2 instances)"
        ),
        "{stdout}"
    );
}

#[test]
fn an_unreachable_cti_is_ruled_out_by_a_mined_lemma() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // Forbidden_Order_0 alone is not inductive: CancelOrder breaks it from a pending Order
    // with a delivery date, which no run reaches. The reached patterns rule that state out.
    let out = verify(&["--prove", &sample("order")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("proved: Forbidden_Order_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("lemma: every present Order row is one of"),
        "{stdout}"
    );
}

/// A rule no mined lemma proves is proved with a lemma generalized from its CTI (#428): the
/// light off and the door ajar, which no reachable state has. The lemma prints as `.lemma()`
/// text, and that text added to the model is a lemma z3 proves, which proves the rule.
#[test]
fn a_lemma_from_the_cti_proves_the_rule_and_reads_as_model_text() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &corpus("z3_cti_true_rule")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nproved: MultiForbidden_Light_0 "),
        "{stdout}"
    );
    let prefix = "lemma: from the CTI of MultiForbidden_Light_0: ";
    let text = stdout
        .lines()
        .find_map(|l| l.strip_prefix(prefix))
        .and_then(|l| l.split(" (for any number of rows").next())
        .unwrap_or_else(|| panic!("no lemma from the CTI\n{stdout}"));
    assert_eq!(
        text,
        "forbidden(Door, Light, Door.state == ajar, Light.state == off).global().lemma()"
    );
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_cti_lemma");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    let src = include_str!("engine_corpus/z3_cti_true_rule.rdra");
    std::fs::write(&file, format!("{src}\n{text}\n")).unwrap();
    let out = verify(&["--prove", file.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nproved: lemma MultiForbidden_Door_1 "),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nproved: MultiForbidden_Light_0 "),
        "{stdout}"
    );
    assert!(!stdout.contains("from the CTI"), "{stdout}");
}

/// The ∀∃ lemmas join only when a rule stays unproved with the fine ones in: a gate needs one
/// (no key links it to a guard), an order does not (a count of its shipments proves it).
#[test]
fn a_forall_exists_lemma_joins_only_past_the_fine_ones() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &corpus("z3_needs_exists_global")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\nproved: Quantifier_Gate_0"), "{stdout}");
    assert!(
        stdout.contains(
            "\nlemma: while a present Gate row has state == ajar, some present Guard row has state == on (for any number of rows"
        ),
        "{stdout}"
    );
    let out = verify(&["--prove", &corpus("z3_needs_exists")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\nproved: Quantifier_Order_0"), "{stdout}");
    assert!(
        stdout.contains("\nlemma: a present Order row with status == ready has at least 1"),
        "{stdout}"
    );
    assert!(!stdout.contains("\nlemma: while "), "{stdout}");
}

/// `verify` with no z3 on PATH, and `RDRA_Z3` only as `env` sets it.
fn verify_without_z3(args: &[&str], env: &[(&str, &str)]) -> Output {
    let empty = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_no_tools");
    std::fs::create_dir_all(&empty).unwrap();
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env("PATH", &empty)
        .env_remove("RDRA_Z3")
        .env("RDRA_ISH_NO_PROOF_CACHE", "1")
        .envs(env.iter().copied())
        .arg("verify")
        .args(args)
        .output()
        .expect("rdra-ish runs")
}

/// The proof runs by default: a run with no flag prints what `--prove` prints, byte for byte.
#[test]
fn the_proof_runs_by_default() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let default = printed(verify(&[&sample("check_met")]));
    let stdout = String::from_utf8_lossy(&default.1).into_owned();
    assert!(
        stdout.contains("\nproved: Forbidden_CartLine_0 (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("; 2 of 2 rules proved for any number of rows"),
        "{stdout}"
    );
    assert_eq!(default, printed(verify(&["--prove", &sample("check_met")])));
}

/// `--no-prove` starts no z3: a z3 first on PATH that records each call is never called, and
/// the run prints no proof line and no note.
#[cfg(unix)]
#[test]
fn no_prove_starts_no_z3() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_no_prove");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let called = dir.join("called");
    let z3 = dir.join("z3");
    std::fs::write(
        &z3,
        format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 3\n", called.display()),
    )
    .unwrap();
    std::fs::set_permissions(&z3, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .env("PATH", &dir)
        .env_remove("RDRA_Z3")
        .args(["verify", "--no-prove", &sample("check_met")])
        .output()
        .expect("rdra-ish runs");
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert_eq!(out.status.code(), Some(0), "{stdout}{stderr}");
    assert!(
        !called.exists(),
        "z3 ran: {:?}",
        std::fs::read_to_string(&called)
    );
    assert!(!stdout.contains("proved"), "{stdout}");
    assert!(!stderr.contains("note:"), "{stderr}");
    assert!(
        stdout.ends_with("OK: no errors within 2 instances per entity, Int 0..5\n"),
        "{stdout}"
    );
}

/// Without z3 a run that did not ask for the proof skips it with one `note:` on stderr, and
/// is otherwise the `--no-prove` run: the same exit code, the same stdout, the same stderr
/// past the note. A `--z3` or `RDRA_Z3` that names no file is no z3 either.
#[test]
fn a_missing_z3_skips_the_proof_with_a_note() {
    let skip = "the proof was skipped (install z3, or pass --no-prove to run without it)\n";
    for (args, env, note) in [
        (
            &[][..],
            &[][..],
            format!("note: z3 not found on PATH: {skip}"),
        ),
        (
            &[][..],
            &[("RDRA_Z3", "/nonexistent/z3")][..],
            format!("note: z3 not found at /nonexistent/z3 (from --z3 or RDRA_Z3): {skip}"),
        ),
        (
            &["--z3", "/nonexistent/z3"][..],
            &[][..],
            format!("note: z3 not found at /nonexistent/z3 (from --z3 or RDRA_Z3): {skip}"),
        ),
    ] {
        // check_unmet fails: the note leaves its exit code and its errors as they are.
        let model = sample("check_unmet");
        let run = verify_without_z3(&[args, &[model.as_str()][..]].concat(), env);
        let off = verify_without_z3(&["--no-prove", &model], &[]);
        let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
        assert_eq!(
            stderr.matches(&note).count(),
            1,
            "{args:?} {env:?}: {stderr}"
        );
        assert_eq!(
            stderr.replacen(&note, "", 1),
            String::from_utf8_lossy(&off.stderr),
            "{args:?} {env:?}"
        );
        assert_eq!(run.stdout, off.stdout, "{args:?} {env:?}");
        assert_eq!(run.status.code(), Some(1), "{args:?} {env:?}: {stderr}");
    }
}

/// A run that asks for the proof, with `--prove` or `--deny-unproved`, fails without z3: the
/// error names where it looked, and no note says the proof was skipped.
#[test]
fn a_missing_z3_fails_a_run_that_asks_for_the_proof() {
    for flag in ["--prove", "--deny-unproved"] {
        for (env, error) in [
            (
                &[][..],
                "z3 not found on PATH (--prove and --deny-unproved need it)\n",
            ),
            (
                &[("RDRA_Z3", "/nonexistent/z3")][..],
                "z3 not found at /nonexistent/z3 (from --z3 or RDRA_Z3)",
            ),
        ] {
            let out = verify_without_z3(&[flag, &sample("check_met")], env);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(1), "{flag} {env:?}: {stderr}");
            assert!(stderr.contains(error), "{flag} {env:?}: {stderr}");
            assert!(!stderr.contains("note: z3"), "{flag} {env:?}: {stderr}");
        }
    }
}

/// A z3 whose `--version` line names a version the resource limits were not measured on
/// prints one `note:` on stderr; the proof, stdout past the version in its header, and the
/// exit code are the same. A verified version prints none; a proof that then fails prints it
/// too. The version comes from a script
/// in front of the z3 on PATH, so the test does not depend on which z3 that is.
#[cfg(unix)]
#[test]
fn an_unverified_z3_version_is_a_note() {
    use std::os::unix::fs::PermissionsExt;
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let z3 = tools::on_path("z3").expect("z3 on PATH");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_z3_version");
    std::fs::create_dir_all(&dir).unwrap();
    // `solve` runs for every call but `--version`.
    let run = |version: &str, solve: &str| {
        let script = dir.join(format!("z3-{version}-{}", solve.len()));
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'Z3 version {version} - 64 bit'; else {solve}; fi\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = script.to_string_lossy().into_owned();
        let out = verify(&["--prove", "--z3", &script, &sample("check_unmet")]);
        let stdout = String::from_utf8_lossy(&out.stdout).replace(version, "<version>");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.code(), stdout, stderr)
    };
    let real = format!("exec '{}' \"$@\"", z3.display());
    let (verified_code, verified_out, verified_err) = run("5.4.1", &real);
    let (code, out, err) = run("5.9.1", &real);
    assert!(
        out.contains("proof (Z3 version <version> - 64 bit): "),
        "{out}"
    );
    assert_eq!((code, &out), (verified_code, &verified_out));
    assert!(!verified_err.contains("note: z3"), "{verified_err}");
    let note = "note: z3 5.9.1 is not a version the proof's resource limits were measured on (5.4.1, 5.1.0); a check may give up, or settle, where it would not on those\n";
    assert_eq!(err.matches(note).count(), 1, "{err}");
    assert_eq!(err.replacen(note, "", 1), verified_err);
    // A z3 that cannot solve: the note still prints, beside the error.
    let (code, _, err) = run("5.9.1", "exit 3");
    assert_eq!(code, Some(1), "{err}");
    assert_eq!(err.matches(note).count(), 1, "{err}");
    assert!(err.contains("z3"), "{err}");
}

/// A z3 that dies hides nothing BFS found: the violation prints with its trace, then the
/// error, and the run is a tool error.
#[cfg(unix)]
#[test]
fn a_z3_that_dies_leaves_the_violation_printed() {
    use std::os::unix::fs::PermissionsExt;
    let z3 = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_dead_z3");
    std::fs::write(&z3, "#!/bin/sh\necho 'Z3 version 5.1.0 - 64 bit'\n").unwrap();
    std::fs::set_permissions(&z3, std::fs::Permissions::from_mode(0o755)).unwrap();
    let z3 = z3.to_string_lossy();
    let model = sample("unique_double_booking");

    let found = verify(&["--no-prove", &model]);
    let found = String::from_utf8_lossy(&found.stderr);
    let (violation, _) = found
        .split_once("result: counterexample")
        .expect("a violation");
    assert!(
        violation.contains("error[Unique_Booking_room_id_slot]"),
        "{found}"
    );

    let out = verify(&["--z3", &z3, &model]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    let after = stderr
        .strip_prefix(violation)
        .expect("the same findings first");
    assert!(after.starts_with("result: tool_error\n"), "{stderr}");
    assert!(after.contains("z3 failed: "), "{stderr}");
}

/// `--no-prove` with a flag of the proof is a usage error.
#[test]
fn no_prove_conflicts_with_the_proofs_flags() {
    for flags in [
        &["--prove"][..],
        &["--deny-unproved"][..],
        &["--z3", "/nonexistent/z3"][..],
    ] {
        let out = verify(&[flags, &["--no-prove", &sample("check_met")][..]].concat());
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {stderr}");
        assert!(
            stderr.contains("cannot be used with '--no-prove'"),
            "{flags:?}: {stderr}"
        );
    }
}

/// A proof covers every bound at which the model builds (z3.md, Definition 3), and each line
/// that says so names them: any number of rows, and every `--int-range-max` from 1,
/// since a run holds the constants past it too, to 255, or 254 with a nullable Int column, past which
/// the column has more values than a state holds. The run's own range, 5, is one of them.
#[test]
fn a_proved_line_names_the_bounds_the_proof_covers() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_claim");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (column, top) in [("n: Int @null", 254), ("n: Int @default(0)", 255)] {
        let file = dir.join(format!("m{top}.rdra"));
        std::fs::write(
            &file,
            format!(
                r#"entity Item "商品" {{ id: Int @pk  {column} }}
usecase Add "追加"
usecase Set "設定"
creates(Add, Item)
updates(Set, Item)
sets(Set, Item.n == 3)
forbidden(Item, n == 4)
"#
            ),
        )
        .unwrap();
        let out = verify(&["--prove", file.to_str().unwrap()]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let claim = format!(
            "for any number of rows and every --int-range-max from 1 to {top}, in the whole model"
        );
        assert!(
            stdout.contains(&format!("proved: Forbidden_Item_0 ({claim})\n")),
            "{column}: {stdout}"
        );
        assert!(
            stdout.contains(&format!(": 1 state rules, {claim}\n")),
            "{column}: {stdout}"
        );
        assert!(
            stdout.contains(&format!("; 1 of 1 rules proved {claim}\n")),
            "{column}: {stdout}"
        );
        assert!(!stdout.contains("any Int value"), "{column}: {stdout}");
    }
}

#[test]
fn the_ok_line_says_how_many_rules_were_proved() {
    if !tool("z3", "RDRA_REQUIRE_Z3") || !tool("tlc", "RDRA_REQUIRE_TLC") {
        return;
    }
    let out = verify(&["--prove", "--deny-unproved", &sample("check_met")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.contains("; 2 of 2 rules proved for any number of rows"),
        "{stdout}"
    );
}

#[test]
fn deny_unproved_fails_a_run_that_bfs_passes() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // BFS passes the rule at 2 instances and again at 3 and 4, and the proof leaves it
    // unproved (it fails only at a number past the Int range that no line names), so only the proof fails the run. The
    // proof runs by default, so `--deny-unproved` needs no `--prove`.
    let out = verify(&["--deny-unproved", &corpus("z3_product_past_the_range")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stdout.contains("escalated: Forbidden_Item_0: ok at 3 instances, ok at 4 instances"),
        "{stdout}"
    );
    assert!(
        stderr.contains("1 of 1 rules unproved for any number of rows"),
        "{stderr}"
    );
}

/// A scope flag drops use cases from the system the prover encodes, so a proof under one is
/// a proof about the smaller system: here `Open` breaks the rule, and without it the rule
/// holds. Every line that says something is proved says the scope too, as the `OK:` line
/// does; a whole run prints none of it.
#[test]
fn a_proof_under_a_scope_says_so_on_every_proved_line() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_scope");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        r#"entity Door "扉" { id: Int @pk  state: Enum(closed, open) @default(closed) }
usecase Fit "扉設置"
usecase Open "開ける"
creates(Fit, Door)
transitions(Open, Door.state, closed -> open)
forbidden(Door, state == open)
"#,
    )
    .unwrap();
    let file = file.to_str().unwrap();
    for flags in [
        &["--without-usecase", "Open"][..],
        &["--entity", "Door"][..],
    ] {
        let mut args = vec!["--prove"];
        args.extend_from_slice(flags);
        args.push(file);
        let out = verify(&args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let claims: Vec<&str> = stdout
            .lines()
            .filter(|l| {
                l.starts_with("proved: ") || l.starts_with("lemma: ") || l.starts_with("proof")
            })
            .collect();
        assert!(!claims.is_empty(), "{flags:?}: {stdout}");
        let claim = format!(
            "for any number of rows, in the selected scope: {}",
            flags.join(" ")
        );
        for line in &claims {
            let scoped = line.ends_with(&format!(" ({claim})"))
                || line.contains(" proved in the selected scope,")
                || line.ends_with(&format!(", {claim}"));
            assert!(scoped, "{flags:?}: {line}\n{stdout}");
        }
        if let Some(ok) = stdout.lines().find(|l| l.starts_with("OK:")) {
            assert!(
                ok.ends_with(&format!(" rules proved {claim}")),
                "{flags:?}: {ok}"
            );
        }
    }
    let out = verify(&["--prove", "--without-usecase", "Open", file]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    assert!(
        stdout.contains(
            "proved: Forbidden_Door_0 (for any number of rows, in the selected scope: --without-usecase Open)\n"
        ),
        "{stdout}"
    );

    let out = verify(&["--prove", file]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("selected scope"), "{stdout}");
    assert!(stdout.contains("refuted: Forbidden_Door_0"), "{stdout}");
}

/// A scope that leaves out the one raiser of a tracked event leaves the event unraised: the
/// handler never runs, as in the model with that use case never running (D24), so the rule
/// the handler would break holds there, natively and by proof. Each flag that leaves Exec out
/// says so; `--buc BucMain` keeps only Req and Handle.
#[test]
fn a_scope_that_leaves_out_a_raiser_does_not_free_its_event() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_left_out_raiser");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        r#"actor Clerk "c"
actor Boss "b"
entity Order "o" {
  id: Int @pk
  status: Enum(requested, executed) @default(requested)
  done: Enum(no, yes) @default(no)
}
buc BucMain "m"
buc BucExec "x"
usecase Req "r"
usecase Exec "e"
usecase Handle "h"
event Ev "ev"
contains(BucMain, Req)
contains(BucMain, Handle)
contains(BucExec, Exec)
performs(Clerk, BucMain)
performs(Boss, BucExec)
creates(Req, Order)
transitions(Exec, Order.status, requested -> executed)
raises(Exec, Ev)
triggers(Ev, Handle)
transitions(Handle, Order.done, no -> yes)
forbidden(Order, status == requested, done == yes)
"#,
    )
    .unwrap();
    let file = file.to_str().unwrap();
    let z3 = tool("z3", "RDRA_REQUIRE_Z3");
    for flags in [
        &["--without-usecase", "Exec"][..],
        &["--without-buc", "BucExec"][..],
        &["--actor", "Clerk"][..],
        &["--buc", "BucMain"][..],
    ] {
        let mut args = vec![if z3 { "--prove" } else { "--no-prove" }];
        args.extend_from_slice(flags);
        args.push(file);
        let out = verify(&args);
        let stdout = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            stdout.contains("Cone_Forbidden_Order_0 [Forbidden_Order_0]: ok"),
            "{flags:?}: {stdout}"
        );
        assert!(
            !stdout.contains("error[Forbidden_Order_0]"),
            "{flags:?}: {stdout}"
        );
        if flags[0] != "--buc" {
            assert!(
                stdout.contains("warning[Runs_Handle]: use case Handle can never run"),
                "{flags:?}: {stdout}"
            );
        }
        if z3 {
            let claim = format!(
                "proved: Forbidden_Order_0 (for any number of rows, in the selected scope: {})\n",
                flags.join(" ")
            );
            assert!(stdout.contains(&claim), "{flags:?}: {stdout}");
        }
    }
}

/// Under `--entity`, a build error the scope defers is in the system the prover encodes, so
/// it must change nothing a proved rule depends on (claim B2). Approve's guard reads a derived
/// column the build cannot evaluate (it is worked out from a key) and is built as `false`; Approve raises the event that
/// starts ShipIt, which ships the shipment the rule forbids. The rule's plain cone runs ShipIt
/// without the mark and reads no Audit var, so the error is deferred. Were the deferred error
/// ignored, the run would print `proved:` for the rule, which the same model with a guard
/// Approve can meet, `Audit.count == 0`, refutes. The deferred error blocks the run.
#[test]
fn a_deferred_error_never_reaches_a_proved_rule() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_deferred");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let model = r#"entity Order "注文" { id: Int @pk  status: Enum(pending, closed) @default(pending) }
entity Shipment "出荷" { id: Int @pk  status: Enum(waiting, shipped) @default(waiting) }
entity Audit "監査記録" { id: Int @pk  shipment_id: Int  count: Int @default("0")  score: Int @derived(shipment_id * 2) }
relate(Shipment, Order, N:1)
relate(Audit, Shipment, N:1).key(shipment_id)
usecase Place "注文確定"
usecase Prepare "出荷準備"
usecase Record "監査記録"
usecase Approve "承認"
usecase ShipIt "出荷"
event EvApproved "承認済"
creates(Place, Order)
creates(Prepare, Shipment)
creates(Record, Audit)
sets(Approve, Audit.count == 1)
condition ZeroScore "点数がゼロ"
holds(ZeroScore, Audit.score == 0)
applies_to(ZeroScore, Approve)
raises(Approve, EvApproved)
triggers(EvApproved, ShipIt)
transitions(ShipIt, Shipment.status, waiting -> shipped)
forbidden(Order, Shipment, Order.status == pending, Shipment.status == shipped).along(Order, Shipment)
"#;
    let broken = dir.join("broken.rdra");
    std::fs::write(&broken, model).unwrap();
    let fixed = dir.join("fixed.rdra");
    std::fs::write(
        &fixed,
        model.replace("Audit.score == 0", "Audit.count == 0"),
    )
    .unwrap();

    let out = verify(&["--prove", "--entity", "Order", fixed.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("refuted: MultiForbidden_Order_0"),
        "{stdout}"
    );

    let out = verify(&["--prove", "--entity", "Order", broken.to_str().unwrap()]);
    let (stdout, stderr) = (
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert!(
        stderr.contains("error[DerivedColumnRead_Audit_score]"),
        "{stderr}"
    );
    assert!(!stdout.contains("proved:"), "{stdout}");
    assert!(!stderr.contains("deferred"), "{stderr}");
}

/// An Int literal past what a calculated column can be in an entity `--entity` leaves out is deferred, and the
/// action that holds it loses the effect at the run's bound. The printed range then holds only
/// the bounds that defer the same errors: `k` holds up to 65 for the literal 64, so `k - 3` is 64
/// from the bound 67 on.
/// A bound that defers less is another system, not a fault of the proof.
#[test]
fn the_int_range_holds_only_bounds_that_defer_the_same_errors() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_deferred_literal");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let model = dir.join("entity_literal.rdra");
    std::fs::write(
        &model,
        r#"entity Door "扉" { id: Int @pk  n: Int @default(0) }
entity Box "箱" { id: Int @pk  k: Int @default(0)  area: Int @derived(k - 3) }
usecase Fit "扉設置"
usecase Bump "数える"
usecase Pack "箱作成"
usecase Big "大きく"
creates(Fit, Door)
updates(Bump, Door)
sets(Bump, Door.n == 1)
creates(Pack, Box)
updates(Big, Box)
sets(Big, Box.k == 1)
forbidden(Door, n > 1)
forbidden(Box, area > 64)
"#,
    )
    .unwrap();
    let model = model.to_str().unwrap();
    for (flags, range) in [
        (&[][..], "every --int-range-max from 1 to 66"),
        (
            &["--int-range-max", "70"][..],
            "every --int-range-max from 67 to 255",
        ),
    ] {
        let mut args = vec!["--entity", "Door"];
        args.extend_from_slice(flags);
        args.push(model);
        let out = verify(&args);
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let all = format!("{flags:?}\n{stdout}{stderr}");
        for bad in ["shadow:", "fault:", "tool_error", "tool error", "panicked"] {
            assert!(!all.contains(bad), "{bad}: {all}");
        }
        assert!(all.contains("proved: Forbidden_Door_0"), "{all}");
        assert!(all.contains(range), "{all}");
    }
}

/// A proof holds for any Int value, so no guard of a step may read the run's Int range. A
/// `present` write guarded by `.when(C)` lists the values it may write, up to the greatest the run
/// holds, and the guard that pins the write to `C` named each of them: z3 then read the write as
/// capped there, and proved a rule that `Fill` breaks with a 7 (14 = 7 * 2, and a run holds 0..5 and
/// 13..15).
/// The same write without `.when` was unproved, as both are now.
#[test]
fn a_guarded_present_write_reaches_past_the_int_range() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_guarded_present");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, when) in [("guarded", ".when(IsOpen)"), ("unguarded", "")] {
        let file = dir.join(format!("{name}.rdra"));
        std::fs::write(
            &file,
            format!(
                r#"entity Item "i" {{ id: Int @pk  open: Bool @default(true)  n: Int @null  m: Int @default(2)  area: Int @null @derived(n * m) }}
usecase Add "a"
usecase Fill "f"
creates(Add, Item)
updates(Fill, Item)
condition IsOpen "o"
holds(IsOpen, Item.open == true)
sets(Fill, Item.n == present){when}
forbidden(Item, area == 14)
"#
            ),
        )
        .unwrap();
        let out = verify(&[
            "--prove",
            "--int-range-max",
            "5",
            "--instance-count",
            "1",
            file.to_str().unwrap(),
        ]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("unproved: Forbidden_Item_0: not inductive; Fill(Item#1) breaks it"),
            "{name}: {stdout}"
        );
    }
}

#[test]
fn a_lemma_the_model_marks_is_reported_apart_from_the_rules() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_lemma");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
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
    let out = verify(&["--prove", file.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("1 state rules and 1 of your lemmas,"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proved: lemma 「no shipment yet」: Quantifier_Order_0 [not enforced by the SQL schema: related rows] (for any number of rows"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proof: 1 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proof: your lemmas: 1 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
}

#[test]
fn a_rule_that_holds_only_under_the_int_bound_is_unproved() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // A run holds 0..5 and 13..15, and none of them times 2 is 14, so `check` passes; Adjust may
    // write a 7.
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_int_top");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        r#"entity Item "商品" {
  id: Int @pk
  qty: Int @null
  price: Int @default(2)
  total: Int @null @derived(qty * price)
}

usecase CreateItem "登録"
usecase Adjust "調整"

creates(CreateItem, Item)
updates(Adjust, Item)
sets(Adjust, Item.qty == present)
forbidden(Item, total == 14)
"#,
    )
    .unwrap();
    let out = verify(&["--prove", file.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("unproved: Forbidden_Item_0: not inductive; Adjust(Item#1) breaks it"),
        "{stdout}"
    );
    // The value z3 picks depends on its version; it is some number above 5.
    let qty = stdout
        .lines()
        .find_map(|l| {
            l.strip_prefix("  Item#1 (present) ")?
                .split_once("-> qty=")
                .map(|(_, v)| v)
        })
        .unwrap_or_else(|| panic!("no CTI line that writes qty\n{stdout}"));
    assert!(qty.trim().parse::<i64>().is_ok_and(|n| n > 5), "{qty}");
}

#[test]
fn a_rule_the_sql_schema_leaves_to_the_application_says_so() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // A forbidden over two entities has no CHECK; a 1:1 key is a UNIQUE constraint.
    let out = verify(&["--prove", &sample("cross_order_payment")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(
            "proved: MultiForbidden_Order_0 [not enforced by the SQL schema: several entities] (for any number of rows"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "proof: the SQL schema leaves 1 rules to the application: 1 proved, 0 unproved, 0 out of scope\n"
        ),
        "{stdout}"
    );
    let out = verify(&["--prove", &sample("one_to_one_shared")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("not enforced by the SQL schema"),
        "{stdout}"
    );
}

#[test]
fn a_cti_shows_the_run_mark_its_step_reads() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // Pay runs in two steps; step 1 reads and sets the Payment's run mark, which no view
    // column shows. The CTI prints it before the step as well as after. BFS reaches the
    // violation within 31 states, which would leave the rule untried, so a cap stops it first.
    let out = verify(&[
        "--prove",
        "--max-states",
        "3",
        &sample("cross_order_payment_split"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("  Payment#") && l.contains("_run_Pay=none -> ")),
        "{stdout}"
    );
}

/// A false `.lemma()` never helps a proof. The engine-corpus case `z3_lemma` with its lemma
/// swapped for a false one: no Door is ever ajar, which `Crack` breaks. A lemma gets no cone of
/// its own, but this one reads only `Door.state`, which the rule's cone holds, so BFS checks it
/// there and its counterexample fails the run, as `check` fails a false lemma. Where BFS does
/// not reach it (a state cap of 2), Houdini drops it: it prints `unproved`, counts among
/// the user's lemmas, not the rules, and the rule is proved without it.
#[test]
fn a_false_lemma_is_refuted_where_bfs_reaches_it_and_dropped_where_not() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_false_lemma");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let case = std::fs::read_to_string(repo().join(corpus("z3_lemma"))).unwrap();
    let true_lemma =
        "forbidden(Light, Door, Light.state == off, Door.state == ajar).global().lemma()";
    assert!(case.contains(true_lemma));
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
        case.replace(true_lemma, "forbidden(Door, Door.state == ajar).lemma()"),
    )
    .unwrap();
    let file = file.to_str().unwrap();

    let out = verify(&["--prove", file]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains("refuted: lemma Forbidden_Door_0 (BFS counterexample at 2 instances)\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proof: your lemmas: 0 proved, 0 unproved, 0 out of scope, 1 refuted\n"),
        "{stdout}"
    );

    let out = verify(&["--prove", "--max-states", "2", file]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("unproved: lemma Forbidden_Door_0: not inductive; Crack(Door#1) breaks it"),
        "{stdout}"
    );
    assert!(
        stdout.contains("proved: MultiForbidden_Light_0 "),
        "{stdout}"
    );
    assert!(
        stdout.contains("proof: your lemmas: 0 proved, 1 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("; 1 of 1 rules proved for any number of rows"),
        "{stdout}"
    );
}

#[test]
fn verify_runs_no_tlc_cone_for_a_lemma() {
    if !tool("tlc", "RDRA_REQUIRE_TLC") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_lemma_cone");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    std::fs::write(
        &file,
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
    let out_dir = dir.join("specs");
    let out = verify(&[
        "--no-prove",
        file.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    let cones = std::fs::read_to_string(out_dir.join("cones.txt")).unwrap();
    assert!(cones.contains("Unique_Shipment_Order"), "{cones}");
    assert!(!cones.contains("Cone_Quantifier_Order_0"), "{cones}");
}

fn corpus(name: &str) -> String {
    format!("crates/rdra-ish-cli/tests/engine_corpus/{name}.rdra")
}

/// insurance-claim-ops without its `.lemma()` (#428, case 1): the fact its lemma states reads
/// one Claim column and two ClaimCase columns (a liability case before negotiation has no
/// completed claim), which a mined lemma over one child column and two parent columns states,
/// so every rule is proved with no lemma of the user's.
#[test]
fn insurance_claim_ops_is_proved_without_its_lemma() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_insurance_no_lemma");
    let _ = std::fs::remove_dir_all(&dir);
    let sample = repo().join("samples/insurance-claim-ops");
    for sub in ["buc", "shared"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
        for entry in std::fs::read_dir(sample.join(sub)).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap();
            if path.extension().is_some_and(|e| e == "rdra") && name != "lemmas.rdra" {
                std::fs::copy(&path, dir.join(sub).join(name)).unwrap();
            }
        }
    }
    let out = verify(&["--prove", dir.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("your lemmas"), "{stdout}");
    assert!(
        stdout.contains("\nproof: 22 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "\nlemma: a present Claim row and the present ClaimCase its Claim._owner_ClaimCase names are one of "
        ) && stdout.contains(" reached pairs of (completed_on) and (coverage, status)"),
        "{stdout}"
    );
}

/// The run line of the safety cone `module`.
fn cone_line<'a>(stdout: &'a str, module: &str) -> &'a str {
    stdout
        .lines()
        .find(|l| l.starts_with(&format!("{module} [")))
        .unwrap_or_else(|| panic!("no {module} line\n{stdout}"))
}

const BY_PROOF: &str = " states, BFS stopped, as it cannot finish the cone, decided by proof: z3 proved every check for any number of rows)";

/// `verify` where explicit BFS finishes no run past 3 states, so a low `--work` leaves a cone
/// neither engine can finish.
fn verify_stopped(args: &[&str]) -> Output {
    verify_env(
        args,
        &[
            ("RDRA_ISH_SYMBOLIC_BFS_CAP", "3"),
            ("RDRA_ISH_SYMBOLIC_COST_CAP", "3"),
        ],
    )
}

/// Whether `line` says its cone is not decided.
fn not_decided(line: &str) -> bool {
    line.contains("]: not decided (")
}

#[test]
fn a_proof_decides_a_cone_bfs_cannot_finish() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // At four instances the cone has tens of states, which the engine and BFS both leave. z3
    // proves both of its rules for any number of rows, so they hold at the run's bounds too,
    // and the run leaves neither open.
    let args = ["--instance-count", "4", "--work", "100"];
    let out = verify_stopped(&[&args[..], &["--prove", &sample("check_met")]].concat());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    let line = cone_line(&stdout, "Cone_Forbidden_CartLine_0");
    assert!(
        line.starts_with(
            "Cone_Forbidden_CartLine_0 [Forbidden_CartLine_0, Check_CartLine_qty_0]: ok ("
        ) && line.ends_with(BY_PROOF),
        "{stdout}"
    );
    assert!(
        stdout.contains("\nOK: no errors within 4 instances per entity"),
        "{stdout}"
    );
    // Without the proof the same cone is not decided.
    let out = verify_stopped(&[&args[..], &["--no-prove", &sample("check_met")]].concat());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        not_decided(cone_line(&stdout, "Cone_Forbidden_CartLine_0")),
        "{stdout}"
    );
}

#[test]
fn a_cone_bfs_cannot_finish_is_decided_only_when_every_rule_in_it_is_proved() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // One true rule. Alone it is not inductive and stays unproved (its proof needs a run
    // mark no mined lemma reads), so its cone, which BFS leaves, stays not
    // decided. In z3_lemma a `.lemma()` makes the rule there inductive, z3 proves both checks
    // of the cone, and that decides it.
    let out = verify_stopped(&["--work", "200", "--prove", &corpus("z3_needs_run_mark")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nunproved: MultiForbidden_Light_0 "),
        "{stdout}"
    );
    assert!(
        not_decided(cone_line(&stdout, "Cone_MultiForbidden_Light_0")),
        "{stdout}"
    );
    let out = verify_stopped(&["--work", "200", "--prove", &corpus("z3_lemma")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = cone_line(&stdout, "Cone_MultiForbidden_Light_0");
    assert!(
        line.starts_with(
            "Cone_MultiForbidden_Light_0 [MultiForbidden_Light_0, MultiForbidden_Light_1]: ok ("
        ) && line.ends_with(BY_PROOF),
        "{stdout}"
    );
}

#[test]
fn a_proof_leaves_an_after_assert_and_a_state_cap_undecided() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    // z3 proves both rules of the cone, but the cone also checks an after-assert, which the
    // proof does not state.
    let out = verify_stopped(&["--work", "200", "--prove", &sample("order")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nproof: 2 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        not_decided(cone_line(&stdout, "Cone_Forbidden_Order_0")),
        "{stdout}"
    );
    // check_met's cone holds only proved rules, but a state cap stops it, which the user chose.
    let out = verify(&["--max-states", "3", "--prove", &sample("check_met")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\nproof: 2 proved, 0 unproved, 0 out of scope\n"),
        "{stdout}"
    );
    assert!(
        not_decided(cone_line(&stdout, "Cone_Forbidden_CartLine_0")),
        "{stdout}"
    );
}

/// The `escalated:` line of `rule`.
fn escalated_line<'a>(stdout: &'a str, rule: &str) -> &'a str {
    stdout
        .lines()
        .find(|l| l.starts_with(&format!("escalated: {rule}: ")))
        .unwrap_or_else(|| panic!("no escalated line for {rule}\n{stdout}"))
}

/// A rule z3 leaves unproved and BFS passes at the run's 2 instances is checked again on its
/// own cone at 3: the counterexample found there is an error, printed with its trace and the
/// instances it needed, and fails the run.
#[test]
fn a_counterexample_past_the_bound_of_an_unproved_rule_is_an_error() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &corpus("z3_two_ok_three_fails")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert_eq!(
        escalated_line(&stdout, "Forbidden_Order_0"),
        "escalated: Forbidden_Order_0: counterexample at 3 instances (BFS on its cone; ok at 2)"
    );
    let block = stderr
        .split("error[")
        .find(|b| b.starts_with("Forbidden_Order_0]"))
        .unwrap_or_else(|| panic!("no error for Forbidden_Order_0\n{stderr}"));
    assert!(block.contains(", at 3 instances):"), "{block}");
    assert!(
        stderr.contains("invariant or after-assert violation(s) at more instances than the run's"),
        "{stderr}"
    );
    // The cone line still says what BFS found at the run's bounds.
    assert!(
        stdout.contains("Cone_Forbidden_Order_0 [Forbidden_Order_0]: ok ("),
        "{stdout}"
    );
    // Without the proof nothing is escalated.
    let out = verify(&["--no-prove", &corpus("z3_two_ok_three_fails")]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("escalated:"));
}

/// The escalation goes on to 4 instances when 3 passes, and stops there.
#[test]
fn an_unproved_rule_that_passes_at_3_is_checked_at_4() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&["--prove", &corpus("safety_at_most_bound")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        escalated_line(&stdout, "Quantifier_Member_0"),
        "escalated: Quantifier_Member_0: ok at 3 instances, counterexample at 4 instances (BFS on its cone; ok at 2)",
        "{stdout}"
    );
    let out = verify(&["--prove", &corpus("z3_product_past_the_range")]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        escalated_line(&stdout, "Forbidden_Item_0"),
        "escalated: Forbidden_Item_0: ok at 3 instances, ok at 4 instances (BFS on its cone; ok at 2)",
        "{stdout}"
    );
    assert!(
        !stderr.contains("more instances than the run's"),
        "{stderr}"
    );
}

/// Claim A25: under `--instances E=k` the cone's entities have different counts, and the escalation
/// names each one's rather than the largest: at two instances with one Member, the rule needs
/// four Loans of one member, which the second step up has with three Members, not four. A
/// refutation at the run's bounds names each count too.
#[test]
fn escalation_names_each_entitys_instances_under_per_entity_bounds() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&[
        "--prove",
        "--instance-count",
        "2",
        "--instances",
        "Member=1",
        &corpus("safety_at_most_bound"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        escalated_line(&stdout, "Quantifier_Member_0"),
        "escalated: Quantifier_Member_0: ok at Loan=3 Member=2 instances, counterexample at Loan=4 Member=3 instances (BFS on its cone; ok at Loan=2 Member=1)",
        "{stdout}"
    );
    assert!(
        stderr.contains("counterexample (5 steps, at Loan=4 Member=3 instances):"),
        "{stderr}"
    );
    // The rule BFS refutes at the run's bounds names each count the same way.
    let out = verify(&[
        "--prove",
        "--instance-count",
        "4",
        "--instances",
        "Member=3",
        &corpus("safety_at_most_bound"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(
            "refuted: Quantifier_Member_0 [not enforced by the SQL schema: related rows] (BFS counterexample at Loan=4 Member=3 instances)"
        ),
        "{stdout}"
    );
}

/// A rule whose cone did not run, because a larger cone that passed covers it, is escalated
/// on its own cone from that cover's run.
#[test]
fn an_unproved_rule_whose_cone_is_covered_is_escalated() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_covered");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("m.rdra");
    // The corpus trap, and a rule over its orders and a lamp: that rule's cone holds the
    // trap's, checks its rule too, and covers it.
    let trap = std::fs::read_to_string(repo().join(corpus("z3_two_ok_three_fails"))).unwrap();
    std::fs::write(
        &file,
        format!(
            r#"{trap}
entity Lamp "灯" {{ id: Int @pk  state: Enum(on, off) @default(off) }}
usecase Switch "切替"
transitions(Switch, Lamp.state, off -> on)
forbidden(Lamp, Order, Lamp.state == on, Order.status == d).global()
"#
        ),
    )
    .unwrap();
    let out = verify(&["--prove", file.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("cones: 2 for 2 invariant(s)"), "{stdout}");
    assert_eq!(
        escalated_line(&stdout, "Forbidden_Order_0"),
        "escalated: Forbidden_Order_0: counterexample at 3 instances (BFS on its cone; ok at 2)",
        "{stdout}"
    );
}

/// A rule whose cone splits off a sub-lifecycle is escalated on the reduced cone, as BFS
/// explores it at the run's bounds: the sub-lifecycle keeps its whole graph, which the
/// quotient reads, even though the rule's own run stops once the rule fails. The run used
/// to panic there. The state cap lets the run at 3 instances finish (1,680 states) and stops
/// the slow one at 4, which this test does not read.
#[test]
fn an_unproved_rule_whose_cone_reduces_is_escalated() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let out = verify(&[
        "--max-states",
        "3000",
        "--prove",
        &corpus("z3_needs_run_mark"),
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(
        escalated_line(&stdout, "MultiForbidden_Light_0")
            .starts_with("escalated: MultiForbidden_Light_0: ok at 3 instances, "),
        "{stdout}"
    );
    assert!(
        !stderr.contains("more instances than the run's"),
        "{stderr}"
    );
}

/// An escalation the state cap stops decides nothing: it says so and leaves the run's exit
/// to what the run decided at its own bounds.
#[test]
fn an_escalation_the_cap_stops_decides_nothing() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let case = corpus("z3_two_ok_three_fails");
    let capped = verify(&["--prove", "--max-states", "20", &case]);
    let stdout = String::from_utf8_lossy(&capped.stdout);
    let stderr = String::from_utf8_lossy(&capped.stderr);
    assert_eq!(
        escalated_line(&stdout, "Forbidden_Order_0"),
        "escalated: Forbidden_Order_0: not decided at 3 instances (BFS on its cone; ok at 2)"
    );
    assert!(
        !stderr.contains("more instances than the run's"),
        "{stderr}"
    );
    let plain = verify(&["--no-prove", "--max-states", "20", &case]);
    assert_eq!(capped.status.code(), plain.status.code(), "{stderr}");
    // A cap that stops the cone at the run's 2 instances leaves the rule to no escalation.
    let out = verify(&["--prove", "--max-states", "5", &case]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("escalated:"), "{stdout}");
}

/// The escalation's counterexample alone fails a run: at one instance BFS passes the rule
/// and the proof leaves it unproved, and at two BFS breaks it. Under `--no-prove` the run
/// passes.
#[test]
fn an_escalation_counterexample_alone_fails_the_run() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let args = ["--instance-count", "1", &sample("one_to_one_shared")];
    let out = verify(&[&["--prove"][..], &args].concat());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert_eq!(
        escalated_line(&stdout, "Unique_Shipment_Order"),
        "escalated: Unique_Shipment_Order: counterexample at 2 instances (BFS on its cone; ok at 1)"
    );
    assert!(stderr.contains("result: counterexample"), "{stderr}");
    assert!(
        stderr.contains("verification failed: 1 invariant or after-assert violation(s) at more instances than the run's\n"),
        "{stderr}"
    );
    let out = verify(&[&["--no-prove"][..], &args].concat());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A run at more instances may hold some MB however small its cone's store was at the run's
/// bounds: from 1 instance, `z3_needs_run_mark` outgrows at 3 the 20 times a large cone gets,
/// and is decided there. Under a state cap below its 1,680 states, the run stops and decides
/// nothing.
#[test]
fn a_small_cones_escalation_is_not_held_to_its_growth() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let args = [
        "--instance-count",
        "1",
        "--prove",
        &corpus("z3_needs_run_mark"),
    ];
    let out = verify(&args);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        escalated_line(&stdout, "MultiForbidden_Light_0"),
        "escalated: MultiForbidden_Light_0: ok at 2 instances, ok at 3 instances (BFS on its cone; ok at 1)"
    );
    let out = verify(&[&["--max-states", "1000"][..], &args].concat());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        escalated_line(&stdout, "MultiForbidden_Light_0"),
        "escalated: MultiForbidden_Light_0: ok at 2 instances, not decided at 3 instances (BFS on its cone; ok at 1)"
    );
}

/// Claim B1: a `.when`-guarded `present` and a `.when`-guarded `null` on one nullable Int join one
/// choice of every number (`build/sets.rs::guarded_set`), with null listed beside the numbers.
/// The encoding read only the numbers (`c ≥ 1`), so it had no step that writes null: with the
/// cone stopped at the state cap, `Forbidden_Item_0` printed `proved` and the run `OK`, though
/// BFS breaks it in three steps (Add, Close, then Fill writes null). The step that writes null
/// is now encoded, and its counterexample to induction is the step BFS takes last.
#[test]
fn a_guarded_null_beside_a_guarded_present_is_a_step_of_the_proof() {
    if !tool("z3", "RDRA_REQUIRE_Z3") {
        return;
    }
    let model = model_file(
        "guarded_null_beside_present",
        r#"
entity Item "i" { id: Int @pk  open: Bool @default(true)  n: Int @null }
usecase Add "a"
usecase Close "c"
usecase Fill "f"
creates(Add, Item)
sets(Add, Item.n == 1)
updates(Close, Item)
sets(Close, Item.open == false)
updates(Fill, Item)
condition IsOpen "o"
holds(IsOpen, Item.open == true)
condition IsClosed "x"
holds(IsClosed, Item.open == false)
sets(Fill, Item.n == present).when(IsOpen)
sets(Fill, Item.n == null).when(IsClosed)
forbidden(Item, n == null)
"#,
    );
    let out = verify(&[
        "--prove",
        "--instance-count",
        "1",
        "--max-states",
        "3",
        &model,
    ]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    // The counterexample to induction is z3's choice but for the step and its write.
    assert!(
        stdout.contains("unproved: Forbidden_Item_0: not inductive; Fill(Item#1) breaks it"),
        "{stdout}"
    );
    assert!(stdout.contains("open=false, n="), "{stdout}");
    assert!(stdout.contains(" -> n=null\n"), "{stdout}");
    assert!(!stdout.contains("proved: Forbidden_Item_0 ("), "{stdout}");
    assert!(
        stdout.contains("; 0 of 1 rules proved for any number of rows"),
        "{stdout}"
    );
    // Without the cap BFS refutes the rule first.
    let out = verify(&["--prove", "--instance-count", "1", &model]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains("refuted: Forbidden_Item_0 (BFS counterexample at 1 instance)\n"),
        "{stdout}"
    );
}

/// A logical `@derived` column that reads another one is null wherever that one is: `d1` is
/// `d0 == true`, so it is null while `x` is, as `d0` is. `verify` reports both rules violated,
/// and z3 proves neither.
#[test]
fn null_passes_through_a_chain_of_derived_columns() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("prove_cli_derived_chain");
    std::fs::create_dir_all(&dir).unwrap();
    let model = dir.join("m.rdra");
    std::fs::write(
        &model,
        r#"entity Order "注文" {
  id: Int @pk
  status: Enum(open, paid) @default(open)
  x: Int @null
  d0: Bool @null @derived(x >= 1)
  d1: Bool @null @derived(d0 == true)
}
usecase Pay "支払う"
transitions(Pay, Order.status, open -> paid)
forbidden(Order, Order.d1 == null)
forbidden(Order, Order.d0 == null)
"#,
    )
    .unwrap();
    let out = verify(&[model.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    for (name, column) in [("Forbidden_Order_0", "d1"), ("Forbidden_Order_1", "d0")] {
        assert!(
            stderr.contains(&format!(
                "error[{name}]: invariant {name} is violated: forbidden state is reachable: \
                 {column}=null witnessed by x=null"
            )),
            "{name}\n{stderr}"
        );
        assert!(!stdout.contains(&format!("proved: {name} (")), "{stdout}");
    }
    if tool("z3", "RDRA_REQUIRE_Z3") {
        assert!(stdout.contains("proof: 0 proved,"), "{stdout}");
    }
}
