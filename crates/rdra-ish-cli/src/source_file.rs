//! Rewriting a file the user wrote (a model, an `rdra.toml`): it is replaced whole or left as
//! it was.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

/// Replaces `file` by one that holds `text`, or creates it. The text goes to a file beside it
/// first, so a full disk or a kill during the write leaves the old text. A link stays a link,
/// the file keeps its mode, and one the user may not write to is refused.
pub(crate) fn replace(file: &Path, text: &str) -> io::Result<()> {
    let target = match dunce::canonicalize(file) {
        Ok(target) => target,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return create(file, text),
        Err(e) => return Err(e),
    };
    // A rename asks for no permission on the file it replaces.
    let mode = (OpenOptions::new().write(true).open(&target)?.metadata()?).permissions();
    beside(&target, |tmp| {
        write_synced(tmp, text)?;
        fs::set_permissions(tmp, mode)
    })
}

fn create(file: &Path, text: &str) -> io::Result<()> {
    beside(file, |tmp| write_synced(tmp, text))
}

/// Fills a file beside `target` and renames it to `target`; a failure removes it.
fn beside(target: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    let tmp = target.with_extension(format!("{}.tmp", std::process::id()));
    let done = fill(&tmp).and_then(|()| fs::rename(&tmp, target));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

fn write_synced(file: &Path, text: &str) -> io::Result<()> {
    let mut out = File::create(file)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()
}
