//! What a use case's `sets`, `copies`, and `drives` write: the guarded effects of an action.

use std::ops::RangeInclusive;

use super::{prior_write, slots_eq, ActionDraft, Builder, CopyMiss, EffectRhs};
use crate::analysis::AppliedBody;
use crate::lifecycle::build::preds::{self, atoms::added};
use crate::lifecycle::diag::StateDiag;
use crate::lifecycle::narrow::id8;
use crate::lifecycle::types::{
    Arith, Arm, At, Choice, CmpOp, Domain, Effect, EntId, Guard, GuardWhy, ModelRef, Numbers,
    Param, ParamRole, Pred, Rhs, Site, Sum, Term, Value, VarId, VarKind, ARITH_MOST,
};
use crate::model::{
    ClockMarks, CmpOpModel, CmpRhs, ColumnEffect, ConditionKey, CrossConstraintScope, DefaultFn,
    DerivedExpr, Duration, EffectValue, EntityKey, FkId, Join, ModelColumn,
    QualifiedModelColumnRef, SetValue, TimeBase, UseCaseKey,
};

impl<'m> Builder<'m> {
    pub(super) fn sets_effects(&mut self, uc: UseCaseKey, a: &mut ActionDraft) {
        let model = self.model;
        // Unguarded lines first, so a guarded line of a column they write conflicts with them.
        let lines = model
            .column_effects
            .iter()
            .enumerate()
            .filter(|(_, ce)| ce.origin == uc);
        let (guarded, unguarded): (Vec<_>, Vec<_>) = lines.partition(|(_, ce)| ce.guard.is_some());
        for (idx, ce) in unguarded.into_iter().chain(guarded) {
            let SetValue::Value(value) = &ce.value else {
                continue;
            };
            // `time_effects` writes every line of such a column.
            if self.dated(ce) {
                continue;
            }
            let Some(&e) = self.ent_of.get(&ce.entity) else {
                continue;
            };
            let Some(p) = self.line_param(a, uc, ce.entity, &ce.by) else {
                continue;
            };
            let Some(&var) = self.col_var.get(&(e, ce.column.clone())) else {
                continue;
            };
            let site = Site::new(ModelRef::ColumnEffect(idx), &ce.site);
            let decl = &self.ts.vars[var.index()];
            let lifecycle = matches!(
                decl.kind,
                VarKind::Column {
                    lifecycle: true,
                    ..
                }
            );
            if lifecycle && a.params[usize::from(p)].role != ParamRole::New {
                self.diag(
                    vec![ce.entity],
                    StateDiag::DoubleModeledEnum {
                        column: ce.column.clone(),
                        usecase: model.use_cases[uc].id.clone(),
                        site,
                    },
                );
                continue;
            }
            let domain = decl.domain.clone();
            let rhs = self.effect_value(&domain, value, &site, ce.entity);
            if let Some(ck) = ce.guard {
                let (values, every) = match rhs {
                    EffectRhs::Value(v) => (vec![v], false),
                    EffectRhs::AnyNonNull => (self.offered(var, 1), domain.is_numeric()),
                    EffectRhs::None => continue,
                };
                self.guarded_set(a, uc, ce.entity, var, p, (values, every), (ck, site));
                continue;
            }
            match rhs {
                EffectRhs::Value(v) => self.assign(a, uc, ce.entity, var, p, Rhs::Lit(v), site),
                EffectRhs::AnyNonNull => {
                    a.effects.push(Effect::Choose {
                        var,
                        param: p,
                        numbers: domain.is_numeric().then(|| Numbers {
                            from: Value(1),
                            conds: Vec::new(),
                            site: site.clone(),
                        }),
                        values: (self.offered(var, 1).into_iter())
                            .map(|value| Choice {
                                value,
                                site: Some(site.clone()),
                                conds: Vec::new(),
                            })
                            .collect(),
                    });
                }
                EffectRhs::None => {}
            }
        }
        for (idx, pe) in model.proposition_effects.iter().enumerate() {
            if pe.origin != uc {
                continue;
            }
            let Some(&e) = self.ent_of.get(&pe.entity) else {
                continue;
            };
            let (Some(p), Some(&var)) =
                (a.param_of(e), self.prop_var.get(&(e, pe.prop.axis_key())))
            else {
                continue;
            };
            let v = if pe.truth { Value::TRUE } else { Value::FALSE };
            let site = Site::new(ModelRef::PropositionEffect(idx), &pe.site);
            self.check_driven_truth(uc, idx, &site);
            self.assign(a, uc, pe.entity, var, p, Rhs::Lit(v), site);
        }
    }

