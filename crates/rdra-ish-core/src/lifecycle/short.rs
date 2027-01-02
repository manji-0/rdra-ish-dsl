//! What a run cannot count up to. A number column holds `0..=int_max` and the constants of the
//! model (`build/constants.rs`), and none of the numbers between. A count that goes up by one from
//! 0 then stops at `int_max`, though the model counts on to its 20. That no state past the 20 is
//! reached is a fact of the bounds, and no error of the model.
//!
//! A rule can hold for the same reason: the number that breaks it is not in the run. So a rule that
//! holds is asked as well for more numbers past the last constant than the run has where it compares columns of several rows, and
//! for the ones beside a constant that a value had no room for (`TransitionSystem::held_at_bound`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use super::build::constants::Cut;
use super::cone::{Cone, Target};
use super::diag::{Diag, StateDiag};
use super::types::{
    Action, ArithOp, At, CmpOp, EachTo, Effect, Guard, GuardWhy, Ltl, ParamRole, Pred, Rhs, Start,
    Term, VarId, VarKind,
};
use super::TransitionSystem;

/// A column, and the number of it that a run would need and does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Short {
    /// `Entity.column`.
    pub column: String,
    pub why: Gap,
}

/// Which numbers a run lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// A step adds to the column or takes from it, and the run holds these two numbers of it and
    /// none between.
    Count { below: i64, above: i64 },
    /// The column is compared with `other`, an `Entity.column` too, and `most` is the greatest number of either:
    /// the rows or the steps may need more different ones than are past the constants.
    Order { other: String, most: i64 },
    /// A product, or a sum with a fixed number, is compared with `number`: the run holds
    /// `number` of the column and not the one that gives it.
    Worked { number: i64 },
    /// The model names more numbers than a value has room for with the ones beside each, so the
    /// run holds `number` without them.
    Alone { number: i64 },
}

