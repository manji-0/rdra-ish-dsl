//! `rdra-ish codegen` on a model with `@personal` and `@secret` columns
//! (`tests/fixtures/codegen/personal_data.rdra`): what the generated types print and log holds
//! no value of a marked column, `expose` and the rows still do, and the names the marks add
//! collide with a model's own as an error, not as code that does not compile. That the code
//! builds and runs as the model does is in `codegen_builds.rs`, `codegen_differential.rs` and
//! the property tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[path = "common/tools.rs"]
mod tools;
use tools::{tool, CODEGEN};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codegen")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-codegen-marks-{}", std::process::id()))
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn codegen(model: &Path, lang: &str, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(model)
        .args(["--lang", lang])
        .args(extra)
        .output()
        .expect("runs rdra-ish")
}

fn generate(lang: &str, out: &Path) {
    let output = codegen(
        &fixtures().join("personal_data.rdra"),
        lang,
        &["-o", out.to_str().expect("a UTF-8 path")],
    );
    assert!(output.status.success(), "{}", text(&output));
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// `cmd` runs, and prints no value the program put into a marked column.
fn prints_no_marked_value(cmd: &mut Command) {
    let output = cmd.output().expect("runs the program");
    let said = text(&output);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("done"), "{said}");
    assert!(said.contains("[REDACTED]"), "{said}");
    assert!(said.contains("shown-nickname"), "{said}");
    for line in said.lines() {
        // 424242 is the Int, in hexadecimal too, and `gold` the value of the marked Enum.
        for value in ["LEAK", "4c45414b", "424242", "67932", "gold"] {
            assert!(!line.contains(value), "{value} in: {line}");
        }
    }
}

#[test]
fn go_prints_no_marked_value() {
    if !tool("go", CODEGEN) {
        return;
    }
    let dir = scratch("go");
    std::fs::create_dir_all(dir.join("domain")).unwrap();
    std::fs::write(dir.join("go.mod"), "module example.com/shop\n\ngo 1.21\n").unwrap();
    generate("go", &dir.join("domain/domain.go"));
    std::fs::copy(fixtures().join("marks/log.go"), dir.join("main.go")).unwrap();
    prints_no_marked_value(Command::new("go").args(["run", "."]).current_dir(&dir));
}

#[test]
fn rust_prints_no_marked_value() {
    let dir = scratch("rust");
    generate("rust", &dir.join("domain.rs"));
    std::fs::copy(fixtures().join("marks/log.rs"), dir.join("main.rs")).unwrap();
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let built = Command::new(rustc)
        .args(["--edition", "2021", "-A", "dead_code", "main.rs"])
        .current_dir(&dir)
        .output()
        .expect("runs rustc");
    assert!(built.status.success(), "{}", text(&built));
    let exe = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    prints_no_marked_value(&mut Command::new(exe));
}

#[test]
fn typescript_prints_no_marked_value() {
    if !tool("node", CODEGEN) {
        return;
    }
    let dir = scratch("ts");
    std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
    generate("ts", &dir.join("domain.ts"));
    std::fs::copy(fixtures().join("marks/log.ts"), dir.join("log.ts")).unwrap();
    prints_no_marked_value(
        Command::new("node")
            .args(["--experimental-strip-types", "--no-warnings", "log.ts"])
            .current_dir(&dir),
    );
}

