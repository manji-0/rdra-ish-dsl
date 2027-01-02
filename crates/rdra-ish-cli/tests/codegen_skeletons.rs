//! `[code.<lang>] skeletons` (docs/design/codegen-skeletons.md): `codegen --code` writes the
//! hand-written files of the service layer once, and `check --code` says which are missing, not
//! written, or left over. On `fixtures/codegen/skeletons/shop.rdra` the files filled in over a
//! store in memory, in TypeScript, Rust and Go, pass `check --code=run` with nothing else in the
//! table: the traces, then the check of each store by itself. That check catches a lookup that
//! loses its rows, which no trace of the model depends on.
//!
//! A language whose tools are not on PATH is skipped, except under `RDRA_REQUIRE_CODEGEN_TOOLS=1`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text_slashed;

#[path = "common/tools.rs"]
mod tools;
use tools::{tools, CODEGEN};

struct Language {
    /// The table's name, and the fixture directory's.
    table: &'static str,
    ext: &'static str,
    tools: &'static [&'static str],
    /// The paths of the table, relative to `model/`.
    paths: &'static str,
    /// The project's own files.
    files: &'static [(&'static str, &'static str)],
    /// The names of the skeletons' directory and one values function's own code there.
    pay: &'static str,
}

const TS: Language = Language {
    table: "ts",
    ext: "ts",
    tools: &["tsc", "node"],
    paths: "domain = \"../src/domain.ts\"\ntraces = \"../src/traces.txt\"\nprobe = \"../src/rdra_contract.ts\"\n",
    files: &[
        ("package.json", "{ \"type\": \"module\" }\n"),
        (
            "tsconfig.json",
            r#"{
  "compilerOptions": {
    "strict": true,
    "target": "es2022",
    "module": "nodenext",
    "allowImportingTsExtensions": true,
    "noEmit": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "exactOptionalPropertyTypes": true,
    "noUncheckedIndexedAccess": true
  },
  "include": ["src"]
}
"#,
        ),
    ],
    pay: "return executePay(db, args, async (context, stores) => {",
};

const RUST: Language = Language {
    table: "rust",
    ext: "rs",
    tools: &["cargo"],
    paths: "domain = \"../src/domain.rs\"\ntraces = \"../tests/traces.txt\"\nprobe = \"../tests/rdra_contract.rs\"\n",
    files: &[
        (
            "Cargo.toml",
            "[package]\nname = \"my-shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
        ),
        (
            "src/lib.rs",
            "//! The shop.\npub mod domain;\npub mod svc;\n",
        ),
    ],
    pay: "execute_pay(db, order, |cx, tx| {",
};

const GO: Language = Language {
    table: "go",
    ext: "go",
    tools: &["go"],
    paths: "domain = \"../domain/domain.go\"\ntraces = \"../src/svc/traces.txt\"\nprobe = \"../src/svc/rdra_contract_test.go\"\n",
    files: &[("go.mod", "module example.com/shop\n\ngo 1.21\n")],
    pay: "return domain.ExecutePay(ctx, db, order, func(ctx context.Context, cx domain.PayContext, stores domain.Stores)",
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/skeletons")
}

fn shop() -> String {
    std::fs::read_to_string(fixtures().join("shop.rdra")).unwrap()
}

/// A project of `lang` with the skeletons in `src/svc`, before `codegen --code`. `more` is
/// appended to the table.
fn project(name: &str, lang: &Language, more: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-skeletons-{}", std::process::id()))
        .join(format!("{name}-{}", lang.table));
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git", "src"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    for (path, text) in lang.files {
        std::fs::write(dir.join(path), text).unwrap();
    }
    std::fs::write(dir.join("model/shop.rdra"), shop()).unwrap();
    std::fs::write(
        dir.join("model/rdra.toml"),
        format!(
            "[model]\nname = \"shop\"\n\n[code.{}]\n{}skeletons = \"../src/svc\"\n{more}",
            lang.table, lang.paths
        ),
    )
    .unwrap();
    dir
}

fn rdra(dir: &Path, args: &[&str], fault: &str) -> (bool, String) {
    let out: Output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("FAULT", fault)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .expect("runs rdra-ish");
    (out.status.success(), text_slashed(&out))
}

fn generate(dir: &Path) -> String {
    let (ok, all) = rdra(dir, &["codegen", "model", "--code"], "");
    assert!(ok, "{all}");
    all
}

/// The filled-in files of `lang` over the skeletons of `dir`.
fn fill(dir: &Path, lang: &Language) {
    for entry in std::fs::read_dir(fixtures().join(lang.table)).unwrap() {
        let path = entry.unwrap().path();
        let to = dir.join("src/svc").join(path.file_name().unwrap());
        assert!(to.is_file(), "no skeleton {}", to.display());
        std::fs::copy(&path, to).unwrap();
    }
}

/// Each file is written where there is none, once: a file the service has changed stays as it
/// is, and one it deleted comes back.
#[test]
fn a_skeleton_is_written_once() {
    for lang in [&TS, &RUST, &GO] {
        let dir = project("once", lang, "");
        let first = generate(&dir);
        let svc = dir.join("src/svc");
        for stem in [
            "db",
            "account_store",
            "order_store",
            "shipment_store",
            "run_store",
            "pay",
            "place",
            "ship2",
        ] {
            assert!(
                first.contains(&format!("wrote src/svc/{stem}.{}\n", lang.ext)),
                "{stem}: {first}"
            );
        }
        // The model decides everything Cancel, Purge and Send write: nothing to fill in.
        for stem in ["cancel", "purge", "send", "ship1"] {
            assert!(!first.contains(&format!("/{stem}.")), "{stem}: {first}");
        }
        let pay = svc.join(format!("pay.{}", lang.ext));
        let text = std::fs::read_to_string(&pay).unwrap();
        assert!(text.contains(lang.pay), "{text}");
        std::fs::write(&pay, "mine\n").unwrap();
        std::fs::remove_file(svc.join(format!("place.{}", lang.ext))).unwrap();
        let second = generate(&dir);
        assert_eq!(std::fs::read_to_string(&pay).unwrap(), "mine\n");
        let skeletons: Vec<&str> = second
            .lines()
            .filter(|l| l.starts_with("wrote src/svc/"))
            .filter(|l| !l.contains("/mod.rs") && !l.contains("contract") && !l.contains("traces"))
            .collect();
        assert_eq!(
            skeletons,
            [format!("wrote src/svc/place.{}", lang.ext)],
            "{second}"
        );
    }
}

/// `check --code` names the files that are missing, not written, and left over.
#[test]
fn check_names_the_files_to_write_and_to_delete() {
    let dir = project("check", &TS, "");
    generate(&dir);
    let (ok, all) = rdra(&dir, &["check", "model", "--code"], "");
    assert!(ok, "{all}");
    assert!(
        all.contains("warning[CodeSkeletonUnwritten]: [code.ts]: 6 hand-written files"),
        "{all}"
    );
    assert!(all.contains("src/svc/pay.ts (the values of Pay)"), "{all}");

    fill(&dir, &TS);
    let (ok, all) = rdra(&dir, &["check", "model", "--code"], "");
    assert!(ok, "{all}");
    assert!(!all.contains("CodeSkeleton"), "{all}");

    // Pay is renamed: its file is left over, and Settle has none yet.
    let renamed = shop()
        .replace("usecase Pay ", "usecase Settle ")
        .replace("(Pay,", "(Settle,");
    std::fs::write(dir.join("model/shop.rdra"), renamed).unwrap();
    generate(&dir);
    std::fs::remove_file(dir.join("src/svc/settle.ts")).unwrap();
    std::fs::write(
        dir.join("src/svc/pay.ts"),
        "// Written once by rdra-ish codegen for the values of Pay: yours to edit, and never written again.\n",
    )
    .unwrap();
    let (ok, all) = rdra(&dir, &["check", "model", "--code"], "");
    assert!(!ok, "{all}");
    assert!(
        all.contains("error[CodeSkeletonMissing]: [code.ts]: 1 hand-written file"),
        "{all}"
    );
    assert!(
        all.contains("src/svc/settle.ts (the values of Settle)"),
        "{all}"
    );
    assert!(
        all.contains("warning[CodeSkeletonLeftOver]: [code.ts]: 1 hand-written file"),
        "{all}"
    );
    assert!(all.contains("src/svc/pay.ts (the values of Pay)"), "{all}");
}

/// A list that a values function or an `allow` reads by itself is named, unless the locks of the
/// use case's conditions keep new rows out of it, or the service's transactions find the conflict.
#[test]
fn a_list_read_with_no_lock_on_it_is_a_warning() {
    let model = std::fs::read_to_string(fixtures().join("../lookups.rdra")).unwrap();
    for (lang, stores, place, all, open, held, level) in [
        (
            &TS,
            "stores = \"postgres\"\n",
            "return unwritten(",
            "await stores.order\n      .all();\n",
            "await stores.token.byGrantId(id);\n",
            "await stores.session.byMemberId(id); await stores.grant.bySessionId(id);\n",
            ("READ COMMITTED\"", "SERIALIZABLE\""),
        ),
        (
            &RUST,
            "stores = \"sqlx\"\ndialect = \"postgres\"\nasync = true\n",
            "let _ = (cx, tx);",
            "tx\n            .all_order().await?;\n",
            "tx.token_by_grant_id_many(&[id]).await?;\n",
            "tx.session_by_member_id(id).await?; tx.grant_by_session_id(id).await?;\n",
            (
                "use ",
                "// at Serializable\nconst LEVEL: &str = \"SERIALIZABLE\";\nuse ",
            ),
        ),
        (
            &GO,
            "stores = \"postgres\"\n",
            "return domain.PlaceValues{}",
            "stores.Order().\n\t\t\tAll(ctx)\n",
            "stores.Token().ByGrantId(ctx, id)\n",
            "stores.Session().ByMemberId(ctx, id); stores.Grant().BySessionId(ctx, id)\n",
            ("import (", "const level = \"SERIALIZABLE\"\n\nimport ("),
        ),
    ] {
        let dir = project("unlocked", lang, stores);
        std::fs::write(dir.join("model/shop.rdra"), &model).unwrap();
        generate(&dir);
        let file = |name: &str| dir.join("src/svc").join(format!("{name}.{}", lang.ext));
        let written = std::fs::read_to_string(file("place")).unwrap();
        let reads = |calls: &str, name: &str| {
            assert!(written.contains(place), "{written}");
            let text = written.replacen(place, &format!("{calls}    {place}"), 1);
            std::fs::write(file(name), text).unwrap();
            let (_, all) = rdra(&dir, &["check", "model", "--code=fresh"], "");
            assert!(all.contains("OK: code"), "{all}");
            all
        };
        let name = "CodeReadUnlocked";
        let quiet = reads(&format!("{held}    // {open}"), "place");
        assert!(!quiet.contains(name), "{quiet}");
        let said = reads(&format!("{all}    {open}    {held}"), "place");
        assert!(
            said.contains(&format!(
                "warning[{name}]: [code.{}]: lists are read",
                lang.table
            )),
            "{said}"
        );
        assert_eq!(
            said.matches(&format!("place.{}: ", lang.ext)).count(),
            2,
            "{said}"
        );
        // No use case runs in a file that only reads, and a test has no other call beside it.
        std::fs::write(file("place"), &written).unwrap();
        std::fs::write(file("report"), format!("{all}{open}")).unwrap();
        let test = if lang.ext == "go" {
            "place_test"
        } else {
            "place.test"
        };
        let quiet = reads(all, test);
        assert!(!quiet.contains(name), "{quiet}");
        // A handler that passes `allow` is a file of the service as well.
        let handler = reads(open, "handler");
        assert!(handler.contains("a list is read"), "{handler}");
        assert!(
            handler.contains(&format!("handler.{}: ", lang.ext)),
            "{handler}"
        );
        let db = std::fs::read_to_string(file("db")).unwrap();
        assert!(db.contains(level.0), "{db}");
        std::fs::write(file("db"), db.replacen(level.0, level.1, 1)).unwrap();
        let quiet = reads(open, "handler");
        assert!(!quiet.contains(name), "{quiet}");
    }
    let dir = project("unlocked-sqlite", &TS, "stores = \"sqlite\"\n");
    std::fs::write(dir.join("model/shop.rdra"), &model).unwrap();
    generate(&dir);
    let place = dir.join("src/svc/place.ts");
    let text = std::fs::read_to_string(&place).unwrap();
    let text = text.replacen(
        "return unwritten(",
        "await stores.order.all();\nreturn unwritten(",
        1,
    );
    std::fs::write(&place, text).unwrap();
    let (ok, all) = rdra(&dir, &["check", "model", "--code=fresh"], "");
    assert!(ok && !all.contains("CodeReadUnlocked"), "{all}");
}

