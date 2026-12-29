//! `[code.<lang>] harness`: the conformance harness and the tests of the stores in a file of
//! their own, so the file a service is built from holds what the service runs. The printers
//! write one text, whose sections start with a `// ── ` line; [`split`] cuts the sections of
//! [`SECTIONS`] out and gives both files what they need of each other.

use std::collections::{BTreeMap, BTreeSet};

use super::Lang;

/// The sections that only tests call, by the start of their title.
const SECTIONS: [&str; 3] = ["The unimplemented port:", "Conformance:", "Service tests:"];

/// The first line of a harness file.
const TITLE: &str =
    "// The conformance harness of the domain code: generated with it, and for tests alone.\n";

/// `code` as two files: the domain code, and the harness. `path` names the one from the other:
/// the domain file's import specifier from the harness (TypeScript), or the harness file from
/// the domain file's directory (Rust). Go's two files are of one package.
pub fn split(lang: Lang, code: &str, path: &str) -> (String, String) {
    let (domain, harness) = cut(code);
    let (domain, harness) = match lang {
        Lang::TypeScript => typescript(&domain, &harness, path),
        Lang::Rust => rust(&domain, &harness, path),
        Lang::Go => go(&domain, &harness),
    };
    let end = |s: String| s.trim_end().to_string();
    (end(domain), end(harness))
}

fn cut(code: &str) -> (String, String) {
    let mut parts = [String::new(), String::new()];
    let mut to = 0;
    for line in code.lines() {
        if let Some(title) = line.strip_prefix("// ── ") {
            to = usize::from(SECTIONS.iter().any(|s| title.starts_with(s)));
        }
        parts[to].push_str(line);
        parts[to].push('\n');
    }
    let [domain, harness] = parts;
    (domain, harness)
}

/// The harness is a private child module, which sees the private items of the domain module,
/// and whose public ones the domain module exports as before.
fn rust(domain: &str, harness: &str, path: &str) -> (String, String) {
    let path = super::string_literal(path);
    (
        format!(
            "{}\n\n#[path = {path}]\nmod harness;\npub use harness::*;\n",
            domain.trim_end()
        ),
        format!("{TITLE}\nuse super::*;\n\n{harness}"),
    )
}

/// The two files of one package: the import block is cut to what each names.
fn go(domain: &str, harness: &str) -> (String, String) {
    let package = (domain.lines())
        .find(|l| l.starts_with("package "))
        .unwrap_or_default();
    let Some((head, rest)) = domain.split_once("\nimport (\n") else {
        return (
            domain.to_string(),
            format!("{TITLE}\n{package}\n\n{harness}"),
        );
    };
    let (imports, body) = rest.split_once("\n)\n").unwrap_or((rest, ""));
    let used = |text: &str| {
        let names: BTreeSet<&str> = words(text, false)
            .into_iter()
            .filter(|w| w.next == Some('.'))
            .map(|w| w.text)
            .collect();
        let kept: String = (imports.lines())
            .filter(|l| {
                let path = l.trim().trim_matches('"');
                names.contains(path.rsplit('/').next().unwrap_or(path))
            })
            .map(|l| format!("{l}\n"))
            .collect();
        if kept.is_empty() {
            String::new()
        } else {
            format!("\nimport (\n{kept})\n")
        }
    };
    (
        format!("{head}{}{body}", used(body)),
        format!("{TITLE}\n{package}\n{}\n{harness}", used(harness)),
    )
}

