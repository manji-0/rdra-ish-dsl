//! What a `verify` run prints, recorded as it prints it, so that `kept` can print it again.
//! `verify/mod.rs` puts `println!`, `print!`, and `eprintln!` of its modules through
//! [`say`]: no line of theirs can miss the record.

use std::fmt::Arguments;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Stream {
    Out,
    Err,
}

/// Each print of a run in order, line ends included.
pub(super) type Transcript = Vec<(Stream, String)>;

/// `None` while nothing records. A process runs one `verify`, on many threads.
static RECORD: Mutex<Option<Transcript>> = Mutex::new(None);

/// Records from here on, until [`take`].
pub(super) fn start() {
    *RECORD.lock().unwrap_or_else(PoisonError::into_inner) = Some(Vec::new());
}

/// What was printed since [`start`].
pub(super) fn take() -> Transcript {
    (RECORD.lock().unwrap_or_else(PoisonError::into_inner).take()).unwrap_or_default()
}

/// Prints `text` to `stream`, and records it. The lock is held over both, so the record has
/// the order of the prints.
pub(super) fn say(stream: Stream, text: Arguments) {
    let mut record = RECORD.lock().unwrap_or_else(PoisonError::into_inner);
    match stream {
        Stream::Out => std::print!("{text}"),
        Stream::Err => std::eprint!("{text}"),
    }
    if let Some(record) = record.as_mut() {
        record.push((stream, text.to_string()));
    }
}