/// A table no skeleton can be written for is refused before anything is written.
#[test]
fn a_table_that_cannot_hold_skeletons_is_refused() {
    let refuse = |lang: &Language, from: &str, to: &str, why: &str| {
        let dir = project("refused", lang, "");
        let toml = dir.join("model/rdra.toml");
        let text = std::fs::read_to_string(&toml).unwrap();
        assert!(text.contains(from), "{text}");
        std::fs::write(&toml, text.replace(from, to)).unwrap();
        let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
        assert!(!ok && all.contains(why), "{all}");
        assert!(!dir.join("src/svc").exists());
    };
    refuse(
        &TS,
        "domain = \"../src/domain.ts\"",
        "adapter = \"../src/adapter.ts\"",
        "names `adapter` and `skeletons`",
    );
    refuse(
        &TS,
        "skeletons = \"../src/svc\"",
        "skeletons = \"../src\"",
        "names the directory of `domain` as `skeletons`",
    );
    refuse(
        &TS,
        "traces = \"../src/traces.txt\"",
        "harness = \"../src/harness.ts\"",
        "names `harness` without `domain` and `traces`",
    );
    refuse(
        &TS,
        "skeletons = \"../src/svc\"",
        "stores = \"memory\"",
        "names `stores` without `skeletons`",
    );
    refuse(
        &RUST,
        "skeletons = \"../src/svc\"",
        "skeletons = \"../src/svc\"\nstores = \"postgres\"\nasync = true",
        "names a database as `stores` with `async = true`",
    );
    for (more, why) in [
        ("async = true", "without `dialect`"),
        ("dialect = \"sqlite\"", "without `async = true`"),
    ] {
        refuse(
            &RUST,
            "skeletons = \"../src/svc\"",
            &format!("skeletons = \"../src/svc\"\nstores = \"sqlx\"\n{more}"),
            why,
        );
    }
    refuse(
        &RUST,
        "skeletons = \"../src/svc\"",
        "skeletons = \"../src/svc\"\nstores = \"sqlite\"\ndialect = \"sqlite\"",
        "names `dialect` without `stores = \"sqlx\"`",
    );
    refuse(
        &RUST,
        "skeletons = \"../src/svc\"",
        "skeletons = \"../src/svc\"\nstores = \"postgres\"\nsqlx_checked = true",
        "names `sqlx_checked` without `stores = \"sqlx\"`",
    );
    for (language, more, why) in [
        (&GO, "", "without `dialect`"),
        (&TS, "dialect = \"sqlite\"\n", "is for [code.go] only"),
    ] {
        refuse(
            language,
            "skeletons = ",
            &format!("stores = \"sqlc\"\n{more}skeletons = "),
            why,
        );
    }
    for (language, more, why) in [
        (&TS, "", "without `dialect`"),
        (&GO, "dialect = \"sqlite\"\n", "is for [code.ts] only"),
    ] {
        refuse(
            language,
            "skeletons = ",
            &format!("stores = \"reylo\"\n{more}skeletons = "),
            why,
        );
    }
    refuse(
        &GO,
        "skeletons = ",
        "harness = \"../src/harness.go\"\nskeletons = ",
        "is a file of the package of `domain`",
    );
    refuse(
        &RUST,
        "skeletons = \"../src/svc\"",
        "skeletons = \"../svc\"",
        "`domain` and `skeletons` are modules of one crate",
    );
}

/// The statements of `stores = "sqlx"` are files, and each has to be what the model generates.
#[test]
fn a_changed_or_left_over_statement_file_is_reported() {
    let dir = project("sqlx", &RUST, "");
    let toml = dir.join("model/rdra.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    let more = "async = true\nstores = \"sqlx\"\ndialect = \"postgres\"\nskeletons = ";
    std::fs::write(&toml, text.replace("skeletons = ", more)).unwrap();
    generate(&dir);
    let fresh = || rdra(&dir, &["check", "model", "--code=fresh"], "");
    let (ok, all) = fresh();
    assert!(ok && all.contains("SQL files of "), "{all}");

    let queries = dir.join("src/svc/sql/queries");
    let load = queries.join("order_load.sql");
    let text = std::fs::read_to_string(&load).unwrap();
    assert!(text.contains("\nFOR NO KEY UPDATE;"), "{text}");
    std::fs::write(&load, text.replace("\nFOR NO KEY UPDATE", "")).unwrap();
    std::fs::write(queries.join("invoice_load.sql"), &text).unwrap();
    std::fs::write(queries.join("mine.sql"), "SELECT 1;\n").unwrap();
    let (ok, all) = fresh();
    assert!(!ok, "{all}");
    let named = |file: &str, what: &str| {
        let line = all.lines().find(|l| l.contains(file));
        line.is_some_and(|l| l.contains(what))
    };
    assert!(named("order_load.sql", "is not what"), "{all}");
    assert!(named("invoice_load.sql", "delete it"), "{all}");
    assert!(!all.contains("mine.sql"), "{all}");

    std::fs::remove_file(queries.join("invoice_load.sql")).unwrap();
    generate(&dir);
    let (ok, all) = fresh();
    assert!(ok, "{all}");

    // A read the model declares is a function of `reads.rs`, which overwrites no file of the
    // project's.
    let model = dir.join("model/shop.rdra");
    let before = std::fs::read_to_string(&model).unwrap();
    std::fs::write(
        &model,
        format!("{before}\nusecase Find \"find\"\nreads(Find, Order).order(id).page(offset)\n"),
    )
    .unwrap();
    let reads = dir.join("src/svc/reads.rs");
    std::fs::write(
        &reads,
        "//! Written once by rdra-ish codegen for the values of Reads: yours to edit.\n",
    )
    .unwrap();
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(!ok && all.contains("move it first"), "{all}");
    std::fs::remove_file(&reads).unwrap();
    generate(&dir);
    assert!(fresh().0);
    let find = dir.join("src/svc/sql/reads/find_order.sql");
    let text = std::fs::read_to_string(&find).unwrap();
    assert!(
        text.ends_with("\nORDER BY \"id\"\nLIMIT $1\nOFFSET $2;\n"),
        "{text}"
    );
    std::fs::write(&model, before).unwrap();
    generate(&dir);
    let (ok, all) = fresh();
    assert!(
        !ok && all.contains("find_order.sql is a generated file"),
        "{all}"
    );
    std::fs::remove_file(find).unwrap();

    // Other stores have no statement files, so each generated one is left over.
    let text = std::fs::read_to_string(&toml).unwrap();
    let memory = text.replace(
        "stores = \"sqlx\"\ndialect = \"postgres\"",
        "stores = \"memory\"",
    );
    std::fs::write(&toml, memory).unwrap();
    generate(&dir);
    let (ok, all) = fresh();
    assert!(
        !ok && all.contains("order_load.sql is a generated file"),
        "{all}"
    );
    assert!(!all.contains("mine.sql"), "{all}");
}

/// The Go code `sqlc` made of a statement that has changed since still compiles, so the check
/// compares the statements.
#[test]
fn statements_sqlc_has_not_made_code_of_are_reported() {
    let dir = project("sqlc", &GO, "");
    let toml = dir.join("model/rdra.toml");
    let text = std::fs::read_to_string(&toml).unwrap();
    let more = "stores = \"sqlc\"\ndialect = \"postgres\"\nskeletons = ";
    std::fs::write(&toml, text.replace("skeletons = ", more)).unwrap();
    let codegen = || {
        let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
        assert!(ok, "{all}");
        all
    };
    let fresh = || rdra(&dir, &["check", "model", "--code=fresh"], "");
    assert!(codegen().contains("run `sqlc generate`"));
    let (ok, all) = fresh();
    assert!(!ok && all.contains("error[CodeSqlcStale]"), "{all}");
    assert!(
        all.contains("OrderLoad of stores.sql (no Go code of it)"),
        "{all}"
    );
    assert!(all.contains("run `sqlc generate` in "), "{all}");

    // What `sqlc` writes for each: a raw string, with numbers for the parameters.
    let svc = dir.join("src/svc");
    let queries = std::fs::read_to_string(svc.join("sql/queries/stores.sql")).unwrap();
    let types = queries.lines().nth(1).unwrap().replace("--", "//");
    assert!(types.starts_with("// Types: "), "{types}");
    let mut code = "// Code generated by sqlc. DO NOT EDIT.\n\npackage sqlcgen\n".to_string();
    for query in queries.split("-- name: ").skip(1) {
        let mut query = query.trim_end().trim_end_matches(';').to_string();
        let mut n = 0;
        while let Some(at) = query.find("sqlc.") {
            let len = query[at..].find(')').unwrap() + 1;
            n += 1;
            let param = query[at..at + len].to_string();
            query = query.replace(&param, &format!("${n}"));
        }
        code.push_str(&format!("\nconst _ = `-- name: {query}\n`\n"));
    }
    // `sqlc` puts the comment of a query file before the first method.
    code.push_str(&format!("\n{types}\n"));
    let made = svc.join("sqlcgen/stores.sql.go");
    std::fs::create_dir_all(made.parent().unwrap()).unwrap();
    std::fs::write(&made, &code).unwrap();
    let (ok, all) = fresh();
    assert!(ok, "{all}");
    assert!(!codegen().contains("run `sqlc generate`"));

    assert!(code.contains("\nFOR NO KEY UPDATE\n"), "{code}");
    std::fs::write(&made, code.replacen("\nFOR NO KEY UPDATE\n", "\n", 1)).unwrap();
    let (ok, all) = fresh();
    assert!(
        !ok && all.contains("(the Go code is of another statement)"),
        "{all}"
    );
    std::fs::write(&made, code.replace("// Types: ", "// Types: 0")).unwrap();
    let (ok, all) = fresh();
    let older = "stores.sql (the Go code has the types of an older model)";
    assert!(!ok && all.contains(older), "{all}");
    assert!(codegen().contains("run `sqlc generate`"));
    std::fs::write(&made, &code).unwrap();

    // `sqlc` keeps the Go file of a query file that is gone.
    let left = svc.join("sqlcgen/reads.sql.go");
    std::fs::write(&left, "package sqlcgen\n").unwrap();
    let (ok, all) = fresh();
    assert!(!ok && all.contains("(left over: no reads.sql)"), "{all}");
    std::fs::remove_file(&left).unwrap();

    // Settings of the project's own are not written over.
    std::fs::write(svc.join("sqlc.yaml"), "version: \"2\"\n").unwrap();
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(!ok && all.contains("move it first"), "{all}");
}

/// The skeletons as written compile, and filled in they pass; a write that ignores the state
/// its row is in fails, and so does a lookup that loses its rows, by the check of the stores.
fn fills_in(lang: &Language) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project("run", lang, "");
    generate(&dir);
    let (ok, all) = rdra(&dir, &["check", "model", "--code=build"], "");
    assert!(ok, "{all}");
    let deny = ["check", "model", "--code=run", "--deny-incomplete"];
    let (ok, all) = rdra(&dir, &deny, "");
    assert!(!ok, "{all}");
    assert!(all.contains("error[CodeSkeletonUnwritten]"), "{all}");

    fill(&dir, lang);
    let run = |fault: &str| rdra(&dir, &["check", "model", "--code=run"], fault);
    let (ok, all) = run("");
    assert!(ok, "{all}");
    assert!(!all.contains("CodeSkeleton"), "{all}");
    assert!(all.contains("  stores: each tried by itself"), "{all}");
    assert!(
        all.contains("  not run: 3 hand-written values functions (Pay, Ship2, Place): "),
        "{all}"
    );

    let (ok, all) = run("lost-lookup");
    assert!(!ok, "{all}");
    assert!(
        all.contains("code:  the store check fails, first at: Shipment: "),
        "{all}"
    );
    let (ok, all) = run("taken-id");
    assert!(!ok, "{all}");
    assert!(
        all.contains("code:  the store check fails, first at: Order: "),
        "{all}"
    );
    let (ok, all) = run("blind-write");
    assert!(!ok && all.contains("error[CodeConformance]"), "{all}");
}