    /// `sets(UC, E.col == v).when(Cond)`: one guarded value of a choice that the step's
    /// `GuardWhy::ArmCondition` guard filters, as a guarded `chooses` value is. The lines of
    /// one column join one `Choose`, and a value two lines give is enabled by either. An
    /// unguarded `sets` of the column conflicts with it, and so does a copy (`copy_effects`).
    #[allow(clippy::too_many_arguments)]
    fn guarded_set(
        &mut self,
        a: &mut ActionDraft,
        uc: UseCaseKey,
        ek: EntityKey,
        var: VarId,
        p: u8,
        (values, every): (Vec<Value>, bool),
        (ck, site): (ConditionKey, Site),
    ) {
        let cond = (ck, self.model.conditions[ck].id.clone());
        let guarded = a.effects.iter().position(|eff| {
            matches!(eff, Effect::Choose { var: v, param: q, values, .. }
                if (*v, *q) == (var, p) && !values.is_empty() && values.iter().all(|c| !c.conds.is_empty()))
        });
        let at = match guarded {
            Some(at) => at,
            None => {
                if let Some(old) = prior_write(a, var, p) {
                    let column = self.ts.var_name(var);
                    self.diag(
                        vec![ek],
                        StateDiag::ConflictingEffects {
                            usecase: self.model.use_cases[uc].id.clone(),
                            column,
                            sites: vec![old, site],
                        },
                    );
                    return;
                }
                a.effects.push(Effect::Choose {
                    var,
                    param: p,
                    values: Vec::new(),
                    numbers: None,
                });
                a.effects.len() - 1
            }
        };
        let Effect::Choose {
            values: have,
            numbers,
            ..
        } = &mut a.effects[at]
        else {
            return;
        };
        if every {
            let numbers = numbers.get_or_insert_with(|| Numbers {
                from: Value(1),
                conds: Vec::new(),
                site: site.clone(),
            });
            if !numbers.conds.contains(&cond) {
                numbers.conds.push(cond.clone());
            }
        }
        for v in values {
            match have.iter_mut().find(|x| x.value == v) {
                Some(c) if !c.conds.contains(&cond) => c.conds.push(cond.clone()),
                Some(_) => {}
                None => have.push(Choice {
                    value: v,
                    site: Some(site.clone()),
                    conds: vec![cond.clone()],
                }),
            }
        }
    }

    /// `sets(UC, E.col == E.col + k)` (or `- k`): a `Transition` of the column whose arms are
    /// `v -> v + k` over the values whose sum the Int range holds, with `k` as its `offset`,
    /// and a guard that the sum stays in the range: `col <= int_max - k` (`GuardWhy::Room`,
    /// which reads the bound) for `k > 0`, `col >= -k` (`GuardWhy::Floor`) for `k < 0`. A step
    /// whose sum leaves the range does not run, rather than wrap or stop at the end. A row the
    /// step creates has no value to add to (`OffsetOnCreatedRow`); another write of the column
    /// in the step conflicts with it.
    pub(super) fn add_effects(&mut self, uc: UseCaseKey, a: &mut ActionDraft) {
        let model = self.model;
        for (idx, ce) in model.column_effects.iter().enumerate() {
            let SetValue::Add(k) = ce.value else {
                continue;
            };
            if ce.origin != uc {
                continue;
            }
            let Some(&e) = self.ent_of.get(&ce.entity) else {
                continue;
            };
            let line = self.line_param(a, uc, ce.entity, &ce.by);
            let (Some(p), Some(&var)) = (line, self.col_var.get(&(e, ce.column.clone()))) else {
                continue;
            };
            let site = Site::new(ModelRef::ColumnEffect(idx), &ce.site);
            let usecase = model.use_cases[uc].id.clone();
            let column = format!("{}.{}", model.entities[ce.entity].id, ce.column);
            if a.params[usize::from(p)].role == ParamRole::New {
                let diag = StateDiag::OffsetOnCreatedRow {
                    usecase,
                    column,
                    site,
                };
                self.diag(vec![ce.entity], diag);
                continue;
            }
            if let Some(old) = prior_write(a, var, p) {
                let column = self.ts.var_name(var);
                let sites = vec![old, site];
                let diag = StateDiag::ConflictingEffects {
                    usecase,
                    column,
                    sites,
                };
                self.diag(vec![ce.entity], diag);
                continue;
            }
            let decl = &self.ts.vars[var.index()];
            let arms: Vec<Arm> = (decl.sums(k))
                .map(|(from, to)| Arm {
                    from,
                    to,
                    site: site.clone(),
                    conds: Vec::new(),
                })
                .collect();
            let slot = Term::Slot {
                var,
                at: At::Param(p),
            };
            let floor = Pred::Cmp(slot.clone(), CmpOp::Ge, Term::Int(-k));
            let guards = [
                (k < 0).then_some((floor, GuardWhy::Floor)),
                decl.room(k, &slot, self.bounds.int_max)
                    .map(|p| (p, GuardWhy::Room)),
            ];
            a.effects.push(Effect::Transition {
                var,
                param: p,
                arms,
                offset: Some(k),
            });
            for (pred, why) in guards.into_iter().flatten() {
                let site = site.clone();
                a.guards.push(Guard { pred, why, site });
            }
        }
    }