impl fmt::Display for Short {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Short { column, why } = self;
        write!(f, ", at the bound: ")?;
        match why {
            Gap::Count { below, above } => {
                write!(
                    f,
                    "{column} is calculated step by step, and the run holds no number of it between {below} and {above}"
                )?;
                match u8::try_from(*above) {
                    Ok(top) if top < u8::MAX => {
                        write!(f, "; --int-range-max {top} holds them all")
                    }
                    _ => write!(
                        f,
                        "; a smaller number in the model shows whether it is reached"
                    ),
                }
            }
            Gap::Order { other, most } if other == column => write!(
                f,
                "two rows are compared by {column}, and the run holds none past {most}; a smaller number in the model shows whether one matters"
            ),
            Gap::Order { other, most } => write!(
                f,
                "{column} is compared with {other}, and the run holds none past {most}; a smaller number in the model shows whether one matters"
            ),
            Gap::Worked { number } => write!(
                f,
                "the run may hold no number of {column} that gives {number}; a smaller number in the model shows whether one does"
            ),
            Gap::Alone { number } => write!(
                f,
                "the model names too many numbers for a run to hold the ones beside each, and {column} takes {number} without them; fewer numbers in the model leave room for them"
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
    /// Calls `f` with each two terms that a predicate of the system compares, copies or sums, and
    /// whether a calculated number stands between them.
    fn beside_each_other(&self, f: &mut impl FnMut(&Term, &Term, bool)) {
        fn pairs(p: &Pred, f: &mut impl FnMut(&Term, &Term, bool)) {
            match p {
                Pred::Cmp(a, _, b) => leaves(a, b, f),
                Pred::In(a, bs) => bs.iter().for_each(|b| leaves(a, b, f)),
                Pred::Not(x) => pairs(x, f),
                Pred::And(xs) | Pred::Or(xs) => xs.iter().for_each(|x| pairs(x, f)),
                Pred::Forall { body, .. }
                | Pred::Exists { body, .. }
                | Pred::Count { body, .. } => pairs(body, f),
                Pred::Total(total) => {
                    total.addends.iter().for_each(|a| pairs(&a.of, f));
                    for amount in total.addends.iter().filter_map(|a| a.amount.as_ref()) {
                        for a in amount.leaves() {
                            total.than.leaves().for_each(|b| f(a, b, true));
                        }
                    }
                }
                Pred::True | Pred::False => {}
            }
        }
        fn leaves(a: &Term, b: &Term, f: &mut impl FnMut(&Term, &Term, bool)) {
            let worked = [a, b].iter().any(|t| matches!(t, Term::Arith(_)));
            for a in a.leaves() {
                b.leaves().for_each(|b| f(a, b, worked));
            }
        }
        for g in self.actions.iter().flat_map(|a| &a.guards) {
            pairs(&g.pred, f);
            if let Some(sum) = g.sum() {
                leaves(&sum.before, &sum.after, f);
                leaves(&sum.amount, &sum.after, f);
            }
        }
        (self.invariants.iter()).for_each(|i| pairs(&i.body, f));
        (self.after.iter().flat_map(|a| &a.steps)).for_each(|s| pairs(&s.post, f));
        (self.properties.iter().flat_map(|p| p.formula.preds())).for_each(|p| pairs(p, f));
    }

    /// Two number columns that a predicate copies, compares or sums and that hold other numbers. A
    /// value of the one would then be another number of the other: `Named::joined` lacks the pair.
    pub(super) fn joined_apart(&self) -> Option<[VarId; 2]> {
        let mut apart = None;
        self.beside_each_other(&mut |a, b, _| {
            let (Term::Slot { var: a, .. }, Term::Slot { var: b, .. }) = (a, b) else {
                return;
            };
            if let (Some(x), Some(y)) = (self.var(*a).ints(), self.var(*b).ints()) {
                if x != y {
                    apart = Some([*a, *b]);
                }
            }
        });
        apart
    }

    /// Whether `var` and the columns it is compared with can be in every order the model allows.
    /// The numbers of a group (`build/constants.rs`) are one more between two constants than the
    /// pairs it compares, so columns of one row, each written once, find room for every order of
    /// theirs. More rows, or a column written again, can need a longer chain.
    fn every_order(&self, var: VarId) -> bool {
        let mut near: Vec<(VarId, VarId)> = Vec::new();
        // The columns read with another row, or in a calculated number.
        let mut beyond: HashSet<VarId> = HashSet::new();
        self.beside_each_other(&mut |a, b, worked| {
            for t in [a, b] {
                match t {
                    Term::Slot { var, .. } if worked => beyond.insert(*var),
                    _ => false,
                };
            }
            let (Term::Slot { var: a, at: x }, Term::Slot { var: b, at: y }) = (a, b) else {
                return;
            };
            if self.var(*a).ints().is_none() || self.var(*b).ints().is_none() {
                return;
            }
            near.push((*a, *b));
            let row = |at: &At| match at {
                At::Param(p) | At::Next(p) => (true, *p),
                At::Bound(b) => (false, *b),
            };
            if row(x) != row(y) {
                beyond.extend([*a, *b]);
            }
        });
        let mut all = vec![var];
        let mut i = 0;
        while let Some(&at) = all.get(i) {
            for (a, b) in &near {
                for (x, y) in [(a, b), (b, a)] {
                    if *x == at && !all.contains(y) {
                        all.push(*y);
                    }
                }
            }
            i += 1;
        }
        let entity = |v: VarId| match self.var(v).kind {
            VarKind::Column { entity, .. } => Some(entity),
            _ => None,
        };
        let once = |v: VarId| {
            let sums = (self.actions.iter().flat_map(|a| &a.guards)).filter_map(Guard::sum);
            let summed = sums.flat_map(|s| [s.before, s.amount, s.after]);
            !summed
                .flat_map(|t| t.leaves().cloned().collect::<Vec<_>>())
                .any(|t| is_var(&t, v))
                && self.actions.iter().all(|a| {
                    let new = |p: u8| a.params[usize::from(p)].role == ParamRole::New;
                    a.effects.iter().all(|e| match e {
                        Effect::Assign { var, param, .. }
                        | Effect::Choose { var, param, .. }
                        | Effect::Transition { var, param, .. } => *var != v || new(*param),
                        Effect::Each(e) => e.writes().all(|var| var != v),
                        _ => true,
                    })
                })
        };
        all.iter().all(|v| {
            entity(*v).is_some()
                && entity(*v) == entity(var)
                && !beyond.contains(v)
                && !self.cut.contains_key(v)
                && once(*v)
        })
    }

    /// The number columns whose every number the run holds, up to the greatest it has: each starts at a
    /// number and takes literals, copies, additions and subtractions of such columns alone, and none
    /// of them gives a number between two the run has (`build/constants.rs`, `Group::worked`).
    fn all_held(&self) -> HashSet<VarId> {
        let is_number = |v: &VarId| self.var(*v).ints().is_some();
        let mut held: HashMap<VarId, BTreeSet<i64>> = HashMap::new();
        let mut unknown: HashSet<VarId> = HashSet::new();
        for var in self.var_ids().filter(is_number) {
            let decl = self.var(var);
            if decl.start != Start::Base {
                unknown.insert(var);
            }
            let start = decl.domain.number(decl.base).into_iter().collect();
            held.insert(var, start);
        }
        loop {
            let before = (
                unknown.len(),
                held.values().map(BTreeSet::len).sum::<usize>(),
            );
            for action in &self.actions {
                for (var, given) in self.given_by_each(action, &held, &unknown) {
                    self.hold(var, given, &mut held, &mut unknown);
                }
                for effect in &action.effects {
                    let (var, param) = match effect {
                        Effect::Assign { var, param, .. }
                        | Effect::Transition { var, param, .. }
                        | Effect::Choose { var, param, .. } => (*var, *param),
                        _ => continue,
                    };
                    if !is_number(&var) {
                        continue;
                    }
                    let given = match effect {
                        Effect::Assign {
                            rhs: Rhs::Lit(n), ..
                        } => Some(self.var(var).domain.number(*n).into_iter().collect()),
                        Effect::Transition {
                            offset: Some(k), ..
                        } => (!unknown.contains(&var))
                            .then(|| held[&var].iter().map(|n| n + k).collect()),
                        Effect::Choose { .. } => self.given(action, (var, param), &held, &unknown),
                        _ => None,
                    };
                    self.hold(var, given, &mut held, &mut unknown);
                }
            }
            if before
                == (
                    unknown.len(),
                    held.values().map(BTreeSet::len).sum::<usize>(),
                )
            {
                break;
            }
        }
        held.into_keys().filter(|v| !unknown.contains(v)).collect()
    }

    /// The numbers of `given` that a row of `var` may hold, `None` where the run lacks one it would
    /// need. Past the greatest the run stops, and what is taken from there is unknown.
    fn in_run(&self, var: VarId, given: BTreeSet<i64>) -> Option<BTreeSet<i64>> {
        let ints = self.var(var).ints().expect("a number column");
        let falls = action_takes(self, var);
        let known = |n: &i64| *n < 0 || ints.iter().any(|x| x == *n) || *n > ints.most() && !falls;
        given.iter().all(known).then(|| {
            (given.into_iter())
                .filter(|n| (0..=ints.most()).contains(n))
                .collect()
        })
    }

    /// Adds `given` to what `var` holds; `None` is a number nobody knows.
    fn hold(
        &self,
        var: VarId,
        given: Option<BTreeSet<i64>>,
        held: &mut HashMap<VarId, BTreeSet<i64>>,
        unknown: &mut HashSet<VarId>,
    ) {
        match given.and_then(|g| self.in_run(var, g)) {
            Some(numbers) => held.entry(var).or_default().extend(numbers),
            None => {
                unknown.insert(var);
            }
        }
    }

    /// The numbers the `.each()` step of `action` gives its number columns: a fixed one, or the
    /// row's own with the amounts of one child, of two, and so on up to every slot.
    fn given_by_each(
        &self,
        action: &Action,
        held: &HashMap<VarId, BTreeSet<i64>>,
        unknown: &HashSet<VarId>,
    ) -> Vec<(VarId, Option<BTreeSet<i64>>)> {
        let Some(each) = action.each() else {
            return Vec::new();
        };
        let of = |v: &VarId| held.get(v).filter(|_| !unknown.contains(v));
        let sets = (each.sets.iter()).filter_map(|s| match s.to {
            EachTo::Lit(n) if self.var(s.var).ints().is_some() => {
                let n = self.var(s.var).domain.number(n);
                Some((s.var, Some(n.into_iter().collect())))
            }
            _ => None,
        });
        let sums = each.sums.iter().map(|s| {
            let sign = if s.minus { -1 } else { 1 };
            let given = || {
                let (mut last, amounts) = (of(&s.var)?.clone(), of(&s.amount)?);
                let mut all = BTreeSet::new();
                for _ in 0..self.slots(each.child) {
                    let next = (last.iter())
                        .flat_map(|n| amounts.iter().map(move |a| n + sign * a))
                        .collect();
                    last = self.in_run(s.var, next)?;
                    all.extend(last.iter().copied());
                }
                Some(all)
            };
            (s.var, given())
        });
        sets.chain(sums).collect()
    }

    /// The numbers the guards of `action` leave a choice of the slot `to`: a copy or a sum of slots.
    /// `None` where a caller chooses it, or a source is `unknown`.
    fn given(
        &self,
        action: &Action,
        to: (VarId, u8),
        held: &HashMap<VarId, BTreeSet<i64>>,
        unknown: &HashSet<VarId>,
    ) -> Option<BTreeSet<i64>> {
        let is_to = |t: &Term| {
            *t == Term::Slot {
                var: to.0,
                at: At::Next(to.1),
            }
        };
        let of = |t: &Term| match t {
            Term::Slot { var, .. } if !unknown.contains(var) => held.get(var),
            _ => None,
        };
        action.guards.iter().find_map(|g| {
            if let Some(sum) = g.sum().filter(|s| is_to(&s.after)) {
                let (before, amount) = (of(&sum.before)?, of(&sum.amount)?);
                let by = |n: &i64| {
                    let n = *n;
                    let sign = if sum.minus { -1 } else { 1 };
                    amount.iter().map(move |a| n + sign * a)
                };
                return Some(before.iter().flat_map(by).collect());
            }
            match (&g.why, &g.pred) {
                (GuardWhy::Copy, Pred::Cmp(target, CmpOp::Eq, from)) if is_to(target) => {
                    of(from).cloned()
                }
                _ => None,
            }
        })
    }

    /// The first gap in the numbers of a column that its steps would count across, one by one.
    pub(super) fn gap(&self) -> Option<Short> {
        if self.ints.is_run() {
            return None;
        }
        let known = self.all_held();
        self.var_ids().find_map(|var| {
            if known.contains(&var) {
                return None;
            }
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
                    why: Gap::Count { below, above },
                })
        })
    }