#[test]
fn typescript_skeletons_fill_in() {
    fills_in(&TS);
    // Every file of the project, the values functions too, which no test calls.
    if tools(TS.tools, CODEGEN) {
        let dir = project("tsc", &TS, "");
        generate(&dir);
        for filled in [false, true] {
            if filled {
                fill(&dir, &TS);
            }
            let out = Command::new("tsc").current_dir(&dir).output().unwrap();
            let all = text_slashed(&out);
            // The probe declares Node's globals, and so does the filled-in store.
            assert!(out.status.success(), "filled: {filled}\n{all}");
        }
    }
}

/// A values function written for an older model fails the build, though neither the probe nor
/// the service it names imports the file.
#[test]
fn a_typescript_skeleton_of_an_older_model_fails_the_build() {
    if !tools(TS.tools, CODEGEN) {
        return;
    }
    let dir = project("older", &TS, "stores = \"memory\"\n");
    generate(&dir);
    let config = std::fs::read_to_string(dir.join("tsconfig.rdra.json")).unwrap();
    for file in ["rdra_contract.ts", "svc/db.ts", "svc/pay.ts"] {
        assert!(config.contains(&format!("\"src/{file}\"")), "{config}");
    }
    let pay = dir.join("src/svc/pay.ts");
    std::fs::copy(fixtures().join("ts/pay.ts"), &pay).unwrap();
    let build = || rdra(&dir, &["check", "model", "--code=build"], "");
    let (ok, all) = build();
    assert!(ok, "{all}");

    let more = shop().replace(
        "  paid_at: DateTime @null\n",
        "  paid_at: DateTime @null\n  receipt: String @null\n",
    ) + "sets(Pay, Order.receipt == present)\n";
    std::fs::write(dir.join("model/shop.rdra"), more).unwrap();
    generate(&dir);
    let (ok, all) = build();
    assert!(!ok, "{all}");
    assert!(all.contains("src/svc/pay.ts"), "{all}");
    assert!(all.contains("orderReceipt"), "{all}");

    std::fs::remove_file(&pay).unwrap();
    generate(&dir);
    let (ok, all) = build();
    assert!(ok, "{all}");
}

/// `harness` moves what only tests call out of the domain code, and the project runs as before.
fn runs_with_a_harness_file(lang: &Language, file: &str, only_there: &[&str]) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project("harness", lang, &format!("harness = \"../{file}\"\n"));
    generate(&dir);
    let read = |path: &str| std::fs::read_to_string(dir.join(path)).unwrap();
    let domain = read(&file.replace("_harness", ""));
    let harness = read(file);
    for text in only_there {
        assert!(harness.contains(text), "{text} is not in {file}");
        assert!(!domain.contains(text), "{text} is in the domain code");
    }
    let (ok, all) = rdra(&dir, &["check", "model", "--code=build"], "");
    assert!(ok, "{all}");
    fill(&dir, lang);
    if lang.table == "ts" {
        let db = dir.join("src/svc/db.ts");
        let text = std::fs::read_to_string(&db).unwrap();
        std::fs::write(&db, text.replace("/domain.ts\"", "/domain_harness.ts\"")).unwrap();
        // With `noUnusedLocals`: neither file names or keeps what it does not use.
        let out = Command::new("tsc").current_dir(&dir).output().unwrap();
        assert!(out.status.success(), "{}", text_slashed(&out));
    }
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(ok, "{all}");
    assert!(all.contains("  stores: each tried by itself"), "{all}");

    std::fs::write(dir.join(file), format!("{harness}// edited\n")).unwrap();
    let (ok, all) = rdra(&dir, &["check", "model", "--code"], "");
    assert!(!ok && all.contains(file), "{all}");
}

#[test]
fn typescript_runs_with_a_harness_file() {
    let only = [
        "function conform(",
        "function servicePort<",
        "StoreSnapshot",
    ];
    runs_with_a_harness_file(&TS, "src/domain_harness.ts", &only);
}

#[test]
fn rust_runs_with_a_harness_file() {
    let only = [
        "pub fn conform",
        "pub struct ServicePort",
        "struct StoreSnapshot",
    ];
    runs_with_a_harness_file(&RUST, "src/domain_harness.rs", &only);
}

#[test]
fn go_runs_with_a_harness_file() {
    let only = [
        "func Conform(",
        "type ServicePort struct",
        "type StoreSnapshot",
    ];
    runs_with_a_harness_file(&GO, "domain/domain_harness.go", &only);
}

/// A database library may run a transaction's body again after a conflict: only the last run
/// says whether a failure was the body's or the database's.
#[test]
fn a_retried_typescript_transaction_fails_as_its_last_run_did() {
    if !tools(TS.tools, CODEGEN) {
        return;
    }
    let dir = project("retry", &TS, "");
    generate(&dir);
    std::fs::write(
        dir.join("src/retry.ts"),
        r#"import { type Db, type OrderId, executeCancel, executePay, OrderId as Id } from "./domain.ts";

const id = Id.parse(1);
if (!id.ok) throw new Error("no id");
const order: OrderId = id.value;
let run = 0;
const stores = {
  order: {
    load: async () => {
      run += 1;
      if (run === 1) throw new Error("conflict");
      return { ok: true, value: null };
    },
  },
};
// Runs the body, runs it again when it throws, and fails to end the transaction.
const db = {
  transaction: async (body: (s: unknown) => Promise<unknown>) => {
    await body(stores).catch(() => body(stores));
    throw new Error("rollback failed");
  },
} as unknown as Db<unknown>;
const pay = await executePay(db, { order }, async () => { throw new Error("not reached"); });
run = 0;
const cancel = await executeCancel(db, { order });
console.log([pay, cancel].map((r) => (r.ok ? "ok" : r.error.kind)).join(" "));
"#,
    )
    .unwrap();
    let out = Command::new("node")
        .current_dir(&dir)
        .arg("src/retry.ts")
        .output()
        .unwrap();
    let all = text_slashed(&out);
    assert!(all.contains("NotFound NotFound"), "{all}");
}

/// Runs Place with no id, which the store numbers 1, a Cancel whose check refuses it, a Cancel whose check lets it and one with no
/// check, over the filled-in store, and compares what each returned. `main` is a program's
/// path and text.
fn a_call_can_be_refused(lang: &Language, main: (&str, &str), run: &[&str]) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project("allow", lang, "");
    generate(&dir);
    fill(&dir, lang);
    let path = dir.join(main.0);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, main.1).unwrap();
    let out = Command::new(run[0])
        .current_dir(&dir)
        .args(&run[1..])
        .output()
        .unwrap();
    let all = text_slashed(&out);
    // The refused call left the order as it was, so the next one runs from the same state.
    assert!(
        all.contains("placed, not yours, cancelled, NotEnabled"),
        "{all}"
    );
}

#[test]
fn typescript_a_call_can_be_refused_on_the_rows_it_loaded() {
    let main = r#"import { AccountId, OrderId, executeCancel, executePlace } from "./domain.ts";
import { openDb } from "./svc/db.ts";

const db = openDb();
const id = OrderId.parse(1);
const account = AccountId.parse(7);
if (!id.ok || !account.ok) throw new Error("no id");
await db.transaction((s) => s.account.insert({ id: account.value }));
const said: string[] = [];
const place = await executePlace(db, { parentAccount: account.value }, async () => ({ ok: true, value: {} }));
said.push(place.ok ? "placed" : place.error.kind);
const cancelAs = (caller: number) =>
  executeCancel(db, { order: id.value }, async ({ order }) =>
    order.account_id === caller ? { ok: true, value: undefined } : { ok: false, error: { kind: "not yours" } as const });
for (const r of [await cancelAs(8), await cancelAs(7), await executeCancel(db, { order: id.value })]) {
  said.push(r.ok ? "cancelled" : r.error.kind);
}
console.log(said.join(", "));
"#;
    a_call_can_be_refused(&TS, ("src/allow.ts", main), &["node", "src/allow.ts"]);
}

