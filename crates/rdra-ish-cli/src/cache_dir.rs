//! Where commands keep files between runs: the user's cache directory, never the project.

use std::path::{Path, PathBuf};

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
