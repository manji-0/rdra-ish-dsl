//! `[code.<lang>] stores = "sqlite"` and `"postgres"`: the generated stores and `db` pass
//! `check --code=run` as written, on the real drivers and databases, in TypeScript, Rust and Go;
//! and the shop runs over the schema `export --kind sql` writes, with calls at the same time.
//!
//! TypeScript over SQLite needs only Node, so it runs in the test suite. The rest fetches the
//! drivers that `fixtures/codegen/stores/` pins (npm, crates.io, the Go module proxy), so it runs
//! only under `RDRA_STORE_DRIVERS=1`, and PostgreSQL only with a server in `TEST_DATABASE_URL`:
//! CI's `sql-stores` job sets both. `RDRA_STORE_MODEL=<name>,..` runs those models alone. `stores = "sqlx"`, Rust's async stores, and `"sqlc"`, Go's,
//! run the same.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use rdra_ish_core::lifecycle::CheckRun;
use rdra_ish_core::SemanticModel;
use rdra_ish_emit::codegen::{build_with, skeleton};
use rdra_ish_emit::sql::{
    read_queries, Dialect, SqlEmitter, StoreTables, TypedQuery, ValueType, Wire,
};
use rdra_ish_emit::{Emitter, View};
use serde_json::{json, Value};

#[path = "common/output.rs"]
mod output;
use output::text_slashed;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tools, CODEGEN};

const MODELS: [&str; 35] = [
    "skeletons/shop",
    "composite_key",
    "composite_key_many",
    "composite_key_marks",
    "composite_key_raised",
    "nullable_enum_bool",
    "same_row",
    "self_key",
    "three_steps",
    "many",
    "many_events",
    "many_total",
    "many_sale",
    "races",
    "decimals",
    "store_names",
    "helper_names",
    "numbered_ids",
    "value_limits",
    "value_formats",
    "id_formats",
    "own_names",
    "store_values",
    "key_texts",
    "time_keys",
    "clock_keys",
    "derived_dates",
    "many_stock",
    "soft_delete",
    "past_rows",
    "many_soft_delete",
    "lookups",
    "each_rows",
    "role_rows",
    "total_rows",
];

/// Whether to run `model`: all of them, or those that `RDRA_STORE_MODEL=<name>,..` names.
fn chosen(model: &&str) -> bool {
    let names = std::env::var("RDRA_STORE_MODEL");
    names.map_or(true, |names| names.split(',').any(|n| n == *model))
}

const TS: &str = r#"
[code.ts]
domain = "../src/ts/domain.ts"
traces = "../src/ts/traces.txt"
probe = "../src/ts/probe.ts"
skeletons = "../src/ts/svc"
"#;

const RUST: &str = r#"
[code.rust]
domain = "../src/domain.rs"
traces = "../tests/traces.txt"
probe = "../tests/probe.rs"
skeletons = "../src/svc"
"#;

const GO: &str = r#"
[code.go]
domain = "../src/go/domain/domain.go"
traces = "../src/go/svc/traces.txt"
probe = "../src/go/svc/probe_test.go"
skeletons = "../src/go/svc"
"#;

/// `sqlx` and `sqlc`, whose dialect [`project_of`] adds.
const SQLX: &str = r#"
[code.rust]
domain = "../src/domain.rs"
traces = "../tests/traces.txt"
probe = "../tests/probe.rs"
skeletons = "../src/svc"
async = true
stores = "sqlx"
"#;

const SQLX_CHECKED: &str = r#"
[code.rust]
domain = "../src/domain.rs"
traces = "../tests/traces.txt"
probe = "../tests/probe.rs"
skeletons = "../src/svc"
async = true
stores = "sqlx"
sqlx_checked = true
"#;

const SQLC: &str = r#"
[code.go]
domain = "../src/go/domain/domain.go"
traces = "../src/go/svc/traces.txt"
probe = "../src/go/svc/probe_test.go"
skeletons = "../src/go/svc"
stores = "sqlc"
"#;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let (passed, all) = ran(dir, program, args, &[]);
    assert!(passed, "{program} {args:?}\n{all}");
    all
}

/// Whether the program succeeds with `env`, and what it says.
fn ran(dir: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> (bool, String) {
    // What the project's packages pin, before what is installed.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let bin = (dir.ancestors().take(2))
        .map(|d| d.join("node_modules/.bin"))
        .chain(std::env::split_paths(&path));
    let out = Command::new(program)
        .current_dir(dir)
        .env("PATH", std::env::join_paths(bin).unwrap())
        .args(args)
        .env("CARGO_TARGET_DIR", dir.join("../target"))
        // The pinned Go drivers name the Go release they need.
        .env("GOTOOLCHAIN", "auto")
        .env_remove("DATABASE_URL")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (out.status.success(), text_slashed(&out))
}

/// A project of the tables `languages`, with its generated code, over `model`.
fn project(model: &str, stores: &str, languages: &[&str]) -> PathBuf {
    let fixtures = fixtures();
    let name = model.replace('/', "-");
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-code-stores-{}", std::process::id()))
        // Two tests may have one model at one time.
        .join(std::thread::current().name().unwrap_or("main"))
        .join(format!("{name}-{stores}-{}", languages.len()));
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git", "src/ts/svc", "src/svc", "src/bin", "tests"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    for from in [
        fixtures.join("stores"),
        fixtures.join("stores").join(stores),
    ] {
        // `memory` needs no driver.
        let files = std::fs::read_dir(from).into_iter().flatten();
        for file in files.map(|f| f.unwrap().path()) {
            let name = file.file_name().unwrap().to_str().unwrap();
            if file.is_file()
                && !name.starts_with("main.")
                && !name.starts_with("raw.")
                && !name.starts_with("rounding.")
                && !name.starts_with("prepared.")
                && !name.starts_with("lines.")
                && !name.starts_with("lookups.")
                && !name.starts_with("each.")
                && ![
                    "keys.ts",
                    "numbered_ids.ts",
                    "key_order.ts",
                    "races.go",
                    "each_races.go",
                    "role_races.go",
                    "total_races.go",
                    "retired.ts",
                    "typed_queries.go",
                ]
                .contains(&name)
            {
                std::fs::copy(&file, dir.join(name)).unwrap();
            }
        }
    }
    if stores == "memory" {
        let cargo =
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n";
        std::fs::write(dir.join("Cargo.toml"), cargo).unwrap();
        std::fs::write(dir.join("go.mod"), "module example.com/shop\n\ngo 1.26\n").unwrap();
    }
    std::fs::write(dir.join("src/lib.rs"), "pub mod domain;\npub mod svc;\n").unwrap();
    std::fs::copy(
        fixtures.join(format!("{model}.rdra")),
        dir.join("model/m.rdra"),
    )
    .unwrap();
    let table = format!("stores = \"{stores}\"\nconformance_states = 256\n");
    let tables: String = languages.iter().map(|l| format!("{l}{table}")).collect();
    // `each.*` posts more than the model's own ceiling of 5.
    let ceilings = match model {
        "each_rows" => "[code.ceilings]\ndefault = 1000\n",
        _ => "",
    };
    std::fs::write(
        dir.join("model/rdra.toml"),
        format!("[model]\nname = \"m\"\n{tables}{ceilings}"),
    )
    .unwrap();
    run(
        &dir,
        env!("CARGO_BIN_EXE_rdra-ish"),
        &["codegen", "model", "--code"],
    );
    dir
}