#[test]
fn rust_a_call_can_be_refused_on_the_rows_it_loaded() {
    let main = r#"use my_shop::domain::*;
use my_shop::svc::db::Database;

enum Refused {
    Model(&'static str),
    NotYours,
}

impl From<CancelError> for Refused {
    fn from(e: CancelError) -> Self {
        Self::Model(match e {
            CancelError::NotEnabled(_) => "NotEnabled",
            _ => "another error",
        })
    }
}

fn main() {
    let mut db = Database::default();
    let mut tx = db.begin().unwrap();
    tx.insert_account(&Account { id: 7.into() }).unwrap();
    StoreTx::commit(tx).unwrap();
    let id = OrderId::from(1);
    let place = execute_place::<_, PlaceError>(&mut db, 7.into(), |_, _| Ok(PlaceValues { order_id: None }));
    let mut said = vec![if place.is_ok() { "placed" } else { "refused" }];
    for caller in [8, 7] {
        let r = execute_cancel_if(&mut db, id, |cx, _| {
            if cx.order.account_id().get() == caller { Ok(()) } else { Err(Refused::NotYours) }
        });
        said.push(match r {
            Ok(_) => "cancelled",
            Err(Refused::NotYours) => "not yours",
            Err(Refused::Model(why)) => why,
        });
    }
    said.push(match execute_cancel(&mut db, id).map_err(Refused::from) {
        Err(Refused::Model(why)) => why,
        _ => "cancelled",
    });
    println!("{}", said.join(", "));
}
"#;
    let run = ["cargo", "run", "--quiet", "--offline", "--bin", "allow"];
    a_call_can_be_refused(&RUST, ("src/bin/allow.rs", main), &run);
}

#[test]
fn go_a_call_can_be_refused_on_the_rows_it_loaded() {
    let main = r#"package main

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"example.com/shop/domain"
	"example.com/shop/src/svc"
)

func main() {
	ctx := context.Background()
	db := svc.Open()
	account, id := domain.AccountId(7), domain.OrderId(1)
	err := db.Transaction(ctx, func(ctx context.Context, s domain.Stores) error {
		_, err := s.Account().Insert(ctx, domain.Account{Id: account})
		return err
	})
	if err != nil {
		panic(err)
	}
	var said []string
	say := func(did string, err error) {
		var refused *domain.CancelError
		if errors.As(err, &refused) && refused.Kind == domain.CancelErrorNotEnabled {
			did = "NotEnabled"
		} else if err != nil {
			did = err.Error()
		}
		said = append(said, did)
	}
	_, err = domain.ExecutePlace(ctx, db, account, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
		return domain.NewPlaceValues(), nil
	})
	say("placed", err)
	for _, caller := range []domain.AccountId{8, 7} {
		_, err := domain.ExecuteCancel(ctx, db, id, func(_ context.Context, cx domain.CancelContext, _ domain.Stores) error {
			if cx.Order.AccountId() != caller {
				return errors.New("not yours")
			}
			return nil
		})
		say("cancelled", err)
	}
	_, err = domain.ExecuteCancel(ctx, db, id)
	say("cancelled", err)
	fmt.Println(strings.Join(said, ", "))
}
"#;
    a_call_can_be_refused(
        &GO,
        ("cmd/allow/main.go", main),
        &["go", "run", "./cmd/allow"],
    );
}

#[test]
fn rust_skeletons_fill_in() {
    fills_in(&RUST);
}

#[test]
fn go_skeletons_fill_in() {
    fills_in(&GO);
}

/// `async = true`: the skeletons are of the async traits.
#[test]
fn async_rust_skeletons_compile() {
    if !tools(RUST.tools, CODEGEN) {
        return;
    }
    let dir = project("async", &RUST, "async = true\n");
    generate(&dir);
    let store = std::fs::read_to_string(dir.join("src/svc/order_store.rs")).unwrap();
    assert!(
        store.contains("async fn load_order(&mut self, id: &OrderId)"),
        "{store}"
    );
    let (ok, all) = rdra(&dir, &["check", "model", "--code=build"], "");
    assert!(ok, "{all}");
}

/// Rows named as the service layer names its own parameters and locals, and labels that hold a
/// comment's end: the skeletons compile as written.
#[test]
fn skeletons_of_hidden_names_compile() {
    compile_as_written("hidden_names");
}

/// A key to its own entity stands before the primary key and has its id type: the skeletons
/// load and store a row by the primary key.
#[test]
fn skeletons_of_a_self_key_compile() {
    compile_as_written("self_key");
}

/// The skeletons of `fixtures/codegen/<name>.rdra` compile as written, in each language.
fn compile_as_written(name: &str) {
    let model = fixtures().join(format!("../{name}.rdra"));
    for lang in [&TS, &RUST, &GO] {
        if !tools(lang.tools, CODEGEN) {
            continue;
        }
        let dir = project(name, lang, "conformance_states = 256\n");
        std::fs::copy(&model, dir.join("model/shop.rdra")).unwrap();
        generate(&dir);
        let (ok, all) = rdra(&dir, &["check", "model", "--code=build"], "");
        assert!(ok, "{all}");
        // The probe builds none of the values functions.
        let (tool, args): (&str, &[&str]) = match lang.table {
            "ts" => ("tsc", &[]),
            "go" => ("go", &["vet", "./..."]),
            _ => continue,
        };
        let out = Command::new(tool).current_dir(&dir).args(args).output();
        let out = out.unwrap();
        assert!(out.status.success(), "{}", text_slashed(&out));
    }
}

/// With `stores = "memory"` the stores and the database are written too, so the traces and the
/// check of the stores pass with nothing filled in: on the shop, and on `fixtures/codegen/<more>`.
fn memory_stores_pass_as_written(lang: &Language, table: &str, more: &[&str]) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let table = format!("stores = \"memory\"\nconformance_states = 256\n{table}");
    let models = (more.iter()).map(|name| fixtures().join(format!("../{name}.rdra")));
    for model in std::iter::once(fixtures().join("shop.rdra")).chain(models) {
        let name = model.file_stem().unwrap().to_string_lossy().into_owned();
        let dir = project(&format!("memory-{name}{}", table.len()), lang, &table);
        std::fs::copy(&model, dir.join("model/shop.rdra")).unwrap();
        generate(&dir);
        let svc = dir.join("src/svc");
        assert!(svc.join(format!("stores.{}", lang.ext)).is_file());
        let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
        assert!(ok, "{name}: {all}");
        assert!(all.contains("  stores: each tried by itself"), "{all}");
        assert!(!all.contains("(the store of"), "{all}");
        assert!(!all.contains("(the database)"), "{all}");
    }
}

const MORE: [&str; 19] = [
    "composite_key_many",
    "composite_key_marks",
    "composite_key_raised",
    "hidden_names",
    "same_row",
    "self_key",
    "many",
    "many_events",
    "many_stock",
    "many_total",
    "many_sale",
    "each_rows",
    "role_rows",
    "total_rows",
    "helper_names",
    "numbered_ids",
    "value_limits",
    "value_formats",
    "id_formats",
];

#[test]
fn typescript_memory_stores_pass_as_written() {
    memory_stores_pass_as_written(&TS, "", &MORE);
}

#[test]
fn rust_memory_stores_pass_as_written() {
    memory_stores_pass_as_written(&RUST, "", &MORE);
}

#[test]
fn async_rust_memory_stores_pass_as_written() {
    memory_stores_pass_as_written(&RUST, "async = true\n", &[]);
}

/// The traces tell a call that writes the rows of two roles wrongly: one row with the other's line,
/// one row alone, and one row in both roles.
#[test]
fn the_traces_find_a_row_written_as_another_role() {
    let faults = [
        (
            "i64::saturating_sub(debit.balance",
            "i64::saturating_add(debit.balance",
        ),
        (
            "balance: i64::saturating_add(credit.balance, transfer.amount)",
            "balance: credit.balance",
        ),
        ("if debit.id == credit.id {", "if false {"),
    ];
    let faults = faults.map(|(from, to)| (from, to, "SettleTransfer"));
    the_traces_find("role_rows", "", &faults);
}

/// The traces tell a condition on a total that counts one row too many, or the rows its conditions
/// leave out. (The stores read the rows of one parent; `totals_are_exact` mixes in those of another.)
#[test]
fn the_traces_find_a_wrong_total() {
    the_traces_find(
        "total_rows",
        // One student leaves and another enrols.
        "\n[check.instances]\nEnrolment = 2\n",
        &[
            (
                " < i128::from(parent_course.capacity)",
                " <= i128::from(parent_course.capacity)",
                "Enrol",
            ),
            (
                " && (enrolment_0.status == EnrolmentStatus::Active)",
                "",
                "Enrol",
            ),
            (" && (entry_line_1.side == Side::Credit)", "", "PostEntry"),
            (" && (!receipt_0.refused)", "", "FileClaim"),
        ],
    );
}

/// Each of `faults`, a text of the domain module of `model` and the one in its place, fails the traces
/// at a call of the use case it names. `more` goes at the end of its rdra.toml.
fn the_traces_find(model: &str, more: &str, faults: &[(&str, &str, &str)]) {
    if !tools(RUST.tools, CODEGEN) {
        return;
    }
    let dir = project(
        &format!("{model}-faults"),
        &RUST,
        &format!("stores = \"memory\"\nconformance_states = 256\n{more}"),
    );
    let model = fixtures().join(format!("../{model}.rdra"));
    std::fs::copy(model, dir.join("model/shop.rdra")).unwrap();
    generate(&dir);
    let domain = dir.join("src/domain.rs");
    let text = std::fs::read_to_string(&domain).unwrap();
    // The probe alone: `check --code` stops at a generated file that was edited.
    let passes = |text: &str| {
        std::fs::write(&domain, text).unwrap();
        let out = Command::new("cargo")
            .args(["test", "--quiet", "--test", "rdra_contract"])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .output()
            .unwrap();
        let all = text_slashed(&out);
        assert!(!all.contains("could not compile"), "{all}");
        (out.status.success(), all)
    };
    let (ok, all) = passes(&text);
    assert!(ok, "{all}");
    for (from, to, usecase) in faults {
        assert!(text.contains(from), "{from}");
        let (ok, all) = passes(&text.replace(from, to));
        assert!(!ok && all.contains(usecase), "{to}: {all}");
    }
}

/// A total is exact at any size: an Int past what the language holds exactly, and amounts of money
/// to the cent, below 0 and of more digits than a number has.
fn totals_are_exact(lang: &Language, file: (&str, &str), run: &[&str]) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project("totals", lang, "stores = \"memory\"\n");
    let model = fixtures().join("../total_rows.rdra");
    std::fs::copy(model, dir.join("model/shop.rdra")).unwrap();
    generate(&dir);
    std::fs::copy(
        fixtures().join(format!("../totals/{}", file.0)),
        dir.join(file.1),
    )
    .unwrap();
    let out = Command::new(run[0])
        .args(&run[1..])
        .current_dir(&dir)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text_slashed(&out));
}

#[test]
fn typescript_totals_are_exact() {
    totals_are_exact(
        &TS,
        ("totals.ts", "src/totals.ts"),
        &["node", "src/totals.ts"],
    );
}

#[test]
fn rust_totals_are_exact() {
    totals_are_exact(
        &RUST,
        ("totals.rs", "tests/totals.rs"),
        &["cargo", "test", "--quiet", "--test", "totals"],
    );
}

#[test]
fn go_totals_are_exact() {
    let file = ("totals.go", "domain/totals_test.go");
    totals_are_exact(&GO, file, &["go", "test", "./domain"]);
}

/// A model begins with its entities, and one use case may have no function: there is no service to
/// probe then, so no file names one, and the check says that there is nothing to run. The next use
/// case brings the service.
#[test]
fn a_model_with_nothing_to_call_has_no_probe() {
    let order = "entity Order \"Order\" {\n  id: Int @pk\n  \
                 status: Enum(open, shipped) @default(open) @end(open, shipped)\n}\n";
    let counted = "usecase Place \"Place\"\nusecase Ship \"Ship\"\nevent EvPlaced \"placed\"\n\
                   creates(Place, Order)\nraises(Place, EvPlaced)\n\
                   triggers(EvPlaced, Ship).counted(2)\n\
                   transitions(Ship, Order.status, open -> shipped)\n";
    for lang in [&TS, &RUST, &GO] {
        for (name, more) in [("entities", ""), ("counted", counted)] {
            let dir = project(&format!("no-calls-{name}"), lang, "stores = \"memory\"\n");
            let model = dir.join("model/shop.rdra");
            std::fs::write(&model, format!("{order}{more}")).unwrap();
            let all = generate(&dir);
            assert!(!all.contains("rdra_contract"), "{all}");
            let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
            assert!(ok, "{} {name}: {all}", lang.table);
            let says = "the model has no use case with a function to call yet";
            assert!(all.contains(says), "{all}");

            let add = "usecase Add \"Add\"\ncreates(Add, Order)\n";
            std::fs::write(&model, format!("{order}{add}")).unwrap();
            let all = generate(&dir);
            assert!(all.contains("rdra_contract"), "{all}");
        }
    }
}

