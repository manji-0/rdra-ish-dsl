//! Claim S2 of docs/theory/syntax.md: `parse` and `format_source` terminate without panicking on
//! every input. The argument is in the document (every repetition consumes a token, recursion
//! is guarded by `(`); this test runs both on token soup and on truncated and mutated sample
//! files, each call under a watchdog, so a hang fails the test instead of stalling it.

use std::sync::mpsc;
use std::time::Duration;

use rdra_ish_syntax::{format_source, parse};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Words of the grammar, so that token soup reaches deep into the productions.
const WORDS: &[&str] = &[
    "module",
    "import",
    "as",
    "entity",
    "actor",
    "usecase",
    "variation",
    "condition",
    "property",
    "goal",
    "field",
    "Int",
    "String",
    "Enum",
    "Bool",
    "@pk",
    "@null",
    "@default",
    "@check",
    "@derived",
    "@end",
    "@label",
    "now",
    "and",
    "or",
    "not",
    "in",
    "{",
    "}",
    "(",
    ")",
    ",",
    "::",
    ":",
    "..",
    ".",
    "*",
    "+",
    "-",
    "->",
    "<=",
    "==",
    "!=",
    "<",
    "\\/",
    "/\\",
    "~",
    "Order",
    "status",
    "paid",
    "N",
    "M",
    "1",
    "2",
    "\"x\"",
    "description",
    "priority",
    "required",
    "true",
    "always",
    "eventually",
    "leads_to",
    "can_reach",
    "stable",
    "unchanged",
    "precedes",
    "when",
    "fair",
    "relate",
    "forbidden",
    "invariant",
    "transitions",
    "sets",
    "in_run",
    "raised",
    "counted",
    "at_most",
    "caller",
    "system",
    "\"",
    "/*",
    "#",
    "注文",
];

/// Runs `parse` and `format_source` on each input on a worker thread, and fails if one call
/// does not return within the deadline or panics.
fn run_all(inputs: Vec<String>) {
    let total = inputs.len();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        for (i, src) in inputs.into_iter().enumerate() {
            let outcome = std::panic::catch_unwind(|| {
                let _ = parse(&src);
                let _ = format_source(&src);
            });
            tx.send((i, src, outcome.is_ok())).unwrap();
        }
    });
    for _ in 0..total {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok((_, src, true)) => drop(src),
            Ok((i, src, false)) => panic!("input {i} panicked: {src:?}"),
            Err(_) => panic!("a call did not return within 20 s: parse or format hangs"),
        }
    }
    worker.join().unwrap();
}

#[test]
fn token_soup_terminates_without_panicking() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let inputs = (0..1_500)
        .map(|_| {
            let n = rng.below(40);
            (0..n)
                .map(|_| WORDS[rng.below(WORDS.len())])
                .collect::<Vec<_>>()
                .join(if rng.below(3) == 0 { "" } else { " " })
        })
        .collect();
    run_all(inputs);
}

/// The sample and corpus files, with their sizes split at `limit` bytes: those under it, and
/// those of `limit` bytes or more.
fn sample_sources(limit: usize) -> (Vec<String>, Vec<String>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![
        root.join("samples"),
        root.join("crates/rdra-ish-cli/tests/engine_corpus"),
    ];
    let (mut small, mut large) = (Vec::new(), Vec::new());
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                let src = std::fs::read_to_string(&path).unwrap();
                if src.len() < limit {
                    small.push(src);
                } else {
                    large.push(src);
                }
            }
        }
    }
    (small, large)
}

/// Prefixes and mutations of each source, `per_file` of each kind.
fn truncations_and_mutations(sources: &[String], per_file: usize, rng: &mut Rng) -> Vec<String> {
    let mut inputs = Vec::new();
    for src in sources {
        let bytes = src.as_bytes();
        for _ in 0..per_file {
            let mut cut = rng.below(bytes.len() + 1);
            while !src.is_char_boundary(cut) {
                cut -= 1;
            }
            // A prefix: an unfinished last item, as while the file is typed.
            inputs.push(src[..cut].to_string());
            // A deleted, duplicated or replaced run of bytes.
            let mut end = (cut + rng.below(40)).min(bytes.len());
            while !src.is_char_boundary(end) {
                end -= 1;
            }
            let mut mutated = src[..cut].to_string();
            match rng.below(3) {
                0 => {}
                1 => mutated.push_str(&src[cut..end].repeat(2)),
                _ => mutated.push_str(WORDS[rng.below(WORDS.len())]),
            }
            mutated.push_str(&src[end..]);
            inputs.push(mutated);
        }
    }
    inputs
}

/// The files of 20 KB or more, with fewer inputs a file than the files under 20 KB get below,
/// so that each test stays in the 10 s budget of a debug run (about 2 s here).
#[test]
fn truncated_and_mutated_large_samples_terminate_without_panicking() {
    let (_, large) = sample_sources(20_000);
    assert!(large.len() >= 4, "found only {} large files", large.len());
    let mut rng = Rng(0x3C6E_F372_FE94_F82B);
    run_all(truncations_and_mutations(&large, 3, &mut rng));
}

#[test]
fn truncated_and_mutated_samples_terminate_without_panicking() {
    // Files under 20 KB; the test above takes the larger ones.
    let (sources, _) = sample_sources(20_000);
    assert!(sources.len() > 100, "found only {} files", sources.len());
    let mut rng = Rng(0xA076_1D64_78BD_642F);
    run_all(truncations_and_mutations(&sources, 1, &mut rng));
}
