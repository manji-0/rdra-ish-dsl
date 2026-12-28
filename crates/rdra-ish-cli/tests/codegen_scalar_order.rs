//! `Money`, `Decimal` and `DateTime` of the generated code are ordered by value
//! (docs/codegen.md, "Scalars"): the operators in Rust, `Compare` in Go and `compare` in
//! TypeScript give one order, which is not the order of the texts. The printed conditions
//! compare by it too. `Date` and `DateTime` take the texts of a day the calendar has and a time
//! the clock has, and no other.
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
const DATE_TIMES: [(&str, &str, i32); 7] = [
    ("2026-01-02T09:00:00+09:00", "2026-01-02T01:00:00Z", -1),
    ("2026-01-02T09:00:00+09:00", "2026-01-02T00:00:00Z", 0),
    ("2026-01-02T00:00:00.10Z", "2026-01-02T00:00:00.1Z", 0),
    ("2026-01-02T00:00:00.1Z", "2026-01-02T00:00:00.09Z", 1),
    ("2026-01-02T09:00+09:00", "2026-01-02T00:00:00Z", 0),
    ("2026-01-02T09:00Z", "2026-01-02T09:00:01Z", -1),
    ("2026-01-02T09:01Z", "2026-01-02T09:00-01:00", -1),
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

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/codegen")
        .join(name)
}

fn generate(lang: &str, file: &Path) {
    generate_from(&fixture("deadlines.rdra"), lang, file);
}

/// The code of compare_amounts.rdra and compare_times.rdra as one model.
fn generate_guards(lang: &str, dir: &Path, file: &Path) {
    let model = dir.join("guards.rdra");
    let source = ["compare_amounts.rdra", "compare_times.rdra"]
        .map(|name| std::fs::read_to_string(fixture(name)).unwrap());
    std::fs::write(&model, source.concat()).unwrap();
    generate_from(&model, lang, file);
}

