//! `[code] schema`: the file of `export --kind sql` the database is made from. Its constraints own
//! the obligations they keep, so the check holds the file against the model.

use std::path::{Path, PathBuf};

use rdra_ish_core::SemanticModel;
use rdra_ish_emit::sql::{missing_lines, Dialect};

use super::CodeDiagnostic;
use crate::paths::shown;

/// What is wrong with the schema file at `path`: it is not there, or lacks lines of the schema the
/// model gives.
pub(super) fn check(
    model: &SemanticModel,
    dialect: Dialect,
    path: &Path,
    inputs: &[PathBuf],
) -> Option<CodeDiagnostic> {
    let finding = |name: &str, message: String, code: Option<String>| CodeDiagnostic {
        name: name.to_string(),
        message,
        model: None,
        code,
        fix: Some(format!(
            "write it again: rdra-ish export {} --kind sql --dialect {} --out {}",
            inputs
                .iter()
                .map(|p| shown(p))
                .collect::<Vec<_>>()
                .join(" "),
            dialect.as_str(),
            shown(path)
        )),
        warning: false,
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        let message = format!("`schema` under [code] names no file: {}", shown(path));
        return Some(finding("CodeSchemaMissing", message, None));
    };
    let missing = missing_lines(model, dialect, &text);
    let first = missing.first()?;
    let more = match missing.len() - 1 {
        0 => String::new(),
        n => format!(" (and {n} more)"),
    };
    Some(finding(
        "CodeSchemaStale",
        format!("{} lacks what the model asks of the database", shown(path)),
        Some(format!("no `{first}`{more}")),
    ))
}