    /// The `HeldAtBound` of an invariant or an after-assert that holds: its cone lacks a number that may
    /// break it. `None` where it lacks none, and for another target.
    pub fn held_at_bound(&self, target: Target) -> Option<Diag> {
        let (name, label, site, broken): (_, _, _, Vec<&Pred>) = match target {
            Target::Invariant(i) => {
                let inv = &self.invariants[i];
                (&inv.name, &inv.label, &inv.site, vec![&inv.body])
            }
            Target::AfterAssert(i) => {
                let a = &self.after[i];
                let posts = a.steps.iter().map(|s| &s.post).collect();
                (&a.name, &a.label, &a.site, posts)
            }
            Target::Entity(_) | Target::Reach(_) => return None,
        };
        if self.ints.is_run() {
            return None;
        }
        let read = broken.into_iter().map(|p| (p, false));
        let short = self.lacks(&self.target_cone(target), read)?;
        Some(Diag {
            entities: self.target_entities(target),
            diag: StateDiag::HeldAtBound {
                name: name.clone(),
                label: label.clone(),
                site: site.clone(),
                short,
            },
        })
    }

    /// `held_at_bound` of temporal property `i`.
    pub fn property_at_bound(&self, i: usize) -> Option<Diag> {
        if self.ints.is_run() {
            return None;
        }
        let p = &self.properties[i];
        let always = matches!(p.formula, Ltl::Always(_));
        let both = [false, true].into_iter().take(if always { 1 } else { 2 });
        let read = both.flat_map(|want| p.formula.preds().map(move |x| (x, want)));
        let short = self.lacks(&self.property_cone(i), read)?;
        Some(Diag {
            entities: (p.binders.iter()).map(|e| self.entity(*e).key).collect(),
            diag: StateDiag::HeldAtBound {
                name: p.name.clone(),
                label: None,
                site: p.site.clone(),
                short,
            },
        })
    }