/// A student enrolls, withdraws, and enrolls again: no store keeps a deleted key over several
/// columns, but for a row that only a mark deletes, which is there still.
#[test]
fn a_key_over_several_columns_holds_again() {
    for (name, column, again) in [
        ("deleted", "", true),
        ("marked", "gone: DateTime @null @soft_delete", false),
    ] {
        let dir = project(&format!("again-{name}"), &TS, "stores = \"postgres\"\n");
        let model = format!(
            "entity Student \"S\" {{ id: Int @pk }}\nentity Course \"C\" {{ id: Int @pk }}\n\
             entity Seat \"Seat\" {{ student_id: Int course_id: Int {column} @pk(student_id, course_id) }}\n\
             relate(Seat, Student, N:1).key(student_id)\nrelate(Seat, Course, N:1).key(course_id)\n\
             usecase AddStudent \"a\"\nusecase AddCourse \"b\"\nusecase Enroll \"c\"\n\
             usecase Withdraw \"d\"\nusecase Leave \"e\"\n\
             creates(AddStudent, Student)\ncreates(AddCourse, Course)\ncreates(Enroll, Seat)\n\
             deletes(Withdraw, Seat)\ndeletes(Leave, Student)\n"
        );
        std::fs::write(dir.join("model/shop.rdra"), model).unwrap();
        generate(&dir);
        let stores = std::fs::read_to_string(dir.join("src/svc/stores.ts")).unwrap();
        assert_eq!(
            !stores.contains("entity = 'Seat'"),
            again,
            "{name}: {stores}"
        );
        // A row with a key of one column is never created again, and the table that keeps the
        // deleted ids has the columns that it had.
        assert!(stores.contains("entity = 'Student'"), "{name}: {stores}");
        assert!(stores.contains("id_2 TEXT NOT NULL"), "{name}: {stores}");
    }
}

/// `Debug` hides a marked column, so the check of the stores says that its value is another one.
#[test]
fn a_store_that_changes_a_hidden_column_fails_its_check() {
    if !tools(RUST.tools, CODEGEN) {
        return;
    }
    let dir = project("memory-hidden", &RUST, "stores = \"memory\"\n");
    let model = "entity Person \"Person\" {\n  id: Int @pk\n  name: String @personal\n}\n\
                 usecase Join \"Join\"\ncreates(Join, Person)\n";
    std::fs::write(dir.join("model/shop.rdra"), model).unwrap();
    generate(&dir);
    let stores = dir.join("src/svc/stores.rs");
    let written = std::fs::read_to_string(&stores).unwrap();
    let broken = written.replacen(
        "Ok(rows.find(id).cloned())",
        "Ok(rows.find(id).cloned().map(|row| PersonRow { name: \"other\".into(), ..row }))",
        1,
    );
    assert_ne!(broken, written);
    std::fs::write(&stores, broken).unwrap();
    // `check --code` stops at a generated file that was edited, so run its probe alone.
    let out = Command::new("cargo")
        .current_dir(&dir)
        .args(["test", "--quiet", "--offline", "--test", "rdra_contract"])
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .expect("runs cargo");
    let all = text_slashed(&out);
    assert!(
        !out.status.success() && all.contains("with another value in a hidden column"),
        "{all}"
    );
    assert!(!all.contains("\"other\""), "{all}");
}

#[test]
fn go_memory_stores_pass_as_written() {
    memory_stores_pass_as_written(&GO, "", &MORE);
}

/// The PostgreSQL stores hold a row a use case writes against every other use of it, and a row it
/// only reads against a change alone.
#[test]
fn postgres_stores_lock_a_read_row_less_than_a_written_one() {
    for lang in [&TS, &RUST, &GO] {
        let dir = project("locks", lang, "stores = \"postgres\"\n");
        let model = fixtures().join("../many_events.rdra");
        std::fs::copy(model, dir.join("model/shop.rdra")).unwrap();
        generate(&dir);
        let stores = dir.join(format!("src/svc/stores.{}", lang.ext));
        let stores = std::fs::read_to_string(stores).unwrap();
        let locks = |table: &str, lock: &str| {
            let from = format!("FROM \"{table}\" WHERE \"id\" = ");
            let loads = stores.lines().filter(|l| l.contains(&from));
            loads.filter(|l| l.contains(lock)).count()
        };
        // Place reads the product and Stop writes it; Mail reads the order and Close writes it.
        for table in ["Product", "Order"] {
            assert_eq!(locks(table, " FOR NO KEY UPDATE"), 1, "{table}: {stores}");
            assert_eq!(locks(table, " FOR SHARE"), 1, "{table}: {stores}");
        }
        // No use case loads a note but to write it.
        assert_eq!(locks("Note", " FOR SHARE"), 0, "{stores}");
    }
}

