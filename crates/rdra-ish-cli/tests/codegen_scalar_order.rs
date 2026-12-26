//! `Money`, `Decimal` and `DateTime` of the generated code are ordered by value
//! (docs/codegen.md, "Scalars"): the operators in Rust, `Compare` in Go and `compare` in
//! TypeScript give one order, which is not the order of the texts.
//!
//! A compiler missing from PATH skips its language, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`, which CI sets in the dev shell.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, tools, CODEGEN};

/// Two decimal texts, and the sign of the first number minus the second.
const DECIMALS: [(&str, &str, i32); 13] = [
    ("9", "10", -1),
    ("100", "99.99", 1),
    ("1.0", "1.00", 0),
    ("007", "7", 0),
    ("0.5", "0.45", 1),
    ("0.05", "0.5", -1),
    ("1.25", "1.2", 1),
    ("-9", "-10", 1),
    ("-0.5", "-0.45", -1),
    ("-1", "1", -1),
    ("-0", "0.00", 0),
    ("0", "-0.01", 1),
    // More digits than a float or a 64-bit integer holds.
    (
        "123456789012345678901234567890.1",
        "123456789012345678901234567890.2",
        -1,
    ),
];

/// Two DateTimes, and the sign of the first instant minus the second.
const DATE_TIMES: [(&str, &str, i32); 4] = [
    ("2026-01-02T09:00:00+09:00", "2026-01-02T01:00:00Z", -1),
    ("2026-01-02T09:00:00+09:00", "2026-01-02T00:00:00Z", 0),
    ("2026-01-02T00:00:00.10Z", "2026-01-02T00:00:00.1Z", 0),
    ("2026-01-02T00:00:00.1Z", "2026-01-02T00:00:00.09Z", 1),
];

/// `line` for each pair of each type, with `TYPE`, `A` and `B` filled in, and what the program
/// prints: the sign both ways round.
fn cases(line: &str) -> (String, String) {
    let (mut code, mut expected) = (String::new(), String::new());
    for (ty, pairs) in [
        ("Money", &DECIMALS[..]),
        ("Decimal", &DECIMALS[..]),
        ("DateTime", &DATE_TIMES[..]),
    ] {
        for (a, b, sign) in pairs {
            let filled = line
                .replace("TYPE", ty)
                .replace("A_TEXT", &format!("{a:?}"))
                .replace("B_TEXT", &format!("{b:?}"));
            code.push_str(&filled);
            code.push('\n');
            expected.push_str(&format!("{ty} {a} {b} {sign} {}\n", -sign));
        }
    }
    (code, expected)
}

fn scratch(lang: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!(
            "rdra-ish-codegen-scalar-order-{}",
            std::process::id()
        ))
        .join(lang);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn generate(lang: &str, file: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(file)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/deadlines.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(output.status.success(), "{}", text(&output));
}

/// Runs `cmd` and returns its stdout.
fn run(cmd: &mut Command, what: &str) -> String {
    let out = cmd.output().expect(what);
    assert!(out.status.success(), "{what}:\n{}", text(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn rust_orders_scalars_by_value() {
    let dir = scratch("rust");
    generate("rust", &dir.join("domain.rs"));
    let main = r#"#[allow(dead_code)]
mod domain;
use domain::*;

fn show<T: Ord + std::hash::Hash + std::fmt::Display>(ty: &str, a: T, b: T) {
    let hash = |v: &T| {
        use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
        BuildHasherDefault::<DefaultHasher>::default().hash_one(v)
    };
    let sign = |a: &T, b: &T| if a < b { -1 } else if a > b { 1 } else { 0 };
    assert_eq!(a == b, sign(&a, &b) == 0);
    assert_eq!(a == b, hash(&a) == hash(&b));
    println!("{ty} {a} {b} {} {}", sign(&a, &b), sign(&b, &a));
}

fn main() {
CASES}
"#;
    let (code, expected) =
        cases("    show::<TYPE>(\"TYPE\", A_TEXT.parse().unwrap(), B_TEXT.parse().unwrap());");
    std::fs::write(dir.join("main.rs"), main.replace("CASES", &code)).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    run(
        Command::new(rustc)
            .args(["--edition", "2021", "-o"])
            .arg(&exe)
            .arg(dir.join("main.rs")),
        "rustc",
    );
    assert_eq!(run(&mut Command::new(&exe), "the program"), expected);
}

#[test]
fn go_orders_scalars_by_value() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go");
    std::fs::create_dir_all(dir.join("domain")).unwrap();
    generate("go", &dir.join("domain/domain.go"));
    std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.21\n").unwrap();
    let main = r#"package main

import (
	"fmt"

	"example.com/m/domain"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func show[T interface{ Compare(T) int }](ty string, a, b T) {
	fmt.Println(ty, a, b, a.Compare(b), b.Compare(a))
}

func main() {
CASES}
"#;
    let (code, expected) =
        cases("\tshow(\"TYPE\", must(domain.ParseTYPE(A_TEXT)), must(domain.ParseTYPE(B_TEXT)))");
    std::fs::write(dir.join("main.go"), main.replace("CASES", &code)).unwrap();
    let mut go = Command::new("go");
    assert_eq!(
        run(go.args(["run", "."]).current_dir(&dir), "go run"),
        expected
    );
}

#[test]
fn typescript_orders_scalars_by_value() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts");
    generate("ts", &dir.join("domain.ts"));
    let main = r#"import * as d from "./domain";

declare const console: { log: (line: string) => void };

const must = <T, E>(r: d.Result<T, E>): T => {
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.value;
};
const sign = (n: number): number => (n < 0 ? -1 : n > 0 ? 1 : 0);
const show = <T>(ty: string, compare: (a: T, b: T) => number, a: T, b: T): void =>
  console.log(`${ty} ${a} ${b} ${sign(compare(a, b))} ${sign(compare(b, a))}`);
CASES"#;
    let (code, expected) = cases(
        "show(\"TYPE\", d.TYPE.compare, must(d.TYPE.parse(A_TEXT)), must(d.TYPE.parse(B_TEXT)));",
    );
    std::fs::write(dir.join("main.ts"), main.replace("CASES", &code)).unwrap();
    run(
        Command::new("tsc")
            .args([
                "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
            ])
            .arg(dir.join("out"))
            .arg(dir.join("main.ts")),
        "tsc",
    );
    assert_eq!(
        run(Command::new("node").arg(dir.join("out/main.js")), "node"),
        expected
    );
}