    /// A number that a run of `cone` lacks and that may give a predicate of `read` the truth beside
    /// it, or let a step of the cone run.
    fn lacks<'a>(
        &self,
        cone: &Cone,
        read: impl Iterator<Item = (&'a Pred, bool)>,
    ) -> Option<Short> {
        let sys = self.restrict_to(&cone.vars, &cone.keep);
        let mut read = read;
        (sys.short.clone())
            .or_else(|| self.alone(cone))
            .or_else(|| read.find_map(|(p, want)| self.apart(p, want)))
            .or_else(|| {
                let guards = sys.actions.iter().flat_map(|a| &a.guards);
                let mut asks = guards.filter(|g| {
                    matches!(
                        g.why,
                        GuardWhy::Condition { .. } | GuardWhy::ArmCondition { .. }
                    )
                });
                asks.find_map(|g| sys.apart(&g.pred, true))
            })
    }

    fn column_text(&self, var: VarId) -> Option<String> {
        match &self.var(var).kind {
            VarKind::Column { entity, column, .. } => {
                Some(format!("{}.{column}", self.entity(*entity).id))
            }
            _ => None,
        }
    }

    /// A constant a column of `cone` holds without the numbers beside it.
    fn alone(&self, cone: &Cone) -> Option<Short> {
        let mut alone = (cone.vars.iter()).filter(|var| self.cut.get(var) == Some(&Cut::Beside));
        alone.find_map(|&var| {
            let number = self.past(var).next()?;
            let column = self.column_text(var)?;
            Some(Short {
                column,
                why: Gap::Alone { number },
            })
        })
    }

