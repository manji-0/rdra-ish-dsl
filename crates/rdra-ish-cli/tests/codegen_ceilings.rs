//! `[code.ceilings]` in `rdra.toml` sets the ceiling constants of the generated code, the top
//! of a column a use case adds to (`sets(UC, E.col == E.col + k)`), on
//! `tests/fixtures/codegen/offsets.rdra`: generating again keeps the value, so `codegen
//! --check` passes; the constant's comment says the value comes from `rdra.toml`; a value below
//! the top of the Int range the model was checked at, and a key that names no such column,
//! fail the command and name the manifest; and the traces leave out the calls the model
//! refuses only past its checked top on a raised column.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/offsets.rdra")
}

/// A directory of its own holding the fixture and an `rdra.toml` with `ceilings` as its
/// `[code.ceilings]` table.
fn project(name: &str, ceilings: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-ceilings-{}", std::process::id()))
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture(), dir.join("offsets.rdra")).unwrap();
    write_manifest(&dir, ceilings);
    dir
}

fn write_manifest(dir: &Path, ceilings: &str) {
    std::fs::write(
        dir.join("rdra.toml"),
        format!("[model]\nname = \"visits\"\n\n[code.ceilings]\n{ceilings}"),
    )
    .unwrap();
}

fn codegen(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(["codegen", "offsets.rdra"])
        .args(args)
        .output()
        .expect("runs rdra-ish")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn the_manifest_sets_the_ceilings_and_generating_again_keeps_them() {
    let dir = project("set", "default = 1000\n\"Visit.points\" = 50\n");
    let out = codegen(&dir, &["--lang", "rust", "-o", "domain.rs"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let code = std::fs::read_to_string(dir.join("domain.rs")).unwrap();
    for line in [
        "pub const CEILING_VISIT_COUNT: i64 = 1000;",
        "pub const CEILING_VISIT_POINTS: i64 = 50;",
        "/// rdra.toml sets it ([code.ceilings]); the model was checked at 0..5, so the values 6..50 are past what the check reached.",
    ] {
        assert!(code.contains(line), "no {line:?}");
    }
    let out = codegen(&dir, &["--lang", "rust", "--check", "domain.rs"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));

    // Without the key, the constant is the checked top again, and the file is out of date.
    write_manifest(&dir, "");
    let out = codegen(&dir, &["--lang", "rust", "--check", "domain.rs"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    let out = codegen(&dir, &["--lang", "ts"]);
    let code = String::from_utf8_lossy(&out.stdout);
    assert!(
        code.contains("export const CEILING_VISIT_COUNT = 5;"),
        "{code}"
    );
    assert!(
        code.contains("set the project's own in rdra.toml, [code.ceilings] \"Visit.count\" = N."),
        "{code}"
    );
}

#[test]
fn a_ceiling_below_the_checked_top_is_refused() {
    for (name, table, key) in [
        (
            "below-column",
            "\"Visit.points\" = 3\n",
            "\"Visit.points\" = 3",
        ),
        ("below-default", "default = 4\n", "default = 4"),
    ] {
        let dir = project(name, table);
        let out = codegen(&dir, &["--lang", "go"]);
        assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
        let err = stderr(&out);
        assert!(err.contains("rdra.toml: [code.ceilings]"), "{err}");
        assert!(
            err.contains(&format!(
                "{key} is below 5, the top of the Int range the model was checked at"
            )),
            "{err}"
        );
    }
}

#[test]
fn a_key_that_names_no_added_column_is_refused() {
    let dir = project("unknown", "\"Visit.status\" = 30\n");
    let out = codegen(&dir, &["--lang", "ts"]);
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("\"Visit.status\" names no column a generated function adds to"),
        "{}",
        stderr(&out)
    );
}

/// On a raised column the code runs the calls the model refuses past its checked top, so the
/// traces do not try them as refused; at the checked top they are tried as `Rejected`.
#[test]
fn the_traces_leave_out_refusals_past_a_raised_ceiling() {
    let dir = project("traces", "\"Visit.count\" = 9\n");
    let out = codegen(
        &dir,
        &[
            "--lang",
            "ts",
            "-o",
            "domain.ts",
            "--conformance",
            "traces.txt",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    let raised = stderr(&out);
    assert!(raised.contains("calls past a raised ceiling: "), "{raised}");
    let traces = std::fs::read_to_string(dir.join("traces.txt")).unwrap();
    assert!(!traces.contains("X Rejected Enter"), "{traces}");

    write_manifest(&dir, "");
    let out = codegen(
        &dir,
        &[
            "--lang",
            "ts",
            "-o",
            "domain.ts",
            "--conformance",
            "traces.txt",
        ],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("raised ceiling"), "{}", stderr(&out));
    let traces = std::fs::read_to_string(dir.join("traces.txt")).unwrap();
    assert!(traces.contains("X Rejected Enter"), "{traces}");
}

/// The code of a model whose `Cart.qty` has the range `range`, with `ceilings` in `rdra.toml`.
fn ranged(name: &str, range: &str, ceilings: &str) -> Output {
    let dir = project(name, ceilings);
    let model = format!(
        "entity Cart \"Cart\" {{\n  id: Int @pk\n  qty: Int @range({range})\n}}\n\
         usecase Open \"Open\"\ncreates(Open, Cart)\nchooses(Open, Cart.qty)\n\
         usecase More \"More\"\nupdates(More, Cart)\nsets(More, Cart.qty == Cart.qty + 1)\n"
    );
    std::fs::write(dir.join("offsets.rdra"), model).unwrap();
    codegen(&dir, &["--lang", "ts"])
}

/// The top of a `@range` is the column's limit, and a key of the manifest can only lower it.
#[test]
fn a_ceiling_lowers_the_top_of_a_range_and_never_raises_it() {
    for (name, ceilings, top) in [
        ("range-alone", "", 100),
        ("range-lowered", "\"Cart.qty\" = 50\n", 50),
        ("range-kept", "\"Cart.qty\" = 1000\n", 100),
    ] {
        let out = ranged(name, "1..100", ceilings);
        assert!(out.status.success(), "{}", stderr(&out));
        let code = String::from_utf8_lossy(&out.stdout);
        for text in [
            format!("1 <= cartQty && cartQty <= {top}"),
            format!("0 <= cart.qty && cart.qty <= {}", top - 1),
            format!("Cart.qty is from 1 to {top}"),
        ] {
            assert!(code.contains(&text), "{name}: no {text:?}");
        }
    }
}

/// A range past 0..5 is checked at its lowest two and its highest, and the code takes all of it.
#[test]
fn a_range_past_the_explored_numbers_has_its_function() {
    let out = ranged("range-past", "10..100", "");
    assert!(out.status.success(), "{}", stderr(&out));
    let code = String::from_utf8_lossy(&out.stdout);
    for text in [
        "10 <= cartQty && cartQty <= 100",
        "9 <= cart.qty && cart.qty <= 99",
    ] {
        assert!(code.contains(text), "no {text:?}");
    }
}

/// `check` runs no step that writes a column whose range holds none of the explored numbers, so
/// there is no function to print for one, and the reason says why.
#[test]
fn a_range_no_run_holds_leaves_the_function_out() {
    let out = ranged("range-unexplored", "3000000000..4000000000", "");
    let all = format!("{}{}", String::from_utf8_lossy(&out.stdout), stderr(&out));
    assert!(!all.contains("export function more("), "{all}");
    assert!(all.contains("int-range-max"), "{all}");
}

/// A lowered top reaches a copy from a column of the same range too.
#[test]
fn a_ceiling_lowers_what_a_copy_may_write() {
    let dir = project("range-copy", "\"Box.n\" = 10\n");
    let model = "entity Src \"Src\" {\n  id: Int @pk\n  n: Int @range(1..100)\n}\n\
                 entity Box \"Box\" {\n  id: Int @pk\n  n: Int @range(1..100)\n}\n\
                 usecase Copy \"Copy\"\nreads(Copy, Src)\ncreates(Copy, Box)\n\
                 sets(Copy, Box.n == Src.n)\nrelate(Box, Src, N:1)\n";
    std::fs::write(dir.join("offsets.rdra"), model).unwrap();
    let out = codegen(&dir, &["--lang", "ts"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let code = String::from_utf8_lossy(&out.stdout);
    assert!(
        code.contains("1 <= parentSrc.n && parentSrc.n <= 10"),
        "{code}"
    );
}
