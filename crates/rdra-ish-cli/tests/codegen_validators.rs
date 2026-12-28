//! `[code.<lang>] validate`: a DTO's generated reader calls a validator of the service's own, a
//! file `codegen --code` writes once, in TypeScript, Rust and Go. Without a language's tools its
//! test is skipped, except under `RDRA_REQUIRE_CODEGEN_TOOLS=1`.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "common/output.rs"]
mod output;
use output::{outcome, text_slashed};

#[path = "common/tools.rs"]
mod tools;
use tools::{tools, CODEGEN};

const MODEL: &str = r#"
entity Order "Order" {
  id: Int @pk
}
api CreateOrder "Create" method POST path "/orders"
dto CreateOrderRequest "Request" {
  email: String(50) @personal
  first_on: Date
  last_on: Date @check(last_on >= first_on)
  note: String(50) @null
}
dto Ack "Ack" {
  done: Bool
}
dto Empty "Empty" {}
request(CreateOrder, CreateOrderRequest)
response(CreateOrder, Ack)
"#;

const GOOD: &str =
    r#"{"email":"LEAK@example.com","first_on":"2026-11-07","last_on":"2026-11-08","note":"hi"}"#;

struct Lang {
    name: &'static str,
    /// The table without `validate`.
    table: &'static str,
    validator: &'static str,
    /// The line of the file as written that accepts every value, and the rule put in its place.
    accepts: &'static str,
    rule: &'static str,
    files: &'static [(&'static str, &'static str)],
    /// Prints `ok` or `refused <why>` for each line of `requests`.
    main: (&'static str, &'static str),
    run: &'static [&'static str],
}