    /// `sets(UC, E, column == F.source)`: the step leaves in `column` the value `F.source` holds
    /// in the row of `F` it binds, read as a condition atom on `F` reads it. The copy is a
    /// choice of the column's value that a successor guard pins to the source, so the explorer
    /// and the TLA+ printer read it as they read an arm guard. It runs after the owner
    /// bindings, so the parent a created child takes is already a param.
    ///
    /// `sets(UC, E.column == E.column - F.amount)` (or `+`) reads the row of `F` the same way:
    /// its guard (`GuardWhy::Sum`) pins the choice to the sum, and holds for no value where the
    /// sum leaves the Int range, so the step does not run there. With another column as the base
    /// (`E.column == B.base - F.amount`) the sum starts at what the row of `B` holds, read the same
    /// way, and the row may be one the step creates. On a row the step creates the column itself
    /// is its `@default`.
    ///
    /// The column read may be an arithmetic `@derived` one: its expression over the row stands in
    /// for it, and the step does not run where the number it gives is outside the Int range.
    pub(super) fn copy_effects(
        &mut self,
        uc: UseCaseKey,
        a: &mut ActionDraft,
        groups: &[Vec<EntityKey>],
    ) {
        let model = self.model;
        for (idx, ce) in model.column_effects.iter().enumerate() {
            let copies = matches!(ce.value, SetValue::Copy(_) | SetValue::AddColumn { .. });
            if ce.origin != uc || !copies {
                continue;
            }
            let Some(&e) = self.ent_of.get(&ce.entity) else {
                continue;
            };
            let line = self.line_param(a, uc, ce.entity, &ce.by);
            let (Some(p), Some(&var)) = (line, self.col_var.get(&(e, ce.column.clone()))) else {
                continue;
            };
            let site = Site::new(ModelRef::ColumnEffect(idx), &ce.site);
            let own = |c: &QualifiedModelColumnRef| c.entity == ce.entity && c.column == ce.column;
            let created = a.params[usize::from(p)].role == ParamRole::New;
            // The column itself on a created row starts at its `@default`, which an absent slot
            // holds (`Var::base`). Without one it holds nothing before the step.
            let no_start = match &ce.value {
                SetValue::AddColumn { base, amount, .. } => {
                    let columns = &model.entities[ce.entity].columns;
                    let starts =
                        (columns.iter()).any(|c| c.name == ce.column && c.default_val.is_some());
                    own(amount) || (base.as_ref().is_none_or(own) && !starts)
                }
                _ => false,
            };
            if created && no_start {
                let diag = StateDiag::OffsetOnCreatedRow {
                    usecase: model.use_cases[uc].id.clone(),
                    column: format!("{}.{}", model.entities[ce.entity].id, ce.column),
                    site,
                };
                self.diag(vec![ce.entity], diag);
                continue;
            }
            // A state model starts at the values its creations name, so a lifecycle column
            // takes no copied value, on a creation either.
            let lifecycle = matches!(
                self.ts.vars[var.index()].kind,
                VarKind::Column {
                    lifecycle: true,
                    ..
                }
            );
            if lifecycle {
                self.diag(
                    vec![ce.entity],
                    StateDiag::DoubleModeledEnum {
                        column: ce.column.clone(),
                        usecase: model.use_cases[uc].id.clone(),
                        site,
                    },
                );
                continue;
            }
            let mut read = Vec::new();
            for source in ce.value.sources() {
                let at = match self.copy_source(a, p, source.entity, &ce.by, groups) {
                    Ok(at) => at,
                    Err(miss) => {
                        self.missed_source(uc, ce, source, miss, site.clone());
                        break;
                    }
                };
                // A copy of a column with no var (a String's) is no step of the lifecycle's.
                read.extend(match self.derived(source.entity, &source.column) {
                    Some(_) => self.read_slot(source.entity, &source.column, at, &site),
                    None => self.slot(source.entity, &source.column, at),
                });
            }
            if read.len() < ce.value.sources().count() {
                continue;
            }
            let target = Term::Slot {
                var,
                at: At::Next(p),
            };
            // A calculated number of the created row that reads the column it goes to.
            if created
                && read
                    .iter()
                    .any(|(t, _)| t.leaves().any(|leaf| *leaf == target))
            {
                let diag = StateDiag::OffsetOnCreatedRow {
                    usecase: model.use_cases[uc].id.clone(),
                    column: format!("{}.{}", model.entities[ce.entity].id, ce.column),
                    site,
                };
                self.diag(vec![ce.entity], diag);
                continue;
            }
            let (copy, why) = match (&ce.value, read.as_slice()) {
                (SetValue::AddColumn { minus, .. }, [base @ .., (amount, _)]) => {
                    let own = Term::Slot {
                        var,
                        at: At::Param(p),
                    };
                    let sum = Sum {
                        before: base.first().map_or(own, |(base, _)| base.clone()),
                        amount: amount.clone(),
                        after: target,
                        minus: *minus,
                    };
                    let pred = sum.pred(sum.ints(&self.ts));
                    if let Pred::Cmp(_, _, total) = &pred {
                        if total.span(&self.ts).is_none() {
                            let of = (ce.value.sources())
                                .find(|s| self.derived(s.entity, &s.column).is_some())
                                .expect("a sum with arithmetic reads a derived column");
                            let reason = format!(
                                "the sum it goes into can pass {ARITH_MOST} at this Int range; lower `--int-range-max`"
                            );
                            self.derived_read(of.entity, &of.column, reason, &site);
                            continue;
                        }
                    }
                    (pred, GuardWhy::Sum { minus: *minus })
                }
                (_, [(source, from), ..]) => {
                    let domain = &self.ts.vars[var.index()].domain;
                    (
                        slots_eq((target, domain), (source.clone(), from)),
                        GuardWhy::Copy,
                    )
                }
                (_, []) => unreachable!("the value has a source"),
            };
            if a.guards.iter().any(|g| g.pred == copy) {
                continue;
            }
            // A delete resets every column of its row to base (D8), so a copy into a row the
            // step deletes is a second write of the slot. The step keeps base, the copy's
            // guard would then pin base to the source, and a cone without the column would
            // drop that guard and run the step where the full system cannot.
            if a.effects.contains(&Effect::Delete { param: p }) {
                let column = self.ts.var_name(var);
                self.diag(
                    vec![ce.entity],
                    StateDiag::ConflictingEffects {
                        usecase: model.use_cases[uc].id.clone(),
                        column,
                        sites: vec![site],
                    },
                );
                continue;
            }
            if let Some(old) = prior_write(a, var, p) {
                let column = self.ts.var_name(var);
                self.diag(
                    vec![ce.entity],
                    StateDiag::ConflictingEffects {
                        usecase: model.use_cases[uc].id.clone(),
                        column,
                        sites: vec![old, site],
                    },
                );
                continue;
            }
            self.choose_any(a, (p, var), &site);
            a.guards.push(Guard {
                pred: copy,
                why,
                site,
            });
        }
    }

