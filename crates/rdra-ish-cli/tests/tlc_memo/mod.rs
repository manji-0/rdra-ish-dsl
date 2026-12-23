//! The answers of finished TLC runs, kept on disk under `RDRA_TLC_MEMO` for the next test run.
//! TLC reads the module, the cfg and its arguments and nothing of this repository, so a run
//! whose three are the ones of a run before, on the same TLC, has nothing new to find; what a
//! change here can move is the module, or what the native checker says of the same model, and
//! both are compared afresh. Without the variable nothing is read or kept. CI sets it, and
//! starts one run a day from an empty store (`.github/workflows/ci.yml`).
//!
//! An entry holds its whole key, which a hit compares, so two keys of one hash cannot answer
//! for each other. `scripts/tlc-memo/prune.sh` drops the entries no run asked for.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The run's own directory, in a kept log and key.
const DIR: &str = "<run-dir>";

static HITS: AtomicUsize = AtomicUsize::new(0);
static KEPT: AtomicUsize = AtomicUsize::new(0);

/// The runs answered from the store, and the runs added to it.
pub fn counts() -> (usize, usize) {
    (HITS.load(Ordering::SeqCst), KEPT.load(Ordering::SeqCst))
}

/// `zstd` from `from` to `to`. The dumped graphs of the samples are 9 GB of text, which packs
/// to a fiftieth.
fn zstd(how: &[&str], from: &Path, to: &Path) {
    let status = Command::new("zstd")
        .args(["-q", "-f"])
        .args(how)
        .arg(from)
        .arg("-o")
        .arg(to)
        .status()
        .expect("RDRA_TLC_MEMO needs zstd on PATH");
    assert!(status.success(), "zstd {how:?} {}", from.display());
}

/// Where the answer of one run is kept.
pub struct Slot {
    store: PathBuf,
    name: String,
    key: String,
    dir: String,
    both: bool,
}

impl Slot {
    /// The slot of a run in `dir` whose key is `parts`, or `None` when no store is set. With
    /// `both`, for a run made in a batch JVM and as a process: it keeps its answer as one the
    /// two agree on, and takes no other.
    pub fn new(dir: &Path, parts: &[&str], both: bool) -> Option<Slot> {
        let store = PathBuf::from(std::env::var_os("RDRA_TLC_MEMO").filter(|v| !v.is_empty())?);
        let dir = dir.to_str()?.to_string();
        let key: String = parts
            .iter()
            .map(|part| part.replace(&dir, DIR))
            .map(|part| format!("{}\n{part}\n", part.len()))
            .collect();
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let name = format!("{:016x}", hasher.finish());
        Some(Slot {
            store,
            name,
            key,
            dir,
            both,
        })
    }

    fn entry(&self) -> PathBuf {
        self.store.join(&self.name)
    }

    /// Marks the entry for `prune.sh`, a new one by a mark that is not empty.
    fn mark_used(&self, new: bool) {
        let used = self.store.join("used");
        std::fs::create_dir_all(&used).expect("memo dir");
        let mark = used.join(&self.name);
        if new || !mark.exists() {
            std::fs::write(mark, if new { "new" } else { "" }).expect("mark a memo entry");
        }
    }

    /// The kept answer, with the graph the run dumped back in its directory.
    pub fn get(&self) -> Option<(bool, String)> {
        let entry = self.entry();
        if std::fs::read_to_string(entry.join("key")).ok()? != self.key {
            return None;
        }
        if self.both && !entry.join("both").exists() {
            return None;
        }
        let answer = std::fs::read_to_string(entry.join("answer")).ok()?;
        let (ok, log) = answer.split_once('\n')?;
        let to = Path::new(&self.dir).join("graph.dot");
        let _ = std::fs::remove_file(&to);
        let graph = entry.join("graph.dot.zst");
        if graph.exists() {
            zstd(&["-d"], &graph, &to);
        }
        self.mark_used(false);
        HITS.fetch_add(1, Ordering::SeqCst);
        Some((ok == "true", log.replace(DIR, &self.dir)))
    }

    /// Keeps the answer of a run TLC finished; one that stopped short, as one out of memory
    /// does, runs again the next time.
    pub fn keep(&self, (ok, log): &(bool, String)) {
        if !log.lines().any(|line| line.starts_with("Finished in ")) {
            return;
        }
        let fresh = self.store.join(format!(
            "tmp-{}-{}",
            std::process::id(),
            KEPT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&fresh).expect("memo dir");
        std::fs::write(fresh.join("key"), &self.key).expect("memo key");
        if self.both {
            std::fs::write(fresh.join("both"), "").expect("memo mark");
        }
        let answer = format!("{ok}\n{}", log.replace(&self.dir, DIR));
        std::fs::write(fresh.join("answer"), answer).expect("memo answer");
        let graph = Path::new(&self.dir).join("graph.dot");
        if graph.exists() {
            zstd(&["-3"], &graph, &fresh.join("graph.dot.zst"));
        }
        let _ = std::fs::remove_dir_all(self.entry());
        // Two tests can finish one run at once: the first to rename is kept.
        if std::fs::rename(&fresh, self.entry()).is_err() {
            let _ = std::fs::remove_dir_all(&fresh);
        }
        self.mark_used(true);
    }
}