/// Where a condition says that a room has no booking yet, the PostgreSQL stores hold the room, and
/// `db` needs no isolation level above `READ COMMITTED`.
#[test]
fn postgres_stores_hold_the_parent_of_rows_a_condition_finds_absent() {
    for (lang, hold) in [
        (&TS, "room.hold?."),
        (&RUST, "hold_room("),
        (&GO, "svcHoldRoom("),
    ] {
        let dir = project("holds", lang, "stores = \"postgres\"\n");
        std::fs::copy(
            fixtures().join("../races.rdra"),
            dir.join("model/shop.rdra"),
        )
        .unwrap();
        generate(&dir);
        let read = |file: &str| {
            let path = dir.join(format!("src/svc/{file}.{}", lang.ext));
            std::fs::read_to_string(path).unwrap()
        };
        let stores = read("stores");
        let held: Vec<&str> = stores
            .lines()
            .filter(|l| l.contains(" FOR UPDATE"))
            .collect();
        assert_eq!(held.len(), 1, "{stores}");
        assert!(held[0].contains(r#"FROM "Room" WHERE "id" = "#), "{stores}");
        let path = lang.paths.split('"').nth(1).unwrap();
        let domain = std::fs::read_to_string(dir.join("model").join(path)).unwrap();
        assert!(domain.contains(hold), "{domain}");
        // A comment says when another level is needed.
        let db = read("db");
        let mut code = db.lines().filter(|l| !l.trim_start().starts_with("//"));
        assert!(
            !code.any(|l| l.to_lowercase().contains("serializable")),
            "{db}"
        );
        assert!(db.contains("SERIALIZABLE") || db.contains("`Serializable`"));
    }
}

/// The comments of the functions that are written by hand say what refuses each value, what the
/// function must not do, and which rows no lock keeps: in the domain module, which is written again
/// with the model, and in the file that is written once.
#[test]
fn comments_say_what_a_hand_written_function_has_to_keep_to() {
    let project_of = |lang: &Language, name: &str| {
        let dir = project(&format!("hints-{name}"), lang, "");
        let model = fixtures().join(format!("../{name}.rdra"));
        std::fs::copy(model, dir.join("model/shop.rdra")).unwrap();
        generate(&dir);
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        let domain = read(
            dir.join("model")
                .join(lang.paths.split('"').nth(1).unwrap()),
        );
        let ext = lang.ext;
        let file = move |name: &str| read(dir.join(format!("src/svc/{name}.{ext}")));
        (domain, file)
    };
    for (lang, execute, hold) in [
        (&TS, "executeRaise", "write `hold` too"),
        (&RUST, "execute_raise", "write `hold_room` too"),
        (&GO, "ExecuteRaise", "write Hold too"),
    ] {
        let (domain, file) = project_of(lang, "given_values");
        let raise = file("raise");
        let checked = "Written to lot.price. Checked by Higher (Higher than the price now, on an open lot), UnderMost (At most what the house takes), ";
        for text in [&domain, &raise] {
            assert!(text.contains(checked), "{text}");
        }
        assert!(
            raise.contains(&format!("The comment of {execute}\n")),
            "{raise}"
        );
        for rule in [
            "runs before the conditions are checked",
            "A new row can join a list that",
            "Isolation: READ COMMITTED is enough",
            "at SERIALIZABLE where the stores do not lock so",
        ] {
            assert!(domain.contains(rule), "{rule}\n{domain}");
        }
        // No condition needs a row held against new ones below it.
        assert!(!file("house_store").contains("SERIALIZABLE"));
        // What a column takes is a condition too.
        let (_, file) = project_of(lang, "value_limits");
        let open = file("open");
        for limit in [
            "Checked by Length_Cart_note (Cart.note has from 1 to 20 characters).",
            "Checked by Range_Cart_qty (Cart.qty is from 1 to 100).",
        ] {
            assert!(open.contains(limit), "{open}");
        }
        // One reads a total the step calculates from the value.
        let (_, file) = project_of(lang, "many_total");
        let place = file("place");
        assert!(
            place.contains("WithinCredit (The total is within the customer's credit)"),
            "{place}"
        );
        // A store that takes a weaker lock on a room, and leaves out the member which holds it, lets two
        // bookings in.
        let (_, file) = project_of(lang, "races");
        let (room, booking) = (file("room_store"), file("booking_store"));
        assert!(room.contains(hold), "{room}");
        assert!(!booking.contains("SERIALIZABLE"), "{booking}");
    }
}

/// PostgreSQL keeps 63 bytes of a name. Stores that find a column by its name do not find a longer
/// one, and two that agree in those bytes are one column to every store.
#[test]
fn a_name_that_postgresql_cuts_is_refused_where_it_breaks_the_stores() {
    let long = "c".repeat(63);
    let model = |columns: &str| {
        format!("entity Item \"i\" {{\n  id: Int @pk\n{columns}}}\nusecase Add \"a\"\ncreates(Add, Item)\n")
    };
    let one = model(&format!("  {long}x: Int @default(1)\n"));
    let two = model(&format!(
        "  {long}x: Int @default(1)\n  {long}y: Int @default(1)\n"
    ));
    let fits = model(&format!("  {long}: Int @default(1)\n"));
    let by_name = format!("shorten Item.{long}x");
    let same = format!("Item.{long}x and Item.{long}y are one");
    let cases = [
        ("cut-pg", "stores = \"postgres\"\n", &one, None),
        ("cut-pg2", "stores = \"postgres\"\n", &two, Some(&same)),
        ("cut-lite", "stores = \"sqlite\"\n", &two, None),
        (
            "cut-reylo",
            "stores = \"reylo\"\ndialect = \"postgres\"\n",
            &one,
            Some(&by_name),
        ),
        (
            "cut-reylo-fits",
            "stores = \"reylo\"\ndialect = \"postgres\"\n",
            &fits,
            None,
        ),
    ];
    for (name, stores, model, why) in cases {
        let dir = project(name, &TS, stores);
        std::fs::write(dir.join("model/shop.rdra"), model).unwrap();
        let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
        assert_eq!(ok, why.is_none(), "{name}: {all}");
        assert!(
            why.is_none_or(|why| all.contains(why.as_str())),
            "{name}: {all}"
        );
    }
}

/// The database computes a `@derived` column, so no statement writes it. One that could be null in
/// a column with no room for it is refused.
#[test]
fn a_database_store_leaves_a_derived_column_to_the_database() {
    let dir = project("derived", &TS, "stores = \"sqlite\"\n");
    let model = std::fs::read_to_string(fixtures().join("../derived.rdra")).unwrap();
    let write = |text: &str| std::fs::write(dir.join("model/shop.rdra"), text).unwrap();
    let total = "  total: Int @derived(qty * 2)\n";
    assert!(model.contains(total));
    write(&model.replace(
        total,
        "  total: Int @derived(qty * 2)\n  cap: Int @null\n  full: Bool @derived(qty > cap)\n",
    ));
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    let why = "Order.full is @derived from cap, and the database computes a null where cap is null: mark full @null";
    assert!(!ok && all.contains(why), "{all}");
    assert!(all.contains("write the stores by hand"), "{all}");
    assert!(!dir.join("src/svc").exists());

    write(&model);
    generate(&dir);
    let stores = std::fs::read_to_string(dir.join("src/svc/stores.ts")).unwrap();
    let insert = "INSERT INTO \"Order\" (\"id\", \"status\", \"qty\", \"note\") VALUES";
    assert!(stores.contains(insert), "{stores}");
    let update = stores.lines().find(|l| l.contains("UPDATE \"Order\""));
    assert!(update.is_some_and(|l| !l.contains("bulk")), "{stores}");
}

/// `stores` is written on every run, so it does not take the place of a hand-written file; the
/// stores written by hand before it are left over.
#[test]
fn generated_stores_replace_no_hand_written_file() {
    let dir = project("memory-over", &TS, "");
    generate(&dir);
    let toml = dir.join("model/rdra.toml");
    let table = std::fs::read_to_string(&toml).unwrap() + "stores = \"memory\"\n";
    std::fs::write(&toml, table).unwrap();
    let svc = dir.join("src/svc");
    std::fs::rename(svc.join("pay.ts"), svc.join("stores.ts")).unwrap();
    let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(!ok && all.contains("a hand-written file is there"), "{all}");
    std::fs::rename(svc.join("stores.ts"), svc.join("pay.ts")).unwrap();
    generate(&dir);
    let (_, all) = rdra(&dir, &["check", "model", "--code"], "");
    let (_, left) = all.split_once("CodeSkeletonLeftOver").expect(&all);
    assert!(
        left.contains("order_store.ts (the store of Order)"),
        "{all}"
    );
}

/// `creates(..).many()`: the values list the call's further rows, which commit with it, and one
/// that a condition refuses, or that has the key of another, undoes the whole call.
fn a_call_takes_further_rows(lang: &Language, main: (&str, &str), run: &[&str]) {
    let said = "placed 1 3 2, RowsDiffer_Line 1 3 2, Open 1 3 2, placed 2 4 3";
    many_calls("many", lang, main, run, said);
}

/// `Open` ranges over the grants of its post's member through two keys, and `See` over the visits of
/// one place, which no key links.
const COSTLY: &str = r#"
entity Member "M" {
  id: Int @pk
  open: Bool @default(true)
}
entity Session "S" {
  id: Int @pk
}
entity Grant "G" {
  id: Int @pk
  state: Enum(live, gone) @default(live)
}
entity Post "P" {
  id: Int @pk
  state: Enum(draft, open) @default(draft)
}
entity Visit "V" {
  id: Int @pk
  place: Int
  state: Enum(asked, booked) @default(asked)
}
relate(Session, Member, N:1)
relate(Grant, Session, N:1)
relate(Post, Member, N:1)
usecase Join "join"
creates(Join, Member)
usecase Enter "enter"
creates(Enter, Session)
usecase Allow "allow"
creates(Allow, Grant)
usecase Revoke "revoke"
transitions(Revoke, Grant.state, live -> gone)
usecase Write "write"
creates(Write, Post)
usecase Open "open"
transitions(Open, Post.state, draft -> open)
condition Allowed "a"
holds(Allowed, Member.open == true).none(Grant.state == live).along(Member, Session, Grant)
applies_to(Allowed, Open)
usecase Ask "ask"
creates(Ask, Visit)
chooses(Ask, Visit.place)
usecase See "see"
transitions(See, Visit.state, asked -> booked)
condition Alone "g"
holds(Alone, Visit).none(Visit).same(place)
applies_to(Alone, See)
"#;

/// The comment of a call names each statement that grows with the table or runs for each row.
#[test]
fn a_call_says_what_it_costs() {
    for (i, lang) in [&TS, &RUST, &GO].into_iter().enumerate() {
        let dir = project(&format!("costs-{i}"), lang, "stores = \"memory\"\n");
        std::fs::write(dir.join("model/shop.rdra"), COSTLY).unwrap();
        generate(&dir);
        let domain = ["src/domain.ts", "src/domain.rs", "domain/domain.go"][i];
        let all = std::fs::read_to_string(dir.join(domain)).unwrap();
        let costs: Vec<&str> = (all.lines())
            .filter_map(|line| Some(line.split_once("SQL cost: ")?.1))
            .collect();
        let whole = |of: &str| {
            [
                format!("a call reads every {of} row, since no key links those its conditions range over to a row it loads. The time grows with the table."),
                format!("a PostgreSQL store locks the {of} table against every other write until the call ends, since it loads no row whose lock keeps a {of} row from being added. Such calls run one at a time."),
            ]
        };
        let expected = [
            // The Session rows below them are looked up by one statement, and so are the Grant rows.
            whole("Member"),
            whole("Visit"),
        ];
        assert_eq!(costs, expected.concat(), "{}", lang.ext);
    }
}

/// The project of the fixture `name` over generated memory stores, with the program `main` in
/// it, prints `said`.
fn many_calls(name: &str, lang: &Language, main: (&str, &str), run: &[&str], said: &str) {
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project(name, lang, "stores = \"memory\"\n");
    let model = fixtures().join(format!("../{name}.rdra"));
    std::fs::copy(model, dir.join("model/shop.rdra")).unwrap();
    generate(&dir);
    let path = dir.join(main.0);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, main.1).unwrap();
    let out = Command::new(run[0])
        .current_dir(&dir)
        .args(&run[1..])
        .output()
        .unwrap();
    let all = text_slashed(&out);
    assert!(all.contains(said), "{all}");
}

#[test]
fn typescript_a_call_takes_further_rows() {
    let main = r#"import { BuyerCapability, ProductId, executePlace } from "./domain.ts";
import { openDb } from "./svc/db.ts";

const db = openDb();
const product = (n: number): ProductId => {
  const id = ProductId.parse(n);
  if (!id.ok) throw new Error("no id");
  return id.value;
};
await db.transaction(async (s) => {
  for (const n of [1, 2, 3]) await s.product.insert({ id: product(n), open: true });
  return s.product.insert({ id: product(4), open: false });
});
const said: string[] = [];
const place = async (products: readonly number[], memos: readonly string[]) => {
  const r = await executePlace(db, BuyerCapability.issue(), { parentProduct: product(1) }, async () => ({
    ok: true,
    value: {
      lineQty: 1,
      memoBody: "first",
      moreLineRows: products.map((n) => ({ parentProduct: product(n), lineQty: n })),
      moreMemoRows: memos.map((memoBody) => ({ memoBody })),
    },
  }));
  const counts = await db.transaction(async (s) => {
    const [order, line, memo] = [await s.order.all(), await s.line.all(), await s.memo.all()];
    if (!order.ok || !line.ok || !memo.ok) throw new Error("no rows");
    return { ok: true, value: [order.value.length, line.value.length, memo.value.length] } as const;
  });
  const how = r.ok ? "placed" : r.error.kind === "Rejected" ? r.error.condition : r.error.kind;
  said.push(`${how} ${counts.ok ? counts.value.join(" ") : ""}`);
};
await place([2, 3], ["second"]);
await place([2, 1], []);
await place([2, 4], []);
await place([], []);
console.log(said.join(", "));
"#;
    a_call_takes_further_rows(&TS, ("src/many.ts", main), &["node", "src/many.ts"]);
}

#[test]
fn rust_a_call_takes_further_rows() {
    let main = r#"use my_shop::domain::*;
use my_shop::svc::db::Database;

fn place(db: &mut Database, products: &[i64], memos: &[&str]) -> String {
    let r = execute_place::<_, PlaceError>(db, BuyerCapability::issue().into(), 1.into(), |_, _| {
        Ok(PlaceValues {
            line_id: None,
            line_qty: 1,
            memo_id: None,
            memo_body: "first".to_string(),
            order_id: None,
            more_line_rows: (products.iter())
                .map(|n| PlaceMoreLineRow {
                    parent_product: (*n).into(),
                    values: PlaceMoreLineValues { line_id: None, line_qty: *n },
                })
                .collect(),
            more_memo_rows: (memos.iter())
                .map(|m| PlaceMoreMemoRow {
                    values: PlaceMoreMemoValues { memo_id: None, memo_body: (*m).to_string() },
                })
                .collect(),
        })
    });
    let how = match r {
        Ok(_) => "placed",
        Err(PlaceError::Rejected(r)) => r.condition,
        Err(_) => "another error",
    };
    let mut tx = db.begin().unwrap();
    let counts = [
        tx.all_order().unwrap().len(),
        tx.all_line().unwrap().len(),
        tx.all_memo().unwrap().len(),
    ];
    format!("{how} {} {} {}", counts[0], counts[1], counts[2])
}

fn main() {
    let mut db = Database::default();
    let mut tx = db.begin().unwrap();
    for n in 1..=4 {
        tx.insert_product(&Product { id: n.into(), open: n < 4 }).unwrap();
    }
    StoreTx::commit(tx).unwrap();
    let said = [
        place(&mut db, &[2, 3], &["second"]),
        place(&mut db, &[2, 1], &[]),
        place(&mut db, &[2, 4], &[]),
        place(&mut db, &[], &[]),
    ];
    println!("{}", said.join(", "));
}
"#;
    let run = ["cargo", "run", "--quiet", "--offline", "--bin", "many"];
    a_call_takes_further_rows(&RUST, ("src/bin/many.rs", main), &run);
}

#[test]
fn go_a_call_takes_further_rows() {
    let main = r#"package main

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"example.com/shop/domain"
	"example.com/shop/src/svc"
)

func main() {
	ctx := context.Background()
	db := svc.NewDatabase()
	in := func(body func(s domain.Stores) error) {
		if err := db.Transaction(ctx, func(_ context.Context, s domain.Stores) error { return body(s) }); err != nil {
			panic(err)
		}
	}
	in(func(s domain.Stores) error {
		for n := domain.ProductId(1); n <= 4; n++ {
			if _, err := s.Product().Insert(ctx, domain.Product{Id: n, Open: n < 4}); err != nil {
				return err
			}
		}
		return nil
	})
	var said []string
	place := func(products []domain.ProductId, memos []string) {
		_, err := domain.ExecutePlace(ctx, db, domain.IssueBuyerCapability(), 1, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
			v := domain.NewPlaceValues(1, "first")
			for _, p := range products {
				v.MoreLineRows = append(v.MoreLineRows, domain.PlaceMoreLineRow{ParentProduct: p, Values: domain.NewPlaceMoreLineValues(int64(p))})
			}
			for _, m := range memos {
				v.MoreMemoRows = append(v.MoreMemoRows, domain.PlaceMoreMemoRow{Values: domain.NewPlaceMoreMemoValues(m)})
			}
			return v, nil
		})
		how := "placed"
		var refused *domain.Rejected
		if errors.As(err, &refused) {
			how = refused.Condition
		} else if err != nil {
			how = err.Error()
		}
		in(func(s domain.Stores) error {
			orders, err1 := s.Order().All(ctx)
			lines, err2 := s.Line().All(ctx)
			memos, err3 := s.Memo().All(ctx)
			said = append(said, fmt.Sprintf("%s %d %d %d", how, len(orders), len(lines), len(memos)))
			return errors.Join(err1, err2, err3)
		})
	}
	place([]domain.ProductId{2, 3}, []string{"second"})
	place([]domain.ProductId{2, 1}, nil)
	place([]domain.ProductId{2, 4}, nil)
	place(nil, nil)
	fmt.Println(strings.Join(said, ", "))
}
"#;
    let run = ["go", "run", "./cmd/many"];
    a_call_takes_further_rows(&GO, ("cmd/many/main.go", main), &run);
}

