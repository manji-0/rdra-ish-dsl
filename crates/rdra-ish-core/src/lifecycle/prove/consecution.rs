//! What the Houdini rounds leave out of z3's work, without a change to the set they keep
//! (docs/theory/z3.md, "What a pass leaves out"):
//!
//! - A lemma another member of the set implies (`Implied`) is neither asserted nor checked while
//!   that member stands. The miner offers a row's patterns whole and by column and by pair of
//!   columns, so most of its lemmas follow from a wider one.
//! - A step that did not break a candidate is not asked about it again while every member z3
//!   used to show that (`Unbroken`, from the unsat core) is still in the set. A fall makes
//!   Houdini go over every step again, and most of those checks never read what fell.
//!
//! Neither depends on the model: they follow from the candidates' formulas and z3's answers.

use std::collections::{BTreeMap, HashMap};

use super::encode::Formula;
use super::Candidate;
use crate::lifecycle::types::Pred;

#[cfg(all(feature = "shadow", not(kani)))]
pub(super) mod reference;

/// A formula's body as a disjunction of conjunctions of literals, each literal a number
/// (`Literals`) and each conjunction sorted.
type Disjuncts = Vec<Vec<u32>>;

/// Numbers literals, equal ones alike.
#[derive(Default)]
struct Literals<'a>(HashMap<&'a Pred, u32>);

impl<'a> Literals<'a> {
    fn number(&mut self, p: &'a Pred) -> u32 {
        let next = u32::try_from(self.0.len()).expect("fewer literals than u32 holds");
        *self.0.entry(p).or_insert(next)
    }

    /// `p` as disjuncts: `or` and `and` taken apart, a conjunct that is itself a choice kept
    /// whole as one literal, and any other predicate a literal.
    fn disjuncts(&mut self, p: &'a Pred) -> Disjuncts {
        match p {
            Pred::True => vec![Vec::new()],
            Pred::False => Vec::new(),
            Pred::Or(ps) => ps.iter().flat_map(|q| self.disjuncts(q)).collect(),
            Pred::And(ps) => {
                let mut all = Vec::new();
                for q in ps {
                    match self.disjuncts(q).as_mut_slice() {
                        [] => return Vec::new(),
                        [one] => all.append(one),
                        _ => all.push(self.number(q)),
                    }
                }
                all.sort_unstable();
                all.dedup();
                vec![all]
            }
            p => vec![vec![self.number(p)]],
        }
    }
}

/// Whether every literal of `a` is one of `b`; both are sorted.
fn within(a: &[u32], b: &[u32]) -> bool {
    let mut rest = b.iter();
    a.len() <= b.len() && a.iter().all(|x| rest.by_ref().any(|y| x == y))
}

/// Per candidate, the lemmas that imply it: over the same rows, each disjunct of the implying
/// one holds every literal of some disjunct of the implied one, so a state where the first holds
/// is one where the second does, whatever the literals say. Of two lemmas that imply each
/// other the later counts as implied, so the relation has no cycle. A rule is never implied: its
/// verdict names what broke it, so it is always checked itself.
pub(super) struct Implied(Vec<Vec<usize>>);

impl Implied {
    /// Over the candidates' formulas; `None` for one that takes no part (a rule).
    pub(super) fn of(formulas: &[Option<&Formula>]) -> Implied {
        let mut literals = Literals::default();
        let shapes: Vec<Option<Disjuncts>> = formulas
            .iter()
            .map(|f| f.map(|f| literals.disjuncts(&f.body)))
            .collect();
        // Only lemmas over the same rows compare.
        let mut alike: BTreeMap<_, Vec<usize>> = BTreeMap::new();
        for (k, f) in formulas.iter().enumerate() {
            if let Some(f) = f {
                alike.entry((&f.binders, f.all_rows)).or_default().push(k);
            }
        }
        let implies = |a: usize, b: usize| match (&shapes[a], &shapes[b]) {
            (Some(x), Some(y)) => x.iter().all(|d| y.iter().any(|e| within(e, d))),
            _ => false,
        };
        let mut by = vec![Vec::new(); formulas.len()];
        for ks in alike.values() {
            for &b in ks {
                by[b] = (ks.iter().copied())
                    .filter(|&a| a != b && implies(a, b) && (a < b || !implies(b, a)))
                    .collect();
            }
        }
        Implied(by)
    }

