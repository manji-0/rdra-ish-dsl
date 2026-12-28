//! The values the generated functions compute for `@derived` columns are those a database
//! computes (docs/codegen.md): the same rounding, the same nulls, and an error where the column
//! would refuse the number. `derived_values.txt` holds, for each row of inputs, what PostgreSQL 16
//! computed over the table that `export --kind sql` gives for `derived_values.rdra`.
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

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/codegen")
        .join(name)
}

/// The inputs, a line for each call, and the lines a program prints for them.
fn cases() -> (String, String) {
    let table = std::fs::read_to_string(fixture("derived_values.txt")).unwrap();
    let (mut inputs, mut expected) = (String::new(), String::new());
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let (given, gives) = line.split_once(" | ").expect("inputs | values");
        inputs.push_str(&format!("{given}\n"));
        expected.push_str(&format!("{given} | {gives}\n"));
    }
    assert!(!inputs.is_empty());
    (inputs, expected)
}

/// An empty directory with the generated code in `file`.
fn generated(lang: &str, file: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-derived-values-{}", std::process::id()))
        .join(lang);
    let file = dir.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(file)
        .arg(fixture("derived_values.rdra"))
        .output()
        .expect("runs rdra-ish");
    assert!(output.status.success(), "{}", text(&output));
    dir
}

/// Runs `cmd` and returns its stdout.
fn run(cmd: &mut Command, what: &str) -> String {
    let out = cmd.output().expect(what);
    assert!(out.status.success(), "{what}:\n{}", text(&out));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The first line that differs, which says more than two whole tables.
fn assert_same(printed: &str, expected: &str) {
    for (printed, expected) in printed.lines().zip(expected.lines()) {
        assert_eq!(printed, expected);
    }
    assert_eq!(printed.lines().count(), expected.lines().count());
}

#[test]
fn rust_computes_what_a_database_does() {
    let dir = generated("rust", "domain.rs");
    let main = r#"#[allow(dead_code)]
mod domain;
use domain::*;

fn show<T: std::fmt::Display>(v: &Option<T>) -> String {
    v.as_ref().map_or("~".to_string(), T::to_string)
}

fn main() {
    for line in std::env::args().nth(1).unwrap().lines() {
        let v: Vec<Option<&str>> = line.split(' ').map(|v| (v != "~").then_some(v)).collect();
        let row = put(
            CalcId::from(1),
            v[0].map(|v| v.parse().unwrap()),
            v[1].unwrap().parse().unwrap(),
            v[2].map(|v| v.parse().unwrap()),
            v[3].unwrap().parse().unwrap(),
            v[4].unwrap().parse().unwrap(),
        );
        let shown = match row {
            Ok(PutResult { calc: c, .. }) => [
                show(&c.net), show(&c.part), show(&c.units), c.raw.to_string(), show(&c.whole),
                c.less.to_string(), show(&c.more), show(&c.same), show(&c.over), show(&c.up),
                show(&c.either), show(&c.both), show(&c.listed), c.known.to_string(), show(&c.picked),
            ]
            .join(" "),
            Err(PutError::InvalidArgument(_)) => "refused".to_string(),
            Err(other) => panic!("{other:?}"),
        };
        println!("{line} | {shown}");
    }
}
"#;
    std::fs::write(dir.join("main.rs"), main).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    run(
        Command::new(rustc)
            .args(["--edition", "2021", "-o"])
            .arg(&exe)
            .arg(dir.join("main.rs")),
        "rustc",
    );
    let (inputs, expected) = cases();
    let printed = run(Command::new(&exe).arg(inputs), "the program");
    assert_same(&printed, &expected);
}

#[test]
fn go_computes_what_a_database_does() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = generated("go", "domain/domain.go");
    std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.21\n").unwrap();
    let main = r#"package main

import (
	"errors"
	"fmt"
	"os"
	"strconv"
	"strings"

	"example.com/m/domain"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func given[T any](text string, parse func(string) (T, error)) *T {
	if text == "~" {
		return nil
	}
	v := must(parse(text))
	return &v
}

func number(text string) (int64, error) { return strconv.ParseInt(text, 10, 64) }

func show[T any](v *T) any {
	if v == nil {
		return "~"
	}
	return *v
}

func main() {
	for _, line := range strings.Split(strings.TrimSpace(os.Args[1]), "\n") {
		v := strings.Split(line, " ")
		row, err := domain.Put(must(domain.ParseCalcId(1)), given(v[0], domain.ParseMoney),
			must(domain.ParseDecimal(v[1])), given(v[2], number), must(number(v[3])),
			must(domain.ParseDecimal(v[4])))
		c := row.Calc
		if err != nil {
			if !errors.As(err, new(*domain.InvalidArgument)) {
				panic(err)
			}
			fmt.Println(line, "| refused")
			continue
		}
		fmt.Println(line, "|", show(c.Net), show(c.Part), show(c.Units), c.Raw, show(c.Whole), c.Less,
			show(c.More), show(c.Same), show(c.Over), show(c.Up), show(c.Either), show(c.Both),
			show(c.Listed), c.Known, show(c.Picked))
	}
}
"#;
    std::fs::write(dir.join("main.go"), main).unwrap();
    let (inputs, expected) = cases();
    let mut go = Command::new("go");
    let printed = run(
        go.args(["run", "."]).arg(inputs).current_dir(&dir),
        "go run",
    );
    assert_same(&printed, &expected);
}

#[test]
fn typescript_computes_what_a_database_does() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = generated("ts", "domain.ts");
    let main = r#"import * as d from "./domain";

declare const console: { log: (line: string) => void };
declare const process: { argv: string[] };

const must = <T, E>(r: d.Result<T, E>): T => {
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.value;
};
const given = <T>(text: string, read: (text: string) => T): T | null => (text === "~" ? null : read(text));
const show = (values: unknown[]): string => values.map((v) => (v === null ? "~" : `${v}`)).join(" ");

for (const line of process.argv[2]!.trim().split("\n")) {
  const [a, b, n, m, plain] = line.split(" ") as [string, string, string, string, string];
  const row = d.put({
    calcId: must(d.CalcId.parse(1)),
    calcA: given(a, (v) => must(d.Money.parse(v))),
    calcB: must(d.Decimal.parse(b)),
    calcN: given(n, Number),
    calcM: Number(m),
    calcPlain: must(d.Decimal.parse(plain)),
  });
  if (!row.ok) {
    if (row.error.kind !== "InvalidArgument") throw new Error(JSON.stringify(row.error));
    console.log(`${line} | refused`);
    continue;
  }
  const c = row.value.calc;
  // `Object.is` tells -0 from 0, which the text does not.
  if (Object.is(c.less, -0) || Object.is(c.whole, -0)) throw new Error("-0");
  console.log(
    `${line} | ${show([c.net, c.part, c.units, c.raw, c.whole, c.less, c.more, c.same, c.over, c.up, c.either, c.both, c.listed, c.known, c.picked])}`,
  );
}
"#;
    std::fs::write(dir.join("main.ts"), main).unwrap();
    run(
        Command::new("tsc")
            .args([
                "--strict", "--target", "es2020", "--module", "commonjs", "--outDir",
            ])
            .arg(dir.join("out"))
            .arg(dir.join("main.ts")),
        "tsc",
    );
    let (inputs, expected) = cases();
    let printed = run(
        Command::new("node")
            .arg(dir.join("out/main.js"))
            .arg(inputs),
        "node",
    );
    assert_same(&printed, &expected);
}
