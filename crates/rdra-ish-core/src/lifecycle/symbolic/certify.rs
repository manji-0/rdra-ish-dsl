//! Stage 1.4 of docs/design/symbolic-engine.md: the run-time certificate of a set the engine
//! finished, checked on the diagrams before the engine decides a cone, in every build.
//!
//! 1. Every initial state is in the set R.
//! 2. R is closed under every learned move: the image of R under each event's relation, built
//!    afresh from the moves the learner recorded, lies in R. A move that writes nothing maps a
//!    state to itself, so the self-loops need no check.
//! 3. Every projection of R onto a group's reads (`Plan::reads`, or the `step_cells` of one
//!    binding of the action for a group per binding, plus the class key on a
//!    reduced system) was asked of the move generator, and its two calls passed the two-fill
//!    check: `Reached::asked` holds a projection only once `Learner::learn` accepted it.
//!
//! 4. On a set learned with the recanon split (`learn/split.rs`), each split event's relation
//!    is its raw relation conjoined afresh with its class part, read off the reduction's
//!    tables on R's projection onto the class key, and no state of R takes a raw move into a
//!    pair of key and written values the tables do not hold.
//!
//! Under 3, and since a step's moves depend only on the cells its group reads, the learned
//! relation is the move generator's on R; with 1 and 2, R then holds every reachable state.
//! proofs/lean/RdraIsh/SymbolicCert.lean proves both steps (`step_iff_learned`, `covers`), and
//! proofs/lean/RdraIsh/SymRefine.lean that a step at one binding depends only on its
//! `step_cells` (`Bound.local`).
//! The count equal to explicit BFS's (A1), or R built as the least set closed under the learned
//! moves (`eq_reach_of_least`), makes R the reachable set.
//!
//! No state is enumerated: 1 walks one path per initial state, 2 walks R against itself
//! through the relations, those of one starting level merged, from that level and without
//! building the image, and 3 walks R once, beside the projections every group asked (`learn::every_asked`).
//! A failed certificate is a bug of the engine: the cone runs explicitly, and a `shadow` build panics.

use crate::fasthash::{FastMap, FastSet};
use crate::lifecycle::narrow::id8;
use crate::lifecycle::TransitionSystem;

use super::learn::{compose, every_asked, relation, Reached, Split};
use super::mdd::{place3, Cache, Mdd, EMPTY, ONE};
use super::meter::Part;
use super::saturate::{sources, Rels, IDENTITY};

#[cfg(any(test, feature = "shadow"))]
mod reference;

/// The condition a set failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// An initial state is not in the set.
    Initial,
    /// The image of the set under a learned move leaves it: the event's index.
    Image(usize),
    /// A projection of the set onto a group's reads was not asked.
    Asked,
    /// A state of the set takes a split move whose class the reduction's tables do not hold,
    /// or the class part could not be built.
    Class,
}

/// Checks the certificate of `reached`, the set the engine finished for `ts`.
pub(super) fn certify(ts: &TransitionSystem, reached: &Reached) -> Result<(), Failed> {
    if !(ts.initial_states().iter()).all(|s| reached.contains(&s.0)) {
        return Err(Failed::Initial);
    }
    // Counted with the set: a refusal makes the meter `over`, which the caller reads.
    let mut rels = Rels::metered(Some(reached.meter()));
    let roots: Vec<u32> = (reached.events.iter())
        .map(|e| {
            let reads = &reached.groups[e.group].1;
            let root = relation(&mut rels, e, reads, &reached.level_of);
            rels.report();
            root
        })
        .collect();
    let (roots, fails) = match reached.split {
        false => (roots, Vec::new()),
        true => {
            let level_of = &reached.level_of;
            let sp = Split::of(ts, level_of).ok_or(Failed::Class)?;
            let groups = &reached.groups;
            let split_event =
                |e: &super::learn::Event| groups[e.group].0.is_some_and(|a| sp.applies(a));
            let (m, root, events) = (&reached.mdd, reached.root, &reached.events);
            // The learner's two fills: an initial state, and every value moved up by one.
            let fill = &reached.fill;
            let up: Vec<u8> = (fill.iter().enumerate())
                .map(|(c, &v)| id8((usize::from(v) + 1) % m.dom(level_of[c])))
                .collect();
            let mut scratch = reached.meter().slot(Part::Scratch);
            let composed = compose(
                ts,
                &sp,
                m,
                root,
                level_of,
                &mut rels,
                events,
                &split_event,
                &roots,
                [fill, &up],
                &mut scratch,
            )
            .map_err(|_| Failed::Class)?;
            rels.report();
            (composed.roots, composed.fails)
        }
    };
    if (fails.iter()).any(|&f| !image_empty(&reached.mdd, &rels, reached.root, f)) {
        return Err(Failed::Class);
    }
    let left = leaves(&reached.mdd, reached.root, &mut rels, &roots);
    #[cfg(any(test, feature = "shadow"))]
    reference::check_images(&reached.mdd, reached.root, &rels, &roots, left);
    if let Some(i) = left {
        return Err(Failed::Image(i));
    }
    let levels = (reached.groups.iter())
        .map(|(_, reads)| reads.iter().map(|&c| reached.level_of[c]).collect());
    let all = every_asked(&reached.mdd, reached.root, levels, &reached.asked);
    #[cfg(any(test, feature = "shadow"))]
    if !reached.meter().over() {
        reference::check_asked(reached, all);
    }
    match all {
        true => Ok(()),
        false => Err(Failed::Asked),
    }
}

