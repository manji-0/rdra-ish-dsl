//! `stores = "sqlc"`: whether the package `sqlc` made is of the statements `codegen` writes. The
//! Go code of an older statement still compiles when only its SQL has changed, such as a lock or
//! a condition, so `check --code` compares the text of each. Code of older types may not compile,
//! and the errors would not say why: the hash of the types in the comments shows it. Neither needs
//! `sqlc`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rdra_ish_core::project::StoreKind;
use rdra_ish_emit::codegen::skeleton::SQLC_TYPES;

use super::skeletons::is_sql;
use super::{CodeDiagnostic, Target};
use crate::paths::shown;

/// What a generated statement starts with, in the query files and in the Go code.
const NAME: &str = "-- name: ";

/// The finding of the statements of `files` that the package lacks or holds otherwise, and of
/// the files `sqlc` left of query files that are gone.
pub(super) fn stale(t: &Target<'_>, files: &[(PathBuf, String)]) -> Option<CodeDiagnostic> {
    if t.target.stores != Some(StoreKind::Sqlc) {
        return None;
    }
    let dir = t.path(t.target.skeletons.as_ref()?);
    let (lines, left) = found(&dir, files);
    if lines.is_empty() && left.is_empty() {
        return None;
    }
    let mut fix = Vec::new();
    if !lines.is_empty() {
        fix.push(format!("run `sqlc generate` in {}", shown(&dir)));
    }
    if !left.is_empty() {
        fix.push("delete the files left over, which `sqlc` does not".to_string());
    }
    Some(CodeDiagnostic {
        name: "CodeSqlcStale".to_string(),
        message: format!(
            "[code.{}]: {} is not what `sqlc generate` makes from the generated statements",
            t.name,
            shown(&dir.join("sqlcgen"))
        ),
        model: None,
        code: Some([lines, left].concat().join("\n")),
        fix: Some(fix.join("; ")),
        warning: false,
    })
}

/// Whether `sqlc generate` has to run again in `dir` for the statements of `files`.
pub(crate) fn needed(dir: &Path, files: &[(PathBuf, String)]) -> bool {
    !found(dir, files).0.is_empty()
}

/// The statements that are missing or changed, and the files left over, a line for each.
fn found(dir: &Path, files: &[(PathBuf, String)]) -> (Vec<String>, Vec<String>) {
    let package = dir.join("sqlcgen");
    let mut held = BTreeMap::new();
    let mut held_types = BTreeMap::new();
    let mut left = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(&package)
        .map(|all| all.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // `sqlc` names the Go file for the query file: `stores.sql.go`.
        let Some(query) = name.strip_suffix(".go").filter(|n| n.ends_with(".sql")) else {
            continue;
        };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if !dir.join("sql/queries").join(query).is_file() {
            left.push(format!("{} (left over: no {query})", shown(&path)));
            continue;
        }
        if let Some(is) = types(&text, "//") {
            held_types.insert(query.to_string(), is.to_string());
        }
        held.extend(of_go(&text.replace("\r\n", "\n")));
    }
    let mut lines = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| is_sql(path)) {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let mut same = true;
        let statements = of_sql(text);
        // The comment is in the Go code with the first statement.
        let now = types(text, "--").filter(|_| !statements.is_empty());
        for (name, statement) in statements {
            let what = match held.get(&name) {
                None => "no Go code of it",
                Some(is) if *is != statement => "the Go code is of another statement",
                Some(_) => continue,
            };
            same = false;
            lines.push(format!("{name} of {file} ({what})"));
        }
        if same && now.is_some() && now != held_types.get(&*file).map(String::as_str) {
            lines.push(format!(
                "{file} (the Go code has the types of an older model)"
            ));
        }
    }
    (lines, left)
}

/// The hash of the types that a query file, or the Go code of one, names in a comment.
fn types<'t>(text: &'t str, comment: &str) -> Option<&'t str> {
    (text.lines()).find_map(|l| {
        l.strip_prefix(comment)?
            .trim_start()
            .strip_prefix(SQLC_TYPES)
    })
}

/// The statements of a query file: the line of each after [`NAME`], and what it runs.
fn of_sql(text: &str) -> Vec<(String, String)> {
    (text.split(NAME).skip(1))
        .filter_map(|q| {
            let (heading, body) = q.split_once('\n')?;
            Some(entry(heading, body.trim_end().trim_end_matches(';')))
        })
        .collect()
}

/// The statements in the Go code `sqlc` made: raw strings, with each backtick of the SQL in a
/// string of its own. Whether spaces stand around the `+` depends on the version of `sqlc`.
fn of_go(text: &str) -> Vec<(String, String)> {
    let text = (text.replace("` + \"`\" + `", "\0")).replace("`+\"`\"+`", "\0");
    (text.split(&format!("`{NAME}")))
        .skip(1)
        .filter_map(|q| {
            let (raw, _) = q.split_once('`')?;
            let raw = raw.replace('\0', "`");
            let (heading, body) = raw.split_once('\n')?;
            Some(entry(heading, body))
        })
        .collect()
}

/// A statement by its name, with its cardinality as part of what it runs.
fn entry(heading: &str, body: &str) -> (String, String) {
    let (name, returns) = heading.split_once(' ').unwrap_or((heading, ""));
    let text = format!("{} {}", returns.trim(), numbered(body.trim()));
    (name.to_string(), text)
}

/// `sql` with each parameter as `{n}`, by its first place: `sqlc.arg('name')` in the query files
/// is `$2` or `?2` in the Go code.
fn numbered(sql: &str) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = String::new();
    let mut rest = sql;
    while let Some(c) = rest.chars().next() {
        let named = ["sqlc.arg('", "sqlc.narg('"].iter().find_map(|call| {
            let name = rest.strip_prefix(call)?;
            let end = name.find("')")?;
            Some((&name[..end], call.len() + end + 2))
        });
        let place = || {
            let digits = rest.strip_prefix(['$', '?'])?;
            let end = digits.find(|c: char| !c.is_ascii_digit());
            let end = end.unwrap_or(digits.len());
            (end > 0).then(|| (&digits[..end], 1 + end))
        };
        let Some((param, len)) = named.or_else(place) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let at = seen.iter().position(|s| *s == param).unwrap_or_else(|| {
            seen.push(param);
            seen.len() - 1
        });
        out.push_str(&format!("{{{at}}}"));
        rest = &rest[len..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_statement_is_the_same_in_the_query_file_and_in_the_go_code() {
        let sql = "-- Generated\n\n-- name: A :one\nSELECT \"a`b\" FROM t\n\
                   WHERE x = sqlc.arg('x') OR y > sqlc.narg('y') OR z = sqlc.arg('x');\n\n\
                   -- name: B :exec\nDELETE FROM t;\n";
        let go = "const a = `-- name: A :one\n\nSELECT \"a`+\"`\"+`b\" FROM t\n\
                  WHERE x = $1 OR y > $2 OR z = $1\n`\n\ntype A struct{}\n\n\
                  const b = `-- name: B :exec\nDELETE FROM t\n`\n";
        assert_eq!(of_sql(sql), of_go(go));
        assert_eq!(
            of_sql(sql),
            of_go(&go.replace("`+\"`\"+`", "` + \"`\" + `"))
        );
        assert_eq!(of_sql(sql).len(), 2);
        assert_ne!(of_sql(sql), of_go(&go.replace("z = $1", "z = $2")));
        assert_ne!(of_sql(sql), of_go(&go.replace(":exec", ":execrows")));
    }
}