const TS: Lang = Lang {
    name: "ts",
    table: "[code.ts]\ndomain = \"../src/domain.ts\"\ndto = \"../src/api/dto.ts\"\n",
    validator: "src/api/create_order_request_validator.ts",
    accepts: "  return [];",
    rule: "  const outside = !_value.email.expose().endsWith(\"@example.com\");
  return [
    ...(_value.note?.includes(\"http\") ? [{ path: [\"note\"], message: \"holds a link\" }] : []),
    ...(outside ? [{ path: [\"email\"], message: \"is of another company\" }] : []),
  ];",
    files: &[
        ("package.json", "{ \"type\": \"module\" }"),
        (
            "tsconfig.json",
            r#"{ "compilerOptions": { "strict": true, "target": "es2022", "module": "nodenext", "noEmit": true,
  "allowImportingTsExtensions": true, "erasableSyntaxOnly": true, "noUnusedLocals": true, "noUnusedParameters": true },
  "files": ["src/api/dto.ts"] }"#,
        ),
    ],
    main: (
        "src/main.ts",
        r#"import { readFileSync } from "node:fs";
import { CreateOrderContract } from "./api/dto.ts";
const { request } = CreateOrderContract;
for (const line of readFileSync("requests", "utf8").split("\n")) {
  const read = request.parseJson(line);
  const said = read.ok ? [] : read.error;
  const framework = request["~standard"].validate(JSON.parse(line)).issues ?? [];
  if (JSON.stringify(said) !== JSON.stringify(framework)) throw new Error("a framework reads otherwise");
  console.log(read.ok ? "ok" : `refused ${said.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ")}`);
}
"#,
    ),
    run: &["node", "--experimental-strip-types", "src/main.ts"],
};

const RUST: Lang = Lang {
    name: "rust",
    table: "[code.rust]\ndomain = \"../src/domain.rs\"\ndto = \"../src/api/dto.rs\"\n",
    validator: "src/api/create_order_request_validator.rs",
    accepts: "    Ok(())",
    rule: "    if _value.note.as_ref().is_some_and(|note| note.contains(\"http\")) {
        return Err(DtoError { field: \"note\".into(), reason: \"holds a link\" });
    }
    if !_value.email.expose().ends_with(\"@example.com\") {
        return Err(DtoError { field: \"email\".into(), reason: \"is of another company\" });
    }
    Ok(())",
    files: &[
        (
            "Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n\n[workspace]\n",
        ),
        (
            "src/lib.rs",
            "//! The shop.\n#![deny(warnings, missing_docs)]\npub mod domain;\n/// Its API.\npub mod api;\n",
        ),
        ("src/api/mod.rs", "pub mod dto;\n"),
    ],
    main: (
        "src/main.rs",
        r#"fn main() {
    for line in std::fs::read_to_string("requests").unwrap().lines() {
        match serde_json::from_str::<shop::api::dto::create_order::Request>(line) {
            Ok(_) => println!("ok"),
            Err(why) => println!("refused {why}"),
        }
    }
}
"#,
    ),
    run: &["cargo", "run", "-q", "--offline"],
};

const GO: Lang = Lang {
    name: "go",
    table: "[code.go]\ndomain = \"../domain/domain.go\"\ndto = \"../api/dto.go\"\n",
    validator: "api/create_order_request_validator.go",
    accepts: "\treturn nil",
    rule: "\tvar errs []DtoError
	if value.Note != nil && len(*value.Note) > 4 && (*value.Note)[:4] == \"http\" {
		errs = append(errs, DtoError{Field: \"note\", Reason: \"holds a link\"})
	}
	if email := value.Email.Expose(); len(email) < 12 || email[len(email)-12:] != \"@example.com\" {
		errs = append(errs, DtoError{Field: \"email\", Reason: \"is of another company\"})
	}
	return errs",
    files: &[("go.mod", "module example.com/shop\n\ngo 1.27\n")],
    main: (
        "main.go",
        r#"package main

import (
	"encoding/json"
	"fmt"
	"os"
	"strings"

	"example.com/shop/api"
)

func main() {
	text, _ := os.ReadFile("requests")
	for line := range strings.Lines(string(text)) {
		request := api.CreateOrderRequest{}
		if err := json.Unmarshal([]byte(line), &request); err != nil {
			if request.Note != nil {
				panic("a refused value is left as it was")
			}
			fmt.Println("refused", strings.ReplaceAll(err.Error(), "\n", "; "))
		} else {
			fmt.Println("ok")
		}
	}
}
"#,
    ),
    run: &["go", "run", "."],
};

fn rdra(dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(dir)
        .args(args)
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .unwrap();
    outcome(&out)
}

/// What `run` prints for each request, a line each.
fn answers(dir: &Path, lang: &Lang, requests: &[String]) -> Vec<String> {
    std::fs::write(dir.join("requests"), requests.join("\n")).unwrap();
    let out = Command::new(lang.run[0])
        .current_dir(dir)
        .args(&lang.run[1..])
        .env("CARGO_TARGET_DIR", dir.join("target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text_slashed(&out));
    let text = String::from_utf8(out.stdout).unwrap();
    text.lines().map(str::to_string).collect()
}

fn table(dir: &Path, lang: &Lang, validate: &str) {
    let text = format!("[model]\nname = \"shop\"\n\n{}{validate}\n", lang.table);
    std::fs::write(dir.join("model/rdra.toml"), text).unwrap();
}

fn project(lang: &Lang, test: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("rdra-ish-code-validators-{}", std::process::id()))
        .join(format!("{}-{test}", lang.name));
    let _ = std::fs::remove_dir_all(&dir);
    // A `.git` marks the project's top, so no rdra.toml above it applies.
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("model/shop.rdra", MODEL);
    for (file, text) in lang.files {
        write(file, text);
    }
    write(lang.main.0, lang.main.1);
    if lang.name == "rust" {
        // The versions the workspace has fetched already.
        let lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        std::fs::copy(lock, dir.join("Cargo.lock")).unwrap();
    }
    table(&dir, lang, "");
    dir
}

/// A validator added to a service that had none: it accepts everything as written, then the reader
/// holds each value to it, after the model's checks, and nothing `codegen` does takes it away.
fn a_validator_is_added_later(lang: &Lang) {
    let dir = project(lang, "later");
    let generate = || {
        let (code, stdout, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
        assert_eq!(code, Some(0), "{stdout}{stderr}");
        stderr
    };
    let requests: Vec<String> = [
        ("", ""),
        ("hi", "http://a"),
        ("LEAK@example.com", "LEAK@other.com"),
        // The model refuses it, so the validator is not asked about its note.
        (
            "\"2026-11-08\",\"note\":\"hi\"",
            "\"2026-11-06\",\"note\":\"http://a\"",
        ),
        // Its note is null.
        (",\"note\":\"hi\"", ""),
    ]
    .iter()
    .map(|(from, to)| GOOD.replacen(from, to, 1))
    .collect();
    let none = |answers: &[String]| {
        let refused: Vec<bool> = answers.iter().map(|a| a != "ok").collect();
        assert_eq!(refused, [false, false, false, true, false], "{answers:?}");
    };

    generate();
    let validator = dir.join(lang.validator);
    assert!(!validator.exists());
    none(&answers(&dir, lang, &requests));

    table(&dir, lang, "validate = [\"CreateOrderRequest\"]");
    assert!(generate().contains(lang.validator));
    none(&answers(&dir, lang, &requests));

    let text = std::fs::read_to_string(&validator).unwrap();
    assert!(text.contains(lang.accepts), "{text}");
    let text = text.replacen(lang.accepts, lang.rule, 1);
    std::fs::write(&validator, &text).unwrap();
    assert!(!generate().contains(lang.validator));
    assert_eq!(std::fs::read_to_string(&validator).unwrap(), text);

    let said = answers(&dir, lang, &requests);
    let holds = |i: usize, words: &str| assert!(said[i].contains(words), "{words}: {said:?}");
    assert_eq!(
        (said[0].as_str(), said[4].as_str()),
        ("ok", "ok"),
        "{said:?}"
    );
    holds(1, "note: holds a link");
    holds(2, "email: is of another company");
    holds(3, "last_on: must hold");
    assert!(!said[3].contains("link"), "{said:?}");
    assert!(!said.concat().contains("LEAK"), "{said:?}");

    let (code, stdout, stderr) = rdra(&dir, &["check", "model", "--code=build"]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stderr.contains("CodeSkeleton"), "{stderr}");
}

#[test]
fn typescript_takes_a_validator_later() {
    if tools(&["tsc", "node"], CODEGEN) {
        a_validator_is_added_later(&TS);
    }
}

#[test]
fn rust_takes_a_validator_later() {
    if tools(&["cargo"], CODEGEN) {
        a_validator_is_added_later(&RUST);
    }
}

#[test]
fn go_takes_a_validator_later() {
    if tools(&["go"], CODEGEN) {
        a_validator_is_added_later(&GO);
    }
}

/// `check --code` names a validator that is gone and one the reader no longer calls. No tool runs.
#[test]
fn check_names_a_validator_nobody_calls() {
    let dir = project(&TS, "check");
    let validated = "validate = [\"CreateOrderRequest\"]";
    let check = || rdra(&dir, &["check", "model", "--code"]);
    let generate = || {
        let (code, _, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
        assert_eq!(code, Some(0), "{stderr}");
    };
    table(&dir, &TS, validated);
    generate();
    let (code, _, stderr) = check();
    assert_eq!(code, Some(0), "{stderr}");
    assert!(!stderr.contains("CodeSkeleton"), "{stderr}");

    std::fs::remove_file(dir.join(TS.validator)).unwrap();
    let (code, _, stderr) = check();
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("CodeSkeletonMissing"), "{stderr}");
    assert!(stderr.contains(TS.validator), "{stderr}");

    generate();
    table(&dir, &TS, "");
    generate();
    let (code, _, stderr) = check();
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stderr.contains("CodeSkeletonLeftOver"), "{stderr}");
    assert!(stderr.contains(TS.validator), "{stderr}");
}

/// The tables `validate` cannot serve, each with the words that say so. No tool runs.
#[test]
fn validate_says_what_it_cannot_serve() {
    let dir = project(&TS, "refused");
    let refused = |text: &str| {
        table(&dir, &TS, text);
        let (code, _, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
        assert_eq!(code, Some(1), "{stderr}");
        stderr
    };
    assert!(refused("validate = [\"Order\"]").contains("Order is no DTO of the model"));
    assert!(refused("validate = [\"Empty\"]").contains("Empty has no field"));
    let text = "[model]\nname = \"shop\"\n\n[code.ts]\ndomain = \"../src/domain.ts\"\nvalidate = [\"Ack\"]\n";
    std::fs::write(dir.join("model/rdra.toml"), text).unwrap();
    let (code, _, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("`validate` without `dto`"), "{stderr}");
}

/// Two DTOs with one file name between them, and a DTOs' file with a validator's. No tool runs.
#[test]
fn a_validator_has_a_file_of_its_own() {
    for lang in [&TS, &RUST, &GO] {
        let dir = project(lang, "names");
        let refused = |why: &str| {
            let (code, _, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
            assert_eq!(code, Some(1), "{stderr}");
            assert!(stderr.contains(why), "{stderr}");
        };
        let model =
            format!("{MODEL}dto ABc \"A\" {{\n  n: Int\n}}\ndto Abc \"A\" {{\n  n: Int\n}}\n");
        std::fs::write(dir.join("model/shop.rdra"), model).unwrap();
        table(&dir, lang, "validate = [\"ABc\", \"Abc\"]");
        refused("abc_validator");

        table(&dir, lang, "validate = [\"Ack\"]");
        let path = dir.join("model/rdra.toml");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replace("api/dto.", "api/ack_validator.")).unwrap();
        refused("the file of the DTOs");
    }
}

/// A validator of another model's DTO, in the directory both keep theirs in, is not left over.
/// No tool runs.
#[test]
fn check_leaves_the_validators_of_another_model() {
    for lang in [&TS, &RUST, &GO] {
        let dir = project(lang, "two-models");
        table(&dir, lang, "validate = [\"CreateOrderRequest\"]");
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let model = "entity Item \"Item\" {\n  id: Int @pk\n}\ndto Request \"R\" {\n  n: Int\n}\n";
        std::fs::write(dir.join("other/other.rdra"), model).unwrap();
        let other = |validate: &str| {
            let table = (lang.table)
                .replace("domain.", "other.")
                .replace("dto.", "other_dto.")
                .replace("../domain/", "../other_domain/");
            let text = format!("[model]\nname = \"other\"\n\n{table}{validate}\n");
            std::fs::write(dir.join("other/rdra.toml"), text).unwrap();
            let (code, _, stderr) = rdra(&dir, &["codegen", "other", "--code"]);
            assert_eq!(code, Some(0), "{stderr}");
        };
        let left_over = |model: &str| {
            let (_, _, stderr) = rdra(&dir, &["check", model, "--code"]);
            stderr.contains("CodeSkeletonLeftOver")
        };
        let (code, _, stderr) = rdra(&dir, &["codegen", "model", "--code"]);
        assert_eq!(code, Some(0), "{stderr}");
        other("validate = [\"Request\"]");
        assert!(!left_over("model") && !left_over("other"), "{}", lang.name);
        // `request_validator` is the end of the other's name too.
        other("");
        assert!(left_over("other"), "{}", lang.name);
    }
}