    /// Whether the use case of `ce` sets its column to a date that a line works out
    /// (`SetValue::Time`).
    fn dated(&self, ce: &ColumnEffect) -> bool {
        self.model.column_effects.iter().any(|other| {
            matches!(other.value, SetValue::Time { .. })
                && (other.origin, other.entity) == (ce.origin, ce.entity)
                && other.column == ce.column
        })
    }

    /// `sets(UC, E.column == now + days(14))`: as a copy, a choice of the column's value that a
    /// successor guard pins to the date, the clock or a column moved by the marks of the length of
    /// time ([`SemanticModel::clock_marks`]). A date past the Int range has no value, so the step
    /// does not run there. With `.when(Cond)` on each line of the column, one
    /// `GuardWhy::ArmCondition` guard lists the lines, each with its date or its literal, as
    /// `arm_guards` does for literals alone.
    pub(super) fn time_effects(
        &mut self,
        uc: UseCaseKey,
        a: &mut ActionDraft,
        groups: &[Vec<EntityKey>],
    ) {
        let model = self.model;
        let mut done: Vec<(EntityKey, &str)> = Vec::new();
        for ce in &model.column_effects {
            let column = (ce.entity, ce.column.as_str());
            if ce.origin != uc || !self.dated(ce) || done.contains(&column) {
                continue;
            }
            done.push(column);
            let lines: Vec<(usize, &ColumnEffect)> = (model.column_effects.iter().enumerate())
                .filter(|(_, l)| {
                    (l.origin, l.entity, l.column.as_str()) == (uc, column.0, column.1)
                })
                .collect();
            self.dated_column(uc, a, groups, &lines);
        }
    }

    /// What the `lines` of `time_effects` write to their one column.
    fn dated_column(
        &mut self,
        uc: UseCaseKey,
        a: &mut ActionDraft,
        groups: &[Vec<EntityKey>],
        lines: &[(usize, &ColumnEffect)],
    ) {
        let model = self.model;
        let ce = lines[0].1;
        let site_of =
            |(idx, ce): &(usize, &ColumnEffect)| Site::new(ModelRef::ColumnEffect(*idx), &ce.site);
        let Some(&e) = self.ent_of.get(&ce.entity) else {
            return;
        };
        let line = self.line_param(a, uc, ce.entity, &ce.by);
        let (Some(p), Some(&var)) = (line, self.col_var.get(&(e, ce.column.clone()))) else {
            return;
        };
        let sites: Vec<Site> = lines.iter().map(site_of).collect();
        let alone = lines.len() == 1;
        let unguarded = lines.iter().any(|(_, l)| l.guard.is_none());
        let deleted = a.effects.contains(&Effect::Delete { param: p });
        // A line without `.when` beside another is a second write, and so is a write of a row
        // the step deletes, which resets the column (D8).
        let clash = match prior_write(a, var, p) {
            Some(old) => Some(std::iter::once(old).chain(sites.clone()).collect()),
            None => (deleted || (unguarded && !alone)).then(|| sites.clone()),
        };
        if let Some(sites) = clash {
            let diag = StateDiag::ConflictingEffects {
                usecase: model.use_cases[uc].id.clone(),
                column: self.ts.var_name(var),
                sites,
            };
            self.diag(vec![ce.entity], diag);
            return;
        }
        let mut arms = Vec::new();
        for (line, site) in lines.iter().zip(&sites) {
            let Some(pred) = self.dated_line(uc, a, groups, line.1, (p, var), site) else {
                return;
            };
            arms.push((pred, line.1.guard, site.clone()));
        }
        self.choose_any(a, (p, var), &sites[0]);
        if let [(pred, None, site)] = arms.as_slice() {
            a.guards.push(Guard {
                pred: pred.clone(),
                why: GuardWhy::Copy,
                site: site.clone(),
            });
            return;
        }
        let (Some(cond), site) = (arms[0].1, arms[0].2.clone()) else {
            unreachable!("every line has a condition here");
        };
        let mut any = Vec::new();
        for (pred, guard, site) in arms {
            let cond = guard.expect("every line has a condition here");
            let body = self.body_pred(uc, cond, &a.params, &site);
            any.push(Pred::And(vec![pred, body]));
        }
        a.guards.push(Guard {
            pred: Pred::Or(any),
            why: GuardWhy::ArmCondition { cond },
            site,
        });
    }

