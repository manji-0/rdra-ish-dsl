//! The result of a `verify` run, kept for the next run of the same model: it prints what the
//! first printed, says `(cached)`, and ends as the first ended.
//!
//! An entry holds everything the result is a function of, written out in full ([`Key`]), and
//! answers only a run whose key is equal: no hash stands for the model or an option. A run
//! that left something undecided, met a tool error, or stopped before its `result:` line is
//! not kept (`End::settled`).

use std::path::PathBuf;

use anyhow::Result;
use rdra_ish_core::fingerprint;
use rdra_ish_core::lifecycle::prove::Z3;
use rdra_ish_core::lifecycle::{Bounds, Scope};
use rdra_ish_core::{load_project, ResolvedProgram, SemanticModel};
use serde::{Deserialize, Serialize};

use super::transcript::{say, Transcript};
use super::Budget;
use crate::cache_dir::{self, Source};
use crate::cli::VerifyFormat;
use crate::prove::find_z3;
use crate::refines_cmd::high_path;

/// The entry of one model at one set of options.
pub(super) struct Entry {
    file: PathBuf,
    key: Key,
}

/// What the output of a run without `-o`, `--with-tlc`, and `--certify` is a function of.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    /// `cache_dir::tool`.
    tool: String,
    /// The z3 the proof runs: its file and what `--version` prints, since the file may be a
    /// script that starts another. Empty without a proof; else why none was found.
    z3: String,
    /// The working directory and the inputs as given, for the JSON report, which prints the
    /// inputs relative to it. Text prints only the canonical paths of `sources`.
    asked: Option<(PathBuf, Vec<PathBuf>)>,
    /// The format, the bounds, the scope, and the whole of `Budget`, defaults and the values
    /// `rdra.toml` gives resolved.
    options: String,
    sources: Vec<Source>,
    /// The source files of the model a `refines(...)` block names, which may decide checks of
    /// this one (`refined::decide`); empty without a block.
    refined: Vec<Source>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    key: Key,
    run: Kept,
}

/// How a run ended and what it printed on the way.
#[derive(Serialize, Deserialize)]
pub(super) struct Kept {
    /// The error the run ended with; `None` when it passed.
    pub(super) error: Option<String>,
    pub(super) printed: Transcript,
}

impl Entry {
    /// The entry of this run; `None` when it must run: an `RDRA_ISH_` variable is set, or the
    /// build is one that measures (`perf`) or checks (`shadow`) the engine as it runs.
    pub(super) fn of(
        (program, model): (&ResolvedProgram, &SemanticModel),
        inputs: &[PathBuf],
        (format, bounds, scope, budget): (VerifyFormat, &Bounds, &Scope, &Budget),
    ) -> Option<Entry> {
        if cfg!(any(feature = "perf", feature = "shadow")) || cache_dir::steered() {
            return None;
        }
        let z3 = match budget.prove.as_ref().map(|p| find_z3(p.z3.clone())) {
            None => String::new(),
            Some(Err(missing)) => missing.to_string(),
            Some(Ok(z3)) => {
                let file = dunce::canonicalize(&z3).ok()?;
                format!("{} {}", cache_dir::file_id(&file)?, Z3::version(&z3).ok()?)
            }
        };
        let refined = match &model.refines {
            None => Vec::new(),
            Some(decl) => {
                let path = high_path(program, decl.site.as_ref(), &decl.path);
                cache_dir::sources(&load_project(&[path], None).ok()?.program)
            }
        };
        let asked = match format {
            VerifyFormat::Text => None,
            VerifyFormat::Json => Some((std::env::current_dir().ok()?, inputs.to_vec())),
        };
        let key = Key {
            tool: cache_dir::tool()?,
            z3,
            asked,
            options: format!("{format:?} {bounds:?} {scope:?} {budget:?}"),
            sources: cache_dir::sources(program),
            refined,
        };
        // Each text of a model has its own entry, so an edit undone finds the one before it.
        // Another build or z3 replaces an entry: the old one is not asked for again.
        let run = serde_json::to_string(&(&key.asked, &key.options, &key.sources, &key.refined));
        let name = fingerprint::hash(run.ok()?.as_bytes());
        let file = cache_dir::root()?
            .join("verify")
            .join(format!("{name}.json"));
        Some(Entry { file, key })
    }

    /// What the entry holds, when it was written for this very key.
    pub(super) fn read(&self) -> Option<Kept> {
        let text = std::fs::read(&self.file).ok()?;
        let stored: Stored = serde_json::from_slice(&text).ok()?;
        if stored.key != self.key {
            return None;
        }
        cache_dir::used(&self.file);
        Some(stored.run)
    }

    pub(super) fn write(self, run: Kept) {
        let stored = Stored { key: self.key, run };
        if let Ok(text) = serde_json::to_string(&stored) {
            cache_dir::write_entry(&self.file, &text);
        }
    }
}

impl Kept {
    /// Prints the run again and ends as it ended. The note goes to stderr, so stdout is the
    /// first run's, a JSON report too.
    pub(super) fn replay(self) -> Result<()> {
        eprintln!(
            "note: (cached) nothing this run reads has changed since it last ran; --no-cache checks again"
        );
        for (stream, text) in self.printed {
            say(stream, format_args!("{text}"));
        }
        match self.error {
            None => Ok(()),
            Some(error) => Err(anyhow::Error::msg(error)),
        }
    }
}
