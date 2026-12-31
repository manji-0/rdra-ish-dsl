//! `Compiled` against `eval`, on predicates drawn at random over the shipped models' systems.

use super::*;
use crate::lifecycle::explore::plan_tests::{random_state, shipped_models, Mix};
use crate::lifecycle::types::{Arith, ArithOp, VarId};
use crate::lifecycle::{Bounds, Scope};

/// Draws predicates over the rows in scope: one param per entity, then the binders.
struct Draw<'a> {
    ts: &'a TransitionSystem,
    mix: &'a mut Mix,
    bound: Vec<EntId>,
}

impl Draw<'_> {
    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[usize::from(self.mix.below(of.len()))].clone()
    }

    fn entity(&mut self) -> EntId {
        let all: Vec<EntId> = self.ts.entity_ids().collect();
        self.pick(&all)
    }

    /// A row in scope and its entity.
    fn row(&mut self) -> (At, EntId) {
        let bound = (self.bound.iter().zip(0u8..)).map(|(&e, b)| (At::Bound(b), e));
        let params = (self.ts.entity_ids().zip(0u8..))
            .flat_map(|(e, p)| [(At::Param(p), e), (At::Next(p), e)]);
        // The binders weigh as much as the params, of which there are more.
        let near: Vec<_> = bound.collect();
        let far: Vec<_> = params.collect();
        match near.is_empty() || self.mix.below(4) == 0 {
            true => self.pick(&far),
            false => self.pick(&near),
        }
    }

    fn slot(&mut self) -> (Term, VarId) {
        let (at, e) = self.row();
        let decl = self.ts.entity(e);
        let vars: Vec<VarId> = (std::iter::once(&decl.exists))
            .chain(&decl.columns)
            .chain(&decl.owners)
            .copied()
            .collect();
        let var = self.pick(&vars);
        (Term::Slot { var, at }, var)
    }

    /// Arithmetic over up to four slots of numbers and an integer; `None` when none of a few
    /// slots drawn is a number.
    fn arith(&mut self, depth: usize) -> Option<Term> {
        if depth == 0 {
            if self.mix.below(4) == 0 {
                return Some(Term::Int(i64::from(self.mix.below(4))));
            }
            return (0..6).find_map(|_| {
                let (term, var) = self.slot();
                self.ts.var(var).domain.is_numeric().then_some(term)
            });
        }
        Some(Term::Arith(Box::new(Arith {
            column: String::new(),
            lhs: self.arith(depth - 1)?,
            op: self.pick(&[ArithOp::Add, ArithOp::Sub, ArithOp::Mul]),
            rhs: self.arith(depth - 1)?,
        })))
    }

    fn atom(&mut self) -> Pred {
        if self.mix.below(4) == 0 {
            let (depth, other) = (1 + self.mix.below(2), self.mix.below(2));
            let sides = (self.arith(depth.into())).zip(self.arith(other.into()));
            if let Some((lhs, rhs)) = sides {
                let op = self.pick(&[CmpOp::Eq, CmpOp::Ne, CmpOp::Lt, CmpOp::Ge]);
                return Pred::Cmp(lhs, op, rhs);
            }
        }
        let (lhs, var) = self.slot();
        let size = self.ts.var(var).domain.size(self.ts);
        let lit = |me: &mut Self| Term::Lit(Value(me.mix.below(size)));
        let op = self.pick(&[
            CmpOp::Eq,
            CmpOp::Ne,
            CmpOp::Lt,
            CmpOp::Le,
            CmpOp::Gt,
            CmpOp::Ge,
        ]);
        match self.mix.below(6) {
            0 => {
                let values = (0..self.mix.below(4)).map(|_| lit(self)).collect();
                Pred::In(lhs, values)
            }
            1 => Pred::Cmp(lhs, op, Term::Int(i64::from(self.mix.below(4)))),
            2 => {
                let at = self.row().0;
                Pred::Cmp(lhs, op, Term::Index(at))
            }
            3 => Pred::Cmp(self.slot().0, op, lhs),
            4 if self.ts.now.is_some() => Pred::Cmp(lhs, op, Term::Now),
            _ => Pred::Cmp(lhs, op, lit(self)),
        }
    }

    fn pred(&mut self, depth: usize) -> Pred {
        if depth == 0 {
            return self.atom();
        }
        match self.mix.below(8) {
            0 => Pred::Not(Box::new(self.pred(depth - 1))),
            1 | 2 => Pred::And(self.parts(depth)),
            3 => Pred::Or(self.parts(depth)),
            n @ 4..=6 => {
                let entity = self.entity();
                self.bound.push(entity);
                let body = Box::new(self.pred(depth - 1));
                self.bound.pop();
                match n {
                    4 => Pred::Forall { entity, body },
                    5 => Pred::Exists { entity, body },
                    _ => Pred::Count {
                        entity,
                        body,
                        op: self.pick(&[CmpOp::Le, CmpOp::Ge, CmpOp::Eq]),
                        n: self.mix.below(3),
                    },
                }
            }
            _ => self.pick(&[Pred::True, Pred::False]),
        }
    }

    fn parts(&mut self, depth: usize) -> Vec<Pred> {
        (0..self.mix.below(4))
            .map(|_| self.pred(depth - 1))
            .collect()
    }
}