    /// What one line of `dated_column` leaves in the var, as a predicate of the successor; `None`
    /// after a report.
    fn dated_line(
        &mut self,
        uc: UseCaseKey,
        a: &mut ActionDraft,
        groups: &[Vec<EntityKey>],
        ce: &ColumnEffect,
        (p, var): (u8, VarId),
        site: &Site,
    ) -> Option<Pred> {
        let model = self.model;
        let next = Term::Slot {
            var,
            at: At::Next(p),
        };
        let is = |value| Pred::Cmp(next.clone(), CmpOp::Eq, value);
        let domain = self.ts.vars[var.index()].domain.clone();
        let (base, shift) = match &ce.value {
            SetValue::Time { base, shift } => (base, shift),
            SetValue::Value(value) => {
                return match self.effect_value(&domain, value, site, ce.entity) {
                    EffectRhs::Value(v) => Some(is(Term::Lit(v))),
                    EffectRhs::AnyNonNull => {
                        Some(Pred::Cmp(next, CmpOp::Ne, Term::Lit(Value::NULL)))
                    }
                    EffectRhs::None => None,
                };
            }
            // `ConflictingEffects`, or `SetsWhenOnCopy` in the analysis.
            SetValue::Copy(_) | SetValue::Add(_) | SetValue::AddColumn { .. } => return None,
        };
        let from = match base {
            // Of a column that no rule reads as a date, only that it is there.
            TimeBase::Now if !domain.is_numeric() => return Some(is(Term::Lit(Value::PRESENT))),
            TimeBase::Now => Term::Now,
            // A created row starts at the clock (`default_times`).
            TimeBase::Own
                if a.params[usize::from(p)].role == ParamRole::New
                    && (model.entities[ce.entity].columns.iter())
                        .any(|c| c.name == ce.column && c.default_fn == Some(DefaultFn::Now)) =>
            {
                Term::Now
            }
            TimeBase::Own => {
                let columns = &model.entities[ce.entity].columns;
                let starts =
                    (columns.iter()).any(|c| c.name == ce.column && c.default_val.is_some());
                if a.params[usize::from(p)].role == ParamRole::New && !starts {
                    let diag = StateDiag::OffsetOnCreatedRow {
                        usecase: model.use_cases[uc].id.clone(),
                        column: format!("{}.{}", model.entities[ce.entity].id, ce.column),
                        site: site.clone(),
                    };
                    self.diag(vec![ce.entity], diag);
                    return None;
                }
                Term::Slot {
                    var,
                    at: At::Param(p),
                }
            }
            TimeBase::Column(source) => {
                let at = match self.copy_source(a, p, source.entity, &ce.by, groups) {
                    Ok(at) => at,
                    Err(miss) => {
                        self.missed_source(uc, ce, source, miss, site.clone());
                        return None;
                    }
                };
                self.slot(source.entity, &source.column, at)?.0
            }
        };
        let Some(shift) = shift else {
            return Some(is(from));
        };
        let clock = (self.ts.clock.clone()).expect("a date that is read has marks");
        let column = (ce.entity, ce.column.as_str());
        let by = Some(model.use_cases[uc].id.clone());
        self.clock_reports(by, column, shift, *base != TimeBase::Now, &clock, site);
        let marks = clock.of_duration(shift);
        Some(is(Term::Arith(Box::new(Arith {
            column: String::new(),
            lhs: from,
            op: added(marks),
            rhs: Term::Int(marks.abs()),
        }))))
    }

    /// The reports of a `@derived` date that something reads. Its marks keep the order of the
    /// lengths for a base that is a time of the clock, and not for one that was moved before.
    pub(super) fn derived_date(&mut self, ek: EntityKey, col: &ModelColumn) {
        let Some(DerivedExpr::Moved(date)) = &col.derived_expr else {
            return;
        };
        if !self.named.any.contains(&(ek, col.name.clone())) {
            return;
        }
        let model = self.model;
        let base = (model.entities[ek].columns.iter()).find(|c| c.name == date.column);
        let moved = base.is_some_and(|c| c.derived_expr.is_some())
            || model.column_effects.iter().any(|ce| {
                (ce.entity, &ce.column) == (ek, &date.column)
                    && !matches!(
                        ce.value,
                        SetValue::Value(_)
                            | SetValue::Time {
                                base: TimeBase::Now,
                                shift: None
                            }
                    )
            });
        let clock = (self.ts.clock.clone()).expect("a date that is read has marks");
        let site = Site::bare(ModelRef::Column {
            entity: ek,
            column: col.name.clone(),
        });
        self.clock_reports(None, (ek, &col.name), &date.shift, moved, &clock, &site);
    }

    /// `ClockTooShort` at a line with the longest length of time, and `MovedDateOrderOnly` at one
    /// that moves another date than the clock's by marks that keep only the order. `by` is the use
    /// case that moves it, and `None` for a `@derived` column.
    fn clock_reports(
        &mut self,
        by: Option<String>,
        (entity, column): (EntityKey, &str),
        shift: &Duration,
        moved: bool,
        clock: &ClockMarks,
        site: &Site,
    ) {
        let marks = clock.of_duration(shift).abs();
        let max = self.bounds.int_max;
        if marks == clock.longest() && marks >= i64::from(max) {
            let diag = StateDiag::ClockTooShort {
                length: shift.text(),
                marks,
                max,
                site: site.clone(),
            };
            self.diag(vec![entity], diag);
        }
        if clock.exact().is_none() && moved {
            let diag = StateDiag::MovedDateOrderOnly {
                usecase: by,
                column: format!("{}.{column}", self.model.entities[entity].id),
                marks: clock.text(),
                site: site.clone(),
            };
            self.diag(vec![entity], diag);
        }
    }

    /// The values from index `from` up that a choice of any value of `var` offers.
    pub(super) fn offered(&self, var: VarId, from: u8) -> Vec<Value> {
        let offered = self.ts.vars[var.index()].offered(&self.ts);
        offered.filter(|v| v.0 >= from).collect()
    }

    /// Lets the step leave any value in the column, for a successor guard to pin.
    fn choose_any(&self, a: &mut ActionDraft, (p, var): (u8, VarId), site: &Site) {
        let domain = &self.ts.vars[var.index()].domain;
        a.effects.push(Effect::Choose {
            var,
            param: p,
            numbers: domain.is_numeric().then(|| Numbers {
                from: Value(0),
                conds: Vec::new(),
                site: site.clone(),
            }),
            values: (self.offered(var, 0).into_iter())
                .map(|value| Choice {
                    value,
                    site: Some(site.clone()),
                    conds: Vec::new(),
                })
                .collect(),
        });
    }

