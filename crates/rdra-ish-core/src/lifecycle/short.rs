//! What a run cannot count up to. A number column holds `0..=int_max` and the constants of the
//! model (`build/constants.rs`), and none of the numbers between. A count that goes up by one from
//! 0 then stops at `int_max`, though the model counts on to its 20. That no state past the 20 is
//! reached is a fact of the bounds, and no error of the model.

use std::collections::HashSet;
use std::fmt;

use super::types::{CmpOp, Effect, Guard, GuardWhy, Pred, Rhs, Start, Term, VarId, VarKind};
use super::TransitionSystem;

/// A column a step adds to or takes from, and the numbers it stops between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short {
    /// `Entity.column`.
    pub column: String,
    /// The run holds these two numbers of the column and none between.
    pub below: i64,
    pub above: i64,
}

impl fmt::Display for Short {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Short {
            column,
            below,
            above,
        } = self;
        write!(
            f,
            ", at the bound: {column} is calculated step by step, and the run holds no number of it between {below} and {above}"
        )?;
        match u8::try_from(*above) {
            Ok(top) if top < u8::MAX => write!(f, "; --int-range-max {top} holds them all"),
            _ => write!(
                f,
                "; a smaller number in the model shows whether it is reached"
            ),
        }
    }
}

/// Where the numbers of a column come from, on both sides of a gap.
#[derive(Default)]
struct From {
    /// Some write gives a number past the gap, or one before it.
    past: bool,
    before: bool,
    /// Some step on the way adds, or takes away.
    adds: bool,
    takes: bool,
}

impl TransitionSystem {
    /// The first gap in the numbers of a column that its steps would count across, one by one.
    pub(super) fn gap(&self) -> Option<Short> {
        if self.ints.is_run() {
            return None;
        }
        self.var_ids().find_map(|var| {
            let decl = self.var(var);
            let VarKind::Column { entity, column, .. } = &decl.kind else {
                return None;
            };
            let numbers: Vec<i64> = decl.ints()?.iter().collect();
            let gaps = numbers.windows(2).filter(|w| w[1] > w[0] + 1);
            gaps.map(|w| (w[0], w[1]))
                .find(|gap| {
                    let mut from = From::default();
                    self.sources(var, *gap, &mut from, &mut HashSet::new());
                    from.adds && !from.past || from.takes && !from.before
                })
                .map(|(below, above)| Short {
                    column: format!("{}.{column}", self.entity(*entity).id),
                    below,
                    above,
                })
        })
    }

    fn sources(&self, var: VarId, gap: (i64, i64), from: &mut From, seen: &mut HashSet<VarId>) {
        if !seen.insert(var) {
            return;
        }
        let decl = self.var(var);
        let mut gives = |n| gives_to(from, gap, n);
        match decl.start {
            Start::Base => gives(decl.domain.number(decl.base)),
            _ => decl
                .numbers
                .iter()
                .for_each(|v| gives(decl.domain.number(*v))),
        }
        for action in &self.actions {
            let pins = |g: &&Guard| {
                matches!(&g.pred, Pred::Cmp(Term::Slot { var: v, .. }, CmpOp::Eq, _) if *v == var)
                    && matches!(g.why, GuardWhy::Copy | GuardWhy::Sum { .. })
                    || g.sum().is_some_and(|s| is_var(&s.after, var))
            };
            for effect in &action.effects {
                match effect {
                    Effect::Assign {
                        var: v,
                        rhs: Rhs::Lit(n),
                        ..
                    } if *v == var => gives_to(from, gap, decl.domain.number(*n)),
                    Effect::Transition {
                        var: v,
                        offset: Some(k),
                        ..
                    } if *v == var => {
                        from.adds |= *k > 0;
                        from.takes |= *k < 0;
                    }
                    Effect::Choose { var: v, values, .. } if *v == var => {
                        let mut pinned = false;
                        for g in action.guards.iter().filter(pins) {
                            pinned = true;
                            self.pinned(g, gap, from, seen);
                        }
                        if pinned {
                            continue;
                        }
                        let ranges = (action.guards.iter())
                            .filter(|g| g.why == GuardWhy::Range)
                            .map(|g| &g.pred);
                        let ranges: Vec<&Pred> = ranges.collect();
                        let held = |n: &i64| ranges.iter().all(|p| within(p, var, *n));
                        (values.iter().filter_map(|c| decl.domain.number(c.value)))
                            .filter(held)
                            .for_each(|n| gives_to(from, gap, Some(n)));
                    }
                    _ => {}
                }
            }
        }
    }

    /// The sources of a column a guard pins to a copy or to a calculated number.
    fn pinned(&self, g: &Guard, gap: (i64, i64), from: &mut From, seen: &mut HashSet<VarId>) {
        if let Some(sum) = g.sum() {
            for t in sum.before.leaves() {
                self.source(t, gap, from, seen);
            }
            // A large amount crosses the gap at once: up where it is added, down where taken.
            let mut amount = From::default();
            for t in sum.amount.leaves() {
                self.source(t, gap, &mut amount, &mut seen.clone());
            }
            match sum.minus {
                false => {
                    from.adds = true;
                    from.past |= amount.past;
                }
                true => {
                    from.takes = true;
                    from.before |= amount.past;
                }
            }
            return;
        }
        let Pred::Cmp(_, _, value) = &g.pred else {
            return;
        };
        if let Term::Arith(_) = value {
            (from.adds, from.takes) = (true, true);
        }
        for t in value.leaves() {
            self.source(t, gap, from, seen);
        }
    }

