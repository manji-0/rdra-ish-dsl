//! `--instances <Entity>=<n>` and `instances` in `rdra.toml`: one entity's slot count, which
//! a flag sets over the command's table and every report states.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
#[path = "common/root.rs"]
mod root;
use output::text;
use root::repo;

/// A repository root of its own with `rdra.toml` and the order sample.
fn project(test: &str, manifest: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("rdra.toml"), manifest).unwrap();
    std::fs::copy(
        repo().join("samples/formal-verification/order.rdra"),
        dir.join("order.rdra"),
    )
    .unwrap();
    dir
}

/// Runs `args`; a `verify` runs with `--no-prove`, since no test here is about the proof.
fn run(cwd: &Path, args: &[&str]) -> Output {
    let (command, rest) = args.split_first().expect("a command");
    let no_prove: &[&str] = match *command {
        "verify" => &["--no-prove"],
        _ => &[],
    };
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(cwd)
        .arg(command)
        .args(no_prove)
        .args(rest)
        .output()
        .expect("rdra-ish runs")
}

#[test]
fn a_flag_sets_one_entity_over_the_table_of_its_command() {
    let dir = project(
        "instances_cli_precedence",
        "[model]\nname = \"order\"\n\n[check]\ninstances = { Order = 2 }\n\n[verify]\ninstances = { Order = 3 }\n",
    );
    let verify = text(&run(&dir, &["verify", "order.rdra"]));
    assert!(
        verify.contains("bounds: 2 instances per entity (Order=3), Int 0..5"),
        "{verify}"
    );
    let flag = text(&run(
        &dir,
        &["verify", "--instances", "Order=1", "order.rdra"],
    ));
    assert!(flag.contains("per entity (Order=1)"), "{flag}");
    // `check` reads `[check]`, not `[verify]`.
    let check = text(&run(&dir, &["check", "order.rdra"]));
    assert!(
        check.contains("1 instance per entity (Order=2), Int 0..5"),
        "{check}"
    );
    // The TLA+ export writes the modules `verify` checks, at `[verify]`'s counts.
    let out = dir.join("tla");
    let export = run(
        &dir,
        &["export", "--kind", "tla", "-o", "tla", "order.rdra"],
    );
    assert!(export.status.success(), "{}", text(&export));
    let tla = std::fs::read_to_string(out.join("RdraSpec.tla")).unwrap();
    assert!(tla.contains("InstanceCount=2 Order=3 IntRange"), "{tla}");
    assert!(tla.contains("Order_Ids == 1..3\n"), "{tla}");
}

#[test]
fn an_id_that_names_no_entity_is_an_error() {
    let dir = project("instances_cli_flag_id", "[model]\nname = \"order\"\n");
    let out = run(&dir, &["verify", "--instances", "Ordr=3", "order.rdra"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out).contains(
            "--instances names Ordr, which is no entity of the model; the entities are Order"
        ),
        "{}",
        text(&out)
    );

    let dir = project(
        "instances_cli_table_id",
        "[model]\nname = \"order\"\n\n[check]\ninstances = { Ordr = 2 }\n",
    );
    let out = run(&dir, &["states", "order.rdra"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out).contains("rdra.toml: `instances` under [check] names Ordr"),
        "{}",
        text(&out)
    );
}

#[test]
fn a_count_outside_one_to_255_is_refused() {
    let dir = project(
        "instances_cli_zero",
        "[model]\nname = \"order\"\n\n[verify]\ninstances = { Order = 0 }\n",
    );
    let out = run(&dir, &["verify", "order.rdra"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(text(&out).contains("rdra.toml:5"), "{}", text(&out));

    let out = run(
        &repo(),
        &[
            "check",
            "--instances",
            "Order=256",
            "samples/formal-verification/order.rdra",
        ],
    );
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(
        text(&out).contains("the count of Order must be between 1 and 255"),
        "{}",
        text(&out)
    );
}

/// The quorum fixture: an approval needs two rows of two entities. The generators run as `check`
/// does, at the counts of `[check]`; at one row the condition holds nowhere, which `check`
/// says of the condition.
#[test]
fn the_generators_run_at_the_counts_of_the_check_table() {
    let dir = project("instances_cli_generators", "[model]\nname = \"quorum\"\n");
    let fixture = repo().join("crates/rdra-ish-cli/tests/fixtures/codegen/quorum");
    std::fs::copy(fixture.join("quorum.rdra"), dir.join("quorum.rdra")).unwrap();
    let codegen = ["codegen", "--lang", "rust", "quorum.rdra"];

    let check = text(&run(&dir, &["check", "quorum.rdra"]));
    assert!(
        check.contains("warning[CountAboveBound_Approval_Quorum]") && check.contains("rdra.toml"),
        "{check}"
    );
    assert!(!run(&dir, &codegen).status.success());

    std::fs::copy(fixture.join("rdra.toml"), dir.join("rdra.toml")).unwrap();
    let code = run(&dir, &codegen);
    assert!(code.status.success(), "{}", text(&code));
    let code = text(&code);
    assert!(
        code.contains("1 instance per entity (Approval=2, Employee=2)"),
        "{code}"
    );
    assert!(code.contains("pub fn finalize("), "{code}");
    let next = text(&run(&dir, &["next", "quorum.rdra"]));
    assert!(!next.contains("Finalize"), "{next}");
}

/// A call that writes both accounts of a transfer runs at two of them, so `check` explores two
/// unless a count of the entity is given.
#[test]
fn an_entity_gets_the_rows_that_one_call_writes_by_their_role() {
    let dir = project("instances_cli_roles", "[model]\nname = \"transfer\"\n");
    let model = r#"
entity Account "A" { id: Int @pk  balance: Int @default(1) }
entity Transfer "T" { id: Int @pk  status: Enum(asked, done) @default(asked) @end(asked, done) }
relate(Transfer, Account, N:1).role(debit)
relate(Transfer, Account, N:1).role(credit)
usecase Open "o"
usecase Ask "a"
usecase Settle "s"
creates(Open, Account)
creates(Ask, Transfer)
transitions(Settle, Transfer.status, asked -> done)
updates(Settle, Account).role(debit)
updates(Settle, Account).role(credit)
sets(Settle, Account.balance == Account.balance - 1).role(debit)
sets(Settle, Account.balance == Account.balance + 1).role(credit)
"#;
    std::fs::write(dir.join("order.rdra"), model).unwrap();
    let out = run(&dir, &["check", "order.rdra"]);
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert!(
        all.contains("bounds: 1 instance per entity (Account=2), Int 0..5"),
        "{all}"
    );
    let given = run(&dir, &["check", "--instances", "Account=1", "order.rdra"]);
    let all = text(&given);
    assert!(all.contains("per entity (Account=1)"), "{all}");
    assert!(all.contains("Runs_Settle"), "{all}");
}