    /// `@default(now())` on a column that a rule reads as a date: a created row starts at the
    /// clock, where no line gives it another value.
    pub(super) fn default_times(&mut self, a: &mut ActionDraft) {
        let model = self.model;
        for p in 0..a.params.len() {
            let Param { entity, role, .. } = a.params[p];
            if role != ParamRole::New {
                continue;
            }
            let p = id8(p);
            let key = self.ts.entities[entity.index()].key;
            for col in &model.entities[key].columns {
                let Some(&var) = self.col_var.get(&(entity, col.name.clone())) else {
                    continue;
                };
                let numeric = self.ts.vars[var.index()].domain.is_numeric();
                if col.default_fn != Some(DefaultFn::Now) || !numeric || a.writes(var, p) {
                    continue;
                }
                let site = self.ts.vars[var.index()].site.clone();
                self.choose_any(a, (p, var), &site);
                let next = Term::Slot {
                    var,
                    at: At::Next(p),
                };
                a.guards.push(Guard {
                    pred: Pred::Cmp(next, CmpOp::Eq, Term::Now),
                    why: GuardWhy::Copy,
                    site,
                });
            }
        }
    }

    /// Reports that `ce` reads `source`, of which the step binds no row.
    fn missed_source(
        &mut self,
        uc: UseCaseKey,
        ce: &ColumnEffect,
        source: &QualifiedModelColumnRef,
        miss: CopyMiss,
        site: Site,
    ) {
        let model = self.model;
        let entity = &model.entities[ce.entity].id;
        let usecase = &model.use_cases[uc].id;
        let diag = match miss {
            CopyMiss::Ambiguous(candidates) => {
                let statement = format!(
                    "sets({usecase}, {entity}.{} == {})",
                    ce.column,
                    ce.value.text(model, ce.entity, &ce.column)
                );
                let (a, b) = (ce.entity, source.entity);
                preds::ambiguous_owner_link(model, &statement, a, b, &candidates, &site)
            }
            CopyMiss::Unbound(reason) => StateDiag::UnboundCopySource {
                usecase: usecase.clone(),
                column: format!("{entity}.{}", ce.column),
                source: format!("{}.{}", model.entities[source.entity].id, source.column),
                reason,
                site,
            },
        };
        self.diag(vec![ce.entity], diag);
    }

    /// The step leaves each column with a `@range` that it writes inside it (`GuardWhy::Range`,
    /// on the successor), so a sum, a copy or a chosen number outside it runs no step. A literal
    /// outside is an error of its line. `StartOutsideRange` for a column of a created row that
    /// nothing writes, where the 0 it would start at is outside.
    pub(super) fn range_guards(&mut self, uc: UseCaseKey, a: &mut ActionDraft) {
        let model = self.model;
        for p in 0..a.params.len() {
            let Param { entity, role, .. } = a.params[p];
            let p = id8(p);
            if a.effects.contains(&Effect::Delete { param: p }) {
                continue;
            }
            let key = self.ts.entities[entity.index()].key;
            for col in &model.entities[key].columns {
                let of = (entity, col.name.clone());
                let (Some(&(min, max)), Some(&var)) = (self.ranges.get(&of), self.col_var.get(&of))
                else {
                    continue;
                };
                let site = self.ts.vars[var.index()].site.clone();
                if !a.writes(var, p) {
                    // A number the database gives starts at the lowest of the range, as the column does.
                    let given = col.default_val.is_some() || col.generated.is_some();
                    let unset = !given && !col.is_nullable && !col.is_version;
                    if role == ParamRole::New && min > 0 && unset {
                        let diag = StateDiag::StartOutsideRange {
                            usecase: model.use_cases[uc].id.clone(),
                            column: format!("{}.{}", model.entities[key].id, col.name),
                            range: (col.range.as_ref())
                                .map(ToString::to_string)
                                .unwrap_or_default(),
                            site,
                        };
                        self.diag(vec![key], diag);
                    }
                    continue;
                }
                let slot = Term::Slot {
                    var,
                    at: At::Next(p),
                };
                let bound = |op, n| Pred::Cmp(slot.clone(), op, Term::Int(n));
                let bounds: Vec<Pred> = (min > 0)
                    .then(|| bound(CmpOp::Ge, min))
                    .into_iter()
                    .chain(max.map(|max| bound(CmpOp::Le, max)))
                    .collect();
                let literal = |eff: &Effect| matches!(eff, Effect::Assign { var: v, param, .. } if (*v, *param) == (var, p));
                if bounds.is_empty() || a.effects.iter().any(literal) {
                    continue;
                }
                let within = Pred::And(bounds);
                let pred = if self.ts.vars[var.index()].domain.has_null() {
                    let null = Pred::Cmp(slot.clone(), CmpOp::Eq, Term::Lit(Value::NULL));
                    Pred::Or(vec![null, within])
                } else {
                    within
                };
                a.guards.push(Guard {
                    pred,
                    why: GuardWhy::Range,
                    site,
                });
            }
        }
    }

