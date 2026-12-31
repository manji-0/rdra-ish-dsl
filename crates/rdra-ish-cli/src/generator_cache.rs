//! What generating code explores, kept between runs: the states `check` reached and the
//! conformance traces. A `codegen` or a `check --code` of a model no file of which changed reads
//! them in place of exploring it again, and prints what it prints without them.
//!
//! An entry holds everything its value is a function of, written out in full, and answers only
//! a run whose key is equal: no hash stands for the model. An edited model replaces its entry.
//! `RDRA_ISH_NO_EXPLORATION_CACHE` turns the cache off, and so does every `RDRA_ISH_` variable
//! that is set, as in `exploration_cache`.

use std::path::{Path, PathBuf};

use rdra_ish_core::fingerprint;
use rdra_ish_core::lifecycle::CheckRun;
use rdra_ish_core::ResolvedProgram;
use rdra_ish_emit::codegen::conformance::Traces;
use rdra_ish_emit::codegen::{CheckStatus, Options, Reached};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::cache_dir::{self, Source};

/// What an exploration for the generator is a function of.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Key {
    /// The executable: its version, path, size, and modification time.
    tool: String,
    /// The bounds and the state and pattern caps. A memory limit changes no exploration that ends.
    run: String,
    /// The options the code is printed with, which name what the traces call; empty for the
    /// states, which read none.
    options: String,
    sources: Vec<Source>,
}

/// The entry of one model: its file, and the key it must hold to answer this run.
pub(crate) struct Entry {
    file: PathBuf,
    key: Key,
}

#[derive(Serialize, Deserialize)]
struct Stored<K, V> {
    key: K,
    value: V,
}

impl Entry {
    /// Where the states `check` reaches at `run` are kept; `None` when the cache is off.
    pub(crate) fn states(program: &ResolvedProgram, run: &CheckRun) -> Option<Entry> {
        Entry::of(program, run, "reached", String::new(), "")
    }

    /// Where the traces that code printed with `options` is held to are kept; `None` when the
    /// cache is off. Every option is in the key, so one that a later version adds is too.
    pub(crate) fn traces(
        program: &ResolvedProgram,
        run: &CheckRun,
        options: &Options,
    ) -> Option<Entry> {
        let lang = format!("{:?}", options.lang);
        // What `check` said is a function of the rest of the key.
        let options = Options {
            check: CheckStatus::Failed { errors: Vec::new() },
            ..options.clone()
        };
        Entry::of(program, run, "traces", format!("{options:?}"), &lang)
    }

    /// The entry in the directory `kind`, of its own for each set of source files and `part`.
    fn of(
        program: &ResolvedProgram,
        run: &CheckRun,
        kind: &str,
        options: String,
        part: &str,
    ) -> Option<Entry> {
        if cache_dir::steered() {
            return None;
        }
        let key = Key {
            tool: cache_dir::tool()?,
            run: format!("{:?} {} {}", run.bounds, run.caps.patterns, run.caps.states),
            options,
            sources: cache_dir::sources(program),
        };
        let mut paths: Vec<&Path> = key.sources.iter().map(|(p, ..)| p.as_path()).collect();
        paths.sort_unstable();
        let name = fingerprint::hash(format!("{part} {paths:?}").as_bytes());
        let file = cache_dir::root()?.join(kind).join(format!("{name}.json"));
        Some(Entry { file, key })
    }

    fn read<V: DeserializeOwned>(&self) -> Option<V> {
        let text = std::fs::read(&self.file).ok()?;
        let stored: Stored<Key, V> = serde_json::from_slice(&text).ok()?;
        if stored.key != self.key {
            return None;
        }
        cache_dir::used(&self.file);
        Some(stored.value)
    }

    fn write<V: Serialize>(&self, value: &V) {
        let key = &self.key;
        if let Ok(text) = serde_json::to_string(&Stored { key, value }) {
            cache_dir::write_entry(&self.file, &text);
        }
    }

    /// The bounds line and the states of a model that passed `check`.
    pub(crate) fn read_states(&self) -> Option<(String, Reached)> {
        self.read()
    }

    /// Keeps the states of a model that passed `check`, whose exploration no cap and no limit
    /// stopped, with its bounds line.
    pub(crate) fn write_states(&self, bounds: &str, reached: &Reached) {
        self.write(&(bounds, reached));
    }

    pub(crate) fn read_traces(&self) -> Option<Traces> {
        self.read()
    }

    pub(crate) fn write_traces(&self, traces: &Traces) {
        self.write(traces);
    }
}
