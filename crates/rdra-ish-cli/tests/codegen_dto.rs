//! `[code.<lang>] dto`: the DTOs' file `codegen --code` writes takes and refuses the same JSON in
//! TypeScript, Rust and Go, shows no marked value, and is one of the files `check --code` keeps
//! fresh and builds. Without a language's tools its test is skipped, except under
//! `RDRA_REQUIRE_CODEGEN_TOOLS=1`.
//!
//! The TypeScript reader is compared with a Zod schema written by hand too. That fetches Zod from
//! npm, so it runs only under `RDRA_STORE_DRIVERS=1`, which CI's `sql-stores` job sets.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/output.rs"]
mod output;
use output::{outcome, text_slashed};

#[path = "common/tools.rs"]
mod tools;
use tools::{tools, CODEGEN};

const TS: &str = "[code.ts]\ndomain = \"../src/domain.ts\"\ndto = \"../src/api/dto.ts\"\n";
const RUST: &str = "[code.rust]\ndomain = \"../src/domain.rs\"\ndto = \"../src/api/dto.rs\"\n";
/// The package has the name of a local of the generated functions.
const GO: &str =
    "[code.go]\ndomain = \"../data/domain.go\"\npackage = \"data\"\ndto = \"../api/dto.go\"\n";

const TSCONFIG: &str = r#"{
  "compilerOptions": {
    "strict": true,
    "target": "es2022",
    "module": "nodenext",
    "noEmit": true,
    "allowImportingTsExtensions": true,
    "erasableSyntaxOnly": true,
    "exactOptionalPropertyTypes": true,
    "noPropertyAccessFromIndexSignature": true,
    "noUncheckedIndexedAccess": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true
  },
  "files": ["src/api/dto.ts"]
}
"#;

const CARGO: &str = r#"[package]
name = "shop"
version = "0.1.0"
edition = "2021"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[workspace]
"#;

/// A request with every field, whose marked values hold `LEAK` or 98765.
const GOOD: &str = r#"{"customer_id":7,"coupon":"SPRING","note":"😀😀😀😀😀","email":"LEAK@example.com","secret":"987.65","pin":98765,"total":"123456.78","price":"1200.50","due":"2028-02-29","at":"2026-11-07T09:00:00+09:00","channel":"web","type":"b_c","ok":false,"gift":true}"#;

