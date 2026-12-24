//! The cells each state rule reads, as masks over a packed state's bits, so that the BFS's
//! admission check skips a rule on a successor whose step changed none of them (#710).
//!
//! A state rule's verdict is a function of the cells it reads: its binders' existence, and
//! every slot of each var its body reads (`pred_reads`), which takes in the existence of each
//! entity a quantifier or a count ranges over, so a rule that quantifies or counts reads every
//! slot of that entity. When a successor agrees with its parent on all of those cells, the
//! rule holds on the successor exactly when it holds on the parent. The parent was admitted
//! before it, and its own admission either found the rule holding (evaluated, or skipped by
//! this same argument) or the rule was already reported, in which case the BFS evaluates it on
//! no later state. So the skip changes no verdict and no first violation.
//!
//! The comparison is on the packed rows the store keeps: the parent's row and the successor's
//! packing (under symmetry both are canonical forms, and the argument holds of any two states).
//! A cell's value is a function of its bits alone (`packing.rs`), so equal bits under a rule's
//! mask are equal read cells.
//!
//! Only the admission check skips. The closure check (claim N5 of docs/theory/claims.md)
//! evaluates every rule on every stored state, independently of the BFS. Under the `shadow`
//! feature every skipped rule is evaluated anyway and must hold (`Bfs::check_invariants`).

use crate::lifecycle::cone::VarSet;
use crate::lifecycle::types::{VarId, VarKind};
use crate::lifecycle::TransitionSystem;

use super::packing::Packing;

/// Per rule the BFS evaluates: the bits of a packed state it reads, as 64-bit words.
pub(super) struct RuleReads {
    /// Words per mask: a packed state's bytes, rounded up to whole words.
    words: usize,
    /// The masks, `words` per rule, in the order of the rules given to `of`.
    masks: Vec<u64>,
}

impl RuleReads {
    /// The masks of `ts`'s invariants `rules`, over states packed as `packing` says.
    pub(super) fn of(ts: &TransitionSystem, packing: &Packing, rules: &[usize]) -> Self {
        let words = packing.bytes().div_ceil(8);
        let mut masks = vec![0u64; words * rules.len()];
        for (k, &i) in rules.iter().enumerate() {
            let mask = &mut masks[k * words..(k + 1) * words];
            for v in reads(ts, i) {
                let at = ts.offset(v);
                for c in at..at + ts.slots_of(&ts.var(v).kind) {
                    packing.mark_cell(c, mask);
                }
            }
        }
        RuleReads { words, masks }
    }

    /// The bits in which the packed states `a` and `b` differ, into `out`.
    #[inline]
    pub(super) fn changed(&self, a: &[u8], b: &[u8], out: &mut Vec<u64>) {
        out.resize(self.words, 0);
        changed(a, b, out);
    }

    /// Whether the `k`th rule reads a bit of `changed`.
    #[inline]
    pub(super) fn reads_any(&self, k: usize, changed: &[u64]) -> bool {
        let mask = &self.masks[k * self.words..(k + 1) * self.words];
        mask.iter().zip(changed).any(|(m, c)| m & c != 0)
    }
}

/// The bits in which the packed states `a` and `b`, of one length, differ, into `out`, of
/// one word per 8 bytes of a state rounded up: as little-endian 64-bit words, the last one's
/// missing high bytes 0, as `Packing::mark_cell` reads a packed state.
#[inline]
pub(super) fn changed(a: &[u8], b: &[u8], out: &mut [u64]) {
    let (a_words, a_rest) = a.as_chunks::<8>();
    let (b_words, b_rest) = b.as_chunks::<8>();
    for ((x, y), o) in a_words.iter().zip(b_words).zip(out.iter_mut()) {
        *o = u64::from_le_bytes(*x) ^ u64::from_le_bytes(*y);
    }
    if !a_rest.is_empty() {
        let word = |rest: &[u8]| rest.iter().rev().fold(0u64, |w, &b| w << 8 | u64::from(b));
        out[a_words.len()] = word(a_rest) ^ word(b_rest);
    }
}

/// The vars invariant `i` of `ts` reads: its binders' existence and what its body reads.
/// A test or a `shadow` build that drops the rule `rule_reads` (`planted::dropped`) leaves
/// out the last var of each rule that is not an entity's existence: the planted bug that
/// shows the `shadow` twin of the skip, and the closure check, catch a read set that misses a
/// cell.
fn reads(ts: &TransitionSystem, i: usize) -> VarSet {
    let inv = &ts.invariants[i];
    let mut out = VarSet::new();
    ts.pred_reads(&inv.body, &mut out);
    out.extend(inv.binders.iter().map(|e| ts.entity(*e).exists));
    if crate::lifecycle::planted::dropped("rule_reads") {
        let column = |v: &VarId| !matches!(ts.var(*v).kind, VarKind::Exists(_));
        if let Some(&v) = out.iter().rev().find(|v| column(v)) {
            out.remove(&v);
        }
    }
    out
}
