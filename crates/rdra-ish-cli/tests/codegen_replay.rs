//! `codegen <MODEL> --replay <CASE>` (experimental, docs/design/pbt-conformance.md,
//! "Attributing a failure"): a case in the traces format followed through the model's step
//! relation at as many rows per entity as it names. The cases under
//! `tests/fixtures/codegen/replay/` run against `conformance.rdra`; each says what it shows.
//!
//! The planted faults that need fast-check (a core edited so the model port answers wrong,
//! and a service bug the property finds) are in `codegen_pbt.rs`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

#[path = "common/output.rs"]
mod output;
use output::text;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn replay(case: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .arg("--replay")
        .arg(fixtures().join("replay").join(case))
        .output()
        .expect("runs rdra-ish")
}

/// The verdict word of the last line, and the exit code.
fn verdict(out: &Output) -> (String, Option<i32>) {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().unwrap_or_default();
    let word = last
        .strip_prefix("verdict: ")
        .and_then(|r| r.split(':').next())
        .unwrap_or_default()
        .to_string();
    (word, out.status.code())
}

/// Two orders, the second id created first, refusals, and interleavings: the model agrees,
/// so a service that fails the case is wrong.
#[test]
fn a_run_of_the_model_points_at_the_service() {
    for case in ["agrees.txt", "seeded.txt"] {
        let out = replay(case);
        assert_eq!(
            verdict(&out),
            ("service".to_string(), Some(0)),
            "{case}: {}",
            text(&out)
        );
    }
    let seeded = text(&replay("seeded.txt"));
    assert!(
        seeded.contains("the seed is reached from an initial state in 2 call(s)"),
        "{seeded}"
    );
    let agrees = text(&replay("agrees.txt"));
    assert!(
        agrees.contains(
            "at Customer=1 Order=2 Shipment=1 row(s) per entity; the seed is an initial state"
        ),
        "{agrees}"
    );
}

/// A case whose answer is not the model's points at the core or the model port's store, and
/// names the line.
#[test]
fn an_answer_the_model_does_not_give_points_at_the_core() {
    for (case, line, why) in [
        (
            "wrong-state.txt",
            15,
            "the model's move with these arguments reaches:\n  Customer 1\n  Order 102 status=paid paid_at=+ qty=2 customer_id=1",
        ),
        ("wrong-refusal.txt", 12, "the model runs it, to:"),
        ("wrong-kind.txt", 12, "the model refuses it with Rejected, not NotEnabled"),
        ("wrong-run.txt", 15, "the model refuses it: no move takes these arguments"),
        (
            "wrong-interleave.txt",
            16,
            "the second call leaves every row the first call writes as it read it",
        ),
    ] {
        let out = replay(case);
        let shown = text(&out);
        assert_eq!(verdict(&out), ("core".to_string(), Some(1)), "{case}: {shown}");
        assert!(
            shown.contains(&format!("the model disagrees at line {line},")),
            "{case}: {shown}"
        );
        assert!(shown.contains(why), "{case}: {shown}");
    }
}

/// A case the model cannot hold shows neither wrong.
#[test]
fn a_case_outside_the_model_points_at_neither() {
    for (case, why) in [
        (
            "outside-seed.txt",
            "the seed is no state the model reaches at the seed's bounds",
        ),
        ("outside-action.txt", "the port has no action Refund"),
    ] {
        let out = replay(case);
        let shown = text(&out);
        assert_eq!(
            verdict(&out),
            ("outside".to_string(), Some(1)),
            "{case}: {shown}"
        );
        assert!(shown.contains(why), "{case}: {shown}");
    }
}