/// `GOOD` with one text in it replaced, and whether it is a request. The field a refusal names is
/// the one the replaced text is of; `""` for JSON that is no object.
const CASES: [(&str, &str, Option<&str>); 61] = [
    ("", "", None),
    (r#""note":"😀😀😀😀😀","#, "", None),
    (r#""😀😀😀😀😀""#, "null", None),
    (r#""secret":"987.65","#, "", None),
    (r#""987.65""#, "null", None),
    (r#","gift":true"#, "", None),
    (":7,", ":0,", None),
    (":7,", ":-9007199254740991,", None),
    // A number is what its value is, however it is written.
    (":7,", ":7.0,", None),
    (":98765", ":0.98765e5", None),
    (":7,", ":-0,", None),
    (":7,", ":9007199254740993.0,", Some("customer_id")),
    (":7,", ":1e400,", Some("")),
    (":98765", ":98765.5", Some("pin")),
    (":7,", ":7,\"customer_id\":7,", Some("customer_id")),
    ("SPRING\"", "a\\\"\",\"c\\u006fupon\":\"\"", Some("coupon")),
    ("LEAK@example.com", "", None),
    ("LEAK@example.com", "<a&b>\\u00e9\\n", None),
    ("987.65", "-000987.6", None),
    ("123456.78", "0", None),
    ("1200.50", "-99999999999999999999.123456", None),
    ("T09:00:00+09:00", "T23:59:59.123456-00:30", None),
    ("T09:00:00+09:00", "T09:00Z", None),
    ("😀😀😀😀😀", "LEAKED", Some("note")),
    ("SPRING", "LEAKLEAKL", Some("coupon")),
    ("SPRING\"", "LEAK\",\"coupons\":\"\"", Some("coupons")),
    (r#""customer_id":7,"#, "", Some("customer_id")),
    (":7,", ":null,", Some("customer_id")),
    (":7,", ":\"7\",", Some("customer_id")),
    (":7,", ":7.5,", Some("customer_id")),
    (":7,", ":18446744073709551616,", Some("customer_id")),
    (r#""email":"LEAK@example.com","#, "", Some("email")),
    (
        "LEAK@example.com",
        "LEAK@example.com.example",
        Some("email"),
    ),
    ("\"LEAK@example.com\"", "98765", Some("email")),
    ("987.65", "LEAK", Some("secret")),
    ("987.65", "1987.65", Some("secret")),
    ("987.65", "7.654", Some("secret")),
    ("\"987.65\"", "987.65", Some("secret")),
    (":98765", ":\"LEAK\"", Some("pin")),
    ("123456.78", "1234567", Some("total")),
    ("123456.78", "--1", Some("total")),
    ("1200.50", "1e5", Some("price")),
    ("1200.50", "1.", Some("price")),
    ("1200.50", " 1", Some("price")),
    ("2028-02-29", "2026-02-29", Some("due")),
    ("2028-02-29", "2028-2-29", Some("due")),
    ("T09:00:00+09:00", "T09:00:00", Some("at")),
    ("T09:00:00+09:00", "T24:00:00Z", Some("at")),
    ("\"web\"", "\"Web\"", Some("channel")),
    ("b_c", "B_C", Some("type")),
    (":false", ":0", Some("ok")),
    (r#""email""#, r#""Email""#, Some("mail")),
    (GOOD, "[]", Some("")),
    (
        GOOD,
        r#"[7,"SPRING","n","LEAK@example.com","987.65",98765,"1.00","1200.50","2028-02-29","2026-11-07T09:00:00+09:00","web","b_c",false,true]"#,
        Some(""),
    ),
    ("SPRING", "\\ud800", Some("")),
    // No text of PostgreSQL holds a NUL. Other control characters are text.
    ("SPRING", "a\\u0000", Some("coupon")),
    ("LEAK@example.com", "LEAK\\u0000", Some("email")),
    (
        "LEAK@example.com",
        "LEAK\\u0000@example.com.example",
        Some("email"),
    ),
    ("LEAK@example.com", "\\u0001\\u007f", None),
    (GOOD, "null", Some("")),
    (GOOD, "{", Some("")),
];

/// A `Rules` that meets every `@check`, whose marked values hold `LEAK` or 98765.
const RULES: &str = r#"{"count":3,"most":3,"total":"10.0","deposit":"9.99","units":"2.9","first_on":"2026-11-07","last_on":"2026-11-08","opens":"2026-11-07T09:00:00+09:00","closes":"2026-11-07T00:00:00.5Z","stamp":"2026-11-07T00:00:00.50Z","status":"closed","note":"LEAK","password":"LEAK1","again":"LEAK1","live":true,"was":false,"customer_id":7,"order_id":8,"pin":98765,"after":"1999-01-01"}"#;

/// `RULES` with one text in it replaced, and the fields whose `@check` it breaks, or whose value is
/// of another type.
const BROKEN: [Case; 38] = [
    ("", "", &[]),
    (":3,\"most\"", ":1,\"most\"", &[]),
    (":3,\"most\"", ":0,\"most\"", &["count"]),
    (":3,\"most\"", ":-1,\"most\"", &["count"]),
    (":3,\"most\":3", ":1000000,\"most\":1e6", &[]),
    (":3,\"most\":3", ":1000001,\"most\":null", &["count"]),
    ("\"most\":3,", "", &[]),
    ("\"most\":3,", "\"most\":2,", &["most"]),
    ("\"10.0\"", "\"9.99\"", &[]),
    ("\"10.0\"", "\"9.98\"", &["total"]),
    ("\"9.99\"", "\"-20\"", &[]),
    ("\"9.99\"", "\"10.001\"", &["total"]),
    ("\"9.99\"", "null", &[]),
    ("\"10.0\",\"deposit\":\"9.99\"", "\"-0.00\"", &["total"]),
    ("\"10.0\",\"deposit\":\"9.99\"", "\"0.01\"", &[]),
    ("\"2.9\"", "\"3.0\"", &["units"]),
    ("\"2.9\"", "\"-3\"", &[]),
    ("2026-11-08", "2026-11-07", &["last_on"]),
    ("\"2026-11-08\"", "null", &[]),
    ("00:00:00.5Z", "00:00:00Z", &["closes", "stamp"]),
    ("00:00:00.50Z", "00:00:00.51Z", &["stamp"]),
    ("00:00:00.50Z", "09:00:00.4+09:00", &[]),
    ("\"closed\"", "\"held\"", &[]),
    ("\"note\":\"LEAK\",", "", &["status"]),
    ("\"closed\",\"note\":\"LEAK\"", "\"open\"", &[]),
    ("\"again\":\"LEAK1\"", "\"again\":\"LEAK2\"", &["again"]),
    ("true,\"was\":false", "false,\"was\":true", &[]),
    ("true,\"was\":false", "false", &[]),
    ("\"was\":false", "\"was\":true", &["was"]),
    ("\"closed\",\"note\":\"LEAK\",\"password\":\"LEAK1\",\"again\":\"LEAK1\",\"live\":true,\"was\":false", "\"open\",\"password\":\"\",\"again\":\"\",\"live\":false", &["live"]),
    ("\"order_id\":8", "\"order_id\":7", &["order_id"]),
    ("98765", "1234", &["pin"]),
    ("98765", "0", &["pin"]),
    (",\"pin\":98765", "", &[]),
    // The checks wait for fields that are right.
    (":3,\"most\":3", ":0,\"most\":\"3\"", &["most"]),
    ("\"2.9\"", "\"x\"", &["units"]),
    ("2026-11-07T09:00:00+09:00", "日本", &["opens"]),
    (":3,\"most\":3,\"total\":\"10.0\"", ":0,\"most\":-1,\"total\":\"0\"", &["count", "most", "total"]),
];

/// A `Ranges` that meets every value condition.
const RANGES: &str = r#"{"qty":3,"temp":0,"price":"1.5","debt":"-1","name":"abc","memo":"LEAK","pin":98765,"code":"abc","level":2,"fee":"2","tier":3,"contact":"LEAK@b.c","reader":"b@c"}"#;

/// `RANGES` with one text in it replaced, and the fields whose condition it breaks.
const OUTSIDE: [Case; 106] = [
    ("", "", &[]),
    ("\"qty\":3", "\"qty\":100", &[]),
    ("\"qty\":3", "\"qty\":101", &["qty"]),
    ("\"qty\":3", "\"qty\":0", &["qty"]),
    ("\"qty\":3", "\"qty\":-1", &["qty"]),
    ("\"qty\":3", "\"qty\":1e2", &[]),
    ("\"qty\":3,", "\"qty\":1,", &["tier"]),
    ("\"qty\":3", "\"qty\":\"3\"", &["qty"]),
    ("\"temp\":0", "\"temp\":-5", &[]),
    ("\"temp\":0", "\"temp\":-6", &["temp"]),
    ("\"temp\":0", "\"temp\":900719925474099", &[]),
    ("\"temp\":0,", "", &[]),
    ("\"1.5\"", "\"0.01\"", &[]),
    ("\"1.5\"", "\"0.00\"", &["price"]),
    ("\"1.5\"", "\"-1.5\"", &["price"]),
    ("\"1.5\"", "\"9999.99\"", &[]),
    ("\"1.5\"", "\"10000\"", &["price"]),
    ("\"1.5\"", "\"x\"", &["price"]),
    ("\"-1\"", "\"-0.50\"", &[]),
    ("\"-1\"", "\"-0.49\"", &["debt"]),
    ("\"-1\"", "null", &[]),
    ("\"name\":\"abc\"", "\"name\":\"\"", &["name"]),
    ("\"name\":\"abc\"", "\"name\":\" \"", &[]),
    ("\"name\":\"abc\"", "\"name\":\"😀😀😀😀😀\"", &[]),
    ("\"name\":\"abc\"", "\"name\":\"abcdef\"", &["name"]),
    ("\"LEAK\"", "\"LE\"", &[]),
    ("\"LEAK\"", "\"L\"", &["memo"]),
    ("\"LEAK\"", "\"😀\"", &["memo"]),
    ("\"LEAK\"", "null", &[]),
    ("98765", "89999", &["pin"]),
    ("\"code\":\"abc\"", "\"code\":\"a\"", &["code"]),
    ("\"code\":\"abc\"", "\"code\":\"abcde\"", &["code"]),
    ("\"level\":2", "\"level\":3", &[]),
    ("\"level\":2", "\"level\":4", &["level"]),
    ("\"level\":2", "\"level\":null", &[]),
    ("\"fee\":\"2\"", "\"fee\":\"5.00\"", &[]),
    ("\"fee\":\"2\"", "\"fee\":\"5.01\"", &["fee"]),
    ("\"fee\":\"2\"", "\"fee\":\"0.99\"", &["fee"]),
    ("\"tier\":3", "\"tier\":0", &["tier"]),
    ("\"tier\":3", "\"tier\":4", &["tier"]),
    ("\"b@c\"", "\"a.b+c@x-1.example.com\"", &[]),
    ("\"b@c\"", "\".!#$%&'*+/=?^_`{|}~-@b\"", &[]),
    (
        "\"b@c\"",
        "\"b@xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx.d\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx.d\"",
        &["reader"],
    ),
    ("\"b@c\"", "\"\"", &["reader"]),
    ("\"b@c\"", "\"b\"", &["reader"]),
    ("\"b@c\"", "\"@c\"", &["reader"]),
    ("\"b@c\"", "\"b@\"", &["reader"]),
    ("\"b@c\"", "\"b@c@d\"", &["reader"]),
    ("\"b@c\"", "\"b@c.\"", &["reader"]),
    ("\"b@c\"", "\"b@.c\"", &["reader"]),
    ("\"b@c\"", "\"b@-c\"", &["reader"]),
    ("\"b@c\"", "\"b@c-\"", &["reader"]),
    ("\"b@c\"", "\"b @c\"", &["reader"]),
    ("\"b@c\"", "\"b@c\\n\"", &["reader"]),
    ("\"b@c\"", "\"b@é\"", &["reader"]),
    ("\"b@c\"", "\"é@c\"", &["reader"]),
    ("\"b@c\"", "\"b@c\\u0000\"", &["reader"]),
    ("\"LEAK@b.c\"", "\"LE@b.c\"", &[]),
    ("\"LEAK@b.c\"", "\"LEAK@b\"", &[]),
    ("\"LEAK@b.c\"", "\"L@b.c\"", &["contact"]),
    ("\"LEAK@b.c\"", "\"LEAKLEAKLEAK@b.cd\"", &["contact"]),
    ("\"LEAK@b.c\"", "\"LEAKLEAK\"", &["contact"]),
    (",\"contact\":\"LEAK@b.c\"", "", &[]),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-42d3-a456-426614174000\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123E4567-E89B-42D3-A456-426614174000\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"00000000-0000-0000-0000-000000000000\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"ffffffff-ffff-ffff-ffff-ffffffffffff\"",
        &[],
    ),
    ("\"b@c\"", "\"b@c\",\"uuid\":\"\"", &["uuid"]),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-02d3-a456-426614174000\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-42d3-c456-426614174000\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567e89b42d3a456426614174000\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"{123e4567-e89b-42d3-a456-426614174000}\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-42d3-a456-42661417400g\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-42d3-a456-426614174000\\n\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567-e89b-42d3-a456-4266141740é\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"uuid\":\"123e4567_e89b_42d3_a456_426614174000\"",
        &["uuid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"guid\":\"123e4567-e89b-02D3-c456-426614174000\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"guid\":\"LEAK4567-e89b-42d3-a456-426614174000\"",
        &["guid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"guid\":\"123e4567-e89b-42d3-a456-42661417400\"",
        &["guid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"guid\":\"123e45670e89b042d30a4560426614174000\"",
        &["guid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5FAV\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01arz3ndektsv4rrffq69g5fav\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"7ZZZZZZZZZZZZZZZZZZZZZZZZZ\"",
        &[],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"80000000000000000000000000\"",
        &["ulid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5FA\"",
        &["ulid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5FAU\"",
        &["ulid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5FAl\"",
        &["ulid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5FA-\"",
        &["ulid"],
    ),
    (
        "\"b@c\"",
        "\"b@c\",\"ulid\":\"01ARZ3NDEKTSV4RRFFQ69G5Fé\"",
        &["ulid"],
    ),
    ("\"b@c\"", "\"b@c\",\"blob\":\"\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zg==\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm8=\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"+/+/\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm9vYg==\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm9vZm9v\"", &[]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm9vZm9vZm9v\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zg\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zh==\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm9=\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"====\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"=\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zg==Zg==\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"-_-_\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zm9\\n\"", &["blob"]),
    ("\"b@c\"", "\"b@c\",\"blob\":\"Zmé\"", &["blob"]),
];

/// An `OrderLinesRequest`, whose marked values hold `LEAK`.
const LINES: &str = r#"{"lines":[{"product_id":1,"qty":2,"options":[{"name":"blue","gift_message":"LEAK1"}]},{"product_id":2,"qty":1.0,"options":null}],"coupon":null,"camelLines":[{"name":"x","gift_message":null}]}"#;

/// `LINES` with one text in it replaced, and the fields that are wrong then.
const LISTS: [Case; 24] = [
    ("", "", &[]),
    (",\"options\":null", "", &[]),
    (
        "[{\"name\":\"blue\",\"gift_message\":\"LEAK1\"}]",
        "[]",
        &[],
    ),
    (
        ",\"camelLines\":[{\"name\":\"x\",\"gift_message\":null}]",
        "",
        &[],
    ),
    ("[{\"name\":\"x\",\"gift_message\":null}]", "null", &[]),
    (
        "[{\"name\":\"x\",\"gift_message\":null}]",
        "[]",
        &["camelLines"],
    ),
    ("\"qty\":2", "\"qty\":0", &["lines[0].qty"]),
    ("\"qty\":1.0", "\"qty\":100", &["lines[1].qty"]),
    ("\"qty\":1.0", "\"qty\":\"LEAK\"", &["lines[1].qty"]),
    ("\"qty\":2,", "", &["lines[0].qty"]),
    ("\"qty\":2", "\"qty\":2,\"price\":1", &["lines[0].price"]),
    ("\"qty\":2", "\"qty\":2,\"qty\":2", &["lines[0].qty"]),
    (
        "\"name\":\"blue\"",
        "\"name\":\"b\",\"n\\u0061me\":\"b\"",
        &["lines[0].options[0].name"],
    ),
    ("\"blue\"", "\"123456789\"", &["lines[0].options[0].name"]),
    (
        "LEAK1",
        "LEAKLEAKLEAKLEAKLEAKLEAK",
        &["lines[0].options[0].gift_message"],
    ),
    (
        "\"LEAK1\"}",
        "\"\"},{\"name\":\"\"},{\"name\":\"\"}",
        &["lines[0].options"],
    ),
    (
        "{\"product_id\":2",
        "{\"product_id\":3,\"qty\":3},{\"product_id\":2",
        &[],
    ),
    (
        "{\"product_id\":2",
        "{\"product_id\":3,\"qty\":3},{},{\"product_id\":2",
        &["lines"],
    ),
    (
        "{\"product_id\":2,\"qty\":1.0,\"options\":null}",
        "null",
        &["lines[1]"],
    ),
    (
        "{\"product_id\":2,\"qty\":1.0,\"options\":null}",
        "[2,1,null]",
        &["lines[1]"],
    ),
    (
        "{\"name\":\"x\",\"gift_message\":null}",
        "[\"x\",null]",
        &["camelLines[0]"],
    ),
    (
        "[{\"name\":\"x\",\"gift_message\":null}]",
        "{}",
        &["camelLines"],
    ),
    ("\"lines\":[", "\"lines\":[],\"lines\":[", &["lines"]),
    ("\"coupon\":null", "\"coupon\":\"\\\"},{,:[\"", &[]),
];

/// The JSON of every `LISTS` case.
fn lists() -> Vec<String> {
    (LISTS.iter())
        .map(|(from, to, _)| {
            assert!(LINES.contains(from), "{from}");
            LINES.replacen(from, to, 1)
        })
        .collect()
}

/// What the reader says of each `LISTS` case: a value comes back with each field, and a refusal
/// says in which item of which list the field is. serde says so of what the DTO checks alone, not
/// of the JSON's shape.
fn lists_agree(out: &str, typed: bool) {
    let mut lines = out.lines().filter_map(|l| l.strip_prefix("list "));
    for (json, (_, _, broken)) in lists().iter().zip(LISTS) {
        let answer = lines.next().unwrap();
        let context = format!("{json}\n{answer}");
        let Some(written) = answer.strip_prefix("ok ") else {
            assert!(!broken.is_empty(), "{context}");
            assert!(!answer.contains("LEAK"), "{context}");
            let shape = ["missing", "unknown", "duplicate", "invalid type", "integer"];
            if typed || !shape.iter().any(|w| answer.contains(w)) {
                let named = |field: &&str| answer.contains(&format!("{field}: "));
                assert!(broken.iter().all(named), "{context}");
            }
            continue;
        };
        assert!(broken.is_empty(), "{context}");
        let written: serde_json::Value = serde_json::from_str(written).unwrap();
        assert_eq!(written, full_lines(json), "{context}");
        let shown = lines.next().unwrap();
        assert!(!shown.contains("LEAK"), "{shown}");
        assert_eq!(shown.contains("REDACTED"), json.contains("LEAK"), "{shown}");
    }
    assert_eq!(lines.next(), None);
}

/// `json` with a `null` for each field left out, and each integer written as one.
fn full_lines(json: &str) -> serde_json::Value {
    let mut v: serde_json::Value = serde_json::from_str(json).unwrap();
    let null = serde_json::Value::Null;
    let fields = v.as_object_mut().unwrap();
    fields.entry("camelLines").or_insert(null.clone());
    for line in fields["lines"].as_array_mut().unwrap() {
        let line = line.as_object_mut().unwrap();
        line.entry("options").or_insert(null.clone());
        let qty = line["qty"].as_f64().unwrap();
        line["qty"] = (qty as i64).into();
    }
    v
}

/// A text of a JSON object, what stands in its place, and the fields that are wrong then.
type Case = (&'static str, &'static str, &'static [&'static str]);

/// The JSON of every `BROKEN` and `OUTSIDE` case, with the case.
fn broken() -> Vec<(String, Case)> {
    let of = |good: &str, case: Case| {
        assert!(good.contains(case.0), "{}", case.0);
        (good.replacen(case.0, case.1, 1), case)
    };
    (BROKEN.into_iter().map(|case| of(RULES, case)))
        .chain(OUTSIDE.into_iter().map(|case| of(RANGES, case)))
        .collect()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen/dto")
}

fn cases() -> Vec<String> {
    (CASES.iter())
        .map(|(from, to, _)| {
            assert!(GOOD.contains(from), "{from}");
            GOOD.replacen(from, to, 1)
        })
        .collect()
}

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .current_dir(dir)
        .args(args)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{program} {args:?}\n{}",
        text_slashed(&out)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// A project of one table, with what its language builds it by, and the files `codegen --code`
/// writes.
fn project(name: &str, table: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-code-dto-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    for d in ["model", ".git", "src/api"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    std::fs::copy(fixtures().join("shop.rdra"), dir.join("model/shop.rdra")).unwrap();
    write(
        "model/rdra.toml",
        &format!("[model]\nname = \"shop\"\n\n{table}"),
    );
    write("cases.jsonl", &cases().join("\n"));
    let rules: Vec<String> = broken().into_iter().map(|(json, _)| json).collect();
    write("rules.jsonl", &rules.join("\n"));
    write("lists.jsonl", &lists().join("\n"));
    if table.starts_with("[code.ts]") {
        write("package.json", "{ \"type\": \"module\" }");
        write("tsconfig.json", TSCONFIG);
    } else if table.starts_with("[code.go]") {
        write("go.mod", "module example.com/shop\n\ngo 1.27\n");
        std::fs::create_dir_all(dir.join("cmd")).unwrap();
        std::fs::copy(fixtures().join("main.go"), dir.join("cmd/main.go")).unwrap();
    } else {
        write("Cargo.toml", CARGO);
        write(
            "src/lib.rs",
            "//! The shop.\n#![deny(warnings, missing_docs)]\npub mod domain;\n/// Its API.\npub mod api;\n",
        );
        write("src/api/mod.rs", "pub mod dto;\n");
        std::fs::copy(fixtures().join("main.rs"), dir.join("src/main.rs")).unwrap();
        // The versions the workspace has fetched already.
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
            dir.join("Cargo.lock"),
        )
        .unwrap();
    }
    run(
        &dir,
        env!("CARGO_BIN_EXE_rdra-ish"),
        &["codegen", "model", "--code"],
    );
    dir
}

/// What the language's reader says of every case is what the case says, and holds no marked
/// value. A case it takes comes back with the same values. serde names no field for a value of
/// another JSON type (`typed`).
fn agrees(out: &str, typed: bool) {
    lists_agree(out, typed);
    let lines: Vec<&str> = (out.lines()).filter(|l| !l.starts_with("list ")).collect();
    assert_eq!(lines.last(), Some(&"contract holds"), "{out}");
    let rules: Vec<&str> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("rule "))
        .collect();
    assert_eq!(rules.len(), broken().len(), "{out}");
    for (answer, (_, (from, to, broken))) in rules.iter().zip(broken()) {
        let context = format!("{from} -> {to}: {answer}");
        assert_eq!(*answer == "ok", broken.is_empty(), "{context}");
        assert!(
            !answer.contains("LEAK") && !answer.contains("98765"),
            "{context}"
        );
        // Rust names the first alone, and serde none for a value of another JSON type.
        let named = |field: &&str| answer.contains(&format!("{field}: "));
        if typed {
            assert!(broken.iter().all(named), "{context}");
        } else if let (Some(field), false) = (broken.first(), answer.contains("integer")) {
            assert!(named(field), "{context}");
        }
    }
    let mut answers =
        (lines.iter()).filter(|l| !l.starts_with("shown ") && !l.starts_with("rule "));
    let full = |json: &str| -> serde_json::Value {
        let mut v: serde_json::Value = serde_json::from_str(json).unwrap();
        for field in ["coupon", "note", "secret", "at", "type", "gift"] {
            // Written with every field, `null` for one left out.
            v.as_object_mut()
                .unwrap()
                .entry(field)
                .or_insert(serde_json::Value::Null);
        }
        for field in ["customer_id", "pin"] {
            // `7.0` is written `7`.
            if let Some(value) = v[field].as_f64() {
                v[field] = (value as i64).into();
            }
        }
        v
    };
    for (json, (_, _, refused)) in cases().iter().zip(CASES) {
        let answer = answers.next().unwrap();
        match (refused, answer.strip_prefix("ok ")) {
            (None, Some(written)) => {
                let written: serde_json::Value = serde_json::from_str(written).unwrap();
                assert_eq!(written, full(json), "{json}");
            }
            (Some(field), None) => {
                let shape = ["type", "invalid value", "integer"]
                    .iter()
                    .any(|w| answer.contains(w));
                assert!(
                    answer.contains(field) || (!typed && shape),
                    "{json}\n{answer} names no {field}"
                );
                assert!(!answer.contains("LEAK"), "{json}\n{answer}");
                assert!(!answer.contains("98765"), "{json}\n{answer}");
                assert!(!answer.contains("987.65"), "{json}\n{answer}");
            }
            _ => panic!("{json}\n{answer}, and the case refuses {refused:?}"),
        }
    }
    let shown: Vec<_> = lines.iter().filter(|l| l.starts_with("shown ")).collect();
    assert!(!shown.is_empty());
    for line in shown {
        for marked in ["LEAK", "98765", "987.6"] {
            assert!(!line.contains(marked), "{line}");
        }
        assert!(line.contains("REDACTED"), "{line}");
        assert!(
            line.contains("1200.50") || line.contains("9999.123456"),
            "{line}"
        );
    }
}

/// `check --code=build` passes on the project as written, and names the DTOs' file once it is
/// edited by hand.
fn is_checked(dir: &Path, dto: &str) {
    let check = |stage: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(dir)
            .args(["check", "model", stage])
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .output()
            .unwrap();
        outcome(&out)
    };
    let (code, stdout, stderr) = check("--code=build");
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("not supported"), "{stderr}");
    let path = dir.join(dto);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(
        &path,
        text.replacen("not an object", "no object", 1) + "\n// mine\n",
    )
    .unwrap();
    let (code, stdout, stderr) = check("--code=fresh");
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stderr.contains(dto), "{stderr}");
}

#[test]
fn typescript_reads_the_dtos_of_an_api() {
    if !tools(&["tsc", "node"], CODEGEN) {
        return;
    }
    let dir = project("ts", TS);
    run(&dir, "tsc", &["-p", "."]);
    std::fs::copy(fixtures().join("main.ts"), dir.join("src/main.ts")).unwrap();
    agrees(
        &run(
            &dir,
            "node",
            &[
                "--experimental-strip-types",
                "src/main.ts",
                "cases.jsonl",
                "rules.jsonl",
                "lists.jsonl",
            ],
        ),
        true,
    );
    is_checked(&dir, "src/api/dto.ts");
}

#[test]
fn rust_reads_the_dtos_of_an_api() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let dir = project("rust", RUST);
    agrees(
        &run(
            &dir,
            "cargo",
            &[
                "run",
                "-q",
                "--offline",
                "--",
                "cases.jsonl",
                "rules.jsonl",
                "lists.jsonl",
            ],
        ),
        false,
    );
    run(
        &dir,
        "cargo",
        &["clippy", "-q", "--offline", "--lib", "--", "-D", "warnings"],
    );
    is_checked(&dir, "src/api/dto.rs");
}

#[test]
fn go_reads_the_dtos_of_an_api() {
    if !tools(&["go", "gofmt"], CODEGEN) {
        return;
    }
    let dir = project("go", GO);
    assert_eq!(run(&dir, "gofmt", &["-l", "api", "data"]), "");
    run(&dir, "go", &["vet", "./..."]);
    agrees(
        &run(
            &dir,
            "go",
            &["run", "./cmd", "cases.jsonl", "rules.jsonl", "lists.jsonl"],
        ),
        true,
    );
    is_checked(&dir, "api/dto.go");

    // The file needs a Go with encoding/json/v2, which go.mod says.
    for go_mod in ["go 1.26.4\n", ""] {
        let text = format!("module example.com/shop\n\n{go_mod}");
        std::fs::write(dir.join("go.mod"), text).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .args(["codegen", "model", "--code"])
            .output()
            .unwrap();
        let (code, _, stderr) = outcome(&out);
        assert_eq!(code, Some(1), "{stderr}");
        assert!(stderr.contains("go mod edit -go=1.27.0"), "{stderr}");
    }
}

/// A service that does not make its routes by the generated function could lack one unseen, which
/// the check says, without failing.
#[test]
fn routes_made_by_hand_are_a_warning() {
    let dir = project("routes", TS);
    let check = || {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .args(["check", "model", "--code"])
            .output()
            .unwrap();
        outcome(&out)
    };
    let app = |text: &str| std::fs::write(dir.join("src/app.ts"), text).unwrap();
    app("app.get(\"/dto\", serve);\n");
    let (code, _, stderr) = check();
    assert_eq!(code, Some(0), "{stderr}");
    let warning = "warning[CodeRoutesUnchecked]: [code.ts]: nothing checks that the service has a route for each API of the model\n  \
                   fix:   make the routes with `apiRoutes` of src/api/dto.ts: ";
    assert!(stderr.contains(warning), "{stderr}");
    app("for (const { api, handler } of apiRoutes(handlers)) {}\n");
    let (code, _, stderr) = check();
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("CodeRoutesUnchecked"), "{stderr}");
}

/// The generated reader and a Zod schema of the same DTO take the same JSON: every case, and
/// every pair of one case's text in place of another's.
#[test]
fn typescript_agrees_with_zod() {
    if std::env::var("RDRA_STORE_DRIVERS").as_deref() != Ok("1") {
        println!("skipped: RDRA_STORE_DRIVERS is not 1");
        return;
    }
    if !tools(&["npm", "node"], CODEGEN) {
        return;
    }
    let dir = project("zod", TS);
    for file in ["package.json", "package-lock.json"] {
        std::fs::copy(fixtures().join(file), dir.join(file)).unwrap();
    }
    for file in ["main.ts", "zod.ts"] {
        std::fs::copy(fixtures().join(file), dir.join("src").join(file)).unwrap();
    }
    run(&dir, "npm", &["ci", "--silent"]);
    let mut lines: Vec<String> = Vec::new();
    for (from, to, _) in CASES {
        for (other, by, _) in CASES {
            let text = GOOD.replacen(from, to, 1).replacen(other, by, 1);
            // Zod takes a NUL, and half of a surrogate pair, which serde does not. It sees no field twice.
            let twice = text.matches("\"customer_id\"").count() > 1 || text.contains("\\u006f");
            let nul = text.contains("\\u0000");
            if !twice && !nul && serde_json::from_str::<serde_json::Value>(&text).is_ok() {
                lines.push(text);
            }
        }
    }
    std::fs::write(dir.join("cases.jsonl"), lines.join("\n")).unwrap();
    let read = |main: &str| -> Vec<String> {
        run(
            &dir,
            "node",
            &[
                "--experimental-strip-types",
                main,
                "cases.jsonl",
                "rules.jsonl",
                "lists.jsonl",
            ],
        )
        .lines()
        .filter(|l| l.starts_with("ok") || l.starts_with("refused"))
        .map(|l| l.split(' ').next().unwrap().to_string())
        .collect()
    };
    let (own, zod) = (read("src/main.ts"), read("src/zod.ts"));
    assert_eq!(own.len(), lines.len());
    for ((own, zod), line) in own.iter().zip(&zod).zip(&lines) {
        assert_eq!(own, zod, "the generated reader and Zod differ on {line}");
    }
}

/// `mod.rs` of the skeletons is generated, so it declares the DTOs that are beside them: a crate
/// that names them compiles, with a validator too. A file of two uses is refused.
#[test]
fn rust_dtos_beside_the_skeletons_are_compiled() {
    if !tools(&["cargo"], CODEGEN) {
        return;
    }
    let table = "[code.rust]\ndomain = \"../src/domain.rs\"\ntraces = \"../traces.txt\"\nprobe = \"../tests/probe.rs\"\nskeletons = \"../src/svc\"\nstores = \"memory\"\nvalidate = [\"OpenTicketRequest\"]\n";
    let dir = project("beside", RUST);
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    std::fs::copy(fixtures().join("tickets.rdra"), dir.join("model/shop.rdra")).unwrap();
    std::fs::remove_file(dir.join("src/main.rs")).unwrap();
    for (dto, module) in [("dto.rs", "dto"), ("wire/dto.rs", "wire::dto")] {
        let _ = std::fs::remove_dir_all(dir.join("src/svc"));
        std::fs::create_dir_all(dir.join("src/svc/wire")).unwrap();
        write("src/svc/wire/mod.rs", "pub mod dto;\n");
        write(
            "src/lib.rs",
            &format!("pub mod domain;\npub mod svc;\npub use svc::{module}::OpenTicketRequest;\n"),
        );
        let dto = format!("dto = \"../src/svc/{dto}\"\n");
        write(
            "model/rdra.toml",
            &format!("[model]\nname = \"shop\"\n\n{table}{dto}"),
        );
        let bin = env!("CARGO_BIN_EXE_rdra-ish");
        run(&dir, bin, &["codegen", "model", "--code"]);
        run(&dir, "cargo", &["check", "-q", "--offline"]);
    }

    let clash = format!("[model]\nname = \"shop\"\n\n{table}dto = \"../src/svc/db.rs\"\n");
    write("model/rdra.toml", &clash);
    std::fs::remove_file(dir.join("src/domain.rs")).unwrap();
    for args in [["codegen", "model", "--code"], ["check", "model", "--code"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        let (code, _, stderr) = outcome(&out);
        assert_eq!(code, Some(1), "{stderr}");
        assert!(
            stderr.contains("two of the files it generates are"),
            "{stderr}"
        );
        assert!(!dir.join("src/domain.rs").exists(), "it wrote a file first");
    }

    // The domain code is generated too, so it declares what only a module of it can be.
    std::fs::remove_dir_all(dir.join("src/svc")).unwrap();
    write(
        "src/lib.rs",
        "pub mod domain;\npub use domain::dto::OpenTicketRequest;\npub use domain::svc::db::Port;\n",
    );
    for (domain, below) in [("domain/mod.rs", "domain"), ("domain.rs", "domain")] {
        let _ = std::fs::remove_dir_all(dir.join("src/domain"));
        std::fs::create_dir_all(dir.join("src/domain")).unwrap();
        let text = (clash.replace("svc/db.rs", &format!("{below}/dto.rs")))
            .replace("src/domain.rs", &format!("src/{domain}"))
            .replace("src/svc", &format!("src/{below}/svc"));
        write("model/rdra.toml", &text);
        let bin = env!("CARGO_BIN_EXE_rdra-ish");
        run(&dir, bin, &["codegen", "model", "--code"]);
        run(&dir, "cargo", &["check", "-q", "--offline"]);
        run(&dir, bin, &["check", "model", "--code"]);
    }
}

/// The tables and models `dto` cannot serve, each with the words that say so. No tool runs.
#[test]
fn dto_says_what_it_cannot_write() {
    let refused = |edit: &dyn Fn(&Path)| -> String {
        let dir = project("refused", TS);
        edit(&dir);
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .current_dir(&dir)
            .args(["codegen", "model", "--code"])
            .output()
            .unwrap();
        let (code, _, stderr) = outcome(&out);
        assert_eq!(code, Some(1), "{stderr}");
        stderr
    };
    let table = |text: &str| {
        let text = format!("[model]\nname = \"shop\"\n\n{text}");
        refused(&|dir| {
            std::fs::write(dir.join("go.mod"), "module example.com/shop\n\ngo 1.27\n").unwrap();
            std::fs::write(dir.join("model/rdra.toml"), &text).unwrap();
        })
    };
    let same = TS.replace("api/dto.ts", "domain.ts");
    assert!(table(&same).contains("names one file as `dto` and as `domain`"));
    let beside = GO.replace("../api/dto.go", "../data/dto.go");
    assert!(table(&beside).contains("needs a package of its own"));

    let member = refused(&|dir| {
        std::fs::write(dir.join("go.mod"), "module example.com/shop\n\ngo\t1.27\n").unwrap();
        let table = format!("[model]\nname = \"shop\"\n\n{GO}");
        std::fs::write(dir.join("model/rdra.toml"), table).unwrap();
        let path = dir.join("model/shop.rdra");
        let model = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, model.replace("  camelCase:", "  unmarshalJSON:")).unwrap();
    });
    assert!(member.contains("Names.unmarshalJSON"), "{member}");

    for name in ["DtoIssue", "ApiFailure", "ApiRefusal"] {
        let taken = refused(&|dir| {
            let path = dir.join("model/shop.rdra");
            let model = std::fs::read_to_string(&path).unwrap();
            let more = format!("dto {name} \"Taken\" {{\n  id: Int\n}}\n");
            std::fs::write(&path, model + &more).unwrap();
        });
        assert!(taken.contains(name), "{taken}");
    }
}

/// Only an API that a router can serve answers with an error, and only a use case has one.
#[test]
fn errors_are_answered_where_an_api_has_a_route() {
    let dir = project("answers", TS);
    let answers = |api: &str, usecase: &str| {
        let model = format!(
            "entity Memo \"Memo\" {{\n  id: Int @pk\n}}\napi AddApi \"Add\" {api}\n\
             dto AddRequest \"Add\" {{\n  id: Int\n}}\nrequest(AddApi, AddRequest)\n{usecase}"
        );
        std::fs::write(dir.join("model/shop.rdra"), model).unwrap();
        run(
            &dir,
            env!("CARGO_BIN_EXE_rdra-ish"),
            &["codegen", "model", "--code"],
        );
        let dto = std::fs::read_to_string(dir.join("src/api/dto.ts")).unwrap();
        dto.contains("function apiRefusal(")
    };
    let route = "method POST path \"/memos\"";
    let add = "usecase Add \"Add\"\ncreates(Add, Memo)\ninvokes(Add, AddApi)\n";
    assert!(answers(route, add));
    assert!(!answers("", add));
    assert!(!answers(route, ""));
}