/// The harness imports what it names of the domain file, which exports it for that, and exports
/// the whole of the domain file again: a test imports one module.
fn typescript(domain: &str, harness: &str, module: &str) -> (String, String) {
    // Each top-level name: whether it is a value, and whether it is exported.
    let declared = |text: &str| -> BTreeMap<String, (bool, bool)> {
        let mut out: BTreeMap<String, (bool, bool)> = BTreeMap::new();
        for line in text.lines() {
            if let Some((name, value, exported)) = declaration(line) {
                let at = out.entry(name.to_string()).or_default();
                *at = (at.0 || value, at.1 || exported);
            }
        }
        out
    };
    let (theirs, own) = (declared(domain), declared(harness));
    let bound = bound(harness);
    let mut imported: BTreeSet<&str> = BTreeSet::new();
    for w in words(harness, true) {
        let Some((value, _)) = theirs.get(w.text) else {
            continue;
        };
        // A member (`x.pay`), a key (`pay:`) and a binding of the harness's own are not the
        // declaration: a function or a constant of the domain file is called or read.
        let lower = !w.text.starts_with(|c: char| c.is_ascii_uppercase());
        let other = w.prev == Some('.')
            || (lower
                && *value
                && !matches!(w.next, Some('(' | '<' | '[' | '.' | ',' | ')' | ';')))
            || w.key;
        if !other && !own.contains_key(w.text) && !(lower && bound.contains(w.text)) {
            imported.insert(w.text);
        }
    }
    let domain: String = domain
        .lines()
        .map(|line| match declaration(line) {
            Some((name, _, false)) if imported.contains(name) => {
                format!("/** For the harness. */\nexport {line}\n")
            }
            _ => format!("{line}\n"),
        })
        .collect();
    let names: String = (imported.iter())
        .map(|n| {
            let ty = if theirs[*n].0 { "" } else { "type " };
            format!("  {ty}{n},\n")
        })
        .collect();
    let module = super::string_literal(module);
    let import = if names.is_empty() {
        String::new()
    } else {
        format!("import {{\n{names}}} from {module};\n\n")
    };
    (
        domain,
        format!("{TITLE}\n{import}export * from {module};\n\n{harness}"),
    )
}

/// The names that `const` and `let` bind in the functions of the TypeScript `text`, and its typed
/// parameters: the function of a use case `Send` is not what `send` is there.
fn bound(text: &str) -> BTreeSet<&str> {
    let words = words(text, true);
    let mut out: BTreeSet<&str> = (words.iter().filter(|w| w.key)).map(|w| w.text).collect();
    for line in text.lines() {
        let line = line.trim_start().trim_start_matches("for (");
        let rest = line.strip_prefix("const ").or(line.strip_prefix("let "));
        let rest = rest.unwrap_or("");
        // A pattern may have defaults: `const [a = "", b] = ..`.
        let head = match rest.find(['[', '{']) {
            Some(0) => (rest.find("] ").or(rest.find("} "))).map_or(rest, |at| &rest[..at]),
            _ => rest.split(['=', ':', ' ']).next().unwrap_or(rest),
        };
        out.extend(head.split(|c| !is_word(c)).filter(|w| !w.is_empty()));
    }
    out
}

/// The name a top-level line of TypeScript declares, whether it is a value, and whether the line
/// exports it.
fn declaration(line: &str) -> Option<(&str, bool, bool)> {
    let (rest, exported) = match line.strip_prefix("export ") {
        Some(rest) => (rest, true),
        None => (line, false),
    };
    let rest = rest.strip_prefix("async ").unwrap_or(rest);
    let (kind, rest) = rest.split_once(' ')?;
    let value = match kind {
        "function" | "const" | "class" => true,
        "type" | "interface" => false,
        _ => return None,
    };
    let end = (rest.find(|c: char| !is_word(c))).unwrap_or(rest.len());
    (end > 0).then_some((&rest[..end], value, exported))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// A word of a program's code, with the character right before and after it.
struct Word<'t> {
    text: &'t str,
    prev: Option<char>,
    next: Option<char>,
    /// `name:` or `name?:`, a key or a parameter's own name.
    key: bool,
}

