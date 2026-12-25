//! `[code.rust] async = true`: the contracts, `ConformancePort` and `CommitStore` are async, on
//! `&self` with `Send` futures (docs/cli-reference.md, "An async Rust service"). On
//! `tests/fixtures/codegen/commit.rdra` the service of `async_service.rs`, whose store suspends
//! in every write until another thread wakes it, passes `check --code=run` with no runtime and
//! no adapter between; `FAULT=keep-mark` fails it; a contract it leaves unimplemented is
//! reported, not run; and the domain code has no clippy warning. The key is for `[code.rust]`
//! with `domain` only.
//!
//! With `RDRA_PROPTEST` (see `codegen_pbt_rust.rs`) the property test holds the same service to
//! generated cases.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{found_or_skip, tool, CODEGEN};

const MANIFEST: &str = r#"[model]
name = "shop"

[code.rust]
domain = "../svc/src/domain.rs"
traces = "../svc/tests/traces.txt"
probe = "../svc/tests/rdra_contract.rs"
service = "svc::service::Service"
module = "svc::domain"
new = "svc::service::Service::new()"
async = true
"#;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

/// An empty directory for the project `name`, with commit.rdra under `model/`.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-async-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::copy(fixtures().join("commit.rdra"), dir.join("model/shop.rdra")).unwrap();
    dir
}

fn rdra(dir: &Path, args: &[&str], fault: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("FAULT", fault)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .expect("runs rdra-ish")
}

/// The model with `manifest`, and `svc/`, a crate of the async service with `dependencies` in
/// its Cargo.toml, its generated files written by `codegen --code`.
fn project(name: &str, manifest: &str, dependencies: &str) -> PathBuf {
    let dir = scratch(name);
    for d in ["svc/src", "svc/tests", "svc/.cargo"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("model/rdra.toml"), manifest).unwrap();
    std::fs::write(
        dir.join("svc/Cargo.toml"),
        format!("[package]\nname = \"svc\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n{dependencies}"),
    )
    .unwrap();
    std::fs::write(
        dir.join("svc/src/lib.rs"),
        "//! The async service.\n#[allow(dead_code)]\npub mod domain;\npub mod service;\n",
    )
    .unwrap();
    std::fs::copy(
        fixtures().join("async_service.rs"),
        dir.join("svc/src/service.rs"),
    )
    .unwrap();
    let out = rdra(&dir, &["codegen", "model", "--code"], "");
    assert!(out.status.success(), "{}", text(&out));
    dir
}

#[test]
fn an_async_service_passes_the_traces_without_an_adapter() {
    if !tool("cargo", CODEGEN) {
        return;
    }
    let dir = project("run", MANIFEST, "");
    let run = |fault: &str| rdra(&dir, &["check", "model", "--code=run"], fault);
    let out = run("");
    assert!(out.status.success(), "{}", text(&out));

    let out = run("keep-mark");
    let all = text(&out);
    assert_eq!(out.status.code(), Some(1), "{all}");
    assert!(all.contains("store only: mark Ship Order "), "{all}");

    let clippy = Command::new("cargo")
        .current_dir(dir.join("svc"))
        .args(["clippy", "--offline", "--", "-D", "warnings"])
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .expect("runs cargo");
    assert!(clippy.status.success(), "{}", text(&clippy));

    let service = dir.join("svc/src/service.rs");
    let whole = std::fs::read_to_string(&service).unwrap();
    let at = whole.find("impl CancelUseCase for Service {").unwrap();
    let end = at + whole[at..].find("\n}\n").unwrap() + 3;
    let without = format!("{}{}", &whole[..at], &whole[end..]);
    std::fs::write(
        &service,
        format!("{without}\nimpl UnimplementedCancelUseCase for Service {{}}\n"),
    )
    .unwrap();
    let out = run("");
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert!(
        all.contains("unimplemented: 1 use case (Cancel): "),
        "{all}"
    );

    std::fs::write(&service, without).unwrap();
    let out = rdra(&dir, &["check", "model", "--code=build"], "");
    let all = text(&out);
    assert_eq!(out.status.code(), Some(1), "{all}");
    assert!(all.contains("CancelUseCase"), "{all}");
}

#[test]
fn the_property_test_runs_on_an_async_service() {
    const REQUIRE: &str = "RDRA_REQUIRE_PROPTEST";
    let vendor = std::env::var_os("RDRA_PROPTEST").map(PathBuf::from);
    if !tool("cargo", REQUIRE)
        || !found_or_skip(
            vendor.as_ref().is_some_and(|d| d.is_dir()),
            "RDRA_PROPTEST names no directory of vendored crates holding proptest",
            REQUIRE,
        )
    {
        return;
    }
    let dir = project(
        "pbt",
        &format!("{MANIFEST}pbt = \"../svc/tests/rdra_pbt.rs\"\n"),
        "\n[dev-dependencies]\nproptest = \"=1.12.0\"\nproptest-state-machine = \"=0.9.0\"\n",
    );
    std::fs::write(
        dir.join("svc/.cargo/config.toml"),
        format!(
            "[source.crates-io]\nreplace-with = \"vendored\"\n\n[source.vendored]\ndirectory = {:?}\n\n[net]\noffline = true\n",
            vendor.unwrap().display().to_string()
        ),
    )
    .unwrap();
    let out = rdra(&dir, &["check", "model", "--code=run"], "");
    let all = text(&out);
    assert!(out.status.success(), "{all}");
    assert!(all.contains("200 cases"), "{all}");
}

#[test]
fn the_key_is_for_the_domain_code_of_rust() {
    let dir = scratch("key");
    for (table, says) in [
        (
            "[code.go]\ndomain = \"../domain.go\"\nasync = true\n",
            "`async` is for [code.rust] only",
        ),
        (
            "[code.rust]\nadapter = \"../a.rs\"\ntraces = \"../t.txt\"\nasync = true\n",
            "`async` changes the contracts of the domain code, and this table names `adapter`",
        ),
    ] {
        std::fs::write(
            dir.join("model/rdra.toml"),
            format!("[model]\nname = \"shop\"\n\n{table}"),
        )
        .unwrap();
        let out = rdra(&dir, &["codegen", "model", "--code"], "");
        assert_eq!(out.status.code(), Some(1), "{}", text(&out));
        assert!(text(&out).contains(says), "{}", text(&out));
    }
}
