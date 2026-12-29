//! `codegen --init <lang>`: the `[code.<lang>]` table it writes is one `codegen --code` takes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const MODEL: &str = r#"
entity Account "Account" { id: Int @pk status: Enum(open, frozen) @default(open) }
usecase Freeze "Freeze"
transitions(Freeze, Account.status, open -> frozen)
"#;

/// A directory with `project_file`, and the model in `model/` under it.
fn project(name: &str, project_file: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rdra-ish-init-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("model")).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("model/account.rdra"), MODEL).unwrap();
    std::fs::write(dir.join(project_file), "module example.com/svc\n").unwrap();
    dir
}

fn codegen(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(["codegen", "model"])
        .args(args)
        .output()
        .expect("runs rdra-ish")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn init_writes_a_table_that_code_takes() {
    for (lang, project_file, files) in [
        (
            "ts",
            "package.json",
            [
                "src/domain/domain.ts",
                "src/domain/harness.ts",
                "src/service/db.ts",
            ],
        ),
        (
            "go",
            "go.mod",
            ["domain/domain.go", "domain/harness.go", "service/db.go"],
        ),
    ] {
        let dir = project(lang, project_file);
        let init = codegen(&dir, &["--init", lang]);
        assert!(init.status.success(), "{lang}: {}", text(&init.stderr));
        let manifest = std::fs::read_to_string(dir.join("model/rdra.toml")).unwrap();
        assert!(
            manifest.starts_with("[model]\nname = \"rdra-ish-init-"),
            "{manifest}"
        );
        assert!(manifest.ends_with("\nvalue_tests = true\n"), "{manifest}");
        let code = codegen(&dir, &["--code"]);
        assert!(code.status.success(), "{lang}: {}", text(&code.stderr));
        for file in files {
            assert!(dir.join(file).is_file(), "{lang}: no {file}");
        }
        let again = codegen(&dir, &["--init", lang]);
        assert!(!again.status.success());
        assert!(
            text(&again.stderr).contains("already has [code."),
            "{}",
            text(&again.stderr)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A manifest that is there keeps its text, and a table for another language joins it.
#[test]
fn init_adds_to_the_manifest_that_is_there() {
    let dir = project("adds", "Cargo.toml");
    let path = dir.join("rdra.toml");
    let old = "# mine\n[model]\nname = \"m\"\n\n[code.go]\ndomain = \"d.go\"\n";
    std::fs::write(&path, old).unwrap();
    let init = codegen(&dir, &["--init", "rust"]);
    assert!(init.status.success(), "{}", text(&init.stderr));
    let manifest = std::fs::read_to_string(&path).unwrap();
    assert!(
        manifest.starts_with(&format!("{old}\n[code.rust]\ndomain = \"src/domain.rs\"\n")),
        "{manifest}"
    );
    assert!(
        text(&init.stdout).contains("pub mod domain;"),
        "{}",
        text(&init.stdout)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The paths stay short where the model is named through a link, as on Windows through the short
/// name of a directory (`RUNNER~1`): the manifest's directory is resolved as the service's is.
#[cfg(unix)]
#[test]
fn init_resolves_a_linked_manifest_directory() {
    let dir = project("linked", "Cargo.toml");
    std::fs::write(dir.join("rdra.toml"), "[model]\nname = \"m\"\n").unwrap();
    let link = dir.with_extension("link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let init = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(link.join("model"))
        .args(["--init", "rust"])
        .output()
        .expect("runs rdra-ish");
    assert!(init.status.success(), "{}", text(&init.stderr));
    let manifest = std::fs::read_to_string(dir.join("rdra.toml")).unwrap();
    assert!(
        manifest.contains("\ndomain = \"src/domain.rs\"\n"),
        "{manifest}"
    );
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(&dir);
}

/// It writes nothing where it does not know the service's directory, or where `--code` would
/// overwrite a file of the project's.
#[test]
fn init_refuses_with_nothing_written() {
    let dir = project("refuses", "Cargo.toml");
    let missing = codegen(&dir, &["--init", "go"]);
    assert!(!missing.status.success());
    assert!(
        text(&missing.stderr).contains("--into <DIR>"),
        "{}",
        text(&missing.stderr)
    );
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/domain.rs"), "// mine\n").unwrap();
    let taken = codegen(&dir, &["--init", "rust"]);
    assert!(!taken.status.success());
    assert!(
        text(&taken.stderr).contains("would overwrite"),
        "{}",
        text(&taken.stderr)
    );
    assert!(!dir.join("model/rdra.toml").exists());
    std::fs::create_dir_all(dir.join("svc")).unwrap();
    let into = codegen(&dir, &["--init", "go", "--into", "svc"]);
    assert!(into.status.success(), "{}", text(&into.stderr));
    let manifest = std::fs::read_to_string(dir.join("model/rdra.toml")).unwrap();
    assert!(
        manifest.contains("domain = \"../svc/domain/domain.go\""),
        "{manifest}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
