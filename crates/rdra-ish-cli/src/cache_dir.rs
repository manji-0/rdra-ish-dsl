//! Where commands keep files between runs: the user's cache directory, never the project.

use std::path::{Path, PathBuf};

use rdra_ish_core::ResolvedProgram;

/// `$XDG_CACHE_HOME/rdra-ish`, else `rdra-ish` in the platform's cache directory.
pub(crate) fn root() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let root = match xdg {
        Some(dir) => dir,
        None if cfg!(target_os = "macos") => home()?.join("Library/Caches"),
        None => home()?.join(".cache"),
    };
    Some(root.join("rdra-ish"))
}

/// Writes `text` to `file` whole or not at all: a run beside this one reads the old file or
/// the new. A failure is ignored; the next run only works without the file.
pub(crate) fn write(file: &Path, text: &str) {
    let Some(dir) = file.parent() else { return };
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&tmp, text))
        .and_then(|()| std::fs::rename(&tmp, file));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The entries a directory of whole results keeps. Each holds a model's text, and a model
/// checked once from a temporary path is never asked for again.
const ENTRIES: usize = 200;

/// Marks an entry that answered a run as used now, so [`write_entry`] removes it last.
pub(crate) fn used(file: &Path) {
    let file = std::fs::File::options().write(true).open(file);
    let _ = file.and_then(|f| f.set_modified(std::time::SystemTime::now()));
}

/// [`write`]s an entry, then removes those of its directory past [`ENTRIES`], the ones not
/// used for the longest time first.
pub(crate) fn write_entry(file: &Path, text: &str) {
    write(file, text);
    let Some(Ok(dir)) = file.parent().map(std::fs::read_dir) else {
        return;
    };
    let mut entries: Vec<_> = (dir.flatten())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    entries.sort_unstable();
    let old = entries.len().saturating_sub(ENTRIES);
    for (_, path) in &entries[..old] {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether an `RDRA_ISH_` variable is set. They choose how a lifecycle is explored or what a
/// run prints of it, so no kept result answers a run under one.
pub(crate) fn steered() -> bool {
    std::env::vars_os().any(|(name, _)| name.to_str().is_some_and(|n| n.starts_with("RDRA_ISH_")))
}

/// This executable, for a key: its version, path, size, and modification time, so a rebuilt
/// one reads no entry of the build before it.
pub(crate) fn tool() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("{} {}", env!("CARGO_PKG_VERSION"), file_id(&exe)?))
}

/// `file`'s path, size, and modification time.
pub(crate) fn file_id(file: &Path) -> Option<String> {
    let meta = std::fs::metadata(file).ok()?;
    let written = meta.modified().ok()?;
    let written = written.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!(
        "{} {} {}",
        file.display(),
        meta.len(),
        written.as_nanos()
    ))
}

/// A source file: its path, which findings print, whether it is the upper model's, and its
/// text.
pub(crate) type Source = (PathBuf, bool, String);

/// The source files of `program` in load order.
pub(crate) fn sources(program: &ResolvedProgram) -> Vec<Source> {
    (program.sources.iter().enumerate())
        .map(|(id, (path, text, _))| (path.clone(), program.upper.contains(&id), text.clone()))
        .collect()
}