    /// The row of `source` a copy into param `p` reads, by the rule a condition atom follows:
    /// a param of the action (on the pre-state, or in the successor when the action creates
    /// it), else the parent `p` belongs to through the key [`SemanticModel::join_key`] picks
    /// (with the copy's `.by`), which joins the action as a `Parent` param that `p`'s owner
    /// names. Any other row is not bound to the step.
    fn copy_source(
        &mut self,
        a: &mut ActionDraft,
        p: u8,
        source: EntityKey,
        by: &[String],
        groups: &[Vec<EntityKey>],
    ) -> Result<At, CopyMiss> {
        let model = self.model;
        let Some(&s) = self.ent_of.get(&source) else {
            return Err(CopyMiss::Unbound(
                "it is published and has no state".to_string(),
            ));
        };
        if let Some(q) = self.read_param(&a.params, s, by) {
            return Ok(match a.params[usize::from(q)].role {
                ParamRole::New => At::Next(q),
                ParamRole::Existing
                | ParamRole::Parent { .. }
                | ParamRole::Earlier { .. }
                | ParamRole::Triggered => At::Param(q),
            });
        }
        let target = a.params[usize::from(p)].entity;
        let target_id = &self.ts.entities[target.index()].id;
        let source_id = &model.entities[source].id;
        let target_ek = self.ts.entities[target.index()].key;
        let key = match model.join_key(target_ek, source, by) {
            Join::Ambiguous(candidates) => return Err(CopyMiss::Ambiguous(candidates)),
            Join::Key(fk) => Some(fk),
            Join::Unrelated => None,
        };
        let owner = key
            .filter(|fk| model.foreign_key(*fk).child == target_ek)
            .and_then(|fk| Some((fk, self.owner_var(fk)?)));
        if let Some((fk, var)) = owner {
            if a.params[usize::from(p)].role == ParamRole::New {
                return Err(CopyMiss::Unbound(format!(
                    "the {target_id} it creates is not linked to a {source_id}: the relate is optional and the use case does not write {source_id}"
                )));
            }
            let q = a.param(s, ParamRole::Parent { key: fk });
            let site = self.ts.vars[var.index()].site.clone();
            a.guards.push(Guard {
                pred: Pred::Cmp(
                    Term::Slot {
                        var,
                        at: At::Param(p),
                    },
                    CmpOp::Eq,
                    Term::Index(At::Param(q)),
                ),
                why: GuardWhy::Owner,
                site,
            });
            return Ok(At::Param(q));
        }
        let child = key.is_some();
        let later = groups.iter().flatten().any(|ek| *ek == source);
        Err(CopyMiss::Unbound(if later {
            format!("the use case writes {source_id} in a later transaction group, a step of its own; order the use case's invokes so {source_id} is written first, or relate {target_id} to {source_id} so one step writes both")
        } else if child {
            format!("several {source_id} rows may belong to one {target_id}; copy from the row the {target_id} belongs to, or from one the use case writes")
        } else {
            format!("the use case does not write {source_id}, and no relate makes it the parent of {target_id}")
        }))
    }

    /// The owner var of key `fk`, if both its entities have state.
    pub(super) fn owner_var(&self, fk: FkId) -> Option<VarId> {
        self.owners.iter().map(|(var, ..)| *var).find(|var| {
            matches!(self.ts.vars[var.index()].kind, VarKind::Owner { fk: id, .. } if id == fk)
        })
    }