    fn source(&self, t: &Term, gap: (i64, i64), from: &mut From, seen: &mut HashSet<VarId>) {
        match t {
            Term::Slot { var, .. } => self.sources(*var, gap, from, seen),
            Term::Int(n) => gives_to(from, gap, Some(*n)),
            _ => {}
        }
    }
}

fn gives_to(from: &mut From, gap: (i64, i64), n: Option<i64>) {
    from.past |= n.is_some_and(|n| n >= gap.1);
    from.before |= n.is_some_and(|n| n <= gap.0);
}

fn is_var(t: &Term, var: VarId) -> bool {
    matches!(t, Term::Slot { var: v, .. } if *v == var)
}

/// Whether the guard `pred` of a `@range` lets `var` be `n`: one on another column does.
fn within(pred: &Pred, var: VarId, n: i64) -> bool {
    match pred {
        Pred::And(parts) => parts.iter().all(|p| within(p, var, n)),
        Pred::Or(parts) => parts.iter().any(|p| within(p, var, n)),
        Pred::Cmp(t, op, Term::Int(end)) if is_var(t, var) => match op {
            CmpOp::Le => n <= *end,
            CmpOp::Ge => n >= *end,
            _ => true,
        },
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::super::diag::Severity;
    use super::super::tests::{derive_src, system_from};
    use super::super::types::Bounds;

    const SHOP: &str = r#"
entity Shop "Shop" {
  id: Int @pk
  rating_count: Int @default(0)
  status: Enum(new, trusted) @default(new)
}
usecase Open "open"
usecase Rate "rate"
usecase Trust "trust"
creates(Open, Shop)
updates(Rate, Shop)
updates(Trust, Shop)
transitions(Trust, Shop.status, new -> trusted)
condition Enough "enough"
holds(Enough, Shop.rating_count >= 20)
applies_to(Enough, Trust)
"#;

    fn short(src: &str) -> Option<(i64, i64)> {
        let gap = system_from(src, Bounds::STATES).gap();
        gap.map(|s| (s.below, s.above))
    }

    #[test]
    fn a_count_stops_before_a_constant() {
        for (step, want) in [
            (
                "sets(Rate, Shop.rating_count == Shop.rating_count + 1)",
                Some((5, 19)),
            ),
            // Adding the constant itself crosses the gap, and a write lands past it.
            ("sets(Rate, Shop.rating_count == 20)", None),
            ("chooses(Rate, Shop.rating_count)", None),
            // No step counts at all: that nobody reaches 20 is the model's own.
            ("sets(Rate, Shop.rating_count == 3)", None),
        ] {
            assert_eq!(short(&format!("{SHOP}{step}\n")), want, "{step}");
        }
        // A constant right past the range leaves no gap.
        let near = SHOP.replace("20", "6");
        let step = "sets(Rate, Shop.rating_count == Shop.rating_count + 1)\n";
        assert_eq!(short(&format!("{near}{step}")), None);
    }

    #[test]
    fn an_amount_crosses_the_gap_where_it_can_be_large() {
        let total = |range: &str| {
            format!(
                r#"
entity Order "Order" {{ id: Int @pk  total: Int @default(0) }}
entity Line "Line" {{ id: Int @pk  amount: Int {range} }}
relate(Line, Order, N:1)
usecase Open "open"
usecase Add "add"
creates(Open, Order)
creates(Add, Line)
chooses(Add, Line.amount)
sets(Add, Order.total == Order.total + Line.amount)
forbidden(Order, total > 50000)
"#
            )
        };
        assert_eq!(short(&total("")), None);
        assert_eq!(short(&total("@range(1..100)")), Some((5, 49_999)));
    }

    #[test]
    fn a_count_down_stops_past_the_range() {
        let stock = |by: &str| {
            format!(
                "entity Item \"Item\" {{ id: Int @pk  left: Int @default(40) }}\nusecase Add \"a\"\nusecase Take \"t\"\ncreates(Add, Item)\nupdates(Take, Item)\nsets(Take, Item.left == Item.left {by} 1)\nforbidden(Item, left == 0)\n"
            )
        };
        assert_eq!(short(&stock("-")), Some((5, 40)));
        // From 40 up, it never was to come below.
        assert_eq!(short(&stock("+")), None);
    }

    /// What a count would reach past the bound is no error, and says how to decide it.
    #[test]
    fn what_a_count_would_reach_is_a_warning() {
        let src = format!("{SHOP}sets(Rate, Shop.rating_count == Shop.rating_count + 1)\n");
        let derived = derive_src(&src);
        let diags: Vec<_> = derived.diags.iter().map(|d| &d.diag).collect();
        let bound = diags.iter().filter(|d| d.short().is_some());
        assert!(bound.clone().count() >= 3, "{diags:?}");
        for d in diags.iter() {
            assert_ne!(d.severity(), Severity::Error, "{d}");
        }
        for d in bound {
            assert!(d.to_string().contains("--int-range-max 19"), "{d}");
        }
    }
}