/// Each line takes its quantity from the stock of its own product, the second line of a product
/// from what the first left, and a line the stock does not cover undoes the whole call: the
/// stock of the two products and the number of orders after each call.
const STOCKS: &str = "placed 5 8 1, Floor_Product_stock 5 8 1, placed 0 8 2";

#[test]
fn typescript_each_line_takes_from_its_own_product() {
    let main = r#"import { ProductId, executePlace } from "./domain.ts";
import { openDb } from "./svc/db.ts";

const db = openDb();
const product = (n: number): ProductId => {
  const id = ProductId.parse(n);
  if (!id.ok) throw new Error("no id");
  return id.value;
};
await db.transaction(async (s) => {
  await s.product.insert({ id: product(1), stock: 10 });
  return s.product.insert({ id: product(2), stock: 10 });
});
const said: string[] = [];
const place = async (first: readonly [number, number], more: readonly (readonly [number, number])[]) => {
  const r = await executePlace(db, { product: product(first[0]) }, async () => ({
    ok: true,
    value: {
      lineQty: first[1],
      moreLineRows: more.map(([n, lineQty]) => ({ product: product(n), lineQty })),
    },
  }));
  const now = await db.transaction(async (s) => {
    const [a, b, orders] = [await s.product.load(product(1)), await s.product.load(product(2)), await s.order.all()];
    if (!a.ok || !b.ok || !orders.ok) throw new Error("no rows");
    return { ok: true, value: `${a.value?.stock} ${b.value?.stock} ${orders.value.length}` } as const;
  });
  const how = r.ok ? "placed" : r.error.kind === "Rejected" ? r.error.condition : r.error.kind;
  said.push(`${how} ${now.ok ? now.value : ""}`);
};
await place([1, 3], [[2, 2], [1, 2]]);
await place([2, 1], [[1, 3], [1, 3]]);
await place([1, 5], []);
console.log(said.join(", "));
"#;
    let run = ["node", "src/stock.ts"];
    many_calls("many_stock", &TS, ("src/stock.ts", main), &run, STOCKS);
}

#[test]
fn rust_each_line_takes_from_its_own_product() {
    let main = r#"use my_shop::domain::*;
use my_shop::svc::db::Database;

fn place(db: &mut Database, first: (i64, i64), more: &[(i64, i64)]) -> String {
    let r = execute_place::<_, PlaceError>(db, first.0.into(), |_, _| {
        Ok(PlaceValues {
            line_id: None,
            line_qty: first.1,
            order_id: None,
            more_line_rows: (more.iter())
                .map(|(n, qty)| PlaceMoreLineRow {
                    product: (*n).into(),
                    values: PlaceMoreLineValues { line_id: None, line_qty: *qty },
                })
                .collect(),
        })
    });
    let how = match r {
        Ok(_) => "placed",
        Err(PlaceError::Rejected(r)) => r.condition,
        Err(_) => "another error",
    };
    let mut tx = db.begin().unwrap();
    let mut stock = |n: i64| tx.load_product(&n.into()).unwrap().unwrap().stock;
    let stocks = [stock(1), stock(2)];
    format!("{how} {} {} {}", stocks[0], stocks[1], tx.all_order().unwrap().len())
}

fn main() {
    let mut db = Database::default();
    let mut tx = db.begin().unwrap();
    for n in [1, 2] {
        tx.insert_product(&Product { id: n.into(), stock: 10 }).unwrap();
    }
    StoreTx::commit(tx).unwrap();
    let said = [
        place(&mut db, (1, 3), &[(2, 2), (1, 2)]),
        place(&mut db, (2, 1), &[(1, 3), (1, 3)]),
        place(&mut db, (1, 5), &[]),
    ];
    println!("{}", said.join(", "));
}
"#;
    let run = ["cargo", "run", "--quiet", "--offline", "--bin", "stock"];
    many_calls(
        "many_stock",
        &RUST,
        ("src/bin/stock.rs", main),
        &run,
        STOCKS,
    );
}

#[test]
fn go_each_line_takes_from_its_own_product() {
    let main = r#"package main

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"example.com/shop/domain"
	"example.com/shop/src/svc"
)

type line struct {
	product domain.ProductId
	qty     int64
}

func main() {
	ctx := context.Background()
	db := svc.NewDatabase()
	in := func(body func(s domain.Stores) error) {
		if err := db.Transaction(ctx, func(_ context.Context, s domain.Stores) error { return body(s) }); err != nil {
			panic(err)
		}
	}
	in(func(s domain.Stores) error {
		_, err1 := s.Product().Insert(ctx, domain.Product{Id: 1, Stock: 10})
		_, err2 := s.Product().Insert(ctx, domain.Product{Id: 2, Stock: 10})
		return errors.Join(err1, err2)
	})
	var said []string
	place := func(first line, more ...line) {
		_, err := domain.ExecutePlace(ctx, db, first.product, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
			v := domain.NewPlaceValues(first.qty)
			for _, l := range more {
				v.MoreLineRows = append(v.MoreLineRows, domain.PlaceMoreLineRow{Product: l.product, Values: domain.NewPlaceMoreLineValues(l.qty)})
			}
			return v, nil
		})
		how := "placed"
		var refused *domain.Rejected
		if errors.As(err, &refused) {
			how = refused.Condition
		} else if err != nil {
			how = err.Error()
		}
		in(func(s domain.Stores) error {
			a, err1 := s.Product().Load(ctx, 1)
			b, err2 := s.Product().Load(ctx, 2)
			orders, err3 := s.Order().All(ctx)
			if err := errors.Join(err1, err2, err3); err != nil {
				return err
			}
			said = append(said, fmt.Sprintf("%s %d %d %d", how, a.Stock, b.Stock, len(orders)))
			return nil
		})
	}
	place(line{1, 3}, line{2, 2}, line{1, 2})
	place(line{2, 1}, line{1, 3}, line{1, 3})
	place(line{1, 5})
	fmt.Println(strings.Join(said, ", "))
}
"#;
    let run = ["go", "run", "./cmd/stock"];
    many_calls("many_stock", &GO, ("cmd/stock/main.go", main), &run, STOCKS);
}

/// A total starts at its `@default` of 1 and takes the amount of each line: the call returns the order
/// as it stores it, and a line that takes the total past the customer's credit of 4 undoes the
/// whole call. After each call the total returned, the totals stored and the number of lines.
const TOTALS: &str = "4 [4] 2, WithinCredit [4] 2, 2 [4 2] 3";

#[test]
fn typescript_a_total_takes_every_line() {
    let main = r#"import { CustomerId, executePlace } from "./domain.ts";
import { openDb } from "./svc/db.ts";

const db = openDb();
const id = CustomerId.parse(1);
if (!id.ok) throw new Error("no id");
const parentCustomer = id.value;
await db.transaction((s) => s.customer.insert({ id: parentCustomer, credit: 4 }));
const said: string[] = [];
const place = async (lineAmount: number, more: readonly number[]) => {
  const r = await executePlace(db, { parentCustomer }, async () => ({
    ok: true,
    value: { lineAmount, moreLineRows: more.map((n) => ({ lineAmount: n })) },
  }));
  const now = await db.transaction(async (s) => {
    const [orders, lines] = [await s.order.all(), await s.line.all()];
    if (!orders.ok || !lines.ok) throw new Error("no rows");
    return { ok: true, value: `[${orders.value.map((o) => o.total).join(" ")}] ${lines.value.length}` } as const;
  });
  const how = r.ok ? r.value.order.total : r.error.kind === "Rejected" ? r.error.condition : r.error.kind;
  said.push(`${how} ${now.ok ? now.value : ""}`);
};
await place(2, [1]);
await place(2, [2]);
await place(1, []);
console.log(said.join(", "));
"#;
    let run = ["node", "src/total.ts"];
    many_calls("many_total", &TS, ("src/total.ts", main), &run, TOTALS);
}

#[test]
fn rust_a_total_takes_every_line() {
    let main = r#"use my_shop::domain::*;
use my_shop::svc::db::Database;

fn place(db: &mut Database, first: i64, more: &[i64]) -> String {
    let r = execute_place::<_, PlaceError>(db, 1.into(), |_, _| {
        Ok(PlaceValues {
            line_id: None,
            line_amount: first,
            order_id: None,
            more_line_rows: (more.iter())
                .map(|n| PlaceMoreLineRow {
                    values: PlaceMoreLineValues { line_id: None, line_amount: *n },
                })
                .collect(),
        })
    });
    let how = match r {
        Ok(placed) => placed.order.total().to_string(),
        Err(PlaceError::Rejected(r)) => r.condition.to_string(),
        Err(_) => "another error".to_string(),
    };
    let mut tx = db.begin().unwrap();
    let totals: Vec<String> = (tx.all_order().unwrap().iter()).map(|o| o.total.to_string()).collect();
    format!("{how} [{}] {}", totals.join(" "), tx.all_line().unwrap().len())
}

fn main() {
    let mut db = Database::default();
    let mut tx = db.begin().unwrap();
    tx.insert_customer(&Customer { id: 1.into(), credit: 4 }).unwrap();
    StoreTx::commit(tx).unwrap();
    let said = [place(&mut db, 2, &[1]), place(&mut db, 2, &[2]), place(&mut db, 1, &[])];
    println!("{}", said.join(", "));
}
"#;
    let run = ["cargo", "run", "--quiet", "--offline", "--bin", "total"];
    many_calls(
        "many_total",
        &RUST,
        ("src/bin/total.rs", main),
        &run,
        TOTALS,
    );
}

#[test]
fn go_a_total_takes_every_line() {
    let main = r#"package main

import (
	"context"
	"errors"
	"fmt"
	"strings"

	"example.com/shop/domain"
	"example.com/shop/src/svc"
)

func main() {
	ctx := context.Background()
	db := svc.NewDatabase()
	in := func(body func(s domain.Stores) error) {
		if err := db.Transaction(ctx, func(_ context.Context, s domain.Stores) error { return body(s) }); err != nil {
			panic(err)
		}
	}
	in(func(s domain.Stores) error {
		_, err := s.Customer().Insert(ctx, domain.Customer{Id: 1, Credit: 4})
		return err
	})
	var said []string
	place := func(first int64, more ...int64) {
		placed, err := domain.ExecutePlace(ctx, db, 1, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
			v := domain.NewPlaceValues(first)
			for _, n := range more {
				v.MoreLineRows = append(v.MoreLineRows, domain.PlaceMoreLineRow{Values: domain.NewPlaceMoreLineValues(n)})
			}
			return v, nil
		})
		var how string
		var refused *domain.Rejected
		if errors.As(err, &refused) {
			how = refused.Condition
		} else if err != nil {
			how = err.Error()
		} else {
			how = fmt.Sprint(placed.Order.Total())
		}
		in(func(s domain.Stores) error {
			orders, err1 := s.Order().All(ctx)
			lines, err2 := s.Line().All(ctx)
			var totals []int64
			for _, o := range orders {
				totals = append(totals, o.Total)
			}
			said = append(said, fmt.Sprintf("%s %v %d", how, totals, len(lines)))
			return errors.Join(err1, err2)
		})
	}
	place(2, 1)
	place(2, 2)
	place(1)
	fmt.Println(strings.Join(said, ", "))
}
"#;
    let run = ["go", "run", "./cmd/total"];
    many_calls("many_total", &GO, ("cmd/total/main.go", main), &run, TOTALS);
}

