//! The exploration the lifecycle gate reads, kept between runs: a `diagram --kind state` of a
//! model no file of which changed reads it in place of exploring the lifecycle again.
//!
//! An entry holds everything the exploration is a function of, written out in full (`key`),
//! and answers only a run whose key is equal: no hash stands for the model. Each set of source
//! files has one entry, so an edited model replaces its entry and the directory does not grow
//! with the edits. `RDRA_ISH_NO_EXPLORATION_CACHE` turns the cache off, and so does every
//! `RDRA_ISH_` variable that is set, since those choose how the lifecycle is explored.

use std::path::{Path, PathBuf};

use rdra_ish_core::fingerprint;
use rdra_ish_core::lifecycle::{Caps, Severity};
use rdra_ish_core::ResolvedProgram;
use rdra_ish_emit::{Explored, StateMarks};
use serde::{Deserialize, Serialize};

use crate::cache_dir;
use crate::state_findings::Finding;

/// The entry of one model: its file, and the key it must hold to answer this run.
pub(crate) struct Entry {
    file: PathBuf,
    key: Key,
}

/// What an exploration at the generators' bounds is a function of.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    /// The executable: its version, path, size, and modification time, so a rebuilt one
    /// reads no entry of the build before it.
    tool: String,
    /// The caps, the memory limit included.
    caps: String,
    /// Each source file in load order: its path, which findings print, whether it is the
    /// upper model's, and its text.
    sources: Vec<(PathBuf, bool, String)>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    key: Key,
    errors: Vec<StoredError>,
    marks: StateMarks,
}

/// A [`Finding`] of severity error, as far as a gate reads it.
#[derive(Serialize, Deserialize)]
struct StoredError {
    name: String,
    message: String,
    is_deadlock: bool,
}

impl Entry {
    /// The entry of `program` explored under `caps`; `None` when the cache is off.
    pub(crate) fn of(program: &ResolvedProgram, caps: Caps) -> Option<Entry> {
        let steered = |(name, _): (std::ffi::OsString, _)| {
            name.to_str().is_some_and(|n| n.starts_with("RDRA_ISH_"))
        };
        if std::env::vars_os().any(steered) {
            return None;
        }
        let key = Key {
            tool: tool()?,
            caps: format!(
                "{} {} {}",
                caps.patterns,
                caps.states,
                caps.memory?.limit().bytes()
            ),
            sources: (program.sources.iter().enumerate())
                .map(|(id, (path, text, _))| {
                    (path.clone(), program.upper.contains(&id), text.clone())
                })
                .collect(),
        };
        let mut paths: Vec<&Path> = key.sources.iter().map(|(p, ..)| p.as_path()).collect();
        paths.sort_unstable();
        let name = fingerprint::hash(format!("{paths:?}").as_bytes());
        let file = cache_dir::root()?
            .join("explorations")
            .join(format!("{name}.json"));
        Some(Entry { file, key })
    }

    /// What the entry holds, when it was written for this very key.
    pub(crate) fn read(&self) -> Option<(Vec<Finding>, Explored)> {
        let text = std::fs::read(&self.file).ok()?;
        let stored: Stored = serde_json::from_slice(&text).ok()?;
        if stored.key != self.key {
            return None;
        }
        let errors = (stored.errors.into_iter())
            .map(|e| Finding::stored_error(e.name, e.message, e.is_deadlock))
            .collect();
        Some((errors, Explored::from_marks(stored.marks)))
    }

    /// Keeps an exploration no cap and no limit stopped.
    pub(crate) fn write(self, findings: &[Finding], explored: &Explored) {
        let errors = (findings.iter())
            .filter(|f| f.severity == Severity::Error)
            .map(|f| StoredError {
                name: f.name.clone(),
                message: f.message.clone(),
                is_deadlock: f.is_deadlock,
            })
            .collect();
        let stored = Stored {
            key: self.key,
            errors,
            marks: explored.marks().clone(),
        };
        if let Ok(text) = serde_json::to_string(&stored) {
            cache_dir::write(&self.file, &text);
        }
    }
}

/// This executable, as [`Key::tool`] names it.
fn tool() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(&exe).ok()?;
    let built = meta.modified().ok()?;
    let built = built.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let version = env!("CARGO_PKG_VERSION");
    Some(format!(
        "{version} {} {} {built}",
        exe.display(),
        meta.len()
    ))
}