/// The words of `text` outside its comments and strings. In a TypeScript template literal
/// (`templates`) the code of `${..}` counts; Go's backquote holds a raw string.
fn words(text: &str, templates: bool) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    // The braces open inside each `${..}` that is open.
    let mut nested: Vec<usize> = Vec::new();
    let mut i = 0;
    // The end of a string that `quote` closes; for a template, also where `${` opens code.
    let string = |mut i: usize, quote: u8, escapes: bool, code: bool| -> (usize, bool) {
        while i < bytes.len() {
            match bytes[i] {
                b'\\' if escapes => i += 2,
                b if b == quote => return (i + 1, false),
                b'$' if code && bytes.get(i + 1) == Some(&b'{') => return (i + 2, true),
                _ => i += 1,
            }
        }
        (i, false)
    };
    while i < bytes.len() {
        let rest = &bytes[i..];
        if rest.starts_with(b"//") {
            i += rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
        } else if rest.starts_with(b"/*") {
            i = text[i..].find("*/").map_or(bytes.len(), |n| i + n + 2);
        } else if matches!(rest[0], b'"' | b'\'') {
            i = string(i + 1, rest[0], true, false).0;
        } else if rest[0] == b'`' {
            let (end, open) = string(i + 1, b'`', templates, templates);
            i = end;
            if open {
                nested.push(0);
            }
        } else if rest[0] == b'{' {
            if let Some(n) = nested.last_mut() {
                *n += 1;
            }
            i += 1;
        } else if rest[0] == b'}' {
            i += 1;
            match nested.last_mut() {
                Some(0) => {
                    let (end, open) = string(i, b'`', true, true);
                    i = end;
                    if !open {
                        nested.pop();
                    }
                }
                Some(n) => *n -= 1,
                None => {}
            }
        } else {
            let c = text[i..].chars().next().expect("inside the text");
            if !is_word(c) {
                i += c.len_utf8();
                continue;
            }
            let end = (text[i..].find(|c: char| !is_word(c))).map_or(text.len(), |n| i + n);
            let after = &text[end..];
            out.push(Word {
                text: &text[i..end],
                prev: text[..i].chars().next_back(),
                next: after.chars().next(),
                key: after.starts_with(':') && !after.starts_with("::") || after.starts_with("?:"),
            });
            i = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_those_of_the_code() {
        let of = |text, templates| -> Vec<String> {
            (words(text, templates).into_iter())
                .map(|w| w.text.to_string())
                .collect()
        };
        assert_eq!(
            of(
                "a // b\n/* c */ \"d\\\" d\" 'e' `f ${g({ h: `${i}` })} j` k",
                true
            ),
            ["a", "g", "h", "i", "k"]
        );
        assert_eq!(of("a `b ${c} \\` d", false), ["a", "d"]);
    }

    #[test]
    fn a_typescript_harness_imports_what_it_names() {
        let code = "// Head.\nexport type Row = 1;\nexport const Id = {};\nexport type Id = 2;\nfunction $load() {}\nexport function pay() {}\nexport function cancel() {}\n// ── Conformance: x ──\ntype Own = Row;\nconst x = { pay: Id, of: $load(), \"cancel\": 1 };\n// ── Service: y ──\nexport type Db = 3;\n// ── Service tests: z ──\nexport type TestDb = Db;";
        let (domain, harness) = split(Lang::TypeScript, code, "./domain.ts");
        assert!(domain.contains("/** For the harness. */\nexport function $load() {}\n"));
        assert!(domain.ends_with("// ── Service: y ──\nexport type Db = 3;"));
        assert!(harness.contains(
            "import {\n  $load,\n  type Db,\n  Id,\n  type Row,\n} from \"./domain.ts\";\n\nexport * from \"./domain.ts\";\n"
        ), "{harness}");
    }

    #[test]
    fn a_name_the_harness_binds_is_not_imported() {
        let code = "export function send() {}\nexport function count() {}\nexport function open() {}\nexport function pay() {}\n// ── Conformance: x ──\nfunction f(send: () => void) {\n  const count = 1;\n  for (const [n, open = \"\"] of g()) {\n    send(count, open);\n    pay();\n  }\n}";
        let (_, harness) = split(Lang::TypeScript, code, "./domain.ts");
        assert!(
            harness.contains("import {\n  pay,\n} from \"./domain.ts\";\n"),
            "{harness}"
        );
    }

    #[test]
    fn a_go_harness_has_its_own_imports() {
        let code = "// Head.\npackage domain\n\nimport (\n\t\"context\"\n\t\"fmt\"\n\t\"log/slog\"\n)\n\nfunc A(ctx context.Context) slog.Value\n\n// ── Conformance: x ──\n\n// B is not context.Context.\nfunc B() error { return fmt.Errorf(\"slog.\") }";
        let (domain, harness) = split(Lang::Go, code, "");
        assert!(
            domain.contains("import (\n\t\"context\"\n\t\"log/slog\"\n)\n\nfunc A"),
            "{domain}"
        );
        assert!(
            harness.contains("package domain\n\nimport (\n\t\"fmt\"\n)\n\n// ── Conformance"),
            "{harness}"
        );
    }
}