/// Whether the image of set `s` of `m` under relation `r` of `rels` is empty.
pub(super) fn image_empty(m: &Mdd, rels: &Rels, s: u32, r: u32) -> bool {
    Within::new(m, rels).image_within(s, r, EMPTY)
}

/// The first of `roots` whose image of the set `root` of `m` leaves the set. The relations of
/// one top level are read merged (`Rels::merge`), and one by one only when one leaves the set.
fn leaves(m: &Mdd, root: u32, rels: &mut Rels, roots: &[u32]) -> Option<usize> {
    let dom: Vec<usize> = (0..m.levels()).map(|l| m.dom(l)).collect();
    let mut memo = FastMap::default();
    let mut by_top: Vec<Option<u32>> = vec![None; dom.len()];
    for &r in roots.iter().filter(|&&r| r != IDENTITY) {
        let at = &mut by_top[rels.level(r)];
        *at = Some(match *at {
            None => r,
            Some(old) => rels.merge(old, r, &dom, &mut memo),
        });
    }
    rels.report();
    let merged: Vec<u32> = by_top.into_iter().flatten().collect();
    first_leaving(m, root, rels, &merged)?;
    first_leaving(m, root, rels, roots)
}

/// The first of `roots` whose image leaves the set. Above the level a relation starts at a step
/// changes nothing, so the set and its image are walked in step, node for node: what is left to
/// check is each node of the set at that level against itself.
fn first_leaving(m: &Mdd, root: u32, rels: &Rels, roots: &[u32]) -> Option<usize> {
    let nodes = by_level(m, root);
    let mut within = Within::new(m, rels);
    roots.iter().position(|&r| {
        r != IDENTITY
            && !(nodes[rels.lvl[r as usize]].iter()).all(|&n| within.image_within(n, r, n))
    })
}

/// The nodes of the set `root` of `m`, per level.
pub(super) fn by_level(m: &Mdd, root: u32) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); m.levels()];
    let mut seen = FastSet::default();
    let mut left = vec![root];
    while let Some(n) = left.pop() {
        if n > ONE && seen.insert(n) {
            out[m.level(n)].push(n);
            left.extend(m.kids(n));
        }
    }
    out
}

/// The places a memo of `Within` may have. One place holds one entry, and a later one takes the
/// place of an earlier, which is worked out again when met again.
const MOST_KEPT: usize = 1 << 23;

/// Whether the image of a set under a relation lies in another set, read on the diagram
/// without building the image, so the check makes no node and cannot fill the diagram. The memos
/// hold what lies in its bound alone: the first image that does not ends the check.
struct Within<'a> {
    m: &'a Mdd,
    rels: &'a Rels,
    /// The (set, relation node, bound) whose image lies in the bound, each at its place
    /// (`place3`), and how many were put since the memo last doubled.
    memo: Vec<[u32; 3]>,
    puts: usize,
    /// The (set, bound) whose set lies in the bound.
    subset: Cache,
}

impl<'a> Within<'a> {
    fn new(m: &'a Mdd, rels: &'a Rels) -> Within<'a> {
        Within {
            m,
            rels,
            memo: vec![[0; 3]; 1 << 12],
            puts: 0,
            subset: Cache::new(MOST_KEPT),
        }
    }

    /// The child of `n` at `value`, `EMPTY` for the empty set.
    fn kid(&self, n: u32, value: usize) -> u32 {
        if n == EMPTY {
            EMPTY
        } else {
            self.m.kid(n, value)
        }
    }

    /// Whether the image of `s` under relation node `r` lies in `t`, `s` and `t` at one level.
    fn image_within(&mut self, s: u32, r: u32, t: u32) -> bool {
        if s == EMPTY {
            return true;
        }
        if r == IDENTITY {
            return self.subset_of(s, t);
        }
        let key = [s, r, t];
        if self.memo[place3(key, self.memo.len())] == key {
            return true;
        }
        // A relation node below the last level would be one past `IDENTITY`.
        debug_assert!(s > ONE, "a relation node at the terminal");
        let l = self.m.level(s);
        let rels = self.rels;
        let ok = if l > rels.lvl[r as usize] {
            (0..self.m.dom(l)).all(|v| self.image_within(self.m.kid(s, v), r, self.kid(t, v)))
        } else {
            (rels.ents[r as usize].iter()).all(|&(x, y, below)| {
                sources(x, self.m.dom(l)).all(|from| {
                    self.image_within(self.m.kid(s, from), below, self.kid(t, usize::from(y)))
                })
            })
        };
        if ok {
            if self.puts >= self.memo.len() && self.memo.len() < MOST_KEPT {
                let len = 2 * self.memo.len();
                for e in std::mem::replace(&mut self.memo, vec![[0; 3]; len]) {
                    self.memo[place3(e, len)] = e;
                }
                self.puts = 0;
            }
            self.puts += 1;
            let len = self.memo.len();
            self.memo[place3(key, len)] = key;
        }
        ok
    }

    /// Whether `s` lies in `t`, both at one level.
    fn subset_of(&mut self, s: u32, t: u32) -> bool {
        if s == EMPTY || s == t {
            return true;
        }
        if t == EMPTY || s == ONE || t == ONE {
            return false;
        }
        if self.subset.get((s, t)).is_some() {
            return true;
        }
        let l = self.m.level(s);
        let ok = (0..self.m.dom(l)).all(|v| self.subset_of(self.m.kid(s, v), self.m.kid(t, v)));
        if ok {
            self.subset.put((s, t), ONE);
        }
        ok
    }
}