    /// The numbers of `var` past the range.
    fn past(&self, var: VarId) -> impl Iterator<Item = i64> + '_ {
        let numbers = self
            .var(var)
            .ints()
            .into_iter()
            .flat_map(|ints| ints.iter());
        numbers.filter(|n| *n > i64::from(self.bounds.int_max))
    }

    /// Two columns `pred` is `want` of only where they differ, with too few numbers past their
    /// constants for every order of the rows.
    fn apart(&self, pred: &Pred, want: bool) -> Option<Short> {
        match pred {
            Pred::Not(p) => self.apart(p, !want),
            Pred::And(ps) | Pred::Or(ps) => ps.iter().find_map(|p| self.apart(p, want)),
            Pred::Forall { body, .. } | Pred::Exists { body, .. } => self.apart(body, want),
            Pred::Count { body, .. } => {
                (self.apart(body, true)).or_else(|| self.apart(body, false))
            }
            Pred::Total(total) => (total.addends.iter())
                .find_map(|a| (self.apart(&a.of, true)).or_else(|| self.apart(&a.of, false))),
            Pred::Cmp(a, CmpOp::Eq, b) if want => self.worked(a, b).or_else(|| self.worked(b, a)),
            Pred::Cmp(a, CmpOp::Ne, b) if !want => self.worked(a, b).or_else(|| self.worked(b, a)),
            Pred::In(t, values) if want => values.iter().find_map(|v| self.worked(t, v)),
            Pred::Cmp(a, op, b) => {
                let strict = match op {
                    CmpOp::Lt | CmpOp::Gt | CmpOp::Ne => want,
                    CmpOp::Le | CmpOp::Ge | CmpOp::Eq => !want,
                };
                if !strict {
                    return None;
                }
                let one = |t: &Term| {
                    t.leaves().find_map(|t| match t {
                        Term::Slot { var, .. } => Some((*var, self.last_of_line(*var)?)),
                        _ => None,
                    })
                };
                let ((a, most), (b, other)) = (one(a)?, one(b)?);
                if self.every_order(a) {
                    return None;
                }
                Some(Short {
                    column: self.column_text(a)?,
                    why: Gap::Order {
                        other: self.column_text(b)?,
                        most: most.max(other),
                    },
                })
            }
            Pred::True | Pred::False | Pred::In(..) => None,
        }
    }

    /// `t` is a product or has a fixed number in it, and is asked to be the constant `n` past the
    /// range. A sum of columns alone is `n` where one of them is and the others are 0.
    fn worked(&self, t: &Term, n: &Term) -> Option<Short> {
        fn fixed(t: &Term) -> bool {
            match t {
                Term::Arith(a) => a.op == ArithOp::Mul || fixed(&a.lhs) || fixed(&a.rhs),
                Term::Int(_) => true,
                _ => false,
            }
        }
        let Term::Int(number) = n else { return None };
        if *number <= i64::from(self.bounds.int_max) || !matches!(t, Term::Arith(_)) || !fixed(t) {
            return None;
        }
        let column = t.leaves().find_map(|t| match t {
            Term::Slot { var, .. } => self.column_text(*var),
            _ => None,
        })?;
        Some(Short {
            column,
            why: Gap::Worked { number: *number },
        })
    }

    /// The greatest number of `var`, when it is past the range and the column could be greater:
    /// no `@range` ends there.
    fn last_of_line(&self, var: VarId) -> Option<i64> {
        let most = self.past(var).last()?;
        let ends = (self.actions.iter().flat_map(|a| &a.guards))
            .any(|g| g.why == GuardWhy::Range && !within(&g.pred, var, most + 1));
        (!ends).then_some(most)
    }

    fn sources(&self, var: VarId, gap: (i64, i64), from: &mut From, seen: &mut HashSet<VarId>) {
        if !seen.insert(var) {
            return;
        }
        let decl = self.var(var);
        let mut gives = |n| gives_to(from, gap, n);
        match decl.start {
            Start::Base => gives(decl.domain.number(decl.base)),
            _ => {
                (decl.ints().into_iter().flat_map(|ints| ints.iter())).for_each(|n| gives(Some(n)))
            }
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
                    Effect::Each(e) => {
                        for s in e.sums.iter().filter(|s| s.var == var) {
                            from.adds |= !s.minus;
                            from.takes |= s.minus;
                        }
                        for s in e.sets.iter().filter(|s| s.var == var) {
                            if let EachTo::Lit(n) = s.to {
                                gives_to(from, gap, decl.domain.number(n));
                            }
                        }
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

/// Whether a step takes a number from a column that has the numbers of `var`.
fn action_takes(ts: &TransitionSystem, var: VarId) -> bool {
    let ints = ts.var(var).ints();
    let shares = |v: VarId| ts.var(v).ints() == ints;
    ts.actions.iter().any(|a| {
        let offsets = a.effects.iter().any(|e| {
            matches!(e, Effect::Transition { var, offset: Some(k), .. } if *k < 0 && shares(*var))
        });
        offsets
            || (a.each().iter()).any(|e| e.sums.iter().any(|s| s.minus && shares(s.var)))
            || (a.guards.iter().filter_map(Guard::sum))
                .any(|s| s.minus && matches!(s.after, Term::Slot { var, .. } if shares(var)))
    })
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
    use super::super::diag::{Severity, StateDiag};
    use super::super::tests::{derive_src, findings_at, model_from, system_from, Derived};
    use super::super::types::Bounds;
    use super::Gap;
    use std::num::NonZeroU8;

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
holds(Enough, Shop.rating_count >= 200)
applies_to(Enough, Trust)
"#;

    fn short(src: &str) -> Option<(i64, i64)> {
        let gap = system_from(src, Bounds::STATES).gap();
        gap.map(|s| match s.why {
            Gap::Count { below, above } => (below, above),
            other => panic!("{other:?}"),
        })
    }

    #[test]
    fn a_count_stops_before_a_constant() {
        for (step, want) in [
            (
                "sets(Rate, Shop.rating_count == Shop.rating_count + 1)",
                Some((5, 199)),
            ),
            // Adding the constant itself crosses the gap, and a write lands past it.
            ("sets(Rate, Shop.rating_count == 200)", None),
            ("chooses(Rate, Shop.rating_count)", None),
            // No step counts at all: that nobody reaches 200 is the model's own.
            ("sets(Rate, Shop.rating_count == 3)", None),
        ] {
            assert_eq!(short(&format!("{SHOP}{step}\n")), want, "{step}");
        }
        // The run holds a count of 64 numbers, and no gap.
        let step = "sets(Rate, Shop.rating_count == Shop.rating_count + 1)\n";
        for (limit, want) in [("6", None), ("68", None), ("69", Some((5, 68)))] {
            let near = SHOP.replace("200", limit);
            assert_eq!(short(&format!("{near}{step}")), want, "{limit}");
        }
    }

    /// A count the run holds reaches its constant, and a wait for it ends.
    #[test]
    fn a_short_count_reaches_its_constant() {
        let src = SHOP.replace("200", "20");
        let step = "sets(Rate, Shop.rating_count == Shop.rating_count + 1)\n";
        let bad = "forbidden(Shop, status == trusted, rating_count == 20)\n";
        let derived = derive_src(&format!("{src}{step}{bad}"));
        let names = derived.diags.iter().map(|d| &d.diag);
        let names: Vec<_> = names.filter(|d| d.severity() != Severity::Info).collect();
        assert!(
            matches!(names[..], [StateDiag::ConstraintViolated { .. }]),
            "{names:?}"
        );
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
                "entity Item \"Item\" {{ id: Int @pk  left: Int @default(400) }}\nusecase Add \"a\"\nusecase Take \"t\"\ncreates(Add, Item)\nupdates(Take, Item)\nsets(Take, Item.left == Item.left {by} 1)\nforbidden(Item, left == 0)\n"
            )
        };
        assert_eq!(short(&stock("-")), Some((5, 400)));
        // From 400 up, it never was to come below.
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
            assert!(d.to_string().contains("--int-range-max 199"), "{d}");
        }
    }

    /// The names of the rules that hold at the bound, with the numbers the finding gives.
    fn held(src: &str) -> Vec<(String, Gap)> {
        held_in(&derive_src(src))
    }

    fn held_in(derived: &Derived) -> Vec<(String, Gap)> {
        let of = |d: &super::super::Diag| match &d.diag {
            StateDiag::HeldAtBound { name, short, .. } => {
                assert_eq!(d.diag.severity(), Severity::Warning);
                Some((name.clone(), short.why.clone()))
            }
            _ => None,
        };
        derived.diags.iter().filter_map(of).collect()
    }

    /// The numbers past a constant are one more than the pairs compared, so a step breaks a rule on
    /// one row that some numbers break, and one that none break holds without a warning.
    #[test]
    fn a_rule_on_columns_of_one_row_has_a_number_for_every_order() {
        let lot = |rule: &str| {
            format!(
                "entity Lot \"Lot\" {{ id: Int @pk  a: Int  b: Int  c: Int }}\nusecase Add \"add\"\ncreates(Add, Lot)\nchooses(Add, Lot.a)\nchooses(Add, Lot.b)\nchooses(Add, Lot.c)\n{rule}\n"
            )
        };
        // `Int` 0..1 beside the constants: the states are the cube of the numbers held.
        let bounds = Bounds::uniform(NonZeroU8::MIN, 1);
        let derived = |src: &String| findings_at(&model_from(src), bounds.clone());
        let broken = |d: &Derived| (d.diags.iter()).any(|d| d.diag.severity() == Severity::Error);
        for rule in [
            "forbidden(Lot, a > 500, b > a)",
            "forbidden(Lot, a > 500, b > a, c > b)",
            "forbidden(Lot, a < 500, b < a, c < b, c > 5)",
            // Broken where `a > b`.
            "required(Lot, a <= b)",
        ] {
            assert!(broken(&derived(&lot(rule))), "{rule}");
        }
        let none = derived(&lot("forbidden(Lot, a > 500, b > a, a > b)"));
        assert!(!broken(&none));
        assert_eq!(held_in(&none), []);
    }

    /// Three rows, or a column written again, can need more numbers than the pairs compared give.
    #[test]
    fn a_rule_on_an_order_of_several_steps_holds_at_the_bound() {
        let bid = "entity Lot \"Lot\" { id: Int @pk  low: Int @default(0)  top: Int @default(0) }\nusecase Add \"add\"\nusecase Bid \"bid\"\ncreates(Add, Lot)\nupdates(Bid, Lot)\nchooses(Bid, Lot.top)\nchooses(Bid, Lot.low)\nforbidden(Lot, low > 500, top > low, top < low)\n";
        let order = Gap::Order {
            other: "Lot.low".into(),
            most: 502,
        };
        assert_eq!(held(bid), [("Forbidden_Lot_0".to_string(), order)]);
    }

    /// `second > 500, top > second` needs a 501 and a 502.
    #[test]
    fn a_rule_on_two_columns_past_a_constant_holds_at_the_bound() {
        let lot = |columns: &str, rule: &str| {
            format!(
                r#"
entity Lot "Lot" {{ id: Int @pk  {columns} }}
usecase Add "add"
creates(Add, Lot)
chooses(Add, Lot.second)
chooses(Add, Lot.top)
{rule}
"#
            )
        };
        let plain = "second: Int  top: Int";
        for (columns, rule, want) in [
            (plain, "forbidden(Lot, second > 500, top > second)", None),
            // Equal numbers break this one.
            (plain, "forbidden(Lot, second > 500, top >= second)", None),
            // No number is both, whatever the run holds.
            (
                plain,
                "forbidden(Lot, second > 9, second < 3, top > second)",
                None,
            ),
            (
                plain,
                "forbidden(Lot, second > 4, second < 3, top > second)",
                None,
            ),
            // No number is past the last one either column can be.
            (
                "second: Int @range(0..501)  top: Int @range(0..501)",
                "forbidden(Lot, second > 500, top > second)",
                None,
            ),
        ] {
            let found = held(&lot(columns, rule));
            assert_eq!(found.first().map(|(_, g)| g.clone()), want, "{rule}");
        }
    }

    #[test]
    fn a_rule_on_a_sum_the_run_does_not_hold_holds_at_the_bound() {
        let order = |extra: &str, most: u32| {
            format!(
                r#"
entity Order "Order" {{ id: Int @pk  base: Int  extra: Int @range(1..350)  total: Int @default(0) }}
usecase Place "place"
usecase Price "price"
creates(Place, Order)
sets(Place, Order.base == 300)
{extra}
updates(Price, Order)
sets(Price, Order.total == Order.base + Order.extra)
forbidden(Order, total > {most})
"#
            )
        };
        let gap = Gap::Count {
            below: 301,
            above: 639,
        };
        // 300 + 350 breaks it, and no caller chooses a 350 in the run.
        let chosen = "chooses(Place, Order.extra)";
        assert_eq!(
            held(&order(chosen, 640)),
            [("Forbidden_Order_0".to_string(), gap)]
        );
        // 300 + 250 breaks it, or gives the greatest there is.
        let written = "sets(Place, Order.extra == 250)";
        assert_eq!(held(&order(written, 500)), []);
        assert_eq!(held(&order(written, 550)), []);
    }

    /// 7 times 2 is 14, and the run holds a 14 and no 7.
    #[test]
    fn a_rule_on_a_product_the_run_does_not_reach_holds_at_the_bound() {
        let item = |rule: &str| {
            format!(
                "entity Item \"I\" {{ id: Int @pk  qty: Int  price: Int @default(2)  total: Int @derived(qty * price)  both: Int @derived(qty + price) }}\nusecase Add \"a\"\ncreates(Add, Item)\nchooses(Add, Item.qty)\nforbidden(Item, {rule})\n"
            )
        };
        let found = |rule: &str| held(&item(rule)).into_iter().map(|(_, g)| g).next();
        assert_eq!(found("total == 14"), Some(Gap::Worked { number: 14 }));
        assert_eq!(found("total in (14, 16)"), Some(Gap::Worked { number: 14 }));
        // The column takes 15, and twice that is past it.
        assert_eq!(found("total > 14"), None);
        assert_eq!(found("both == 14, qty < 3"), None);
    }

    /// Many numbers on one column leave it without the neighbours of its constants, and no other.
    #[test]
    fn a_rule_without_the_numbers_beside_its_constant_holds_at_the_bound() {
        let model = |many: usize, column: &str| {
            let sets: String = (0..many)
                .map(|i| {
                    format!(
                        "usecase B{i} \"b\"\ncreates(B{i}, {})\nsets(B{i}, {column} == {})\n",
                        &column[..1],
                        2000 + 10 * i
                    )
                })
                .collect();
            format!("entity A \"A\" {{ id: Int @pk  k: Int }}\nentity B \"B\" {{ id: Int @pk  n: Int }}\nusecase Add \"a\"\ncreates(Add, A)\nsets(Add, A.k == 1)\nforbidden(A, k > 5000)\n{sets}")
        };
        assert_eq!(held(&model(2, "A.k")), []);
        let alone = Gap::Alone { number: 2000 };
        assert_eq!(
            held(&model(120, "A.k")),
            [("Forbidden_A_0".to_string(), alone)]
        );
        assert_eq!(held(&model(120, "B.n")), []);
    }
}
