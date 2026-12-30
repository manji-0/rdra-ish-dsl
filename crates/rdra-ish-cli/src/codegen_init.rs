//! `codegen --init <lang>`: the `[code.<lang>]` table of `rdra.toml`, with a path for each file
//! `codegen --code` writes.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rdra_ish_core::project::{self, CodeSection};

use crate::cli::CodegenLang;
use crate::paths::{relative, shown};

/// Where the files of one language go, from the directory of its project file.
struct Layout {
    /// The table's name in `rdra.toml`.
    table: &'static str,
    /// The file that marks the service's directory.
    project_file: &'static str,
    /// Each key of the table with its path. `codegen --code` overwrites the files, so none
    /// may be there; `skeletons`, a directory, may.
    files: &'static [(&'static str, &'static str)],
    skeletons: &'static str,
    /// What is left to do by hand before the code builds.
    after: Option<&'static str>,
}

fn layout(lang: CodegenLang) -> Layout {
    match lang {
        CodegenLang::Ts => Layout {
            table: "ts",
            project_file: "package.json",
            files: &[
                ("domain", "src/domain/domain.ts"),
                ("harness", "src/domain/harness.ts"),
                ("traces", "src/domain/traces.txt"),
                ("probe", "src/domain/contract.ts"),
            ],
            skeletons: "src/service",
            after: Some("npm install --save-dev typescript @types/node"),
        },
        CodegenLang::Rust => Layout {
            table: "rust",
            project_file: "Cargo.toml",
            files: &[
                ("domain", "src/domain.rs"),
                ("harness", "src/domain_harness.rs"),
                ("traces", "tests/rdra_traces.txt"),
                ("probe", "tests/rdra_contract.rs"),
            ],
            skeletons: "src/service",
            after: Some("add `pub mod domain;` and `pub mod service;` to src/lib.rs"),
        },
        CodegenLang::Go => Layout {
            table: "go",
            project_file: "go.mod",
            files: &[
                ("domain", "domain/domain.go"),
                ("harness", "domain/harness.go"),
                ("traces", "service/testdata/traces.txt"),
                ("probe", "service/contract_test.go"),
            ],
            skeletons: "service",
            after: None,
        },
    }
}

/// Writes the table for `lang` into the project's `rdra.toml`, or a new one beside the model,
/// named after the service's directory.
pub(crate) fn run(inputs: &[PathBuf], lang: CodegenLang, into: Option<&Path>) -> Result<()> {
    let files = project::collect_rdra_files(inputs, None)?;
    if files.is_empty() {
        bail!("no .rdra files found in the given inputs");
    }
    let layout = layout(lang);
    let manifest = project::discover(inputs)?;
    let has_table = (manifest.iter())
        .filter_map(|m| m.code.as_ref())
        .flat_map(CodeSection::targets)
        .any(|(name, _)| name == layout.table);
    if let (Some(m), true) = (&manifest, has_table) {
        bail!("{} already has [code.{}]", shown(&m.path), layout.table);
    }
    let model_dir = absolute(&directory(&inputs[0]))?;
    let path = manifest.as_ref().map_or_else(
        || model_dir.join(project::MANIFEST_FILE),
        |m| m.path.clone(),
    );
    let service = match into {
        Some(dir) => absolute(dir)?,
        None => project_above(&model_dir, layout.project_file).with_context(|| {
            format!(
                "no {} in {} or above it: name the service's directory with --into <DIR>",
                layout.project_file,
                shown(&model_dir)
            )
        })?,
    };
    let taken: Vec<String> = (layout.files.iter())
        .map(|(_, file)| service.join(file))
        .filter(|file| file.exists())
        .map(|file| shown(&file))
        .collect();
    if !taken.is_empty() {
        bail!(
            "`codegen --code` would overwrite {}: move it, or write the table by hand with other paths",
            taken.join(", ")
        );
    }

    // Resolved as `service` is: the manifest may be named through a link or a Windows short name.
    let base = absolute(path.parent().unwrap_or(Path::new(".")))?;
    let keys = (layout.files.iter().copied()).chain([("skeletons", layout.skeletons)]);
    let mut table = format!("[code.{}]\n", layout.table);
    for (key, file) in keys {
        let value = quoted(&relative(&base, &service.join(file)));
        table.push_str(&format!("{key} = {value}\n"));
    }
    // The service runs from the start; the stores move to a real database later.
    table.push_str("stores = \"memory\"\nvalue_tests = true\n");
    let text = match &manifest {
        Some(_) => {
            let old = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", shown(&path)))?;
            format!("{}\n\n{table}", old.trim_end())
        }
        None => {
            let name = (service.file_name())
                .map_or_else(|| "model".to_string(), |n| n.to_string_lossy().into_owned());
            format!("[model]\nname = {}\n\n{table}", quoted(&name))
        }
    };
    crate::source_file::replace(&path, &text)
        .with_context(|| format!("cannot write {}", shown(&path)))?;

    println!(
        "wrote [code.{}] to {}:\n\n{table}",
        layout.table,
        shown(&path)
    );
    let inputs: Vec<String> = (inputs.iter())
        .map(|p| crate::next::shell_word(&p.display().to_string()))
        .collect();
    let inputs = inputs.join(" ");
    println!("Next, in this order:");
    let steps = [
        Some(format!("rdra-ish codegen {inputs} --code")),
        layout.after.map(str::to_string),
        Some(format!(
            "fill in a function in {} and the test beside it, then: rdra-ish check {inputs} --code=run",
            shown(&service.join(layout.skeletons))
        )),
    ];
    for (i, step) in steps.into_iter().flatten().enumerate() {
        println!("  {}. {step}", i + 1);
    }
    Ok(())
}

/// The directory of `input`: itself, or a file's.
fn directory(input: &Path) -> PathBuf {
    if input.is_dir() {
        input.to_path_buf()
    } else {
        input.parent().unwrap_or(Path::new("")).to_path_buf()
    }
}

/// `dir` from the root, its `.` and `..` resolved; a path that is no directory is an error.
fn absolute(dir: &Path) -> Result<PathBuf> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let full = dunce::canonicalize(dir).with_context(|| format!("no directory {}", shown(dir)))?;
    if !full.is_dir() {
        bail!("{} is not a directory", shown(dir));
    }
    Ok(full)
}

/// The nearest directory from `dir` up that holds `file`, no higher than the repository's.
fn project_above(dir: &Path, file: &str) -> Option<PathBuf> {
    for dir in dir.ancestors() {
        if dir.join(file).is_file() {
            return Some(dir.to_path_buf());
        }
        if dir.join(".git").exists() {
            break;
        }
    }
    None
}

/// `text` as a TOML basic string, whose escapes are JSON's.
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}