/// A project of `model` with the one table `table`, whose stores are over the database `dialect`.
fn project_of(model: &str, dialect: &str, table: &str) -> PathBuf {
    let (name, pins) = match table {
        SQLX => ("sqlx", "sqlx"),
        SQLX_CHECKED => ("sqlx-checked", "sqlx/checked"),
        _ => ("sqlc", ""),
    };
    let sqlx = !pins.is_empty();
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-code-stores-{}", std::process::id()))
        .join(format!("{}-{name}-{dialect}-one", model.replace('/', "-")));
    for d in ["model", ".git", "src/svc", "src/bin", "src/go/svc", "tests"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let stores = fixtures().join("stores");
    let files = if sqlx {
        [
            format!("{pins}/{dialect}/Cargo.toml"),
            format!("{pins}/{dialect}/Cargo.lock"),
        ]
    } else {
        [format!("{dialect}/go.mod"), format!("{dialect}/go.sum")]
    };
    for file in files {
        let to = Path::new(&file).file_name().unwrap();
        std::fs::copy(stores.join(&file), dir.join(to)).unwrap();
    }
    std::fs::write(dir.join("src/lib.rs"), "pub mod domain;\npub mod svc;\n").unwrap();
    let from = fixtures().join(format!("{model}.rdra"));
    std::fs::copy(from, dir.join("model/m.rdra")).unwrap();
    let manifest = format!(
        "[model]\nname = \"m\"\n{table}dialect = \"{dialect}\"\nconformance_states = 256\n"
    );
    std::fs::write(dir.join("model/rdra.toml"), manifest).unwrap();
    let bin = env!("CARGO_BIN_EXE_rdra-ish");
    run(&dir, bin, &["codegen", "model", "--code"]);
    if !sqlx {
        run(&dir.join("src/go/svc"), "sqlc", &["generate"]);
    }
    dir
}

/// The traces and the check of the stores pass in every language, with nothing filled in.
fn check(dir: &Path, languages: usize, env: &[(&str, &str)]) -> String {
    let args = ["check", "model", "--code=run"];
    let (passed, all) = ran(dir, env!("CARGO_BIN_EXE_rdra-ish"), &args, env);
    assert!(passed, "{all}");
    let tried = all.matches("  stores: each tried by itself").count();
    assert_eq!(tried, languages, "{all}");
    all
}

/// [`check`] of stores that have the declared reads, which calls every one.
fn check_with_reads(dir: &Path, env: &[(&str, &str)]) {
    let all = check(dir, 1, env);
    let model = std::fs::read_to_string(dir.join("model/m.rdra")).unwrap();
    let declared = |l: &&str| l.starts_with("reads(") && l.contains(").");
    let called = match model.lines().filter(declared).count() {
        0 => return assert!(!all.contains("declared reads called"), "{all}"),
        n => format!("  reads: {n} of {n} declared reads called"),
    };
    assert!(all.contains(&called), "{called}\n{all}");
}

/// The check of the reads fails each of `faults`, written into the statements of every file of
/// `files` at once, for as many reads as the fault says. `probe` runs what `check --code=run` does:
/// that stops at a generated file that was edited.
fn broken_reads_fail(files: &[PathBuf], probe: &dyn Fn() -> Command) {
    let written: Vec<String> = (files.iter())
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect();
    // Of the model `reads`: a sort the other way, both edges of the ranges, the pages after the
    // first, a row of a null, and the rows that are not deleted.
    let faults = [
        (" DESC", "", 7),
        ("\" >= ", "\" > ", 2),
        ("\" < ", "\" <= ", 5),
        ("\"rank\" IS NULL", "\"rank\" IS NOT NULL", 1),
        ("\"gone_at\" IS NULL", "\"gone_at\" IS NOT NULL", 1),
    ];
    for (from, to, least) in faults {
        let mut edited = 0;
        for (file, text) in files.iter().zip(&written) {
            edited += text.matches(from).count();
            std::fs::write(file, text.replace(from, to)).unwrap();
        }
        assert!(edited > 0, "no statement has {from}");
        let out = probe().output().unwrap();
        let said = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        assert!(said.contains("the read check fails"), "{from}\n{said}");
        let wrong: BTreeSet<&str> = (said.lines())
            .filter(|l| l.contains(" of the answer: want ") && !l.contains("conformance: "))
            .filter_map(|l| l.trim().split('(').next())
            .collect();
        assert!(wrong.len() >= least, "{from}: {wrong:?}\n{said}");
    }
    for (file, text) in files.iter().zip(&written) {
        std::fs::write(file, text).unwrap();
    }
}

/// The files of `dir` whose names end with `end`.
fn files_of(dir: PathBuf, end: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    files
        .filter(|f| f.to_str().unwrap().ends_with(end))
        .collect()
}

/// Whether TypeScript's stores over SQLite, which need only Node, can run here.
fn node_sqlite() -> bool {
    let probe = ["-e", "require('node:sqlite')"];
    tools(&["tsc", "node"], CODEGEN)
        && found_or_skip(
            Command::new("node")
                .args(probe)
                .output()
                .unwrap()
                .status
                .success(),
            "node has no node:sqlite",
            CODEGEN,
        )
}

#[test]
fn typescript_sqlite_stores_pass_as_written() {
    if !node_sqlite() {
        return;
    }
    for model in MODELS[..3].iter().chain(&MODELS[11..]) {
        let dir = project(model, "sqlite", &[TS]);
        let types = dir.join("node_modules/@types/node");
        std::fs::create_dir_all(&types).unwrap();
        std::fs::rename(dir.join("node_sqlite.d.ts"), types.join("index.d.ts")).unwrap();
        check(&dir, 1, &[]);
        if *model == "numbered_ids" {
            // Each id meets the condition of its key, which the exported tables check.
            let driver = "stores/sqlite/numbered_ids.ts";
            std::fs::copy(fixtures().join(driver), dir.join("src/ts/numbered_ids.ts")).unwrap();
            export_schema(&dir, "sqlite");
            let args = ["--no-warnings", "src/ts/numbered_ids.ts", "schema.sql"];
            assert_eq!(run(&dir, "node", &args), "100 101\n0001 0002\n36 36\n");
        }
    }
}

/// One call writes a row and one whose key names it, and deletes both, with the foreign keys on;
/// an amount SQLite holds as `Inf` is refused, and the table is read after.
#[test]
fn rows_are_written_in_the_order_of_their_foreign_keys() {
    if !node_sqlite() {
        return;
    }
    let dir = project("key_order", "sqlite", &[TS]);
    let driver = "stores/sqlite/key_order.ts";
    std::fs::copy(fixtures().join(driver), dir.join("src/ts/key_order.ts")).unwrap();
    export_schema(&dir, "sqlite");
    let args = ["--no-warnings", "src/ts/key_order.ts", "schema.sql"];
    let said = "placed 1 1\nStoreFailed 1 1\n1200.5\ndropped 0 0\n";
    assert_eq!(run(&dir, "node", &args), said);
}

/// A delete marks the row of an entity with a `@soft_delete` column, under the foreign keys of the
/// exported schema: its child still names it, no call finds it again, and its unique values are
/// free for a new row. A row that a use case marked is found, and a delete removes it.
#[test]
fn a_delete_marks_the_row_of_a_soft_deleted_entity() {
    if !node_sqlite() {
        return;
    }
    let dir = project("soft_delete", "sqlite", &[TS]);
    let driver = "stores/sqlite/soft_delete.ts";
    std::fs::copy(fixtures().join(driver), dir.join("src/ts/soft_delete.ts")).unwrap();
    export_schema(&dir, "sqlite");
    let args = ["--no-warnings", "src/ts/soft_delete.ts", "schema.sql"];
    let said = "a second badge StoreFailed\n\
                take the badge ok 9999-99-99\n\
                another badge ok\n\
                a second attic StoreFailed\n\
                retire ok 9999-99-99T99:99:99.999999Z\n\
                retire again NotFound\n\
                book it NotFound\n\
                another attic ok 9999-99-99T99:99:99.999999Z null\n\
                call off ok 9999-99-99T99:99:99.999999Z\n\
                tear ok 9\n\
                trash ok 9999-99-99T99:99:99.999999Z\n\
                trash again ok\n\
                purge ok \n\
                retire a restored room ok\n";
    assert_eq!(run(&dir, "node", &args), said);
}

/// The check of the stores fails one that writes a column into another of its type, or a value
/// without its last digits.
#[test]
fn a_store_that_swaps_columns_or_cuts_values_fails() {
    if !node_sqlite() {
        return;
    }
    let dir = project("store_values", "sqlite", &[TS]);
    let file = dir.join("src/ts/svc/stores.ts");
    let stores = std::fs::read_to_string(&file).unwrap();
    let probe = |stores: &str| -> String {
        std::fs::write(&file, stores).unwrap();
        // `check --code=run` stops at a generated file that was edited.
        let mut node = Command::new("node");
        let out = node.current_dir(&dir).arg("src/ts/probe.ts").output();
        let out = out.unwrap();
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    };
    let passed = probe(&stores);
    assert!(!passed.contains("store check fails"), "{passed}");

    let line = |table: &str| -> &str {
        let insert = format!("INSERT INTO \"{table}\"");
        stores.lines().find(|l| l.contains(&insert)).unwrap()
    };
    let plan = line("Plan");
    let swap = |line: &str, a: &str, b: &str| -> String {
        let [a, b] = [a, b].map(|c| format!("\"{c}\""));
        let line = line.replacen(&a, "\"\"", 1).replacen(&b, &a, 1);
        line.replacen("\"\"", &b, 1)
    };
    let swapped = [
        ("low", "high"),
        ("net", "gross"),
        ("hot", "cold"),
        ("cold", "dry"),
        ("hot", "dry"),
        ("opened_at", "closed_at"),
        ("name", "memo"),
    ]
    .map(|(a, b)| (plan, swap(plan, a, b)));
    let grid = line("Grid");
    let keys = [("left", "right"), ("mid", "other")].map(|(a, b)| (grid, swap(grid, a, b)));
    let flat = line("Flat");
    let (cents, time) = ("AS INTEGER), ?)", "%H:%M:%S");
    let levy = line("Levy");
    let cut = [
        (levy, swap(levy, "price", "vat")),
        (
            flat,
            flat.replace(cents, "AS INTEGER), CAST(? AS INTEGER))"),
        ),
        (plan, plan.replacen(time, "00:00:00", 1)),
    ];
    for (line, broken) in swapped.into_iter().chain(keys).chain(cut) {
        assert_ne!(line, broken);
        let said = probe(&stores.replace(line, &broken));
        assert!(said.contains("store check fails"), "{broken}\n{said}");
    }
}

/// A row is found by any text of its key, `1` or `1.00`, by each step of a use case and by the event
/// one raises, and a text that is no number is a key too.
#[test]
fn stores_find_a_row_by_another_text_of_its_key() {
    if !node_sqlite() {
        return;
    }
    let postgres = drivers().then_some("postgres");
    for stores in ["memory", "sqlite"].into_iter().chain(postgres) {
        let dir = project("key_spellings", stores, &[TS]);
        std::fs::copy(
            fixtures().join("stores/keys.ts"),
            dir.join("src/ts/keys.ts"),
        )
        .unwrap();
        if stores == "postgres" {
            run(&dir, "npm", &["ci", "--silent", "--prefer-offline"]);
        }
        let said = run(&dir, "node", &["--no-warnings", "src/ts/keys.ts"]);
        assert_eq!(said, KEYS, "{stores}");
    }
}

/// Every store, in memory or not, gives back an amount with the digits of its column and a time with
/// six, rounded alike, and knows a row and an event by a key it rounded.
#[test]
fn every_store_rounds_alike() {
    if tools(&["cargo", "go", "tsc", "node"], CODEGEN) {
        rounds("memory", &[TS, RUST, GO]);
    }
    if !drivers() {
        return;
    }
    for stores in ["sqlite", "postgres"] {
        rounds(stores, &[TS, RUST, GO]);
        rounds(stores, &[SQLX]);
        if tools(&["sqlc"], CODEGEN) {
            rounds(stores, &[SQLC]);
        }
    }
}

/// Runs the program in each of `languages` over the stores of `stores`.
fn rounds(stores: &str, languages: &[&str]) {
    let kept = |l: &str| l.contains("stores = ");
    let dir = match languages {
        [one] if kept(one) => project_of("key_spellings", stores, one),
        _ => project("key_spellings", stores, languages),
    };
    let from = fixtures().join("stores");
    let write = |to: &str, text: &str| {
        let to = dir.join(to);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    };
    let copy = |file: &str, to: &str| {
        write(to, &std::fs::read_to_string(from.join(file)).unwrap());
    };
    let memory = stores == "memory";
    if !memory {
        export_schema(&dir, stores);
    }
    for language in languages {
        let sqlx = *language == SQLX;
        let (name, program, args): (&str, &str, &[&str]) = if *language == TS {
            copy("rounding.ts", "src/ts/rounding.ts");
            if memory {
                let text = "import { memoryDb } from \"./svc/stores.ts\";\nexport const prepared = async () => memoryDb();\n";
                write("src/ts/prepared.ts", text);
            } else {
                run(&dir, "npm", &["ci", "--silent", "--prefer-offline"]);
                copy("prepared.ts", "src/ts/prepared.ts");
                copy(&format!("{stores}/raw.ts"), "src/ts/raw.ts");
            }
            ("ts", "node", &["--no-warnings", "src/ts/rounding.ts"])
        } else if *language == RUST || sqlx {
            copy("rounding.rs", "src/bin/rounding/main.rs");
            if sqlx {
                copy("sqlx/prepared.rs", "src/bin/rounding/prepared.rs");
            } else if memory {
                let ready = "use std::future::{Future, ready};\nuse std::pin::pin;\nuse std::task::{Context, Waker};\nuse shop::svc::db::Database;\nmacro_rules! ran { ($call:expr) => { $call.unwrap() }; }\npub fn run(program: impl Future<Output = ()>) {\n    assert!(pin!(program).poll(&mut Context::from_waker(Waker::noop())).is_ready());\n}\npub fn prepared() -> impl Future<Output = Database> { ready(Database::default()) }\n";
                write("src/bin/rounding/prepared.rs", ready);
            } else {
                copy("prepared.rs", "src/bin/rounding/prepared.rs");
                copy(&format!("{stores}/raw.rs"), "src/bin/rounding/raw.rs");
            }
            (
                "rust",
                "cargo",
                &["run", "--quiet", "--bin", "rounding", "--"],
            )
        } else {
            copy("rounding.go", "src/go/cmd/main.go");
            // Else `go run` prints what it downloads among what the program says.
            run(&dir, "go", &["mod", "download"]);
            if memory {
                let text = "package main\n\nimport \"example.com/shop/src/go/svc\"\n\nfunc prepared() svc.Database { return svc.NewDatabase() }\n";
                write("src/go/cmd/prepared.go", text);
            } else {
                copy("prepared.go", "src/go/cmd/prepared.go");
                if *language == SQLC && stores == "postgres" {
                    let driver = "package main\n\nimport _ \"github.com/jackc/pgx/v5/stdlib\"\n";
                    write("src/go/cmd/driver.go", driver);
                }
            }
            let driver = if stores == "sqlite" { "sqlite" } else { "pgx" };
            ("go", "go", &["run", "./src/go/cmd", driver])
        };
        let said = if memory {
            run(&dir, program, args)
        } else {
            let (url, before) =
                database(&dir, stores, &format!("round_{name}_{}", languages.len()));
            run(
                &dir,
                program,
                &[args, &[url.as_str(), before.as_str()]].concat(),
            )
        };
        assert_eq!(said, ROUNDED, "{stores}: {language}");
    }
}

fn drivers() -> bool {
    let asked = std::env::var("RDRA_STORE_DRIVERS").as_deref() == Ok("1");
    if !asked {
        println!("skipped: RDRA_STORE_DRIVERS is not 1");
    }
    asked && tools(&["cargo", "go", "npm", "tsc", "node"], CODEGEN)
}

#[test]
fn sqlite_stores_pass_as_written() {
    if drivers() {
        pass_as_written("sqlite");
    }
}

#[test]
fn postgres_stores_pass_as_written() {
    if drivers() {
        std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL names a PostgreSQL server");
        pass_as_written("postgres");
    }
}

#[test]
fn sqlx_sqlite_stores_pass_as_written() {
    if drivers() {
        sqlx_passes_as_written("sqlite");
    }
}

#[test]
fn sqlx_postgres_stores_pass_as_written() {
    if drivers() {
        std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL names a PostgreSQL server");
        sqlx_passes_as_written("postgres");
    }
}

/// The async stores of `stores = "sqlx"` over the database `dialect`.
fn sqlx_passes_as_written(dialect: &str) {
    let fixtures = fixtures();
    let sqlx = fixtures.join("stores/sqlx");
    for model in MODELS
        .iter()
        .copied()
        .chain(["typed_queries", "reads", "read_rows"])
        .filter(chosen)
    {
        let dir = std::env::temp_dir()
            .join(format!("rdra-ish-code-stores-{}", std::process::id()))
            .join(format!("{}-sqlx-{dialect}", model.replace('/', "-")));
        for d in ["model", ".git", "src/svc", "src/bin", "tests"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        // Not `fs::copy`, which keeps the file's old time on macOS: cargo then takes a file that
        // replaces a generated one for unchanged, and builds on the generated one.
        let copy = |from: PathBuf, to: &str| {
            std::fs::write(dir.join(to), std::fs::read(from).unwrap()).unwrap();
        };
        copy(sqlx.join(dialect).join("Cargo.toml"), "Cargo.toml");
        copy(sqlx.join(dialect).join("Cargo.lock"), "Cargo.lock");
        let mut source = std::fs::read_to_string(fixtures.join(format!("{model}.rdra"))).unwrap();
        if model == "store_names" {
            // TypeScript refuses this name, so the shared model cannot have it.
            source.push_str(
                "entity Result \"Result\" {\n  id: Int @pk\n  score: Money\n}\n\
                 usecase AddResult \"Add Result\"\ncreates(AddResult, Result)\n",
            );
        }
        std::fs::write(dir.join("model/m.rdra"), source).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub mod domain;\npub mod svc;\n").unwrap();
        let table = format!("async = true\nstores = \"sqlx\"\ndialect = \"{dialect}\"\n");
        std::fs::write(
            dir.join("model/rdra.toml"),
            format!("[model]\nname = \"m\"\n{RUST}{table}conformance_states = 256\n"),
        )
        .unwrap();
        let bin = env!("CARGO_BIN_EXE_rdra-ish");
        run(&dir, bin, &["codegen", "model", "--code"]);
        let files = ["src/svc/stores.rs", "src/svc/reads.rs"].map(|f| dir.join(f));
        let texts: Vec<(&PathBuf, String)> = (files.iter())
            .filter_map(|f| Some((f, std::fs::read_to_string(f).ok()?)))
            .collect();
        for (file, text) in &texts {
            let denied = "#![deny(warnings, clippy::all, missing_docs)]";
            std::fs::write(file, format!("{denied}\n{text}")).unwrap();
        }
        run(&dir, "cargo", &["clippy", "--quiet"]);
        for (file, text) in texts {
            std::fs::write(file, text).unwrap();
        }
        check_with_reads(&dir, &[]);
        if model == "reads" {
            broken_reads_fail(&files_of(dir.join("src/svc/sql/reads"), ".sql"), &|| {
                let mut cargo = Command::new("cargo");
                cargo.current_dir(&dir);
                cargo.env("CARGO_TARGET_DIR", dir.join("../target"));
                cargo.args(["test", "--quiet", "--test", "probe"]);
                cargo
            });
        }

        let program = match (model, dialect) {
            ("skeletons/shop", _) => {
                copy(sqlx.join("pay.rs"), "src/svc/pay.rs");
                "main.rs"
            }
            ("races", "postgres") => "races.rs",
            ("reads", _) => "reads.rs",
            _ => continue,
        };
        // The projects share a target directory, where the test of the other database writes its
        // program at the same time: each has a name of its own.
        let bin = format!("program_{dialect}");
        copy(sqlx.join(program), &format!("src/bin/{bin}.rs"));
        export_schema(&dir, dialect);
        let (url, before) = database(&dir, dialect, &format!("sqlx_{}", &program[..4]));
        let args = ["run", "--quiet", "--bin", &bin, "--", &url, &before];
        let expected = match program {
            "main.rs" => SHOP,
            "reads.rs" => READS,
            _ => RACES,
        };
        assert_eq!(run(&dir, "cargo", &args), expected);
    }
}

#[test]
fn sqlx_checked_sqlite_stores_pass_as_written() {
    if drivers() {
        sqlx_checks_when_it_compiles("sqlite");
    }
}

#[test]
fn sqlx_checked_postgres_stores_pass_as_written() {
    if drivers() {
        std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL names a PostgreSQL server");
        sqlx_checks_when_it_compiles("postgres");
    }
}

/// The stores of `sqlx_checked = true` compile and pass over a database of the exported schema and
/// over what `sqlx` keeps of it, and do not compile over another.
fn sqlx_checks_when_it_compiles(dialect: &str) {
    let bin = env!("CARGO_BIN_EXE_rdra-ish");
    let stores = fixtures().join("stores/sqlx/checked");
    for model in [
        "skeletons/shop",
        "typed_queries",
        "reads",
        "read_rows",
        "key_spellings",
        "derived",
        "own_names",
    ] {
        let dir = project_of(model, dialect, SQLX_CHECKED);
        // A crate of its own: the project's does not compile before the database is there.
        let tool = dir.join("apply");
        std::fs::create_dir_all(tool.join("src")).unwrap();
        std::fs::copy(dir.join("Cargo.lock"), tool.join("Cargo.lock")).unwrap();
        // A name of its own in the target directory that the test of the other database shares,
        // or `cargo run` may start the program that one has just written.
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let named = format!("[[bin]]\nname = \"apply_{dialect}\"\npath = \"src/main.rs\"\n");
        std::fs::write(tool.join("Cargo.toml"), format!("{manifest}\n{named}")).unwrap();
        let database_ty = match dialect {
            "sqlite" => "Sqlite",
            _ => "Postgres",
        };
        let source = std::fs::read_to_string(stores.join("apply.rs")).unwrap();
        let source = source.replace("DATABASE", database_ty);
        std::fs::write(tool.join("src/main.rs"), source).unwrap();
        let (url, before) = database(&dir, dialect, &format!("ck_{}", model.replace('/', "_")));
        let url = match dialect {
            "sqlite" => format!("sqlite://{url}?mode=rwc"),
            _ => url,
        };
        let apply = |files: &[&str]| {
            let target = dir.join("../target");
            let args = [
                "run",
                "--quiet",
                "--manifest-path",
                "apply/Cargo.toml",
                "--",
            ];
            let args = [&args[..], &[&url], files].concat();
            let target = target.to_str().unwrap();
            let (passed, all) = ran(&dir, "cargo", &args, &[("CARGO_TARGET_DIR", target)]);
            assert!(passed, "{files:?}\n{all}");
        };
        export_schema(&dir, dialect);
        std::fs::write(dir.join("before.sql"), before).unwrap();
        let mut files = vec!["before.sql", "schema.sql"];
        let own = "src/svc/sql/store_schema.sql";
        files.extend(dir.join(own).is_file().then_some(own));
        apply(&files);

        let kept = dir.join(".sqlx");
        std::fs::create_dir_all(&kept).unwrap();
        // What `cargo sqlx prepare` runs a build with.
        let live = [
            ("DATABASE_URL", url.as_str()),
            ("SQLX_OFFLINE_DIR", kept.to_str().unwrap()),
        ];
        check_with_reads(&dir, &live);
        let clippy = ["clippy", "--quiet", "--", "-D", "clippy::all"];
        let (passed, all) = ran(&dir, "cargo", &clippy, &live);
        assert!(passed && !all.contains("src/svc"), "{all}");
        // No database: the build reads what the one before kept.
        check_with_reads(&dir, &[]);
        if model != "typed_queries" {
            continue;
        }

        std::fs::remove_dir_all(&kept).unwrap();
        let refused = |env: &[(&str, &str)], why: &str| {
            let (passed, all) = ran(&dir, bin, &["check", "model", "--code=build"], env);
            assert!(!passed, "{why}\n{all}");
            let found = (all.lines()).find(|l| l.starts_with("error[CodeSqlUntyped]"));
            assert!(found.is_some_and(|l| l.contains(why)), "{why}\n{all}");
        };
        refused(&[], "set `DATABASE_URL`");
        let mut changes = vec![(
            r#"ALTER TABLE "sales" RENAME COLUMN "note" TO "remark""#,
            r#"ALTER TABLE "sales" RENAME COLUMN "remark" TO "note""#,
            "note",
        )];
        if dialect == "postgres" {
            changes.push((
                r#"ALTER TABLE "sales" ALTER COLUMN "items" DROP NOT NULL"#,
                r#"ALTER TABLE "sales" ALTER COLUMN "items" SET NOT NULL"#,
                "Option<i64>",
            ));
        }
        for (change, back, why) in changes {
            std::fs::write(dir.join("change.sql"), change).unwrap();
            apply(&["change.sql"]);
            // No file changed since the build that passed.
            refused(&live[..1], why);
            std::fs::write(dir.join("change.sql"), back).unwrap();
            apply(&["change.sql"]);
        }
        let manifest = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        let without = manifest.replacen("\"macros\"", "\"derive\"", 1);
        std::fs::write(dir.join("Cargo.toml"), without).unwrap();
        refused(&live[..1], "no macros of `sqlx`");
    }
}

#[test]
fn sqlc_sqlite_stores_pass_as_written() {
    if drivers() && tools(&["sqlc"], CODEGEN) {
        sqlc_passes_as_written("sqlite");
    }
}

#[test]
fn sqlc_postgres_stores_pass_as_written() {
    if drivers() && tools(&["sqlc"], CODEGEN) {
        std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL names a PostgreSQL server");
        sqlc_passes_as_written("postgres");
    }
}

/// The Go stores of `stores = "sqlc"` over the database `dialect`, with the code `sqlc` makes of
/// their statements.
fn sqlc_passes_as_written(dialect: &str) {
    let fixtures = fixtures();
    for model in (MODELS.iter().copied())
        .chain([
            "typed_queries",
            "reads",
            "read_rows",
            "key_spellings",
            "stores/sqlc/names",
        ])
        .filter(chosen)
    {
        let dir = std::env::temp_dir()
            .join(format!("rdra-ish-code-stores-{}", std::process::id()))
            .join(format!("{}-sqlc-{dialect}", model.replace('/', "-")));
        for d in ["model", ".git", "src/go/domain", "src/go/svc", "src/go/cmd"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let copy = |from: &str, to: &str| {
            std::fs::copy(fixtures.join(from), dir.join(to)).unwrap();
        };
        copy(&format!("stores/{dialect}/go.mod"), "go.mod");
        copy(&format!("stores/{dialect}/go.sum"), "go.sum");
        copy(&format!("{model}.rdra"), "model/m.rdra");
        let table = format!("stores = \"sqlc\"\ndialect = \"{dialect}\"\n");
        std::fs::write(
            dir.join("model/rdra.toml"),
            format!("[model]\nname = \"m\"\n{GO}{table}conformance_states = 256\n"),
        )
        .unwrap();
        let bin = env!("CARGO_BIN_EXE_rdra-ish");
        let said = run(&dir, bin, &["codegen", "model", "--code"]);
        assert!(said.contains("run `sqlc generate`"), "{said}");
        run(&dir.join("src/go/svc"), "sqlc", &["generate"]);
        let said = run(&dir, bin, &["codegen", "model", "--code"]);
        assert!(!said.contains("run `sqlc generate`"), "{said}");
        run(&dir, "go", &["vet", "./src/go/domain", "./src/go/svc/..."]);
        assert_eq!(run(&dir, "gofmt", &["-l", "."]), "");
        check_with_reads(&dir, &[]);
        if model == "reads" {
            broken_reads_fail(&[dir.join("src/go/svc/sqlcgen/reads.sql.go")], &|| {
                let mut go = Command::new("go");
                go.current_dir(&dir).args(["test", "./src/go/svc"]);
                go.env("GOTOOLCHAIN", "auto");
                go
            });
        }

        let (program, expected) = match (model, dialect) {
            ("skeletons/shop", _) => {
                let pay = std::fs::read_to_string(fixtures.join("skeletons/go/pay.go")).unwrap();
                let pay = pay.replace("example.com/shop/domain", "example.com/shop/src/go/domain");
                std::fs::write(dir.join("src/go/svc/pay.go"), pay).unwrap();
                ("main.go", SHOP)
            }
            ("races", "postgres") => ("postgres/races.go", RACES),
            ("reads", _) => ("sqlc/reads.go", GO_READS),
            ("key_spellings", _) => ("sqlc/keys.go", KEYS),
            _ => continue,
        };
        copy(&format!("stores/{program}"), "src/go/cmd/main.go");
        copy(&format!("stores/sqlc/{dialect}.go"), "src/go/cmd/handle.go");
        assert_eq!(run(&dir, "gofmt", &["-l", "src/go/cmd"]), "");
        export_schema(&dir, dialect);
        let schema = format!("sqlc_{}", model.replace('/', "_"));
        let (url, before) = database(&dir, dialect, &schema);
        let driver = if dialect == "sqlite" { "sqlite" } else { "pgx" };
        let args = ["run", "./src/go/cmd", driver, &url, &before];
        assert_eq!(run(&dir, "go", &args), expected);
    }
}

#[test]
fn reylo_sqlite_stores_pass_as_written() {
    if drivers() && reylo_runs() {
        reylo_passes_as_written("sqlite");
    }
}

#[test]
fn reylo_postgres_stores_pass_as_written() {
    if drivers() && reylo_runs() {
        std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL names a PostgreSQL server");
        reylo_passes_as_written("postgres");
    }
}

/// Whether Node is one `reylo` runs on.
fn reylo_runs() -> bool {
    let new = "process.exit(Number(process.versions.node.split('.')[0]) >= 24 ? 0 : 1)";
    tools(&["node", "npm"], CODEGEN)
        && found_or_skip(
            (Command::new("node").args(["-e", new]).status().unwrap()).success(),
            "node is older than 24",
            CODEGEN,
        )
}

/// The TypeScript stores of `stores = "reylo"` over the database `dialect`, with the types the
/// development database gives their statements.
fn reylo_passes_as_written(dialect: &str) {
    let fixtures = fixtures();
    let root = std::env::temp_dir()
        .join(format!("rdra-ish-code-stores-{}", std::process::id()))
        .join(format!("reylo-{dialect}"));
    std::fs::create_dir_all(&root).unwrap();
    // One `node_modules` above every project, which pins the compiler too.
    for file in ["package.json", "package-lock.json"] {
        let from = fixtures.join(format!("stores/reylo/{dialect}/{file}"));
        std::fs::copy(from, root.join(file)).unwrap();
    }
    let install = ["ci", "--silent", "--prefer-offline", "--ignore-scripts"];
    run(&root, "npm", &install);

    let more = [
        "typed_queries",
        "reads",
        "read_rows",
        "covered_types",
        "key_spellings",
        "stores/sqlc/names",
        "stores/reylo/names",
    ];
    for model in MODELS.iter().copied().chain(more).filter(chosen) {
        let dir = root.join(model.replace('/', "-"));
        for d in ["model", ".git", "src/ts/svc"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let copy = |from: &str, to: &str| {
            std::fs::copy(fixtures.join(from), dir.join(to)).unwrap();
        };
        copy(&format!("{model}.rdra"), "model/m.rdra");
        copy(&format!("stores/{dialect}/raw.ts"), "src/ts/raw.ts");
        copy("stores/reylo/dev.ts", "src/ts/dev.ts");
        std::fs::copy(root.join("package.json"), dir.join("package.json")).unwrap();
        let options = std::fs::read_to_string(fixtures.join("stores/tsconfig.json")).unwrap();
        let mapped = "\"contentMappers\": [{ \"package\": \"reylo\" }],\n  \"include\"";
        std::fs::write(
            dir.join("tsconfig.json"),
            options.replace("\"include\"", mapped),
        )
        .unwrap();
        let table = format!("stores = \"reylo\"\ndialect = \"{dialect}\"\n");
        std::fs::write(
            dir.join("model/rdra.toml"),
            format!("[model]\nname = \"m\"\n{TS}{table}conformance_states = 256\n"),
        )
        .unwrap();
        let bin = env!("CARGO_BIN_EXE_rdra-ish");
        run(&dir, bin, &["codegen", "model", "--code"]);

        export_schema(&dir, dialect);
        let named = model.replace('/', "_");
        let (url, before) = database(&dir, dialect, &format!("reylo_dev_{named}"));
        run(&dir, "node", &["src/ts/dev.ts", &url, &before]);
        let url = match dialect {
            "sqlite" => format!("sqlite:{url}"),
            _ => url,
        };
        std::fs::write(dir.join(".reylo.yaml"), format!("direct_url: {url}\n")).unwrap();
        check_with_reads(&dir, &[]);
        if model == "reads" {
            broken_reads_fail(&files_of(dir.join("src/ts/svc/sql/reads"), ".sql"), &|| {
                let mut node = Command::new("node");
                let probe = ["--import", "reylo/register", "src/ts/probe.ts"];
                node.current_dir(&dir).args(probe);
                node
            });
        }

        let (program, expected) = match (model, dialect) {
            ("skeletons/shop", _) => {
                copy("skeletons/ts/pay.ts", "src/ts/svc/pay.ts");
                ("main.ts", SHOP)
            }
            ("races", "postgres") => ("reylo/races.ts", RACES),
            ("reads", _) => ("reylo/reads.ts", TS_READS),
            ("key_spellings", _) => ("keys.ts", KEYS),
            _ => continue,
        };
        copy(&format!("stores/{program}"), "src/ts/main.ts");
        run(&dir, "tsc", &["-p", ".", "--runExternalCode"]);
        let said = |program: &str| {
            let (url, before) = database(&dir, dialect, &format!("reylo_{named}"));
            let main = ["--import", "reylo/register", program];
            run(&dir, "node", &[&main[..], &[&url, &before]].concat())
        };
        assert_eq!(said("src/ts/main.ts"), expected);
        if model == "key_spellings" {
            copy("stores/rounding.ts", "src/ts/rounding.ts");
            copy("stores/prepared.ts", "src/ts/prepared.ts");
            assert_eq!(said("src/ts/rounding.ts"), ROUNDED);
        }
    }
}

/// What the programs of the shop print.
const SHOP: &str = "placed 1 2 3 4 5 6 7 8 9 10 11 12\n\
                    paid ok NotEnabled NotEnabled\n\
                    NotFound\n\
                    paid at 2026-12-25T00:30:00.250Z\n";

/// What the programs of the rounding print.
const ROUNDED: &str = "1.001 3 2026-11-07T09:00:00.123457Z\n\
                       -1.001 -3 2027-01-01T00:00:00Z\n\
                       1673.935 99 2027-01-01T00:00:00Z\n\
                       0.000 0 2028-02-29T00:30:00Z\n\
                       null 100 2026-11-07T09:00:00Z\n\
                       true false 2.68 true\n\
                       true false 2026-11-07T09:00:00.123457Z true\n";

/// What the program of the keys prints: a second row of one key and a step run twice are refused.
const KEYS: &str = "1: ok NotEnabled ok ok NotEnabled ok\n\
                    -0.5: ok NotEnabled ok ok NotEnabled ok\n\
                    2026-11-07T09:00Z: ok NotEnabled ok ok NotEnabled ok\n\
                    2026-11-07T09:00:00.25Z: ok NotEnabled ok ok NotEnabled ok\n\
                    1: ok ok ok ok\n\
                    1.00: ok ok ok ok\n\
                    tokyo: ok ok ok ok\n";

/// What the program of the reads prints.
const READS: &str = "pages of 72 72 72\n\
                     12 visits, 9.50 10.00 10.01\n\
                     slots 9 8 7 6 5 4 3 2 1\n\
                     no rank: 18\n\
                     MemberApiMemberQuery { team_id: TeamId(1), email: [REDACTED] }\n\
                     MemberApiMemberItem { mail: [REDACTED], limit: 1, joinedOn: Date(\"2026-12-02\"), limit_2: None, paid: None }\n\
                     18 parcels, 180.06\n";

/// The same in Go, whose rows of `sqlc` keep a marked column from print too.
const GO_READS: &str = "pages of 72 72 72\n\
                        12 visits, 9.50 10.00 10.01\n\
                        slots 9 8 7 6 5 4 3 2 1\n\
                        no rank: 18\n\
                        MemberApiMemberQuery{TeamId:1 Email:[REDACTED]}\n\
                        MemberApiMemberItem{Mail:[REDACTED] Limit:1 JoinedOn:2026-12-02 Limit2:<nil> Paid:<nil>}\n\
                        MemberApiMemberParams{TeamID:1 Email:[REDACTED]}\n\
                        18 parcels, 180.06\n";

/// The same in TypeScript, whose rows of a read are plain objects.
const TS_READS: &str = "pages of 72 72 72\n\
                        12 visits, 9.50 10.00 10.01\n\
                        slots 9 8 7 6 5 4 3 2 1\n\
                        no rank: 18\n\
                        18 parcels, 180.06\n";

/// What the programs of the races print.
const RACES: &str = "first ok, second ok\n\
                     first ok, second Rejected\n\
                     first ok, second ok inserted false\n";

fn pass_as_written(stores: &str) {
    for model in MODELS.iter().copied().filter(chosen) {
        let dir = project(model, stores, &[TS, RUST, GO]);
        std::fs::remove_file(dir.join("node_sqlite.d.ts")).unwrap();
        run(&dir, "npm", &["ci", "--silent", "--prefer-offline"]);
        run(&dir, "tsc", &[]);
        run(&dir, "go", &["vet", "./..."]);
        assert_eq!(run(&dir, "gofmt", &["-l", "."]), "");
        check(&dir, 3, &[]);
        if model == MODELS[0] {
            runs_over_the_exported_schema(&dir, stores);
        }
        if model == "many_stock" && stores == "postgres" {
            more_rows_take_no_more_statements(&dir, "lines", &ORDER_OF_LINES);
        }
        if model == "lookups" && stores == "postgres" {
            more_rows_take_no_more_statements(&dir, "lookups", &LEAVE);
        }
        if model == "each_rows" && stores == "postgres" {
            more_rows_take_no_more_statements(&dir, "each", &POST);
            let said = side_by_side(&dir, "each_races");
            let expected = "first ok, second NotEnabled\naccount 2 ok\npost ok\n\
                            balance 2\nbalance 1\n";
            assert_eq!(said, expected);
        }
        if model == "role_rows" && stores == "postgres" {
            let expected = "account 2 ok\nsettle ok\nfirst ok, second ok\nself NotEnabled\n\
                            balance 1\nbalance 5\n";
            assert_eq!(side_by_side(&dir, "role_races"), expected);
        }
        if model == "total_rows" && stores == "postgres" {
            let expected = "first ok, second Rejected\nfirst ok, second NotEnabled\n\
                            active 1\nreceipts 1\n";
            assert_eq!(side_by_side(&dir, "total_races"), expected);
        }
        if model == "many_soft_delete" && stores == "postgres" {
            let program = fixtures().join("stores/postgres/retired.ts");
            std::fs::copy(program, dir.join("src/ts/retired.ts")).unwrap();
            run(&dir, "tsc", &[]);
            let said = run(&dir, "node", &["src/ts/retired.ts"]);
            let expected = "with 2 3 NotFound\nwith 3 ok\nchange all false\n\
                            close Rejected\nclose Rejected\nclose ok\n";
            assert_eq!(said, expected);
        }
        if model == "races" && stores == "postgres" {
            assert_eq!(side_by_side(&dir, "races"), RACES);
        }
    }
}

/// The typed queries of the stores and of the declared reads, with the values as the database's
/// own types: PostgreSQL infers for every parameter and column the type the query says it has,
/// and SQLite prepares each and returns its columns.
#[test]
fn typed_queries_have_the_types_the_databases_infer() {
    if !drivers() {
        return;
    }
    for (stores, dialect) in [("postgres", Dialect::Postgres), ("sqlite", Dialect::Sqlite)] {
        let mut models = Vec::new();
        let mut count = 0;
        for model in MODELS.iter().chain(&["typed_queries", "reads"]) {
            let file = fixtures().join(format!("{model}.rdra"));
            let model = rdra_ish_core::load_project(std::slice::from_ref(&file), None)
                .unwrap()
                .model;
            let (own, queries) = typed_queries(&model, dialect);
            count += queries.len();
            let schema = SqlEmitter { dialect }.emit(&model, &View::whole()).unwrap();
            models.push(json!({
                "schema": schema,
                "own": own,
                "queries": queries.iter().map(|q| in_json(&model, q)).collect::<Vec<_>>(),
            }));
        }
        let dir = std::env::temp_dir()
            .join(format!("rdra-ish-code-stores-{}", std::process::id()))
            .join(format!("typed-queries-{stores}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        for file in ["go.mod", "go.sum", "typed_queries.go"] {
            let from = fixtures().join("stores").join(stores).join(file);
            std::fs::copy(from, dir.join(file)).unwrap();
        }
        std::fs::write(dir.join("models.json"), Value::from(models).to_string()).unwrap();
        let (url, _) = database(&dir, stores, "typed");
        // Built first: Go reports the drivers it downloads, which is not the program's output.
        run(
            &dir,
            "go",
            &["build", "-o", "typed_queries", "typed_queries.go"],
        );
        let said = run(&dir, "./typed_queries", &[&url]);
        assert_eq!(said, format!("{count} queries\n"), "{stores}");
    }
}

/// The stores' own tables, and the queries of the stores and of the reads.
fn typed_queries(model: &SemanticModel, dialect: Dialect) -> (Vec<String>, Vec<TypedQuery>) {
    let domain = build_with(model, Some(&CheckRun::DEFAULT), true, &|_| None).unwrap();
    let tables = StoreTables::new(model, dialect).unwrap();
    let (own, mut queries) = skeleton::store_queries(&domain, &tables, Wire::Native);
    assert!(!queries.is_empty());
    queries.extend(read_queries(model, dialect));
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    for q in &queries {
        *names.entry(&q.name).or_default() += 1;
        let mut params: BTreeMap<&str, usize> = BTreeMap::new();
        for p in &q.params {
            *params.entry(&p.name).or_default() += 1;
        }
        params.retain(|_, n| *n > 1);
        assert!(params.is_empty(), "{}: duplicate params {params:?}", q.name);
        let mut results: BTreeMap<&str, usize> = BTreeMap::new();
        for c in &q.result {
            *results.entry(&c.name).or_default() += 1;
        }
        results.retain(|_, n| *n > 1);
        assert!(
            results.is_empty(),
            "{}: duplicate result columns {results:?}",
            q.name
        );
    }
    names.retain(|_, n| *n > 1);
    assert!(names.is_empty(), "{names:?}");
    (own, queries)
}

fn in_json(model: &SemanticModel, q: &TypedQuery) -> Value {
    let value = |name: &str, ty: &ValueType, nullable: bool| {
        let of = |entity: &str, column: &str| {
            let mut entities = model.entities.values();
            let entity = entities.find(|e| e.id == entity).unwrap();
            (entity.table_name().to_string(), column.to_string())
        };
        let (kind, (table, column)) = match ty {
            ValueType::Column { entity, column } => ("column", of(entity, column)),
            ValueType::Sum { entity, column } => ("sum", of(entity, column)),
            ValueType::Text => ("text", Default::default()),
            ValueType::Int => ("integer", Default::default()),
            ValueType::Count => ("bigint", Default::default()),
            ValueType::Bool => ("boolean", Default::default()),
        };
        json!({ "name": name, "kind": kind, "table": table, "column": column, "nullable": nullable })
    };
    json!({
        "name": q.name,
        "sql": q.sql,
        "params": q.params.iter().map(|p| value(&p.name, &p.ty, p.nullable)).collect::<Vec<_>>(),
        "result": q.result.iter().map(|c| value(&c.name, &c.ty, c.nullable)).collect::<Vec<_>>(),
    })
}

/// The shop with its one open value written, over the tables `export --kind sql` writes.
fn runs_over_the_exported_schema(dir: &Path, stores: &str) {
    let fixtures = fixtures();
    let copy = |from: &str, to: &str| {
        std::fs::create_dir_all(dir.join(to).parent().unwrap()).unwrap();
        let text = std::fs::read_to_string(fixtures.join(from)).unwrap();
        let text = text.replace("example.com/shop/domain", "example.com/shop/src/go/domain");
        std::fs::write(dir.join(to), text).unwrap();
    };
    copy("skeletons/ts/pay.ts", "src/ts/svc/pay.ts");
    copy("skeletons/rust/pay.rs", "src/svc/pay.rs");
    copy("skeletons/go/pay.go", "src/go/svc/pay.go");
    copy("stores/main.ts", "src/ts/main.ts");
    copy("stores/main.rs", "src/bin/shop/main.rs");
    copy("stores/main.go", "src/go/cmd/main.go");
    copy(&format!("stores/{stores}/raw.ts"), "src/ts/raw.ts");
    copy(&format!("stores/{stores}/raw.rs"), "src/bin/shop/raw.rs");
    export_schema(dir, stores);
    run(dir, "tsc", &[]);

    let driver = if stores == "sqlite" { "sqlite" } else { "pgx" };
    let programs: [(&str, &str, &[&str]); 3] = [
        ("ts", "node", &["--no-warnings", "src/ts/main.ts"]),
        ("rust", "cargo", &["run", "--quiet", "--bin", "shop", "--"]),
        ("go", "go", &["run", "./src/go/cmd", driver]),
    ];
    for (lang, program, args) in programs {
        let (url, before) = database(dir, stores, lang);
        let args = [args, &[url.as_str(), before.as_str()]].concat();
        assert_eq!(run(dir, program, &args), SHOP, "{lang}");
    }
}

/// What the program `name` says of calls at one time. PostgreSQL runs them at `READ COMMITTED`: the
/// locks of the stores alone keep what a condition read true until its call commits.
fn side_by_side(dir: &Path, name: &str) -> String {
    let main = dir.join("src/go/cmd/main.go");
    std::fs::create_dir_all(main.parent().unwrap()).unwrap();
    std::fs::copy(fixtures().join(format!("stores/postgres/{name}.go")), main).unwrap();
    export_schema(dir, "postgres");
    let (url, before) = database(dir, "postgres", name);
    run(dir, "go", &["run", "./src/go/cmd", "pgx", &url, &before])
}

/// The program `name` of `fixtures/codegen/stores/postgres/` makes a call over 1, 2 and 20 rows. One
/// over 20 takes the statements of one over 2, `expected`, in every language: what the rows read is
/// read by one statement a table, and so is what they write.
fn more_rows_take_no_more_statements(dir: &Path, name: &str, expected: &[&str]) {
    let said = |file: &str, at: &str, print: &str, program: (&str, &str), run_it: &[&str]| {
        let db = dir.join(file);
        let text = std::fs::read_to_string(&db).unwrap();
        assert!(text.contains(at), "{text}");
        std::fs::write(&db, text.replacen(at, &format!("{print}{at}"), 1)).unwrap();
        let main = dir.join(program.1);
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        std::fs::copy(
            fixtures().join(format!("stores/postgres/{name}.{}", program.0)),
            main,
        )
        .unwrap();
        let said = run(dir, run_it[0], &run_it[1..]);
        std::fs::write(&db, text).unwrap();
        let calls: Vec<Vec<String>> = (said.split("-- ").skip(1))
            .map(|call| {
                let statements = call.lines().skip(1);
                // What a statement does, and the first table it names.
                let brief = |sql: &str| {
                    let verb = sql.split(' ').next().unwrap_or_default();
                    let table = ["FROM \"", "INTO \"", "UPDATE \"", "nextval('\""].iter();
                    let table = table.filter_map(|p| sql.split_once(p)?.1.split('"').next());
                    format!("{verb} {}", table.into_iter().next().unwrap_or("?"))
                };
                statements.map(brief).collect()
            })
            .collect();
        assert_eq!(calls.len(), 3, "{said}");
        calls
    };
    let ts = said(
        "src/ts/svc/db.ts",
        "          try {\n            return (await client.query(",
        "          console.log(text.replaceAll(\"\\n\", \" \"));\n",
        ("ts", &format!("src/ts/{name}.ts")),
        &["node", &format!("src/ts/{name}.ts")],
    );
    let rust = said(
        "src/svc/db.rs",
        "        let params: Vec<&(dyn ToSql + Sync)>",
        "        println!(\"{}\", sql.replace('\\n', \" \"));\n",
        ("rs", &format!("src/bin/{name}.rs")),
        &["cargo", "run", "--quiet", "--bin", name],
    );
    let go = said(
        "src/go/svc/db.go",
        "\trows, err := t.tx.QueryContext(",
        "\tos.Stdout.WriteString(query + \"\\n\")\n",
        ("go", &format!("src/go/{name}/main.go")),
        &["go", "run", &format!("./src/go/{name}")],
    );
    for (lang, calls) in [("TypeScript", ts), ("Rust", rust), ("Go", go)] {
        assert_eq!(calls[1], calls[2], "{lang}");
        assert_eq!(calls[1], expected, "{lang}");
    }
}

/// The statements of an order of several lines: the product of the first line, the ids of the
/// lines and of the order, the products of the other lines, and what the call writes.
const ORDER_OF_LINES: [&str; 7] = [
    "SELECT Product",
    "SELECT Line_rdra_id",
    "SELECT Order_rdra_id",
    "SELECT Product",
    "INSERT Order",
    "INSERT Line",
    "UPDATE Product",
];

/// The statements of a batch that is posted: the batch is locked and read, its entries, the accounts
/// they name, and then what the call writes.
const POST: [&str; 7] = [
    "SELECT Batch",
    "SELECT Batch",
    "SELECT Entry",
    "SELECT Account",
    "UPDATE Batch",
    "UPDATE Entry",
    "UPDATE Account",
];

/// The statements of a member that leaves: a table is read by one, and the rows that others refer to
/// are locked by one more; then the write.
const LEAVE: [&str; 8] = [
    "SELECT Member",
    "SELECT Member",
    "SELECT Session",
    "SELECT Session",
    "SELECT Grant",
    "SELECT Grant",
    "SELECT Token",
    "UPDATE Member",
];

fn export_schema(dir: &Path, stores: &str) {
    let args = ["export", "--kind", "sql", "--dialect", stores, "model"];
    let args = [&args[..], &["-o", "schema.sql"]].concat();
    run(dir, env!("CARGO_BIN_EXE_rdra-ish"), &args);
}

/// An empty database for the program in `lang`, and the statement to run there first: a file, or
/// a schema of the server's.
fn database(dir: &Path, stores: &str, lang: &str) -> (String, String) {
    if stores == "sqlite" {
        let file = dir.join(format!("{lang}.db"));
        return (file.to_str().unwrap().to_string(), "SELECT 1".to_string());
    }
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let and = if url.contains('?') { '&' } else { '?' };
    let schema = format!("rdra_{}_{lang}", std::process::id());
    (
        format!("{url}{and}options=-csearch_path%3D{schema}"),
        format!("CREATE SCHEMA {schema}"),
    )
}
