//! The reference twin of the reduced step's class moves (#252, #275): `moves_from` as it was
//! before `moves_of_into` wrote the class moves into `Moves` from buffers it keeps, with the
//! class of the state looked up afresh and each successor built in a state of its own. A
//! `shadow` build holds the class moves of every reduced step to it.
//!
//! Also the twins of the copies `Runs` merges (#296): a state's key, its input bytes and the
//! write of a representative's S part, as they were before, one span of `Reduction::spans`
//! at a time. A `shadow` build holds every `key_into`, `input_bytes_into` and `write` to
//! them, counted as `reduction_runs`.
//!
//! And the twin of the input bits read from tables (`bits.rs`): `push_bits` as it was, every
//! fold evaluated on the state, counted as `bit_table`.

use crate::lifecycle::explore::Moves;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::TransitionSystem;

use crate::lifecycle::narrow::id8;

use super::{Reduction, Step};

/// The class moves from `s`: the last action, its params, and the successor.
fn moves_from(r: &Reduction, ts: &TransitionSystem, s: &StateSlice) -> Vec<Step> {
    // The one class of an unobserved S has no moves (`Classes::unobserved`).
    if r.obs.is_empty() {
        return Vec::new();
    }
    let class = *r
        .class_of
        .get(key(r, ts, s).as_slice())
        .expect("a reduced state holds a representative");
    r.moves[class as usize]
        .iter()
        .map(|(act, params, to)| {
            let mut s2 = s.to_owned();
            write(r, &mut s2, &r.reps[*to as usize]);
            (*act, params.clone(), s2)
        })
        .collect()
}

/// Holds `out`'s moves from index `from` on, the class moves `moves_of_into` pushed for `s`,
/// to `moves_from`, and panics naming the call when they differ.
pub(super) fn check_class_moves(
    r: &Reduction,
    ts: &TransitionSystem,
    s: &StateSlice,
    out: &Moves,
    from: usize,
) {
    let want = moves_from(r, ts, s);
    let got: Vec<Step> = (from..out.len())
        .map(|i| {
            let (act, params, next) = out.get(i);
            (act, params.into(), StateSlice::new(next).to_owned())
        })
        .collect();
    assert!(
        got == want,
        "shadow: moves_of_into({:?}): the class moves {:?}, reference moves_from {:?}",
        &s.0,
        got.iter()
            .map(|(a, p, s2)| (ts.actions[a.index()].name.as_str(), p, &s2.0))
            .collect::<Vec<_>>(),
        want.iter()
            .map(|(a, p, s2)| (ts.actions[a.index()].name.as_str(), p, &s2.0))
            .collect::<Vec<_>>()
    );
    crate::shadow::compared(crate::shadow::Twin::ClassMoves);
}

/// `Reduction::key`, one span at a time.
fn key(r: &Reduction, ts: &TransitionSystem, s: &StateSlice) -> Vec<u8> {
    let mut out = Vec::new();
    for &(at, w, _) in &r.spans {
        out.extend_from_slice(&s.0[at..at + w]);
    }
    out.extend_from_slice(&r.tail);
    push_bits(r, ts, s, &mut out);
    out
}

/// `Reduction::input_bytes`, one span at a time.
fn input_bytes(r: &Reduction, ts: &TransitionSystem, s: &StateSlice) -> Vec<u8> {
    let mut out = Vec::new();
    for &(at, w, in_s) in &r.spans {
        if !in_s {
            out.extend_from_slice(&s.0[at..at + w]);
        }
    }
    push_bits(r, ts, s, &mut out);
    out
}

/// `Reduction::write`, one span at a time.
fn write(r: &Reduction, s: &mut State, bytes: &[u8]) {
    let mut i = 0;
    for &(at, w, in_s) in &r.spans {
        if in_s {
            s.0[at..at + w].copy_from_slice(&bytes[i..i + w]);
        }
        i += w;
    }
}

/// Appends the input bits of a state to `out`: per bit group and slot of its key, whether
/// some fold of the group holds there.
fn push_bits(r: &Reduction, ts: &TransitionSystem, s: &StateSlice, out: &mut Vec<u8>) {
    for group in &r.bits {
        for c in 0..id8(ts.slots(group[0].key_entity(ts))) {
            out.push(u8::from(group.iter().any(|f| f.holds(ts, s, c))));
        }
    }
}

/// Holds `got`, the bits `Reduction::push_bits` appended for `s`, to `push_bits`.
pub(super) fn check_bits(r: &Reduction, ts: &TransitionSystem, s: &StateSlice, got: &[u8]) {
    let mut want = Vec::new();
    push_bits(r, ts, s, &mut want);
    assert!(
        got == want,
        "shadow: Reduction::push_bits({:?}): from tables {got:?}, by folds {want:?}",
        &s.0
    );
    crate::shadow::compared(crate::shadow::Twin::BitTable);
}

/// Holds `got`, what `key_into` built for `s`, to `key`.
pub(super) fn check_key(r: &Reduction, ts: &TransitionSystem, s: &StateSlice, got: &[u8]) {
    let want = key(r, ts, s);
    assert!(
        got == want,
        "shadow: Reduction::key_into({:?}): by runs {got:?}, by spans {want:?}",
        &s.0
    );
    crate::shadow::compared(crate::shadow::Twin::ReductionRuns);
}

/// Holds `got`, what `input_bytes_into` built for `s`, to `input_bytes`.
pub(super) fn check_input_bytes(r: &Reduction, ts: &TransitionSystem, s: &StateSlice, got: &[u8]) {
    let want = input_bytes(r, ts, s);
    assert!(
        got == want,
        "shadow: Reduction::input_bytes_into({:?}): by runs {got:?}, by spans {want:?}",
        &s.0
    );
    crate::shadow::compared(crate::shadow::Twin::ReductionRuns);
}

/// `s` once `write` has written `bytes` into it, for `check_written`.
pub(super) fn written(r: &Reduction, s: &StateSlice, bytes: &[u8]) -> State {
    let mut want = s.to_owned();
    write(r, &mut want, bytes);
    want
}

/// Holds `got`, the state `Reduction::write` left, to `want`, what `write` leaves.
pub(super) fn check_written(got: &StateSlice, want: &State) {
    assert!(
        *got == **want,
        "shadow: Reduction::write: by runs {:?}, by spans {:?}",
        &got.0,
        want.0
    );
    crate::shadow::compared(crate::shadow::Twin::ReductionRuns);
}

/// Holds `got`, the class `Reduction::recanon` moves `class` to when the inputs change from
/// `before` to `after`, to the stages one by one, each rise found by a scan of the class's.
pub(super) fn check_recanon(
    r: &Reduction,
    class: u32,
    (before, after): (&[u8], &[u8]),
    got: Option<u32>,
) {
    let rise = |c: u32, inputs: &[u8]| {
        (r.rises_from(c).into_iter())
            .find(|(k, _)| *k == inputs)
            .map(|(_, to)| to)
    };
    let want = (r.stages(before, after).iter()).try_fold(class, |c, stage| rise(c, stage));
    assert!(
        got == want,
        "shadow: Reduction::recanon: class {class} from {before:?} to {after:?} rises to {got:?}, stage by stage to {want:?}"
    );
    crate::shadow::compared(crate::shadow::Twin::Recanon);
}