/// `-` reads the case from stdin; a file that is not a case is an error, not a verdict.
#[test]
fn replay_reads_stdin_and_refuses_a_file_that_is_no_case() {
    let case = std::fs::read(fixtures().join("replay/agrees.txt")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .args(["--replay", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("runs rdra-ish");
    child.stdin.take().unwrap().write_all(&case).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        verdict(&out),
        ("service".to_string(), Some(0)),
        "{}",
        text(&out)
    );

    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .arg("--replay")
        .arg(fixtures().join("conformance.rdra"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        text(&out).contains("does not start with `# rdra-ish conformance traces 5`"),
        "{}",
        text(&out)
    );
    assert!(!text(&out).contains("verdict:"), "{}", text(&out));
}

fn replay_on(model: &Path, case: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(model)
        .arg("--replay")
        .arg(case)
        .output()
        .expect("runs rdra-ish")
}

/// The traces `codegen --conformance` writes are the model's own answers, so every trace of
/// them replays to `service`: run marks and their `X -` steps, interleavings of two steps,
/// quantifiers over related rows, refusals by kind, and seeds at reached states.
#[test]
fn the_generators_own_traces_replay_to_the_service() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("rdra-ish-codegen-replay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, model) in [
        ("conformance", fixtures().join("conformance.rdra")),
        ("commit", fixtures().join("commit.rdra")),
        ("choice_column", fixtures().join("choice_column.rdra")),
        (
            "nullable_enum_bool",
            fixtures().join("nullable_enum_bool.rdra"),
        ),
        ("deadlines", fixtures().join("deadlines.rdra")),
        ("sum_columns", fixtures().join("sum_columns.rdra")),
        ("derived_sets", fixtures().join("derived_sets.rdra")),
        ("derived_copies", fixtures().join("derived_copies.rdra")),
        ("moved_times", fixtures().join("moved_times.rdra")),
        ("moved_days", fixtures().join("moved_days.rdra")),
        ("derived_times", fixtures().join("derived_times.rdra")),
        ("derived_days", fixtures().join("derived_days.rdra")),
        ("created_copies", fixtures().join("created_copies.rdra")),
        ("given_values", fixtures().join("given_values.rdra")),
        ("given_fields", fixtures().join("given_fields.rdra")),
        ("nullable_inputs", fixtures().join("nullable_inputs.rdra")),
        ("quorum", fixtures().join("quorum")),
        ("compare_keys", fixtures().join("compare_keys")),
        ("same_columns", fixtures().join("same_columns")),
        ("peer_order", fixtures().join("peer_order")),
        ("peer_amount", fixtures().join("peer_amount")),
        ("written_values", fixtures().join("written_values.rdra")),
        ("compare_columns", fixtures().join("compare_columns.rdra")),
        ("compare_amounts", fixtures().join("compare_amounts.rdra")),
        ("compare_times", fixtures().join("compare_times.rdra")),
        ("caller_values", fixtures().join("caller_values.rdra")),
        ("many", fixtures().join("many.rdra")),
        ("many_stock", fixtures().join("many_stock.rdra")),
        ("many_total", fixtures().join("many_total.rdra")),
        ("each_rows", fixtures().join("each_rows.rdra")),
        ("role_rows", fixtures().join("role_rows.rdra")),
        ("total_rows", fixtures().join("total_rows.rdra")),
        ("three_steps", fixtures().join("three_steps.rdra")),
        ("composite_key", fixtures().join("composite_key.rdra")),
        (
            "none_any_child",
            repo.join("samples/formal-verification/none_any_child.rdra"),
        ),
        (
            "quantifier_guard",
            repo.join("samples/formal-verification/quantifier_guard.rdra"),
        ),
        ("reserved", fixtures().join("replay/reserved.rdra")),
        ("ec-site", repo.join("samples/ec-site")),
    ] {
        let traces = dir.join(format!("{name}.txt"));
        let generated = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .arg("codegen")
            .arg(&model)
            .args(["--lang", "ts", "--conformance"])
            .arg(&traces)
            .arg("-o")
            .arg(dir.join(format!("{name}.ts")))
            .output()
            .unwrap();
        assert!(generated.status.success(), "{name}: {}", text(&generated));
        let out = replay_on(&model, &traces);
        assert_eq!(
            verdict(&out),
            ("service".to_string(), Some(0)),
            "{name}: {}",
            text(&out)
        );
        if name == "created_copies" {
            // A value that the `chooses` lines leave out, on a column a rule reads and on one
            // none does.
            let text = std::fs::read_to_string(&traces).unwrap();
            for row in ["X Rejected Refuse 101 other", "X Rejected Judge 101 unsure"] {
                assert!(text.lines().any(|l| l == row), "no `{row}` in {text}");
            }
        }
    }
}

/// A row of the seed that refers to a row not created yet names the slot the model creates
/// first: a case that creates another id there is outside the model, also as the first call
/// of an interleaving, while a wrong state at the right id is still the core's.
#[test]
fn a_created_row_the_seed_refers_to_keeps_its_id() {
    let model = fixtures().join("replay/reserved.rdra");
    for (case, word, why) in [
        (
            "reserved-create.txt",
            "outside",
            "line 11: a row of the seed refers to Account 1, which does not exist; the model creates that row first",
        ),
        (
            "reserved-interleave.txt",
            "outside",
            "line 11: a row of the seed refers to Account 1, which does not exist",
        ),
        ("reserved-wrong.txt", "core", "the model disagrees at line 11,"),
    ] {
        let out = replay_on(&model, &fixtures().join("replay").join(case));
        let shown = text(&out);
        assert_eq!(verdict(&out), (word.to_string(), Some(1)), "{case}: {shown}");
        assert!(shown.contains(why), "{case}: {shown}");
    }
}

/// A seed whose path deleted the one row of an entity it holds none of: the model has another row
/// for the one the case creates.
#[test]
fn a_seed_with_a_deleted_row_leaves_room_for_a_new_one() {
    let dir = fixtures().join("replay");
    let out = replay_on(
        &dir.join("deleted-seed.rdra"),
        &dir.join("deleted-seed.txt"),
    );
    assert_eq!(
        verdict(&out),
        ("service".to_string(), Some(0)),
        "{}",
        text(&out)
    );
}

/// A call whose event no raise names, and whose functions refuse it for a condition, has the
/// functions' kind, as the model's own traces write it; `NotEnabled`, the answer of a store
/// that checks the raise first, is not the model's. The model port and the reference services
/// check the raise last, after the core.
#[test]
fn a_refusal_without_its_raise_has_the_functions_kind() {
    let model = fixtures().join("replay/event-first.rdra");
    let first = replay_on(&model, &fixtures().join("replay/event-first.txt"));
    assert_eq!(
        verdict(&first),
        ("service".to_string(), Some(0)),
        "{}",
        text(&first)
    );
    let raise_first = replay_on(&model, &fixtures().join("replay/event-raise-first.txt"));
    let shown = text(&raise_first);
    assert_eq!(
        verdict(&raise_first),
        ("core".to_string(), Some(1)),
        "{shown}"
    );
    assert!(
        shown.contains("the model refuses it with Rejected, not NotEnabled"),
        "{shown}"
    );
}

/// A call whose event names another row than the one it loads is `InvalidArgument`, as the
/// core refuses it: the event's ids are an argument check, before the conditions.
#[test]
fn an_event_that_names_another_row_is_an_invalid_argument() {
    let model = fixtures().join("replay/event-first.rdra");
    let other = replay_on(&model, &fixtures().join("replay/event-other-row.txt"));
    assert_eq!(
        verdict(&other),
        ("service".to_string(), Some(0)),
        "{}",
        text(&other)
    );
    let rejected = replay_on(
        &model,
        &fixtures().join("replay/event-other-row-rejected.txt"),
    );
    let shown = text(&rejected);
    assert_eq!(verdict(&rejected), ("core".to_string(), Some(1)), "{shown}");
    assert!(
        shown.contains("the model refuses it with InvalidArgument, not Rejected"),
        "{shown}"
    );
}

/// A later step of a split use case that continues no run mark has the functions' kind when
/// they refuse it, as the traces write it, and `NotFound` when its row does not exist: the
/// rows load first, the core checks them, and the mark is checked last. `NotEnabled` for a
/// missing row, the answer of a store that checks the mark first, is not the model's.
#[test]
fn a_later_step_without_its_mark_is_checked_in_the_models_order() {
    let model = fixtures().join("replay/mark-first.rdra");
    let first = replay_on(&model, &fixtures().join("replay/mark-first.txt"));
    assert_eq!(
        verdict(&first),
        ("service".to_string(), Some(0)),
        "{}",
        text(&first)
    );
    let mark_first = replay_on(&model, &fixtures().join("replay/mark-checked-first.txt"));
    let shown = text(&mark_first);
    assert_eq!(
        verdict(&mark_first),
        ("core".to_string(), Some(1)),
        "{shown}"
    );
    assert!(
        shown.contains("the model refuses it with NotFound, not NotEnabled"),
        "{shown}"
    );
}

/// A later step whose run mark names another row than the one it loads is `InvalidArgument`:
/// the core checks its arguments before the conditions.
#[test]
fn a_mark_that_names_another_row_is_an_invalid_argument() {
    let model = fixtures().join("three_steps.rdra");
    let out = replay_on(&model, &fixtures().join("replay/mark-other-row.txt"));
    assert_eq!(
        verdict(&out),
        ("service".to_string(), Some(0)),
        "{}",
        text(&out)
    );
}

/// The first call of an interleaving with a date the model does not write there is outside the
/// model, as the same call alone is: the core takes any date.
#[test]
fn an_interleaved_call_with_another_date_is_outside_the_model() {
    let model = fixtures().join("deadlines.rdra");
    let out = replay_on(&model, &fixtures().join("replay/date-interleave.txt"));
    let shown = text(&out);
    assert_eq!(verdict(&out), ("outside".to_string(), Some(1)), "{shown}");
    assert!(
        shown.contains("the model's Extend writes the date 2026-01-04, not 2026-01-03"),
        "{shown}"
    );
}

/// `--replay` takes the model and the case only.
#[test]
fn replay_takes_no_generator_flags() {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("conformance.rdra"))
        .args(["--lang", "ts", "--replay"])
        .arg(fixtures().join("replay/agrees.txt"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
}