/// On each shipped model, a guard and a rule drawn at random are read compiled as `eval` and
/// `find_violation` read them, in states whose bytes are drawn from their domains.
#[test]
fn a_compiled_predicate_says_what_eval_does_on_every_shipped_model() {
    let mut mix = Mix(938);
    let (mut held, mut failed) = (0, 0);
    for (name, model) in shipped_models() {
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        if ts.entity_ids().next().is_none() {
            continue;
        }
        for _ in 0..60 {
            let mut draw = Draw {
                ts: &ts,
                mix: &mut mix,
                bound: Vec::new(),
            };
            let guard = draw.pred(4);
            let binders = [draw.entity(), draw.entity()];
            draw.bound = binders.to_vec();
            let rule = draw.pred(3);
            let guard = (Compiled::of(&ts, &guard), guard);
            let rule_compiled = Compiled::rule(&ts, &binders, &rule);
            for _ in 0..6 {
                let state = random_state(&ts, &mut mix);
                let next = random_state(&ts, &mut mix);
                let params: Vec<u8> = (ts.entity_ids()).map(|e| mix.below(ts.slots(e))).collect();
                let env = || Env {
                    next: Some(&next),
                    ..Env::new(&params)
                };
                let got = guard.0.holds(&ts, &state, &params, Some(&next));
                let want = ts.eval(&guard.1, &state, &mut env());
                assert_eq!(got, want, "{name}: {:?} in {state:?}", guard.1);
                *(if want { &mut held } else { &mut failed }) += 1;
                let got = rule_compiled.holds(&ts, &state, &params, Some(&next));
                // `rule` under its binders, as `eval` quantifies.
                let want = (0..ts.slots(binders[0])).all(|a| {
                    (0..ts.slots(binders[1])).all(|b| {
                        let mut env = env();
                        env.bound = vec![a, b]
                            .into_iter()
                            .map(crate::lifecycle::narrow::id8)
                            .collect();
                        !state.is_present(&ts, binders[0], a)
                            || !state.is_present(&ts, binders[1], b)
                            || ts.eval(&rule, &state, &mut env)
                    })
                });
                assert_eq!(got, want, "{name}: {binders:?} {rule:?} in {state:?}");
            }
        }
    }
    assert!(held > 1000 && failed > 1000, "{held} held, {failed} failed");
}

/// A predicate under more binders than `BOUND` is left to `eval`, with the same answer.
#[test]
fn a_predicate_too_deep_to_compile_is_read_by_eval() {
    let (_, model) = shipped_models().swap_remove(0);
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let entity = ts.entity_ids().next().expect("an entity");
    let deep = |n: usize| {
        (0..n).fold(Pred::False, |body, _| Pred::Exists {
            entity,
            body: Box::new(Pred::Not(Box::new(body))),
        })
    };
    let state = random_state(&ts, &mut Mix(1));
    for (n, compiles) in [(BOUND, true), (BOUND + 1, false)] {
        let pred = deep(n);
        let compiled = Compiled::of(&ts, &pred);
        assert_eq!(matches!(compiled.0, Body::Node(_)), compiles);
        assert_eq!(
            compiled.holds(&ts, &state, &[], None),
            ts.eval(&pred, &state, &mut Env::new(&[]))
        );
    }
}

/// A guard that pins a column to a sum is compiled to the sum. On every value of the three slots
/// it says what `eval` says of the cases `Sum::pred` lists, and so does the one case `eval_guard`
/// picks.
#[test]
fn a_compiled_sum_says_what_its_cases_do() {
    let mut sums = 0;
    for case in ["safety_two_column_sums", "safety_column_sums"] {
        let ts = crate::lifecycle::tests::corpus_case(case);
        let s = ts.initial_states().remove(0);
        for action in ts.actions() {
            let params = vec![0u8; action.params.len()];
            for guard in &action.guards {
                let Some(sum) = guard.sum() else { continue };
                let compiled = Compiled::guard(&ts, guard);
                assert!(matches!(compiled.0, Body::Node(Node::Sum { .. })));
                assert_eq!(
                    sum.cases(sum.ints(&ts)),
                    sum.pred(sum.ints(&ts))
                        .nodes()
                        .filter(|p| matches!(p, Pred::And(_)))
                        .count()
                );
                let vars = [&sum.before, &sum.amount, &sum.after].map(|t| match t {
                    Term::Slot { var, at } => (*var, matches!(at, At::Next(_))),
                    _ => unreachable!("a sum reads slots"),
                });
                let top = ts.bounds.int_max;
                for n in 0..(usize::from(top) + 1).pow(3) {
                    let (mut state, mut next) = (s.clone(), s.clone());
                    let mut left = n;
                    for (var, in_next) in vars {
                        let value = (left % (usize::from(top) + 1)) as u8;
                        left /= usize::from(top) + 1;
                        let at = if in_next { &mut next } else { &mut state };
                        at.0[ts.offset(var)] = value;
                    }
                    let mut env = Env {
                        next: Some(&next),
                        ..Env::new(&params)
                    };
                    let want = ts.eval(&guard.pred, &state, &mut env);
                    assert_eq!(compiled.holds(&ts, &state, &params, Some(&next)), want);
                    assert_eq!(eval_guard(&ts, guard, &state, &params, &next), want);
                }
                sums += 1;
            }
        }
    }
    assert!(sums >= 5, "{sums} sums");
}