/// The stores over PostgreSQL take the values of a row out of the error the driver throws, which a
/// service logs as the cause of its `StoreFailed`. A model with no mark keeps them.
#[test]
fn typescript_stores_fail_without_marked_values() {
    if !tool("node", CODEGEN) {
        return;
    }
    let marked = std::fs::read_to_string(fixtures().join("personal_data.rdra")).unwrap();
    let plain = "entity Member \"M\" {\n  id: Int @pk\n  email: String @unique\n}\nusecase Join \"J\"\ncreates(Join, Member)\n";
    for (name, model, shown) in [
        ("marked", marked.as_str(), "[REDACTED]"),
        ("plain", plain, "Key (email)=(LEAK) already exists."),
    ] {
        let dir = scratch(&format!("ts-stores-{name}"));
        std::fs::create_dir_all(dir.join("model")).unwrap();
        std::fs::write(dir.join("model/m.rdra"), model).unwrap();
        std::fs::write(dir.join("package.json"), "{ \"type\": \"module\" }\n").unwrap();
        std::fs::write(
            dir.join("model/rdra.toml"),
            "[model]\nname = \"m\"\n\n[code.ts]\ndomain = \"../src/domain.ts\"\nharness = \"../src/harness.ts\"\ntraces = \"../src/traces.txt\"\nskeletons = \"../src/service\"\nstores = \"postgres\"\n",
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
            .args(["codegen", "model", "--code"])
            .current_dir(&dir)
            .output()
            .expect("runs rdra-ish");
        assert!(out.status.success(), "{}", text(&out));
        std::fs::write(
            dir.join("fail.ts"),
            r#"import { stores } from "./src/service/stores.ts";
import { MemberId } from "./src/domain.ts";
const refused = Object.assign(new Error("duplicate key"), {
  code: "23505",
  constraint: "Member_email_key",
  detail: "Key (email)=(LEAK) already exists.",
  where: "unnamed portal parameter $1 = 'LEAK'",
});
const id = MemberId.parse(1);
if (!id.ok) throw new Error("an id is refused");
const out = await stores({ query: () => Promise.reject(refused) }).member.load(id.value);
if (out.ok || out.error !== refused) throw new Error("the statement did not fail");
console.log(refused.code, refused.constraint, refused.message, refused.detail, refused.where);
"#,
        )
        .unwrap();
        let out = Command::new("node")
            .args(["--experimental-strip-types", "--no-warnings", "fail.ts"])
            .current_dir(&dir)
            .output()
            .expect("runs node");
        let said = text(&out);
        assert!(out.status.success(), "{said}");
        let kept = format!("23505 Member_email_key duplicate key {shown} ");
        assert!(said.contains(&kept), "{said}");
        assert_eq!(said.contains("LEAK"), name == "plain", "{said}");
    }
}

/// The names the marks add are taken only when a column has one, and a clash is an error that
/// names what to rename.
#[test]
fn a_name_the_marks_need_is_refused() {
    let dir = scratch("names");
    let model = |name: &str, entity: &str, mark: &str, column: &str| {
        let path = dir.join(format!("{name}.rdra"));
        let src = format!(
            "entity {entity} \"E\" {{\n  id: Int @pk\n  email: String{mark}\n  {column}: String\n}}\nusecase Add \"Add\"\ncreates(Add, {entity})\n"
        );
        std::fs::write(&path, src).unwrap();
        path
    };
    for lang in ["ts", "rust", "go"] {
        let plain = codegen(&model("plain", "Sensitive", "", "format"), lang, &[]);
        assert!(plain.status.success(), "{lang}: {}", text(&plain));
        let marked = model("marked", "Sensitive", " @personal", "note");
        let refused = codegen(&marked, lang, &[]);
        assert!(!refused.status.success(), "{lang}: {}", text(&refused));
        assert!(text(&refused).contains("Sensitive"), "{}", text(&refused));
    }
    // Go alone gives the row a method `Format`.
    let format = model("format", "Card", " @secret", "format");
    let refused = codegen(&format, "go", &[]);
    assert!(!refused.status.success(), "{}", text(&refused));
    assert!(text(&refused).contains("Card.format"), "{}", text(&refused));
    assert!(codegen(&format, "rust", &[]).status.success());
    assert!(codegen(&format, "ts", &[]).status.success());
}

/// The JSON contract carries the mark, the row type of a record that has one, and which inputs
/// the code takes wrapped.
#[test]
fn the_json_contract_names_the_marks() {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("personal_data.rdra"))
        .args(["--format", "json"])
        .output()
        .expect("runs rdra-ish");
    assert!(out.status.success(), "{}", text(&out));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let types = json["types"].as_array().expect("types");
    let memo = types.iter().find(|t| t["name"] == "Memo").expect("Memo");
    assert_eq!(memo["row"], "MemoRow");
    let mark = |name: &str| {
        let fields = memo["fields"].as_array().expect("fields");
        let field = fields.iter().find(|f| f["name"] == name).expect(name);
        field.get("sensitivity").cloned()
    };
    assert_eq!(mark("body"), Some("personal".into()));
    assert_eq!(mark("flagged"), Some("secret".into()));
    assert_eq!(mark("written_at"), None);
    let functions = json["functions"].as_array().expect("functions");
    let join = functions.iter().find(|f| f["name"] == "Join");
    let inputs = join.expect("Join")["inputs"].as_array().expect("inputs");
    let sensitive: Vec<bool> = (inputs.iter())
        .map(|i| i.get("sensitive").is_some())
        .collect();
    assert_eq!(sensitive, [false, true], "{inputs:?}");
}

/// A slice to the use case that reads every memo keeps the record its list of `MemoRow` is of.
#[test]
fn a_slice_keeps_the_record_of_a_row_it_names() {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .arg("codegen")
        .arg(fixtures().join("personal_data.rdra"))
        .args(["--format", "json", "--usecase", "Leave"])
        .output()
        .expect("runs rdra-ish");
    assert!(out.status.success(), "{}", text(&out));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let types = json["types"].as_array().expect("types");
    let memo = types.iter().find(|t| t["name"] == "Memo");
    assert_eq!(memo.expect("Memo")["row"], "MemoRow");
}

/// The Verus crate keeps plain types: with a mark or without one, it is the same.
#[test]
fn the_verus_crate_ignores_the_marks() {
    let dir = scratch("verus");
    let crate_of = |name: &str, mark: &str| {
        let model = dir.join("model.rdra");
        let src = format!(
            r#"entity Member "Member" {{
  id: Int @pk
  status: Enum(active, gone) @default(active)
  vip: Bool @default(false){mark}
}}
entity Note "Note" {{
  id: Int @pk
  flagged: Bool @default(false){mark}
}}
usecase Join "Join"
usecase Leave "Leave"
usecase Write "Write"
creates(Join, Member)
transitions(Leave, Member.status, active -> gone)
creates(Write, Note)
updates(Write, Member)
relate(Note, Member, N:1)
condition NoFlag "No flagged note"
holds(NoFlag, Member.status == active).none(Note.flagged == true)
applies_to(NoFlag, Leave)
condition Plain "Not a VIP"
holds(Plain, Member.vip == false)
applies_to(Plain, Write)
"#
        );
        std::fs::write(&model, src).unwrap();
        let krate = dir.join(name);
        let out = codegen(
            &model,
            "rust",
            &[
                "--allow-failing",
                "--verus",
                krate.to_str().unwrap(),
                "-o",
                dir.join(format!("{name}.rs")).to_str().unwrap(),
            ],
        );
        assert!(out.status.success(), "{}", text(&out));
        let mut files: Vec<(String, String)> = std::fs::read_dir(&krate)
            .unwrap()
            .map(|f| f.unwrap().path())
            .map(|f| {
                let name = f.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read_to_string(&f).unwrap())
            })
            .collect();
        files.sort();
        files
    };
    let plain = crate_of("plain", "");
    assert!(plain.len() > 5, "{} files", plain.len());
    assert_eq!(plain, crate_of("marked", " @personal"));
}
