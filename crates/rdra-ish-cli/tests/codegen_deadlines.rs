//! A condition that compares a DateTime column with `now` compares instants (docs/codegen.md,
//! "The current time"): the printed `Use` and `Expire` of `tests/fixtures/codegen/deadlines.rdra`
//! agree in every language on dates written with other offsets and fractions. The
//! traces of the model pass on the generated core in codegen_pbt*.rs, and
//! `a_core_that_ignores_a_deadline_fails_the_traces` of codegen_pbt.rs plants the fault.
//!
//! A compiler missing from PATH skips its language, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`, which CI sets in the dev shell.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/output.rs"]
mod output;
use output::text;

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, tools, CODEGEN};

/// A coupon's `expires_at`, the time of the call, and whether the coupon is still valid then.
const CASES: [(&str, &str, bool); 14] = [
    ("2026-01-02T00:00:00Z", "2026-01-01T23:59:59Z", true),
    ("2026-01-02T00:00:00Z", "2026-01-02T00:00:00Z", false),
    ("2026-01-02T00:00:00Z", "2026-01-02T00:00:01Z", false),
    // One instant with two offsets, then texts whose order is not the instants'.
    ("2026-01-02T00:00:00+09:00", "2026-01-01T15:00:00Z", false),
    ("2026-01-02T00:00:00+09:00", "2026-01-01T14:59:59Z", true),
    ("2026-01-01T23:30:00-01:00", "2026-01-02T00:00:00Z", true),
    ("2026-01-02T05:29:59+05:30", "2026-01-02T00:00:00Z", false),
    // Fractions of one to nine digits.
    ("2026-01-02T00:00:00Z", "2026-01-02T00:00:00.000Z", false),
    ("2026-01-02T00:00:00.1Z", "2026-01-02T00:00:00.09Z", true),
    ("2026-01-02T00:00:00.10Z", "2026-01-02T00:00:00.1Z", false),
    (
        "2026-01-02T00:00:00.123456789Z",
        "2026-01-02T00:00:00.12345678Z",
        true,
    ),
    // Over the end of a year, a leap day and a century that has none.
    ("2027-01-01T00:30:00+01:00", "2026-12-31T23:30:00Z", false),
    ("2028-03-01T00:00:00Z", "2028-02-29T23:59:59Z", true),
    ("2100-03-01T00:00:00+01:00", "2100-02-28T23:00:00Z", false),
];

fn scratch(lang: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-deadlines-{}", std::process::id()))
        .join(lang);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The code of the fixture in `lang`, written to `file`.
fn generate(lang: &str, file: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(file)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/deadlines.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(output.status.success(), "{}", text(&output));
}

/// `cmd` prints, per case, whether `Use` ran and whether `Expire` ran.
fn check(cmd: &mut Command) {
    let out = cmd.output().expect("runs the program");
    assert!(out.status.success(), "{}", text(&out));
    let mut expected = String::new();
    for (expires, now, valid) in CASES {
        writeln!(expected, "{expires} {now} {valid} {}", !valid).unwrap();
    }
    assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
}

fn run_ok(cmd: &mut Command, what: &str) {
    let out = cmd.output().expect(what);
    assert!(out.status.success(), "{what}:\n{}", text(&out));
}

/// The cases as list elements of `open "expires", "now" close`.
fn cases(open: &str, close: &str) -> String {
    CASES
        .iter()
        .map(|(expires, now, _)| format!("{open}{expires:?}, {now:?}{close}"))
        .collect()
}

#[test]
fn rust_compares_instants() {
    let dir = scratch("rust");
    generate("rust", &dir.join("domain.rs"));
    let main = r#"#[allow(dead_code)]
mod domain;
use domain::*;

fn main() {
    for (expires, now) in [CASES] {
        let coupon = || {
            Coupon::from_row(CouponRow {
                id: CouponId::try_from(1).unwrap(),
                status: CouponStatus::Active,
                expires_at: expires.parse().unwrap(),
                paused_until: None,
            })
            .unwrap()
        };
        let used = run_use(coupon(), now.parse().unwrap()).is_ok();
        let expired = run_expire(coupon(), now.parse().unwrap()).is_ok();
        println!("{expires} {now} {used} {expired}");
    }
}
"#;
    let main = main.replace("CASES", &cases("(", "), "));
    std::fs::write(dir.join("main.rs"), main).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    run_ok(
        Command::new(rustc)
            .args(["--edition", "2021", "-o"])
            .arg(&exe)
            .arg(dir.join("main.rs")),
        "rustc",
    );
    check(&mut Command::new(&exe));
}

#[test]
fn go_compares_instants() {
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

func main() {
	for _, c := range [][2]string{CASES} {
		coupon := must(domain.CouponFromRow(domain.CouponRow{
			Id:        domain.CouponId(1),
			Status:    domain.CouponStatusActive,
			ExpiresAt: must(domain.ParseDateTime(c[0])),
		}))
		now := must(domain.ParseDateTime(c[1]))
		_, use := domain.RunUse(coupon, now)
		_, expire := domain.RunExpire(coupon, now)
		fmt.Println(c[0], c[1], use == nil, expire == nil)
	}
}
"#;
    std::fs::write(
        dir.join("main.go"),
        main.replace("CASES", &cases("{", "}, ")),
    )
    .unwrap();
    check(Command::new("go").args(["run", "."]).current_dir(&dir));
}

#[test]
fn typescript_compares_instants() {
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
const cases: [string, string][] = [CASES];
for (const [expires, at] of cases) {
  const coupon = must(d.Coupon.fromRow({ id: must(d.CouponId.parse(1)), status: "active", expires_at: must(d.DateTime.parse(expires)), paused_until: null }));
  const now = must(d.DateTime.parse(at));
  console.log(`${expires} ${at} ${d.runUse({ coupon, now }).ok} ${d.runExpire({ coupon, now }).ok}`);
}
"#;
    std::fs::write(
        dir.join("main.ts"),
        main.replace("CASES", &cases("[", "], ")),
    )
    .unwrap();
    run_ok(
        Command::new("tsc")
            .args([
                "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
            ])
            .arg(dir.join("out"))
            .arg(dir.join("main.ts")),
        "tsc",
    );
    check(Command::new("node").arg(dir.join("out/main.js")));
}

/// The doc of a function names where the model declares its use case.
#[test]
fn a_function_names_the_declaration_of_its_use_case() {
    let file = scratch("site").join("domain.ts");
    generate("ts", &file);
    let code = std::fs::read_to_string(file).unwrap();
    let line = code.lines().find(|l| l.starts_with(" * 使用 (Use) at "));
    assert!(
        line.is_some_and(|l| l.contains("deadlines.rdra:")),
        "{line:?}"
    );
}
