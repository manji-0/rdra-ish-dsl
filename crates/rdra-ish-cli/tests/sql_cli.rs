//! `rdra-ish export --kind sql` runs as printed: the SQLite script of every `samples.txt`
//! root loads into SQLite, and the `CHECK` constraints reject the rows the model's rules
//! forbid, null operands included. SQLite runs through Python's `sqlite3` module; without
//! `python3` on PATH each test is skipped with a printed reason. `RDRA_REQUIRE_SQLITE=1`
//! turns the skip into a failure.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[path = "common/samples.rs"]
mod samples;
#[path = "common/scratch.rs"]
mod scratch;
use samples::{repo, samples};
use scratch::scratch;

#[path = "common/tools.rs"]
mod tools;
use tools::found_or_skip;

#[macro_use]
#[path = "../../rdra-ish-syntax/tests/shard/mod.rs"]
mod shard;

fn have_python() -> bool {
    // sqlite3 is a module python3 may lack, so the probe imports it.
    let found = Command::new("python3")
        .args(["-c", "import sqlite3"])
        .output()
        .is_ok_and(|o| o.status.success());
    found_or_skip(
        found,
        "python3 with sqlite3 is not on PATH",
        "RDRA_REQUIRE_SQLITE",
    )
}

fn export_sqlite(input: &Path, out: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(repo())
        .args(["export", "--kind", "sql", "--dialect", "sqlite", "-o"])
        .arg(out)
        .arg(input)
        .output()
        .expect("rdra-ish runs");
    assert!(
        output.status.success(),
        "{}: {}",
        input.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Runs `script` (Python) with the DDL file as `sys.argv[1]`; returns its stdout, with
/// Windows line ends read as `\n` so a test compares the same text on every OS.
fn python(script: &str, ddl: &Path) -> String {
    let mut child = Command::new("python3")
        .arg("-I")
        .arg("-")
        .arg(ddl)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("python3 runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}: {}",
        ddl.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

// The samples in shards by root, so that each test stays in a pull request's 10 s a test.
shards!(samples_load_into_sqlite, of 4:
    every_sample_loads_into_sqlite_shard_0 = 0,
    every_sample_loads_into_sqlite_shard_1 = 1,
    every_sample_loads_into_sqlite_shard_2 = 2,
    every_sample_loads_into_sqlite_shard_3 = 3,
);

/// The shard count of the test above, for `every_sample_is_in_one_shard`.
const SQLITE_SHARDS: usize = 4;

/// The shards above partition the `samples.txt` roots: each is in exactly one shard.
#[test]
fn every_sample_is_in_one_shard() {
    let roots = samples();
    shard::assert_keys_partition(roots.iter().map(String::as_str), SQLITE_SHARDS);
}

/// The SQLite script of each `samples.txt` root in shard `shard` of `of` loads into SQLite.
fn samples_load_into_sqlite(shard: usize, of: usize) {
    assert_eq!(of, SQLITE_SHARDS);
    let mine: Vec<String> = (samples().into_iter())
        .filter(|root| shard::in_shard(root, shard, of))
        .collect();
    assert!(!mine.is_empty(), "shard {shard} of {of} holds no sample");
    if !have_python() {
        return;
    }
    let dir = scratch(&format!("sql_every_sample_{shard}"));
    let load = r#"
import sqlite3, sys
con = sqlite3.connect(":memory:")
con.execute("PRAGMA foreign_keys = ON")
con.executescript(open(sys.argv[1], encoding="utf-8").read())
"#;
    for (i, sample) in mine.iter().enumerate() {
        let ddl = dir.join(format!("sample_{i}.sql"));
        export_sqlite(&repo().join(sample), &ddl);
        python(load, &ddl);
    }
}

const RULES: &str = r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid, shipped) @default(pending)
  total: Int @check(total >= 0)
  discount: Int @default(0)
  paid_at: DateTime @null
  qty: Int @null @check(qty >= 1)
}
forbidden(Order, status == shipped, paid_at == null)
invariant(Order).when(status == paid).then(paid_at == present)
required(Order, total >= discount)
"#;

/// Each row the rules forbid is rejected by the constraint `check` names, and a row they
/// allow is stored.
#[test]
fn checks_reject_what_the_rules_forbid() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_checks");
    let model = dir.join("rules.rdra");
    std::fs::write(&model, RULES).unwrap();
    let ddl = dir.join("rules.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import sqlite3, sys
con = sqlite3.connect(":memory:")
con.executescript(open(sys.argv[1], encoding="utf-8").read())
rows = {
    "ok": "INSERT INTO \"Order\" (id, status, total, discount, paid_at, qty) VALUES (1, 'paid', 5, 1, '2026-01-01', 2)",
    "Check_Order_total_0": "INSERT INTO \"Order\" (id, total, qty) VALUES (2, -1, 1)",
    "Check_Order_qty_0": "INSERT INTO \"Order\" (id, total, qty) VALUES (3, 1, NULL)",
    "Forbidden_Order_0": "INSERT INTO \"Order\" (id, status, total, qty) VALUES (4, 'shipped', 1, 1)",
    "Inv_Order_0": "INSERT INTO \"Order\" (id, status, total, qty) VALUES (5, 'paid', 1, 1)",
    "Required_Order_0": "INSERT INTO \"Order\" (id, total, discount, qty) VALUES (6, 1, 2, 1)",
    "Order_status_values": "INSERT INTO \"Order\" (id, status, total, qty) VALUES (7, 'lost', 1, 1)",
}
for name, sql in rows.items():
    try:
        con.execute(sql)
        print(name, "stored")
    except sqlite3.IntegrityError as e:
        print(name, "rejected", e)
"#;
    let out = python(script, &ddl);
    assert!(out.contains("ok stored"), "{out}");
    for name in [
        "Check_Order_total_0",
        "Check_Order_qty_0",
        "Forbidden_Order_0",
        "Inv_Order_0",
        "Required_Order_0",
        "Order_status_values",
    ] {
        assert!(
            out.lines()
                .any(|l| l.starts_with(&format!("{name} rejected")) && l.contains(name)),
            "{name} not rejected by its own constraint:\n{out}"
        );
    }
}

/// A unique set on a soft-deleted entity holds among live rows: a deleted row frees its
/// value, and two live rows still conflict.
#[test]
fn a_live_unique_index_frees_the_value_of_a_deleted_row() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_live_unique");
    let model = dir.join("live.rdra");
    std::fs::write(
        &model,
        "entity Account \"Account\" {\n  id: Int @pk\n  email: String @unique\n  deleted_at: DateTime @null @soft_delete\n}\n",
    )
    .unwrap();
    let ddl = dir.join("live.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import sqlite3, sys
con = sqlite3.connect(":memory:")
con.executescript(open(sys.argv[1], encoding="utf-8").read())
con.execute("INSERT INTO Account (id, email, deleted_at) VALUES (1, 'a@x', '2026-01-01')")
con.execute("INSERT INTO Account (id, email) VALUES (2, 'a@x')")
print("reused")
try:
    con.execute("INSERT INTO Account (id, email) VALUES (3, 'a@x')")
    print("duplicate stored")
except sqlite3.IntegrityError:
    print("duplicate rejected")
"#;
    let out = python(script, &ddl);
    assert_eq!(out, "reused\nduplicate rejected\n");
}

/// SQLite rounds half a cent of a calculated amount away from zero, as PostgreSQL does, where its
/// binary fractions make it a little less than half.
#[test]
fn a_calculated_amount_rounds_half_a_cent_up() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_half_a_cent");
    let model = dir.join("sale.rdra");
    std::fs::write(
        &model,
        "entity Sale \"Sale\" {\n  id: Int @pk\n  price: Money(15, 2)\n  rate: Decimal(6, 4)\n  fee: Money\n  bare: Money\n  tax: Money(15, 2) @derived(price * rate)\n  net: Money(15, 1) @derived(bare - fee)\n}\n",
    )
    .unwrap();
    let ddl = dir.join("sale.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import random, sqlite3, sys
from decimal import Decimal, ROUND_HALF_UP
con = sqlite3.connect(":memory:")
con.executescript(open(sys.argv[1], encoding="utf-8").read())
random.seed(1)
wrong, halves = 0, 0
for i in range(20000):
    price = Decimal(random.randrange(10 ** (3 + i % 10)) * (-1) ** i).scaleb(-2)
    rate = Decimal(random.randrange(5, 300, 5)).scaleb(-2) if i % 2 else Decimal(random.randrange(10**6)).scaleb(-4)
    bare, fee = [Decimal(random.randrange(10**7)).scaleb(-2) for _ in range(2)]
    want = (price * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    net = (bare - fee).quantize(Decimal("0.1"), rounding=ROUND_HALF_UP)
    halves += abs(price * rate - want) == Decimal("0.005")
    row = (i, str(price), str(rate), str(bare), str(fee))
    con.execute("INSERT INTO Sale (id, price, rate, bare, fee) VALUES (?, ?, ?, ?, ?)", row)
    got = con.execute("SELECT printf('%.2f', tax), printf('%.1f', net) FROM Sale WHERE id = ?", (i,)).fetchone()
    wrong += [Decimal(g) for g in got] != [want, net]
print(wrong, "wrong", halves > 500)
"#;
    let out = python(script, &ddl);
    assert_eq!(out, "0 wrong True\n");
}

/// `.at_most(1, ...)` holds in the database: a second row the condition holds for is rejected
/// for one parent, and stored for another parent or at another state.
#[test]
fn an_at_most_one_rule_rejects_a_second_matching_child() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_at_most_one");
    let model = dir.join("plans.rdra");
    std::fs::write(
        &model,
        "entity Member \"Member\" { id: Int @pk }\nentity Plan \"Plan\" {\n  id: Int @pk\n  status: Enum(trial, paid, ended)\n}\nrelate(Plan, Member, N:1)\ninvariant(Member).at_most(1, Plan.status in (trial, paid))\n",
    )
    .unwrap();
    let ddl = dir.join("plans.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import sqlite3, sys
con = sqlite3.connect(":memory:")
con.executescript(open(sys.argv[1], encoding="utf-8").read())
rows = [(1, 1, "ended"), (2, 1, "ended"), (3, 1, "trial"), (4, 2, "paid"), (5, 1, "paid")]
for id, member, status in rows:
    try:
        con.execute("INSERT INTO Plan (id, member_id, status) VALUES (?, ?, ?)", (id, member, status))
        print(id, "stored")
    except sqlite3.IntegrityError:
        print(id, "rejected")
"#;
    let out = python(script, &ddl);
    assert_eq!(out, "1 stored\n2 stored\n3 stored\n4 stored\n5 rejected\n");
}

/// A cursor over a sort column that is null in some rows returns every row once.
#[test]
fn a_cursor_over_a_nullable_column_returns_every_row_once() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_null_cursor");
    let model = dir.join("reads.rdra");
    std::fs::write(
        &model,
        "entity Task \"Task\" {\n  id: Int @pk\n  due: Int @null\n  size: Int @null\n}\nusecase U \"u\"\nreads(U, Task).order(due).page(cursor)\nreads(U, Task).order(due.desc).page(cursor)\nreads(U, Task).order(due.desc, size).page(cursor)\n",
    )
    .unwrap();
    let ddl = dir.join("reads.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import sqlite3, sys
text = open(sys.argv[1], encoding="utf-8").read()
con = sqlite3.connect(":memory:")
con.executescript(text)
rows = [(1, None, 1), (2, None, None), (3, 5, None), (4, 5, 2), (5, 3, 1), (6, None, 1)]
con.executemany('INSERT INTO "Task" (id, due, size) VALUES (?, ?, ?)', rows)
selects = [l[5:].rstrip(";") for l in text.splitlines() if l.startswith("--   SELECT")]
for first, after, keys in zip(selects[::2], selects[1::2], [[1, 0], [1, 0], [1, 2, 0]]):
    whole = con.execute(first, {"1": 99}).fetchall()
    page = con.execute(first, {"1": 1}).fetchall()
    paged = []
    while page:
        paged += page
        last = [page[-1][k] for k in keys] + [1]
        page = con.execute(after, {str(i + 1): v for i, v in enumerate(last)}).fetchall()
    print(len(whole), paged == whole)
"#;
    assert_eq!(python(script, &ddl), "6 True\n6 True\n6 True\n");
}

/// Each suggested index and each `SELECT` the reads become runs in SQLite as written, and a
/// keyset page over a sort that mixes directions continues where the previous page ended.
#[test]
fn suggested_indexes_and_reads_run_in_sqlite() {
    if !have_python() {
        return;
    }
    let dir = scratch("sql_reads");
    let model = dir.join("reads.rdra");
    std::fs::write(
        &model,
        "entity Order \"Order\" {\n  id: Int @pk\n  status: Enum(open, paid)\n  amount: Int\n}\nusecase U \"u\"\nreads(U, Order).by(status).order(amount, id.desc).page(cursor)\nreads(U, Order).by(status).count()\n",
    )
    .unwrap();
    let ddl = dir.join("reads.sql");
    export_sqlite(&model, &ddl);
    let script = r#"
import re, sqlite3, sys
text = open(sys.argv[1], encoding="utf-8").read()
con = sqlite3.connect(":memory:")
con.executescript(text)
for line in text.splitlines():
    if line.startswith("-- CREATE INDEX"):
        con.execute(line[3:].split(" -- ")[0])
selects = [l[5:] for l in text.splitlines() if l.startswith("--   SELECT")]
rows = [(1, "open", 5), (2, "open", 5), (3, "open", 7), (4, "paid", 1), (5, "open", 9)]
con.executemany('INSERT INTO "Order" (id, status, amount) VALUES (?, ?, ?)', rows)
first = con.execute(selects[0], {"1": "open", "2": 2}).fetchall()
last = first[-1]
second = con.execute(selects[1], {"1": "open", "2": last[2], "3": last[0], "4": 2}).fetchall()
print([r[0] for r in first], [r[0] for r in second])
print(con.execute(selects[2], {"1": "open"}).fetchone()[0])
"#;
    let out = python(script, &ddl);
    assert_eq!(out, "[2, 1] [3, 5]\n4\n");
}
