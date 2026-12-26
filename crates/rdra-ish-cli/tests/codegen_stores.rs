//! `[code.<lang>] stores = "sqlite"` and `"postgres"`: the generated stores and `db` pass
//! `check --code=run` as written, on the real drivers and databases, in TypeScript, Rust and Go;
//! and the shop runs over the schema `export --kind sql` writes, with calls at the same time.
//!
//! TypeScript over SQLite needs only Node, so it runs in the test suite. The rest fetches the
//! drivers that `fixtures/codegen/stores/` pins (npm, crates.io, the Go module proxy), so it runs
//! only under `RDRA_STORE_DRIVERS=1`, and PostgreSQL only with a server in `TEST_DATABASE_URL`:
//! CI's `sql-stores` job sets both.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/output.rs"]
mod output;
use output::text_slashed;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tools, CODEGEN};

const MODELS: [&str; 8] = [
    "skeletons/shop",
    "composite_key",
    "nullable_enum_bool",
    "self_key",
    "three_steps",
    "many",
    "many_events",
    "races",
];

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

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .current_dir(dir)
        .args(args)
        .env("CARGO_TARGET_DIR", dir.join("../target"))
        // The pinned Go drivers name the Go release they need.
        .env("GOTOOLCHAIN", "auto")
        .output()
        .unwrap();
    let all = text_slashed(&out);
    assert!(out.status.success(), "{program} {args:?}\n{all}");
    all
}

/// A project of the tables `languages`, with its generated code, over `model`.
fn project(model: &str, stores: &str, languages: &[&str]) -> PathBuf {
    let fixtures = fixtures();
    let name = model.replace('/', "-");
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-code-stores-{}", std::process::id()))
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
        for file in std::fs::read_dir(from).unwrap().map(|f| f.unwrap().path()) {
            let name = file.file_name().unwrap().to_str().unwrap();
            if file.is_file()
                && !name.starts_with("main.")
                && !name.starts_with("raw.")
                && name != "races.go"
            {
                std::fs::copy(&file, dir.join(name)).unwrap();
            }
        }
    }
    std::fs::write(dir.join("src/lib.rs"), "pub mod domain;\npub mod svc;\n").unwrap();
    std::fs::copy(
        fixtures.join(format!("{model}.rdra")),
        dir.join("model/m.rdra"),
    )
    .unwrap();
    let table = format!("stores = \"{stores}\"\nconformance_states = 256\n");
    let tables: String = languages.iter().map(|l| format!("{l}{table}")).collect();
    std::fs::write(
        dir.join("model/rdra.toml"),
        format!("[model]\nname = \"m\"\n{tables}"),
    )
    .unwrap();
    run(
        &dir,
        env!("CARGO_BIN_EXE_rdra-ish"),
        &["codegen", "model", "--code"],
    );
    dir
}

/// The traces and the check of the stores pass in every language, with nothing filled in.
fn check(dir: &Path, languages: usize) {
    let args = ["check", "model", "--code=run"];
    let all = run(dir, env!("CARGO_BIN_EXE_rdra-ish"), &args);
    let tried = all.matches("  stores: each tried by itself").count();
    assert_eq!(tried, languages, "{all}");
}

#[test]
fn typescript_sqlite_stores_pass_as_written() {
    let probe = ["-e", "require('node:sqlite')"];
    if !tools(&["tsc", "node"], CODEGEN)
        || !found_or_skip(
            Command::new("node")
                .args(probe)
                .output()
                .unwrap()
                .status
                .success(),
            "node has no node:sqlite",
            CODEGEN,
        )
    {
        return;
    }
    for model in &MODELS[..3] {
        let dir = project(model, "sqlite", &[TS]);
        let types = dir.join("node_modules/@types/node");
        std::fs::create_dir_all(&types).unwrap();
        std::fs::rename(dir.join("node_sqlite.d.ts"), types.join("index.d.ts")).unwrap();
        check(&dir, 1);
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

fn pass_as_written(stores: &str) {
    for (i, model) in MODELS.iter().enumerate() {
        let dir = project(model, stores, &[TS, RUST, GO]);
        std::fs::remove_file(dir.join("node_sqlite.d.ts")).unwrap();
        run(&dir, "npm", &["ci", "--silent", "--prefer-offline"]);
        run(&dir, "tsc", &[]);
        run(&dir, "go", &["vet", "./..."]);
        assert_eq!(run(&dir, "gofmt", &["-l", "."]), "");
        check(&dir, 3);
        if i == 0 {
            runs_over_the_exported_schema(&dir, stores);
        }
        if *model == "races" && stores == "postgres" {
            calls_side_by_side_keep_the_conditions(&dir);
        }
    }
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

    let expected = "placed 1 2 3 4 5 6 7 8 9 10 11 12\n\
                    paid ok NotEnabled NotEnabled\n\
                    NotFound\n\
                    paid at 2026-12-25T00:30:00.250Z\n";
    let driver = if stores == "sqlite" { "sqlite" } else { "pgx" };
    let programs: [(&str, &str, &[&str]); 3] = [
        ("ts", "node", &["--no-warnings", "src/ts/main.ts"]),
        ("rust", "cargo", &["run", "--quiet", "--bin", "shop", "--"]),
        ("go", "go", &["run", "./src/go/cmd", driver]),
    ];
    for (lang, program, args) in programs {
        let (url, before) = database(dir, stores, lang);
        let args = [args, &[url.as_str(), before.as_str()]].concat();
        assert_eq!(run(dir, program, &args), expected, "{lang}");
    }
}

/// PostgreSQL runs the calls at `READ COMMITTED`: the locks of the stores alone keep what a
/// condition read true until its call commits.
fn calls_side_by_side_keep_the_conditions(dir: &Path) {
    let main = dir.join("src/go/cmd/main.go");
    std::fs::create_dir_all(main.parent().unwrap()).unwrap();
    std::fs::copy(fixtures().join("stores/postgres/races.go"), main).unwrap();
    export_schema(dir, "postgres");
    let (url, before) = database(dir, "postgres", "races");
    let said = run(dir, "go", &["run", "./src/go/cmd", "pgx", &url, &before]);
    let expected = "first ok, second ok\n\
                    first ok, second Rejected\n\
                    first ok, second ok inserted false\n";
    assert_eq!(said, expected);
}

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
