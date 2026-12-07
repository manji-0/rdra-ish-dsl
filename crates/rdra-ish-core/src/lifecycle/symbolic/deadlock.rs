//! The deadlock reader (claim N14) on the engine's set: per open state `v` of a state model
//! and slot `k`, the states that can leave are the least `X` with
//! `X = Leave ∪ (A ∩ pre(X))` inside `A = R ∩ present_k ∩ c_k = v`, where `Leave` is the
//! states of `A` with a move out of `A` (`pre(R \ A)`), and `pre` the pre-image under the
//! learned relations. A state of `A` outside `X` holds an instance no path moves off `v`: a
//! `Deadlock`. This is `leave_cells` and `mark_backward` of `findings.rs`, on sets: a move
//! that writes nothing stays in `A`, as a self-loop does there.
//!
//! The relations are exact on R: each was learned from every projection of R onto its
//! action's reads, so `pre(Y) ∩ R` is the states of R with a move into `Y`.
//!
//! The sets of one value and slot are made in R's diagram and are of no use to the next, so
//! after each the diagram drops every node R does not reach (`Mdd::collect`), and the memos,
//! keyed by those nodes, go with it. The memos are charged to the engine's meter as
//! saturation's are, so a pool that refuses them stops the reader as it stops the diagram.
//! Under a pool the pool alone bounds the diagram while the reader reads it, not `NODE_CAP`.

use std::collections::HashMap;

use crate::fasthash::FastMap;
use crate::lifecycle::findings::{Progress, ValueProgress};
use crate::lifecycle::types::EntId;
use crate::lifecycle::TransitionSystem;

use super::learn::Reached;
use super::mdd::{Mdd, EMPTY, ONE};
use super::meter::{table_with, Part, Slot};
use super::read::{Reader, Stop, PRESENT};
use super::saturate::{Rels, IDENTITY};

/// The set operations of the reader, with their memos, on one diagram.
struct Ops<'a> {
    m: &'a mut Mdd,
    rels: &'a Rels,
    and: FastMap<(u32, u32), u32>,
    minus: FastMap<(u32, u32), u32>,
    pre: FastMap<(u32, u32), u32>,
    select: FastMap<(u32, usize, u8), u32>,
    /// What the memos hold of the engine's meter, as `Part::Memos`.
    slot: Option<Slot>,
}

impl<'a> Ops<'a> {
    fn new(m: &'a mut Mdd, rels: &'a Rels) -> Ops<'a> {
        let slot = m.meter().map(|meter| meter.slot(Part::Memos));
        Ops {
            m,
            rels,
            and: HashMap::default(),
            minus: HashMap::default(),
            pre: HashMap::default(),
            select: HashMap::default(),
            slot,
        }
    }

    /// Whether the memos may take one more entry; when the meter refuses the growth, the
    /// diagram is made `full` and the caller stores nothing. Once the diagram is `full` every
    /// result is wrong, so the operations stop there, as saturation does.
    fn fits(&mut self) -> bool {
        let (a, m, p, s) = (&self.and, &self.minus, &self.pre, &self.select);
        let room = |len: usize, cap: usize| len < cap;
        if room(a.len(), a.capacity())
            && room(m.len(), m.capacity())
            && room(p.len(), p.capacity())
            && room(s.len(), s.capacity())
        {
            return !self.m.full;
        }
        let bytes = table_with::<((u32, u32), u32)>(a.len(), a.capacity(), 1)
            + table_with::<((u32, u32), u32)>(m.len(), m.capacity(), 1)
            + table_with::<((u32, u32), u32)>(p.len(), p.capacity(), 1)
            + table_with::<((u32, usize, u8), u32)>(s.len(), s.capacity(), 1);
        let fits = self.slot.as_mut().is_none_or(|s| s.set(bytes));
        self.m.full |= !fits;
        fits
    }

    fn and(&mut self, a: u32, b: u32) -> u32 {
        if a == EMPTY || b == EMPTY || self.m.full {
            return EMPTY;
        }
        if a == b || a == ONE {
            return b;
        }
        let key = (a.min(b), a.max(b));
        if let Some(r) = self.and.get(&key) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = (0..self.m.dom(l))
            .map(|i| {
                let (x, y) = (self.m.kid(a, i), self.m.kid(b, i));
                self.and(x, y)
            })
            .collect();
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.and.insert(key, r);
        }
        r
    }

    fn minus(&mut self, a: u32, b: u32) -> u32 {
        if a == EMPTY || a == b || self.m.full {
            return EMPTY;
        }
        if b == EMPTY {
            return a;
        }
        if let Some(r) = self.minus.get(&(a, b)) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = (0..self.m.dom(l))
            .map(|i| {
                let (x, y) = (self.m.kid(a, i), self.m.kid(b, i));
                self.minus(x, y)
            })
            .collect();
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.minus.insert((a, b), r);
        }
        r
    }

    /// The rows of `a` whose value at `level` is `value`.
    fn select(&mut self, a: u32, level: usize, value: u8) -> u32 {
        if a <= ONE || self.m.full {
            return a;
        }
        if let Some(r) = self.select.get(&(a, level, value)) {
            return *r;
        }
        let l = self.m.level(a);
        let ch: Vec<u32> = match l == level {
            true => (0..self.m.dom(l))
                .map(|i| match i == usize::from(value) {
                    true => self.m.kid(a, i),
                    false => EMPTY,
                })
                .collect(),
            false => (0..self.m.dom(l))
                .map(|i| {
                    let k = self.m.kid(a, i);
                    self.select(k, level, value)
                })
                .collect(),
        };
        let r = self.m.mk(l, &ch);
        if self.fits() {
            self.select.insert((a, level, value), r);
        }
        r
    }

    /// The rows with a step under relation node `r` into a row of `s`: `Sat::image`, backward.
    fn pre(&mut self, s: u32, r: u32) -> u32 {
        if s == EMPTY || self.m.full {
            return EMPTY;
        }
        if r == IDENTITY {
            return s;
        }
        if let Some(x) = self.pre.get(&(s, r)) {
            return *x;
        }
        let l = self.m.level(s);
        let d = self.m.dom(l);
        let mut ch = vec![EMPTY; d];
        if l > self.rels.lvl[r as usize] {
            for (i, c) in ch.iter_mut().enumerate() {
                let k = self.m.kid(s, i);
                *c = self.pre(k, r);
            }
        } else {
            let rels = self.rels;
            for &(x, y, below) in &rels.ents[r as usize] {
                let k = self.m.kid(s, usize::from(y));
                let f = self.pre(k, below);
                let from = match x {
                    None => 0..d,
                    Some(x) => usize::from(x)..usize::from(x) + 1,
                };
                for i in from {
                    ch[i] = self.m.union(ch[i], f);
                }
            }
        }
        let t = self.m.mk(l, &ch);
        if self.fits() {
            self.pre.insert((s, r), t);
        }
        t
    }
}