    /// The param a statement with selector `by` reads for a row of entity `e`: the row of `e`
    /// the action writes or an earlier step of its run wrote, else the `Parent` param of the
    /// key the statement's join follows ([`SemanticModel::join_key`] from that key's child).
    /// One `Parent` param of `e` whose join no `.by` names is the row the action reads.
    /// Otherwise, for a key with no `Parent` param or for several such params and no `.by`
    /// naming one, `None`: the statement joins its own row of `e`.
    pub(super) fn read_param(&self, params: &[Param], e: EntId, by: &[String]) -> Option<u8> {
        if let Some(p) = params.iter().position(|p| p.entity == e && p.role.is_row()) {
            return Some(id8(p));
        }
        let model = self.model;
        let ek = self.ts.entities[e.index()].key;
        let parents: Vec<(u8, FkId)> = params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p.role {
                ParamRole::Parent { key } if p.entity == e => Some((id8(i), key)),
                _ => None,
            })
            .collect();
        let join = |fk: FkId| model.join_key(model.foreign_key(fk).child, ek, by);
        let named: Vec<u8> = parents
            .iter()
            .filter(|&&(_, fk)| join(fk) == Join::Key(fk))
            .map(|&(p, _)| p)
            .collect();
        match (parents.as_slice(), named.as_slice()) {
            (_, [p]) => Some(*p),
            ([(p, fk)], []) if matches!(join(*fk), Join::Ambiguous(_)) => Some(*p),
            _ => None,
        }
    }

    /// Whether a `holds` body the action carries reads `parent` through key `fk` from a
    /// `child` the action creates, so the creation links to the row the guard reads: the body
    /// compares the parent and its join follows `fk`, or its `.along(..)` takes a hop through
    /// `fk`.
    pub(super) fn guard_reads_parent(&self, bodies: &[AppliedBody<'m>], fk: FkId) -> bool {
        let model = self.model;
        let key = model.foreign_key(fk);
        bodies.iter().any(|b| {
            let along = match &b.body.along {
                CrossConstraintScope::RelationPath { links, .. } => links.contains(&Some(fk)),
                CrossConstraintScope::GlobalProduct => false,
            };
            let compared = b
                .body
                .conds
                .iter()
                .flat_map(preds::cond_entities)
                .any(|ek| ek == key.parent)
                && model.join_key(key.child, key.parent, &b.body.by) == Join::Key(fk);
            along || compared
        })
    }

    /// A use case that drives a comparison and also sets every Int operand of it to a literal
    /// must drive the truth those literals give. Otherwise the model contradicts itself.
    fn check_driven_truth(&mut self, uc: UseCaseKey, idx: usize, site: &Site) {
        let model = self.model;
        let pe = &model.proposition_effects[idx];
        let literal = |column: &str| {
            model.column_effects.iter().enumerate().find_map(|(i, ce)| {
                match (ce.origin == uc && ce.entity == pe.entity && ce.column == column)
                    .then(|| ce.value.literal())
                    .flatten()
                {
                    Some(EffectValue::Int(n)) => Some((*n, i)),
                    _ => None,
                }
            })
        };
        let Some((lhs, lhs_at)) = literal(&pe.prop.lhs_column) else {
            return;
        };
        let (rhs, rhs_at) = match &pe.prop.rhs {
            CmpRhs::IntLit(n) => (*n, None),
            CmpRhs::Column(c) => match literal(c) {
                Some((n, i)) => (n, Some(i)),
                None => return,
            },
            CmpRhs::Now | CmpRhs::Value(_) | CmpRhs::Values(_) => return,
        };
        let holds = match pe.prop.op {
            CmpOpModel::Lt => lhs < rhs,
            CmpOpModel::Gt => lhs > rhs,
            CmpOpModel::Le => lhs <= rhs,
            CmpOpModel::Ge => lhs >= rhs,
            CmpOpModel::Eq => lhs == rhs,
            CmpOpModel::Ne => lhs != rhs,
            // A driven comparison is never a set: `drives` rejects `in`.
            CmpOpModel::In | CmpOpModel::NotIn => return,
        };
        if holds == pe.truth {
            return;
        }
        let mut sites = vec![site.clone()];
        for i in std::iter::once(lhs_at).chain(rhs_at) {
            sites.push(Site::new(
                ModelRef::ColumnEffect(i),
                &model.column_effects[i].site,
            ));
        }
        self.diag(
            vec![pe.entity],
            StateDiag::ContradictoryDrivenComparison {
                usecase: model.use_cases[uc].id.clone(),
                proposition: pe.prop.display(),
                driven: pe.truth,
                sites,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn assign(
        &mut self,
        a: &mut ActionDraft,
        uc: UseCaseKey,
        ek: EntityKey,
        var: VarId,
        param: u8,
        rhs: Rhs,
        site: Site,
    ) {
        let existing = a.effects.iter_mut().find_map(|eff| match eff {
            Effect::Assign {
                var: v,
                param: q,
                rhs,
                site,
            } if *v == var && *q == param => Some((rhs, site)),
            _ => None,
        });
        if let Some((old_rhs, old_site)) = existing {
            if *old_rhs != rhs {
                let sites = vec![old_site.clone(), site.clone()];
                *old_rhs = rhs;
                *old_site = site;
                let column = self.ts.var_name(var);
                self.diag(
                    vec![ek],
                    StateDiag::ConflictingEffects {
                        usecase: self.model.use_cases[uc].id.clone(),
                        column,
                        sites,
                    },
                );
            }
            return;
        }
        a.effects.push(Effect::Assign {
            var,
            param,
            rhs,
            site,
        });
    }

    fn effect_value(
        &mut self,
        domain: &Domain,
        value: &EffectValue,
        site: &Site,
        ek: EntityKey,
    ) -> EffectRhs {
        match (domain, value) {
            (Domain::Enum(_) | Domain::NullableEnum(_), EffectValue::EnumVariant(s)) => {
                domain.of_name(s).map_or(EffectRhs::None, EffectRhs::Value)
            }
            (Domain::Bool | Domain::NullableBool, EffectValue::Bool(b)) => {
                EffectRhs::Value(domain.of_bool(*b))
            }
            (Domain::NullableEnum(_) | Domain::NullableBool, EffectValue::Null) => {
                EffectRhs::Value(Value::NULL)
            }
            (Domain::NullableEnum(_) | Domain::NullableBool, EffectValue::Present) => {
                EffectRhs::AnyNonNull
            }
            (Domain::Nullable, EffectValue::Null) => EffectRhs::Value(Value::NULL),
            (Domain::Nullable, EffectValue::Present | EffectValue::Int(_)) => {
                EffectRhs::Value(Value::PRESENT)
            }
            (Domain::Int(_) | Domain::NullableInt(_), EffectValue::Int(n)) => {
                match domain.of_number(*n) {
                    Some(v) => EffectRhs::Value(v),
                    None => {
                        self.out_of_bounds(*n, site, ek);
                        EffectRhs::None
                    }
                }
            }
            (Domain::NullableInt(_), EffectValue::Null) => EffectRhs::Value(Value::NULL),
            (Domain::NullableInt(_), EffectValue::Present) => EffectRhs::AnyNonNull,
            _ => EffectRhs::None,
        }
    }

    pub(super) fn out_of_bounds(&mut self, value: i64, site: &Site, ek: EntityKey) {
        self.past(value, 0..=i64::from(self.bounds.int_max), site, ek);
    }

    /// `IntLiteralOutOfBounds` for a literal outside `domain`.
    pub(super) fn past(
        &mut self,
        value: i64,
        domain: RangeInclusive<i64>,
        site: &Site,
        ek: EntityKey,
    ) {
        self.diag(
            vec![ek],
            StateDiag::IntLiteralOutOfBounds {
                value,
                min: *domain.start(),
                max: *domain.end(),
                site: site.clone(),
            },
        );
    }
}