/// The test `text` with the call of the user's function, which it has as a comment, made code.
fn called(text: &str) -> String {
    let (before, rest) = text.split_once("// Call your function").expect("a call");
    let (line, rest) = rest.split_once('\n').unwrap();
    let mut call = true;
    let rest: Vec<String> = (rest.lines())
        .map(|l| {
            call &= l.trim_start().starts_with("//");
            match call {
                true => l.replacen("// ", "", 1),
                false => l.to_string(),
            }
        })
        .collect();
    format!("{before}// Call your function{line}\n{}\n", rest.join("\n"))
}

/// `value_tests = true` writes a test beside each values function, once: it runs as written up to
/// its last line, and with what the call must store there it fails on a wrong value, and
/// `check --code=run` with it.
fn value_tests_find_a_wrong_value(lang: &Language, test: &str, command: &[&str], fill: [&str; 4]) {
    let [last, expected, open, value] = fill;
    if !tools(lang.tools, CODEGEN) {
        return;
    }
    let dir = project(
        "value-tests",
        lang,
        "stores = \"memory\"\nvalue_tests = true\n",
    );
    // What @types/node says of the modules a test imports.
    std::fs::write(
        dir.join("src/node.d.ts"),
        "declare module \"node:test\" {\n  export function test(name: string, run: () => Promise<void>): void;\n}\ndeclare module \"node:assert/strict\" {\n  const assert: { deepEqual(got: unknown, want: unknown): void; ifError(error: unknown): void };\n  export default assert;\n}\n",
    )
    .unwrap();
    let written = generate(&dir);
    // The store can give the id `place` and `ship2` leave open: their functions are complete.
    let tests: Vec<&str> = (written.lines())
        .filter(|l| l.contains("test.") && l.contains("src/svc/") && !l.contains("contract"))
        .collect();
    assert_eq!(tests, [format!("wrote src/svc/{test}")], "{written}");

    let test = dir.join("src/svc").join(test);
    let text = std::fs::read_to_string(&test).unwrap();
    let (_, all) = rdra(&dir, &["check", "model", "--code"], "");
    assert!(all.contains("(the test of the values of Pay)"), "{all}");
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(
        ok && all.contains("write the tests beside Pay, and test the others"),
        "{all}"
    );

    let run = || {
        let out = Command::new(command[0])
            .args(&command[1..])
            .current_dir(&dir)
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .output()
            .unwrap();
        (out.status.success(), text_slashed(&out))
    };
    let pay = dir.join(format!("src/svc/pay.{}", lang.ext));
    let function = std::fs::read_to_string(&pay).unwrap();
    assert_eq!(function.matches(open).count(), 1, "{function}");
    let pays = |at: &str| {
        let written = function.replace(open, &value.replace("@AT", at));
        // TypeScript's import of it, which nothing uses then.
        std::fs::write(&pay, written.replace("  unwritten,\n", "")).unwrap();
    };
    pays("2026-02-01T09:00:00Z");
    let (ok, all) = run();
    assert!(!ok && all.contains("not implemented"), "{all}");
    // A test that nobody has written compiles whatever the function takes by then.
    let takes_one = std::fs::read_to_string(&pay).unwrap();
    std::fs::write(
        &pay,
        takes_one.replacen("order: ", "more: bool, order: ", 1),
    )
    .unwrap();
    let (ok, all) = run();
    assert!(!ok && all.contains("not implemented"), "{all}");
    std::fs::write(&pay, takes_one).unwrap();

    assert_eq!(text.matches(last).count(), 1, "{text}");
    // A test that passes says nothing of the function where it does not call it, or is skipped.
    let quiet = match lang.ext {
        "ts" => "void after;",
        _ => last.lines().next().unwrap(),
    };
    let uncalled = text.replace(last, quiet);
    std::fs::write(&test, &uncalled).unwrap();
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    let never = "your functions: not tested: ";
    assert!(
        ok && all.contains(never) && all.contains("Pay (its tests never name it)"),
        "{all}"
    );
    let skipped = match lang.ext {
        "ts" => uncalled.replacen("test(\"", "test.skip(\"", 1),
        "rs" => uncalled.replacen("#[test]", "#[test]\n#[ignore]", 1),
        _ => uncalled.replacen("t *testing.T) {\n", "t *testing.T) {\n\tt.Skip()\n", 1),
    };
    assert_ne!(skipped, uncalled);
    std::fs::write(&test, skipped).unwrap();
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(
        !ok && all.contains("the command ran no test of your functions"),
        "{all}"
    );

    std::fs::write(&test, called(&text).replace(last, expected)).unwrap();
    generate(&dir);
    assert!(std::fs::read_to_string(&test).unwrap().contains(expected));
    let (ok, all) = run();
    assert!(ok, "{all}");
    // `check --code=run` runs it with the model's traces.
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(
        ok && all.contains("your functions: the tests of Pay passed; not tested: "),
        "{all}"
    );
    pays("2026-02-01T10:00:00Z");
    let (ok, all) = run();
    assert!(!ok && all.contains("2026-02-01T10:00:00"), "{all}");
    let (ok, all) = rdra(&dir, &["check", "model", "--code=run"], "");
    assert!(
        !ok && all.contains("error[CodeServiceTest]")
            && all.contains("a test of your functions fails: "),
        "{all}"
    );
}

#[test]
fn typescript_value_tests_find_a_wrong_value() {
    value_tests_find_a_wrong_value(
        &TS,
        "pay.test.ts",
        &["node", "--experimental-strip-types", "--test", "src/svc/pay.test.ts"],
        [
            "unwritten(\"the values of Pay\", after);",
            "assert.deepEqual(after.order.map((o) => o.paid_at), [\"2026-02-01T09:00:00Z\"]);",
            "return unwritten(\"Pay\", context, stores);",
            "void context;\n    void stores;\n    const { DateTime } = await import(\"../domain.ts\");\n    const at = DateTime.parse(\"@AT\");\n    if (!at.ok) throw at.error;\n    return { ok: true, value: { orderPaidAt: at.value } };",
        ],
    );
}

#[test]
fn rust_value_tests_find_a_wrong_value() {
    value_tests_find_a_wrong_value(
        &RUST,
        "pay.test.rs",
        &["cargo", "test", "--offline", "--lib"],
        [
            "let _ = after;\n    unimplemented!(\"rdra-ish unimplemented port\")",
            "let paid_at = after.order[0].paid_at.as_ref();\n    assert_eq!(paid_at.unwrap().to_string(), \"2026-02-01T09:00:00Z\");",
            "let _ = (cx, tx);\n        unimplemented!(\"rdra-ish unimplemented port\")",
            "let _ = (cx, tx);\n        Ok(crate::domain::PayValues { order_paid_at: \"@AT\".parse().unwrap() })",
        ],
    );
}

#[test]
fn go_value_tests_find_a_wrong_value() {
    value_tests_find_a_wrong_value(
        &GO,
        "pay_test.go",
        &["go", "test", "./src/svc", "-run", "TestPayValues"],
        [
            "_ = after\n\tt.Fatal(domain.ErrUnimplemented)",
            "if at := *after.Order[0].PaidAt; at != \"2026-02-01T09:00:00Z\" {\n\t\tt.Fatal(at)\n\t}",
            "return domain.PayValues{}, domain.ErrUnimplemented",
            "return domain.NewPayValues(\"@AT\"), nil",
        ],
    );
}

/// The tests of `fixtures/codegen/<name>.rdra` compile as written: rows with keys over several
/// columns and wrapped values, callers, events, and actions named as the tests name their own.
#[test]
fn value_tests_of_other_models_compile() {
    for name in [
        "composite_key",
        "caller_values",
        "personal_data",
        "hidden_names",
        "value_test_names",
    ] {
        for (lang, more) in [(&RUST, ""), (&RUST, "async = true\n"), (&GO, "")] {
            if !tools(lang.tools, CODEGEN) {
                continue;
            }
            let table = format!(
                "stores = \"memory\"\nvalue_tests = true\nconformance_states = 256\n{more}"
            );
            let dir = project(&format!("tests-{name}{}", more.len()), lang, &table);
            std::fs::copy(
                fixtures().join(format!("../{name}.rdra")),
                dir.join("model/shop.rdra"),
            )
            .unwrap();
            generate(&dir);
            let (tool, args): (&str, &[&str]) = match lang.table {
                "go" => ("go", &["vet", "./..."]),
                _ => ("cargo", &["test", "--offline", "--lib", "--no-run"]),
            };
            let out = Command::new(tool)
                .current_dir(&dir)
                .args(args)
                .env("CARGO_TARGET_DIR", dir.join("target"))
                .output()
                .unwrap();
            assert!(out.status.success(), "{name}: {}", text_slashed(&out));
        }
    }
}

/// `value_tests` without what the tests are made of is refused.
#[test]
fn value_tests_need_the_skeletons_and_the_traces() {
    let dir = project("needs", &GO, "value_tests = true\n");
    let table = dir.join("model/rdra.toml");
    let text = std::fs::read_to_string(&table).unwrap();
    for key in ["skeletons", "traces"] {
        let without: Vec<&str> = text.lines().filter(|l| !l.starts_with(key)).collect();
        std::fs::write(&table, without.join("\n")).unwrap();
        let (ok, all) = rdra(&dir, &["codegen", "model", "--code"], "");
        assert!(!ok && all.contains("names `value_tests` without"), "{all}");
    }
}

/// Stores over PostgreSQL with no server to test them on end the check before the traces and the build,
/// and say what to do.
#[test]
fn a_run_without_its_database_says_so_first() {
    let table = "stores = \"postgres\"\n";
    let dir = project("no-server", &TS, table);
    generate(&dir);
    let run = |url: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
        command
            .current_dir(&dir)
            .args(["check", "model", "--code=run"]);
        command.env_remove("TEST_DATABASE_URL");
        let out = command
            .envs(url.map(|u| ("TEST_DATABASE_URL", u)))
            .output()
            .unwrap();
        assert!(!out.status.success());
        let all = text_slashed(&out);
        assert!(
            all.contains("error[CodeTestDatabase]: [code.ts]: "),
            "{all}"
        );
        assert!(!all.contains("running the model's"), "{all}");
        all
    };
    let all = run(None);
    assert!(
        all.contains("add `test_database = \"postgres:17\"` to [code.ts]"),
        "{all}"
    );
    // A port that was free a moment ago.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = free.local_addr().unwrap().to_string();
    drop(free);
    let all = run(Some(&format!("postgres://u:secret@{at}/x")));
    assert!(all.contains(&format!("nothing answers at {at}")), "{all}");
    assert!(!all.contains("secret"), "{all}");
    let _ = std::fs::remove_dir_all(&dir);
}
