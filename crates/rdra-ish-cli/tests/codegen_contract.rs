//! The part of `codegen` that docs/compatibility.md covers ("The types of `codegen`"), one
//! snapshot per language. In TypeScript: `Result`, `InvalidValue`, `InvalidRow`, the scalars, ids, value sets, state
//! types and `<Entity>Kind`, the `<Entity>Row` types, the signatures of their companion objects
//! (`parse`, `is`, `values`, `fromRow`, `toRow`), and `parse<Entity>Row`, with comments and
//! function bodies left out. In Rust and Go: the same types, with the signatures of their exported
//! functions and methods. Each snapshot holds only those declarations, so a change to the
//! experimental rest (functions, rule checks, dispatchers, the header, the bodies) leaves it as
//! it is, and a change to a covered declaration shows up as a diff to review against the
//! contract.

use std::path::Path;
use std::process::Command;

const FIXTURE: &str = "tests/fixtures/codegen/covered_types.rdra";

/// The sections whose every exported declaration is covered; in `Rows`, the row types and
/// their parsers.
const COVERED_SECTIONS: &[&str] = &[
    "Results and errors",
    "Scalars",
    "Ids",
    "Value sets",
    "Entities with states",
    "Rows",
];

/// What `codegen --lang <lang>` prints for the fixture. No `--allow-failing`: the contract
/// covers a model `check` passes.
fn module(lang: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_rdra-ish"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .args(["codegen", FIXTURE, "--lang", lang])
        .output()
        .expect("rdra-ish runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn covered_types() {
    let covered = covered(&module("ts"));
    // Every kind of covered declaration made it through the filter.
    for expected in [
        "export type Result<T, E>",
        "export type InvalidRow",
        "export const Money = {",
        "  parse: (value: unknown): Result<Money, InvalidValue>",
        "export type OrderKind =",
        "  fromRow: (row: OrderRow): Result<Order, InvalidRow>",
        "export function parseOrderRow(value: unknown): Result<OrderRow, InvalidRow>",
    ] {
        assert!(covered.contains(expected), "{expected} missing:\n{covered}");
    }
    insta::assert_snapshot!(covered);
}

#[test]
fn covered_rust_types() {
    let covered = covered_blocks(
        &module("rust"),
        &[
            "Boundary",
            "Scalars",
            "Ids",
            "Value sets",
            "Entities with states",
            "Rows",
        ],
        |decl| decl.starts_with("pub ") || decl.starts_with("impl ") || decl.starts_with("#["),
        // A trait's method in an `impl`, a variant, and a `pub` member; not a private field.
        |decl, member| {
            member.starts_with("pub ") || decl.starts_with("impl ") || decl.contains(" enum ")
        },
        "fn ",
    );
    for expected in [
        "pub struct InvalidValue {",
        "pub struct InvalidRow {",
        "impl ::core::str::FromStr for Money {",
        "    pub const ALL: [Self; 6]",
        "    pub fn paid_at(&self) -> &DateTime",
        "pub enum Order {",
        "pub struct OrderRow {",
        "    pub fn from_row(row: OrderRow)",
    ] {
        assert!(covered.contains(expected), "{expected} missing:\n{covered}");
    }
    insta::assert_snapshot!(covered);
}

#[test]
fn covered_go_types() {
    let exported = |name: &str| name.starts_with(|c: char| c.is_ascii_uppercase());
    let covered = covered_blocks(
        &module("go"),
        &[
            "Scalars",
            "Ids",
            "Value sets",
            "Entities with states",
            "Rows",
        ],
        |decl| {
            let decl = decl
                .strip_prefix("type ")
                .or(decl.strip_prefix("var "))
                .unwrap_or(decl);
            match decl.strip_prefix("func ") {
                // A method, on an exported type; or a function.
                Some(f) => match f.strip_prefix('(').and_then(|f| f.split_once(") ")) {
                    Some((receiver, method)) => {
                        let ty = receiver.rsplit(' ').next().unwrap_or(receiver);
                        exported(ty.trim_start_matches('*')) && exported(method)
                    }
                    None => exported(f),
                },
                None => decl.starts_with("const (") || exported(decl),
            }
        },
        // An interface's sealing method is unexported.
        |_, member| exported(member) || member.starts_with("is"),
        "func ",
    );
    for expected in [
        "type InvalidValue struct {",
        "type InvalidRow struct {",
        "func ParseMoney(s string) (Money, error)",
        "OrderKindPending OrderKind = \"Pending\"",
        "type OrderPaid interface {",
        "\tPaidAt() DateTime",
        "type OrderRow struct {",
        "func OrderFromRow(row OrderRow) (Order, error)",
    ] {
        assert!(covered.contains(expected), "{expected} missing:\n{covered}");
    }
    insta::assert_snapshot!(covered);
}

/// The declarations of `sections` that `keep` takes, by their first line, without comments:
/// a function's signature (a line that holds `function` and opens a body), and of any other
/// block the members `member` takes, given the block's first line.
fn covered_blocks(
    module: &str,
    sections: &[&str],
    keep: impl Fn(&str) -> bool,
    member: impl Fn(&str, &str) -> bool,
    function: &str,
) -> String {
    let mut out = String::new();
    let mut inside = false;
    // The first line of the open declaration, and whether it is kept.
    let mut open: Option<(String, bool)> = None;
    // The indentation of the function whose body is skipped.
    let mut body: Option<String> = None;
    for line in module.lines() {
        if let Some(title) = line.strip_prefix("// ── ") {
            inside = sections.iter().any(|s| title.starts_with(s));
            continue;
        }
        let code = uncommented(line);
        if !inside || code.trim().is_empty() {
            continue;
        }
        let text = code.trim_start();
        let indent = &code[..code.len() - text.len()];
        if let Some(at) = &body {
            if indent == at && text.starts_with('}') {
                body = None;
            }
            continue;
        }
        let kept = match &open {
            None => keep(&code),
            Some(_) if indent.is_empty() => {
                let kept = open.take().is_some_and(|(_, kept)| kept);
                if kept {
                    out.push_str(&code);
                    out.push('\n');
                }
                continue;
            }
            Some((decl, kept)) => *kept && member(decl, text),
        };
        let opens = code.ends_with('{') || code.ends_with('(');
        if opens && code.contains(function) {
            body = Some(indent.to_string());
        } else if opens && open.is_none() {
            open = Some((code.clone(), kept));
        }
        if kept {
            out.push_str(if body.is_some() {
                code.trim_end_matches(" {")
            } else {
                &code
            });
            out.push('\n');
        }
    }
    out
}

/// What one exported declaration keeps.
enum Block {
    /// A type: every line to its end (`}>;`, or the `;` of its last union case).
    Type,
    /// A companion object: the member signatures, to `} as const;`.
    Companion,
}

/// The covered declarations of a generated module, without comments and bodies.
fn covered(module: &str) -> String {
    let mut out = String::new();
    let mut section = "";
    let mut block: Option<Block> = None;
    for line in module.lines() {
        let code = uncommented(line);
        match block {
            Some(Block::Type) => {
                if !code.is_empty() {
                    out.push_str(&code);
                    out.push('\n');
                }
                if code == "}>;" || (code.starts_with("  | ") && code.ends_with(';')) {
                    block = None;
                }
                continue;
            }
            Some(Block::Companion) => {
                if code == "} as const;" {
                    out.push_str("} as const;\n");
                    block = None;
                } else if let Some(member) = member_signature(&code) {
                    out.push_str(&member);
                    out.push('\n');
                }
                continue;
            }
            None => {}
        }
        if let Some(title) = line.strip_prefix("// ── ") {
            section = COVERED_SECTIONS
                .iter()
                .find(|s| title.starts_with(**s))
                .copied()
                .unwrap_or("");
            continue;
        }
        if section.is_empty() || !line.starts_with("export ") {
            continue;
        }
        if let Some(rest) = code.strip_prefix("export function ") {
            // In `Rows`, `parse<Entity>Row`: its signature.
            if section == "Rows" && rest.starts_with("parse") {
                out.push_str(code.trim_end_matches(" {"));
                out.push('\n');
            }
            continue;
        }
        if code.starts_with("export const ") {
            out.push_str(&code);
            out.push('\n');
            block = Some(Block::Companion);
            continue;
        }
        // `export type`: whole when it ends on its line, else to its end.
        out.push_str(&code);
        out.push('\n');
        if !code.ends_with(';') {
            block = Some(Block::Type);
        }
    }
    out
}

/// A companion member's name and type: `  parse: (value: unknown): Result<..>` from its
/// definition, or the whole line of a member that is not a function.
fn member_signature(code: &str) -> Option<String> {
    let member = code.strip_prefix("  ")?;
    if member.starts_with(' ') || !member.contains(": ") {
        return None;
    }
    let head = member
        .split_once(" =>")
        .map_or(member, |(signature, _)| signature);
    Some(format!("  {head}"))
}

/// `line` without a comment: empty for a comment line, a trailing `// label` cut.
fn uncommented(line: &str) -> String {
    let trimmed = line.trim_start();
    if ["/**", "*", "//"].iter().any(|p| trimmed.starts_with(p)) {
        return String::new();
    }
    line.split_once(" // ")
        .map_or(line, |(code, _)| code)
        .to_string()
}