/// `state_model_findings`' deadlocks of `e` on R: an instance that can get stuck is a finding.
pub(super) fn deadlocks(
    ts: &TransitionSystem,
    r: &mut Reached,
    e: EntId,
) -> Result<Vec<ValueProgress>, Stop> {
    let open = ts.open_states(e, &ts.state_model_values(e));
    if open.is_empty() {
        return Ok(Vec::new());
    }
    // The reader's sets and memos are charged to the pool, which bounds them in place of
    // `NODE_CAP` (`Mdd::cap_by_pool`).
    r.mdd.cap_by_pool();
    let roots: Vec<u32> = r.roots.iter().copied().filter(|&x| x != IDENTITY).collect();
    let exists = ts.offset(ts.entity(e).exists);
    let mut out = Vec::with_capacity(open.len());
    for (var, value, _) in open {
        for k in 0..ts.slots(e) {
            let levels = [r.level_of[exists + k], r.level_of[ts.offset(var) + k]];
            let stuck = stuck(r, &roots, levels, value.0)?;
            if super::stats() {
                eprintln!(
                    "symbolic-deadlock: var={var:?} value={} slot={k} held={} made={}",
                    value.0,
                    r.mdd.held(),
                    r.mdd.made()
                );
            }
            if stuck {
                return Err(Stop::Found(Reader::Deadlock));
            }
            let mut keep = [r.root];
            r.mdd.collect(&mut keep);
            r.root = keep[0];
        }
        out.push(ValueProgress {
            var,
            value,
            progress: Progress::Leaves,
        });
    }
    Ok(out)
}

/// Whether a state of R holds a present slot at `levels[0]` whose column at `levels[1]` holds
/// `value` and no path moves off it: the states of `A` outside the least `X` above.
fn stuck(r: &mut Reached, roots: &[u32], levels: [usize; 2], value: u8) -> Result<bool, Stop> {
    let whole = r.root;
    let mut ops = Ops::new(&mut r.mdd, &r.rels);
    let present = ops.select(whole, levels[0], PRESENT);
    let a = ops.select(present, levels[1], value);
    if a == EMPTY {
        return match ops.m.full {
            true => Err(Stop::Wide),
            false => Ok(false),
        };
    }
    let rest = ops.minus(whole, a);
    let mut leave = EMPTY;
    for &root in roots {
        let p = ops.pre(rest, root);
        let p = ops.and(a, p);
        leave = ops.m.union(leave, p);
    }
    // Chaotic iteration: each relation's pre-image joins at once.
    loop {
        let before = leave;
        for &root in roots {
            let p = ops.pre(leave, root);
            let p = ops.and(a, p);
            leave = ops.m.union(leave, p);
        }
        if ops.m.full {
            return Err(Stop::Wide);
        }
        if leave == before {
            break;
        }
    }
    let stuck = ops.minus(a, leave) != EMPTY;
    match ops.m.full {
        true => Err(Stop::Wide),
        false => Ok(stuck),
    }
}
