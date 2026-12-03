//! The reference twin of the reduced step's class moves (#252, #275): `moves_from` as it was
//! before `moves_of_into` wrote the class moves into `Moves` from buffers it keeps, with the
//! class of the state looked up afresh and each successor built in a state of its own. A
//! `shadow` build holds the class moves of every reduced step to it.
//!
//! Also the twins of the copies `Runs` merges (#296): a state's key, its input bytes and the
//! write of a representative's S part, as they were before, one span of `Reduction::spans`
//! at a time. A `shadow` build holds every `key_into`, `input_bytes_into` and `write` to
//! them, counted as `reduction_runs`.

use crate::lifecycle::explore::Moves;
use crate::lifecycle::expr::{State, StateSlice};
use crate::lifecycle::TransitionSystem;

use super::{Reduction, Step};

/// The class moves from `s`: the last action, its params, and the successor.
fn moves_from(r: &Reduction, ts: &TransitionSystem, s: &StateSlice) -> Vec<Step> {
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
    r.push_bits(ts, s, &mut out);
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
    r.push_bits(ts, s, &mut out);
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
        &want.0
    );
    crate::shadow::compared(crate::shadow::Twin::ReductionRuns);
}