fn generate_from(model: &Path, lang: &str, file: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .args(["codegen", "--lang", lang, "-o"])
        .arg(file)
        .arg(model)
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
    let (mut code, mut expected) = cases(
        "show(\"TYPE\", d.TYPE.compare, must(d.TYPE.parse(A_TEXT)), must(d.TYPE.parse(B_TEXT)));",
    );
    // A request may hold as many zeros before a last digit as its size allows: the time to compare
    // or refuse it grows with the length, where a regular expression for the zeros takes about 25 s a text here.
    code.push_str(
        r#"const zeros = "0".repeat(200000);
const start = Date.now();
const long = must(d.Decimal.parse(`1.${zeros}1`));
const late = d.DateTime.parse(`2026-01-02T00:00:00.${zeros}1Z`);
console.log(`${sign(d.Decimal.compare(long, long))} ${late.ok} ${Date.now() - start < 5000}`);
"#,
    );
    expected.push_str("0 false true\n");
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

/// A wallet's balance, the amount of a charge, and whether `pay` of compare_amounts.rdra takes
/// it: `amount >= 1`, `amount <= balance`, and at most the ceiling 5. The order of the texts
/// gives another answer on most.
const CHARGES: [(&str, &str, bool); 9] = [
    ("12", "3", true),
    ("3", "12", false),
    ("03", "2", true),
    ("2.50", "2.5", true),
    ("2.5", "2.75", false),
    ("12", "0.9", false),
    ("12", "1.0", true),
    ("12", "5.00", true),
    ("12", "05.1", false),
];

/// When a window closes, the time of a booking, and whether `book` takes it: `at <= closes_at`.
const BOOKINGS: [(&str, &str, bool); 4] = [
    ("2026-01-02T00:00:00+09:00", "2026-01-01T15:00:00Z", true),
    ("2026-01-02T00:00:00+09:00", "2026-01-01T15:00:01Z", false),
    ("2026-01-01T23:30:00-01:00", "2026-01-02T00:00:00Z", true),
    ("2026-01-02T00:00:00.09Z", "2026-01-02T00:00:00.1Z", false),
];

/// The calls of `pay` and `book` from two templates, and the lines they print.
fn guarded(pay: &str, book: &str) -> (String, String) {
    let (mut code, mut expected) = (String::new(), String::new());
    let all = (CHARGES.iter().map(|c| (pay, c))).chain(BOOKINGS.iter().map(|c| (book, c)));
    for (template, (row, given, ok)) in all {
        let filled = template
            .replace("ROW", &format!("{row:?}"))
            .replace("GIVEN", &format!("{given:?}"));
        code.push_str(&filled);
        code.push('\n');
        expected.push_str(&format!("{row} {given} {ok}\n"));
    }
    (code, expected)
}

#[test]
fn rust_guards_compare_scalars_by_value() {
    let dir = scratch("rust-guards");
    generate_guards("rust", &dir, &dir.join("domain.rs"));
    let main = r#"#[allow(dead_code)]
mod domain;
use domain::*;

fn show_pay(balance: &str, amount: &str) {
    let wallet = Wallet { id: WalletId::from(1), balance: balance.parse().unwrap(), floor: None };
    let paid = pay(wallet, ChargeId::from(1), amount.parse().unwrap(), None);
    println!("{balance} {amount} {}", paid.is_ok());
}

fn show_book(closes_at: &str, at: &str) {
    let window = Window {
        id: WindowId::from(1),
        opens_at: None,
        closes_at: closes_at.parse().unwrap(),
        from_day: "2026-01-01".parse().unwrap(),
        to_day: "2026-01-01".parse().unwrap(),
    };
    println!("{closes_at} {at} {}", book(window, BookingId::from(1), at.parse().unwrap()).is_ok());
}

fn main() {
CASES}
"#;
    let (code, expected) = guarded("    show_pay(ROW, GIVEN);", "    show_book(ROW, GIVEN);");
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
fn go_guards_compare_scalars_by_value() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-guards");
    std::fs::create_dir_all(dir.join("domain")).unwrap();
    generate_guards("go", &dir, &dir.join("domain/domain.go"));
    std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.21\n").unwrap();
    let main = r#"package main

import (
	"fmt"

	"example.com/m/domain"
)

func showPay(balance, amount string) {
	_, err := domain.Pay(domain.Wallet{Id: 1, Balance: domain.Money(balance)}, 1, domain.Money(amount), nil)
	fmt.Println(balance, amount, err == nil)
}

func showBook(closesAt, at string) {
	_, err := domain.Book(domain.Window{Id: 1, ClosesAt: domain.DateTime(closesAt)}, 1, domain.DateTime(at))
	fmt.Println(closesAt, at, err == nil)
}

func main() {
CASES}
"#;
    let (code, expected) = guarded("\tshowPay(ROW, GIVEN)", "\tshowBook(ROW, GIVEN)");
    std::fs::write(dir.join("main.go"), main.replace("CASES", &code)).unwrap();
    let mut go = Command::new("go");
    assert_eq!(
        run(go.args(["run", "."]).current_dir(&dir), "go run"),
        expected
    );
}

#[test]
fn typescript_guards_compare_scalars_by_value() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts-guards");
    generate_guards("ts", &dir, &dir.join("domain.ts"));
    let main = r#"import * as d from "./domain";

declare const console: { log: (line: string) => void };

const must = <T, E>(r: d.Result<T, E>): T => {
  if (!r.ok) throw new Error(JSON.stringify(r.error));
  return r.value;
};
const day = must(d.Date.parse("2026-01-01"));
const showPay = (balance: string, amount: string): void => {
  const parentWallet: d.Wallet = { id: 1 as d.WalletId, balance: must(d.Money.parse(balance)), floor: null };
  const paid = d.pay({ parentWallet, chargeId: 1 as d.ChargeId, chargeAmount: must(d.Money.parse(amount)), chargeRate: null });
  console.log(`${balance} ${amount} ${paid.ok}`);
};
const showBook = (closesAt: string, at: string): void => {
  const parentWindow: d.Window = {
    id: 1 as d.WindowId, opens_at: null, closes_at: must(d.DateTime.parse(closesAt)), from_day: day, to_day: day,
  };
  const booked = d.book({ parentWindow, bookingId: 1 as d.BookingId, bookingAt: must(d.DateTime.parse(at)) });
  console.log(`${closesAt} ${at} ${booked.ok}`);
};
CASES"#;
    let (code, expected) = guarded("showPay(ROW, GIVEN);", "showBook(ROW, GIVEN);");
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

/// A text, and whether it is a `Date`.
const DATES: [(&str, bool); 19] = [
    ("0001-01-01", true),
    // PostgreSQL refuses the year 0, and an offset of 16 hours or more.
    ("0000-01-01", false),
    ("2026-11-07", true),
    ("2026-01-31", true),
    ("2026-04-30", true),
    ("2024-02-29", true),
    ("2000-02-29", true),
    ("2026-12-31", true),
    ("2026-13-45", false),
    ("2026-13-01", false),
    ("2026-00-01", false),
    ("2026-01-00", false),
    ("2026-01-32", false),
    ("2026-04-31", false),
    ("2026-02-29", false),
    ("2024-02-30", false),
    ("1900-02-29", false),
    ("0000-00-00", false),
    ("2026-1-01", false),
];

/// A text, and whether it is a `DateTime`.
const TIMES: [(&str, bool); 36] = [
    // An instant outside the years 1 to 9999 in UTC cannot be read back from a database.
    ("0001-01-01T00:00:00Z", true),
    ("0001-01-01T09:00:00+09:00", true),
    ("0001-01-01T08:59:59.9+09:00", false),
    ("0001-01-01T00:00:00-15:59", true),
    ("9999-12-31T00:00-05:00", true),
    ("9999-12-31T19:00-05:00", false),
    ("9999-12-31T23:59:59+15:59", true),
    ("9999-12-31T23:59:59.9999994Z", true),
    ("9999-12-31T23:59:59.9999995Z", false),
    ("2026-01-01T00:00:00+15:59", true),
    ("2026-01-01T00:00:00+16:00", false),
    ("0000-01-01T00:00:00Z", false),
    ("2026-11-07T09:00Z", true),
    ("2026-11-07T09:00-03:30", true),
    ("2026-11-07T09:00.5Z", false),
    ("2026-11-07T09Z", false),
    ("2026-11-07T09:00", false),
    ("2026-11-07T09:00:00+09:00", true),
    ("2024-02-29T23:59:59.999Z", true),
    // PostgreSQL refuses a text that is too long.
    ("2024-02-29T23:59:59.123456789+09:00", true),
    ("2024-02-29T23:59:59.1234567891+09:00", false),
    ("2026-01-01T00:00:00-23:59", false),
    ("2026-02-31T99:99Z", false),
    ("2026-02-31T00:00:00Z", false),
    ("2026-02-29T00:00:00Z", false),
    ("2026-01-01T24:00Z", false),
    ("2026-01-01T24:00:00Z", false),
    ("2026-01-01T00:60:00Z", false),
    ("2026-01-01T00:00:60Z", false),
    ("2026-01-01T00:00+25:00", false),
    ("2026-01-01T00:00:00+24:00", false),
    ("2026-01-01T00:00:00-24:00", false),
    ("2026-01-01T00:00:00+00:60", false),
    ("2026-01-01T00:00:00", false),
    ("2026-01-01T00:00:00.Z", false),
    ("2026-01-01", false),
];

/// `line` for each text of each type, with `TYPE` and `TEXT` filled in, and what the program
/// prints.
fn parses(line: &str) -> (String, String) {
    let (mut code, mut expected) = (String::new(), String::new());
    let all = (DATES.iter().map(|c| ("Date", c))).chain(TIMES.iter().map(|c| ("DateTime", c)));
    for (ty, (given, ok)) in all {
        code.push_str(
            &line
                .replace("TYPE", ty)
                .replace("TEXT", &format!("{given:?}")),
        );
        code.push('\n');
        expected.push_str(&format!("{ty} {given} {ok}\n"));
    }
    (code, expected)
}

#[test]
fn rust_takes_the_dates_of_the_calendar() {
    let dir = scratch("rust-dates");
    generate("rust", &dir.join("domain.rs"));
    let (code, expected) =
        parses("    println!(\"TYPE {} {}\", TEXT, TEXT.parse::<domain::TYPE>().is_ok());");
    let main = format!("#[allow(dead_code)]\nmod domain;\n\nfn main() {{\n{code}}}\n");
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
    assert_eq!(run(&mut Command::new(&exe), "the program"), expected);
}

#[test]
fn go_takes_the_dates_of_the_calendar() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go-dates");
    std::fs::create_dir_all(dir.join("domain")).unwrap();
    generate("go", &dir.join("domain/domain.go"));
    std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.21\n").unwrap();
    let (code, expected) = parses("\tshow(\"TYPE\", TEXT, domain.ParseTYPE)");
    let main = r#"package main

import (
	"fmt"

	"example.com/m/domain"
)

func show[T any](ty, text string, parse func(string) (T, error)) {
	_, err := parse(text)
	fmt.Println(ty, text, err == nil)
}

func main() {
CASES}
"#;
    std::fs::write(dir.join("main.go"), main.replace("CASES", &code)).unwrap();
    let mut go = Command::new("go");
    assert_eq!(
        run(go.args(["run", "."]).current_dir(&dir), "go run"),
        expected
    );
}

#[test]
fn typescript_takes_the_dates_of_the_calendar() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = scratch("ts-dates");
    generate("ts", &dir.join("domain.ts"));
    let (code, expected) =
        parses("console.log(`TYPE ${TEXT} ${d.TYPE.parse(TEXT).ok && d.TYPE.is(TEXT)}`);");
    let main = format!(
        "import * as d from \"./domain\";\n\ndeclare const console: {{ log: (line: string) => void }};\n\n{code}"
    );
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
    assert_eq!(
        run(Command::new("node").arg(dir.join("out/main.js")), "node"),
        expected
    );
}