    /// Whether some member of the set implies candidate `k`. The relation is transitive
    /// and has no cycle, so a member that does and is itself implied by none stands for it.
    pub(super) fn covers(&self, k: usize, member: impl Fn(usize) -> bool) -> bool {
        self.0[k].iter().any(|a| member(*a))
    }
}

/// The checks z3 answered `unsat`: per step and candidate, the members its unsat core names.
/// While all of them are in the set, the step cannot break the candidate from a state of the
/// set, whatever else fell or joined.
#[derive(Default)]
pub(super) struct Unbroken(BTreeMap<(usize, usize), Vec<usize>>);

impl Unbroken {
    pub(super) fn record(&mut self, step: usize, k: usize, core: Vec<usize>) {
        self.0.insert((step, k), core);
    }

    pub(super) fn stands(&self, step: usize, k: usize, member: impl Fn(usize) -> bool) -> bool {
        (self.0.get(&(step, k))).is_some_and(|core| core.iter().all(|c| member(*c)))
    }
}

/// `ks` in runs of at most `GROUP` candidates over the same rows, for a round that expects
/// every check to be `unsat` (`super::reusable`): one check then answers for a whole run.
pub(super) fn groups(cands: &[Candidate], ks: &[usize]) -> Vec<Vec<usize>> {
    const GROUP: usize = 16;
    let mut alike: BTreeMap<(_, u32), Vec<usize>> = BTreeMap::new();
    for &k in ks {
        let c = &cands[k];
        (alike.entry((&c.formula.binders, c.rlimit)).or_default()).push(k);
    }
    alike
        .values()
        .flat_map(|ks| ks.chunks(GROUP).map(<[usize]>::to_vec))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::types::{EntId, Pred};

    /// An opaque literal: a count of present rows, told apart by its bound.
    fn lit(n: u8) -> Pred {
        Pred::Count {
            entity: EntId::at(0),
            body: Box::new(Pred::True),
            op: crate::lifecycle::types::CmpOp::Le,
            n,
        }
    }

    fn all(ls: &[u8]) -> Pred {
        Pred::And(ls.iter().map(|n| lit(*n)).collect())
    }

    fn over(body: Pred) -> Formula {
        Formula {
            binders: vec![EntId::at(0)],
            body,
            all_rows: false,
        }
    }

    #[test]
    fn a_wider_pattern_implies_its_projections_and_no_more() {
        let whole = over(Pred::Or(vec![all(&[1, 2, 3]), all(&[1, 4, 5])]));
        let pair = over(Pred::Or(vec![all(&[1, 2]), all(&[4, 1])]));
        let fewer = over(Pred::Or(vec![all(&[1, 2])]));
        let other_rows = Formula {
            all_rows: true,
            ..pair.clone()
        };
        let i = Implied::of(&[
            Some(&whole),
            Some(&pair),
            Some(&fewer),
            Some(&other_rows),
            Some(&pair),
            None,
        ]);
        // `fewer` implies `pair`, and of the two equal ones the later is implied.
        assert_eq!(
            i.0,
            [vec![], vec![0, 2], vec![], vec![], vec![0, 1, 2], vec![]]
        );
        assert!(i.covers(1, |k| k == 2) && !i.covers(1, |k| k == 4));
    }

    #[test]
    fn a_choice_inside_a_conjunction_is_one_literal() {
        let choice = Pred::Or(vec![lit(1), lit(2)]);
        let both = over(Pred::And(vec![choice.clone(), lit(3)]));
        let i = Implied::of(&[Some(&both), Some(&over(lit(3))), Some(&over(choice))]);
        // `choice` alone is two disjuncts, which the literal does not name: not told, not wrong.
        assert_eq!(i.0, [vec![], vec![0], vec![]]);
        // `true` is implied by all, and `false` implies all.
        let i = Implied::of(&[
            Some(&over(lit(1))),
            Some(&over(Pred::True)),
            Some(&over(Pred::And(vec![lit(2), Pred::False]))),
        ]);
        assert_eq!(i.0, [vec![2], vec![0, 2], vec![]]);
    }

    #[test]
    fn an_answer_stands_while_its_core_does() {
        let mut u = Unbroken::default();
        u.record(3, 7, vec![7, 9]);
        assert!(u.stands(3, 7, |_| true));
        assert!(u.stands(3, 7, |k| k != 8));
        assert!(!u.stands(3, 7, |k| k != 9));
        assert!(!u.stands(2, 7, |_| true));
    }
}
