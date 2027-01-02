//! The generated functions' conditions and source states read on a state of the transition
//! system: which function of an action a move takes, and whether a function allows a run.
//! `tests/codegen_equivalence.rs` checks these against every move BFS makes; the traces read
//! them to pick each move's function and the calls the model refuses.

use std::cell::RefCell;
use std::collections::BTreeMap;

use rdra_ish_core::lifecycle::{Domain, StateSlice, TransitionSystem, Value, VarId, VarKind};
use rdra_ish_core::model::{ArithOperand, DerivedExpr};
use rdra_ish_core::SemanticModel;
use rdra_ish_syntax::ast::ArithOp;

use crate::codegen::ir::{
    Addend, Against, Amount, ArgCheck, Assigned, ChangedRows, CmpOp, CondGuard, DateLine,
    DateLocal, EachDecl, Expr, Field, FieldType, FnDecl, Local, Operand, OutKind, Scalar, Tally,
    TimeOperand,
};

/// The var of `entity.column` in `ts`.
pub fn column_var(ts: &TransitionSystem, entity: &str, column: &str) -> Option<VarId> {
    ts.var_ids().find(|v| match &ts.var(*v).kind {
        VarKind::Column {
            entity: e,
            column: c,
            ..
        } => ts.entity(*e).id == entity && c == column,
        _ => false,
    })
}

/// The mark `state`'s clock is at; `None` when the system has no clock.
pub fn now(ts: &TransitionSystem, state: &StateSlice) -> Option<i64> {
    let var = (ts.var_ids()).find(|v| matches!(ts.var(*v).kind, VarKind::Now))?;
    Some(i64::from(state.get(ts, var, 0).0))
}

/// The name of an enum var's value.
pub fn enum_name(ts: &TransitionSystem, var: VarId, value: Value) -> Option<String> {
    ts.var(var).domain.name(value).map(str::to_string)
}

/// The value a call gives an input, as the conditions read it: a time is its mark of the
/// model's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Given {
    Null,
    Number(i64),
    Bool(bool),
    /// An enum's value, or a value of another type no condition reads but for null.
    Text(String),
}

/// The value of a row's column, by the row's slot; `None` when the system does not track it.
pub struct Rows<'a> {
    ts: &'a TransitionSystem,
    model: &'a SemanticModel,
    state: &'a StateSlice,
    /// `(entity id, slot)` per row of the function.
    rows: Vec<(String, usize)>,
    /// The entity of each row a quantifier binds, numbered after `rows`.
    elems: Vec<String>,
    /// The slot each quantifier's row is at while its body is evaluated.
    env: RefCell<Vec<usize>>,
    /// The value of each input of the function the call is known to give ([`Rows::give`]).
    inputs: BTreeMap<usize, Given>,
    /// The numbers the function calculates.
    locals: Vec<Local>,
    dates: Vec<DateLocal>,
    /// What the function does to every matching row of a list.
    each: Option<EachDecl>,
    /// The version of each row whose version the caller gives, which the state may not hold.
    versions: BTreeMap<usize, i64>,
}

/// `left op right`, as the lifecycle calculates it.
pub(super) fn calculate(op: ArithOp, left: i64, right: i64) -> i64 {
    match op {
        ArithOp::Add => left.saturating_add(right),
        ArithOp::Sub => left.saturating_sub(right),
        ArithOp::Mul => left.saturating_mul(right),
    }
}

impl<'a> Rows<'a> {
    pub fn new(
        ts: &'a TransitionSystem,
        model: &'a SemanticModel,
        state: &'a StateSlice,
        rows: Vec<(String, usize)>,
        elems: Vec<String>,
    ) -> Rows<'a> {
        let n = elems.len();
        Rows {
            ts,
            model,
            state,
            rows,
            elems,
            env: RefCell::new(vec![0; n]),
            inputs: BTreeMap::new(),
            locals: Vec::new(),
            dates: Vec::new(),
            each: None,
            versions: BTreeMap::new(),
        }
    }

    /// Has row `row` hold `version`, and the call give it as input `i`: the one it last saw.
    pub fn see(&mut self, row: usize, i: usize, version: i64) {
        self.versions.insert(row, version);
        self.give(i, Some(Given::Number(version)));
    }

    /// Has the conditions read the numbers `locals` calculate.
    pub fn calculating(mut self, locals: &[Local]) -> Self {
        self.locals = locals.to_vec();
        self
    }

    /// Has them read the dates `dates` compute.
    pub fn dating(mut self, dates: &[DateLocal]) -> Self {
        self.dates = dates.to_vec();
        self
    }

    /// Has them read what the matching rows of a list come to.
    pub fn changing(mut self, each: &Option<EachDecl>) -> Self {
        self.each.clone_from(each);
        self
    }

    /// The slots of the present rows that `body` holds for, as the row `elem`; `None` where the
    /// state does not tell.
    fn slots(&self, elem: usize, body: &Expr) -> Option<Vec<usize>> {
        let k = elem - self.rows.len();
        let e = (self.ts.entity_ids()).find(|e| self.ts.entity(*e).id == self.elems[k])?;
        let present = (0..self.ts.slots(e)).filter(|s| self.state.is_present(self.ts, e, *s));
        let held = self.over(elem, body)?;
        Some(
            (present.zip(held))
                .filter(|(_, v)| *v)
                .map(|(s, _)| s)
                .collect(),
        )
    }

    /// The slots of the rows of `list` that the function changes.
    pub fn changed(&self, list: &ChangedRows) -> Option<Vec<usize>> {
        let each = self.each.as_ref()?;
        let named = each.named.iter().find(|n| n.rows.elem == list.elem);
        match named {
            None => self.slots(each.rows.elem, &each.matches),
            Some(n) => self.slots(n.rows.elem, &self.named(each, &n.key)),
        }
    }

    /// That some matching row names the row `key` reads.
    fn named(&self, each: &EachDecl, key: &Expr) -> Expr {
        Expr::Exists {
            input: each.rows.input,
            elem: each.rows.elem,
            body: Box::new(Expr::And(vec![each.matches.clone(), key.clone()])),
        }
    }

    /// What the rows of `t` come to.
    fn tally(&self, t: &Tally) -> Option<i64> {
        let mut sum = 0_i64;
        for slot in self.slots(t.elem, &t.of)? {
            let worth = match &t.amount {
                None => 1,
                Some(f) => {
                    self.env.borrow_mut()[t.elem - self.rows.len()] = slot;
                    self.held(t.elem, &f.wire)??
                }
            };
            sum = sum.saturating_add(worth);
        }
        Some(sum)
    }

    /// The sum `name` of a number of each matching row, or of those that name the row at hand.
    fn total(&self, name: &str) -> Option<i64> {
        let each = self.each.as_ref()?;
        let (total, body) = match each.totals.iter().find(|t| t.name == name) {
            Some(t) => (t, each.matches.clone()),
            None => each.named.iter().find_map(|n| {
                let t = n.totals.iter().find(|t| t.name == name)?;
                Some((t, Expr::And(vec![each.matches.clone(), n.key.clone()])))
            })?,
        };
        let k = each.rows.elem - self.rows.len();
        let mut sum = 0_i64;
        for slot in self.slots(each.rows.elem, &body)? {
            self.env.borrow_mut()[k] = slot;
            sum = sum.saturating_add(self.held(each.rows.elem, &total.amount.wire)??);
        }
        Some(sum)
    }

    /// The number each sum over the matching rows leaves a column at, with the column as
    /// `Entity.column`; none where the state does not tell.
    pub fn summed(&self, f: &FnDecl) -> Vec<(String, i64)> {
        let Some(each) = &self.each else {
            return Vec::new();
        };
        let sums = |entity: &str, fields: &[(Field, Assigned)]| -> Vec<(String, i64)> {
            (fields.iter())
                .filter_map(|(target, assigned)| {
                    let Assigned::SumOf {
                        base,
                        amount,
                        minus,
                    } = assigned
                    else {
                        return None;
                    };
                    let op = if *minus { ArithOp::Sub } else { ArithOp::Add };
                    let (left, right) = (self.side(base)?, self.side(amount)?);
                    Some((
                        format!("{entity}.{}", target.wire),
                        calculate(op, left, right),
                    ))
                })
                .collect()
        };
        let mut found = Vec::new();
        for o in &f.outputs {
            if let OutKind::Row { fields, .. } = &o.kind {
                let row = f.rows.iter().find(|r| r.param == Some(o.param));
                found.extend(row.iter().flat_map(|r| sums(&r.entity, fields)));
            }
        }
        for n in &each.named {
            for slot in self.changed(&n.rows).unwrap_or_default() {
                self.env.borrow_mut()[n.rows.elem - self.rows.len()] = slot;
                found.extend(sums(&f.row(n.rows.elem).entity, &n.rows.writes));
            }
        }
        found
    }

    /// The conditions of `f` that do not hold on these rows.
    pub fn failed<'f>(&self, f: &'f FnDecl) -> Vec<&'f CondGuard> {
        let own = (f.conditions.iter()).filter(|c| self.eval(&c.expr) == Some(false));
        let of_named = f.each.iter().flat_map(|each| {
            each.named.iter().flat_map(move |n| {
                let named = self.named(each, &n.key);
                n.conditions.iter().filter(move |c| {
                    // Some row that a matching one names fails it.
                    let fails = Expr::And(vec![named.clone(), c.expr.fails()]);
                    self.over(n.rows.elem, &fails)
                        .is_some_and(|rows| rows.contains(&true))
                })
            })
        });
        own.chain(of_named).collect()
    }

    /// The line of `d` that gives the date, and the mark of the clock it moves: `None` in it for
    /// null. `None` when the state does not tell.
    pub fn date<'d>(&self, d: &'d DateLocal) -> Option<(&'d DateLine, Option<i64>)> {
        for line in &d.lines {
            if line
                .when
                .as_ref()
                .is_none_or(|e| self.eval(e) == Some(true))
            {
                let base = line.base.as_ref().map(|o| self.number(o));
                return Some((line, base.unwrap_or(Some(None))?));
            }
            if (line.when.as_ref()).is_some_and(|e| self.eval(e).is_none()) {
                return None;
            }
        }
        None
    }

    /// Has the conditions read `value` for input `i`; for no value, as one they do not know.
    pub fn give(&mut self, i: usize, value: Option<Given>) {
        match value {
            Some(value) => self.inputs.insert(i, value),
            None => self.inputs.remove(&i),
        };
    }

    /// The number the call gives input `i`, and `None` in it for null; `None` when it is not
    /// known.
    fn given_number(&self, i: usize) -> Option<Option<i64>> {
        match self.inputs.get(&i)? {
            Given::Null => Some(None),
            Given::Number(n) => Some(Some(*n)),
            Given::Bool(_) | Given::Text(_) => None,
        }
    }

    fn at(&self, row: usize) -> (String, usize) {
        match self.rows.get(row) {
            Some(r) => r.clone(),
            None => {
                let k = row - self.rows.len();
                (self.elems[k].clone(), self.env.borrow()[k])
            }
        }
    }

    /// The var and value of row `row`'s `column`; `None` when the system does not track it.
    pub fn get(&self, row: usize, column: &str) -> Option<(VarId, Value)> {
        let (entity, slot) = self.at(row);
        let var = column_var(self.ts, &entity, column)?;
        Some((var, self.state.get(self.ts, var, slot)))
    }

    /// `body` on every present row of the entity a quantifier's row `elem` ranges over, as
    /// the condition reads it; `None` when the body reads a column the system does not track.
    fn over(&self, elem: usize, body: &Expr) -> Option<Vec<bool>> {
        let k = elem - self.rows.len();
        let entity = self.elems[k].clone();
        let e = self
            .ts
            .entity_ids()
            .find(|e| self.ts.entity(*e).id == entity)?;
        let mut out = Vec::new();
        for slot in 0..self.ts.slots(e) {
            if !self.state.is_present(self.ts, e, slot) {
                continue;
            }
            self.env.borrow_mut()[k] = slot;
            out.push(self.eval(body)?);
        }
        Some(out)
    }

    /// `None` when the expression reads a column the system does not track, or an input whose
    /// value is not known: the pre-state does not hold it.
    pub fn eval(&self, e: &Expr) -> Option<bool> {
        Some(match e {
            Expr::True => true,
            Expr::False => false,
            Expr::Not(inner) => !self.eval(inner)?,
            Expr::And(items) => {
                let mut all = true;
                for i in items {
                    all &= self.eval(i)?;
                }
                all
            }
            Expr::Or(items) => {
                let mut any = false;
                for i in items {
                    any |= self.eval(i)?;
                }
                any
            }
            Expr::InputIsNull { input } => *self.inputs.get(input)? == Given::Null,
            Expr::LocalIsNull { name } => self.local(name)?.is_none(),
            Expr::InputEnumEq { input, value, .. } => {
                *self.inputs.get(input)? == Given::Text(value.wire.clone())
            }
            Expr::InputBoolEq { input, value, .. } => {
                *self.inputs.get(input)? == Given::Bool(*value)
            }
            Expr::ValueCeiling { value, ceiling } => self
                .number(value)?
                .is_none_or(|n| (0..=ceiling.value()).contains(&n)),
            Expr::IsNull { row, field } => match self.get(*row, &field.wire) {
                Some((_, v)) => v == Value::NULL,
                None => self.held(*row, &field.wire)?.is_none(),
            },
            Expr::EnumEq { row, field, value } => {
                let (var, v) = self.get(*row, &field.wire)?;
                // Null satisfies no comparison (#359); a plain Enum holds no null, and its first
                // value shares the encoding.
                match self.ts.var(var).domain {
                    Domain::NullableEnum(_) if v == Value::NULL => false,
                    _ => enum_name(self.ts, var, v)? == value.wire,
                }
            }
            Expr::BoolEq { row, field, value } => {
                let (var, v) = self.get(*row, &field.wire)?;
                self.ts.var(var).domain.truth(v) == Some(*value)
            }
            Expr::KeyEq {
                child,
                child_field,
                parent,
                ..
            } => {
                let (owner, cslot) = self.owner(*child, &child_field.wire)?;
                let (_, pslot) = self.at(*parent);
                self.ts
                    .var(owner)
                    .domain
                    .slot(self.state.get(self.ts, owner, cslot))
                    == Some(u8::try_from(pslot).ok()?)
            }
            Expr::Exists { elem, body, .. } => self.over(*elem, body)?.iter().any(|v| *v),
            Expr::Forall { elem, body, .. } => self.over(*elem, body)?.iter().all(|v| *v),
            Expr::Count {
                elem, body, op, n, ..
            } => {
                let count = self.over(*elem, body)?.iter().filter(|v| **v).count();
                op.holds(i64::try_from(count).ok()?, i64::from(*n))
            }
            Expr::Total(t) => {
                let right = match &t.right {
                    Against::Rows(other) => self.tally(other)?,
                    Against::Value(v) => self.number(v)??,
                };
                t.op.holds(self.tally(&t.left)?, right)
            }
            Expr::IntCmp {
                row,
                field,
                op,
                value,
            } => match self.held(*row, &field.wire)? {
                Some(n) => op.holds(n, *value),
                None => *op == CmpOp::Ne,
            },
            Expr::TimeCmp { left, op, .. } => {
                let time = match left {
                    TimeOperand::Field { row, field } => self.held(*row, &field.wire)?,
                    TimeOperand::Input { input, .. } => self.given_number(*input)?,
                    TimeOperand::Local { name, .. } => self.local(name)?,
                };
                match time {
                    Some(n) => op.holds(n, now(self.ts, self.state)?),
                    None => *op == CmpOp::Ne,
                }
            }
            Expr::Compare { left, op, right } if left.is_enum() => {
                // The value's name; `None` in it for null.
                let name = |o: &Operand| match o {
                    Operand::Field { row, field } => {
                        let (var, v) = self.get(*row, &field.wire)?;
                        match self.ts.var(var).domain {
                            Domain::NullableEnum(_) if v == Value::NULL => Some(None),
                            _ => Some(Some(enum_name(self.ts, var, v)?.to_string())),
                        }
                    }
                    Operand::Choice { input, .. } => match self.inputs.get(input)? {
                        Given::Null => Some(None),
                        Given::Text(text) => Some(Some(text.clone())),
                        Given::Number(_) | Given::Bool(_) => None,
                    },
                    _ => None,
                };
                match (name(left)?, name(right)?) {
                    (Some(l), Some(r)) => (l == r) == (*op == CmpOp::Eq),
                    _ => *op == CmpOp::Ne,
                }
            }
            Expr::Compare { left, op, right } if left.scalar() == Some(Scalar::Bool) => {
                let truth = |o: &Operand| match o {
                    Operand::Field { row, field } => {
                        let (var, v) = self.get(*row, &field.wire)?;
                        Some(self.ts.var(var).domain.truth(v))
                    }
                    Operand::Input { input, .. } => match self.inputs.get(input)? {
                        Given::Null => Some(None),
                        Given::Bool(b) => Some(Some(*b)),
                        Given::Number(_) | Given::Text(_) => None,
                    },
                    _ => None,
                };
                match (truth(left)?, truth(right)?) {
                    (Some(l), Some(r)) => (l == r) == (*op == CmpOp::Eq),
                    _ => *op == CmpOp::Ne,
                }
            }
            Expr::Compare { left, op, right } => match (self.number(left)?, self.number(right)?) {
                (Some(l), Some(r)) => op.holds(l, r),
                _ => *op == CmpOp::Ne,
            },
            // An unknown value, such as one of a column the system does not track, is a sample
            // the traces pick inside the limit.
            Expr::Takes { value, column, .. } => match value {
                Operand::Field { row, field } => {
                    let (var, v) = self.get(*row, &field.wire)?;
                    match self.ts.var(var).domain.number(v) {
                        Some(n) => column.limit.takes(&n.to_string()),
                        None if v == Value::NULL => true,
                        None => return None,
                    }
                }
                Operand::Input { input, .. } => match self.inputs.get(input)? {
                    Given::Null => true,
                    Given::Number(n) => column.limit.takes(&n.to_string()),
                    Given::Text(text) => column.limit.takes(text),
                    Given::Bool(_) => return None,
                },
                Operand::Number { n, .. } => column.limit.takes(&n.to_string()),
                Operand::Local { name, .. } => {
                    (self.local(name)?).is_none_or(|n| column.limit.takes(&n.to_string()))
                }
                Operand::Choice { .. } | Operand::Sum { .. } => return None,
            },
            Expr::SumTaken { base, add, column } => {
                let by = match add {
                    Addend::Number(k) => *k,
                    Addend::Amount { amount, minus, .. } => {
                        let by = self.side(amount)?;
                        if *minus {
                            -by
                        } else {
                            by
                        }
                    }
                };
                let (min, max) = column.limit.ints();
                (min..=max).contains(&(self.side(base)? + by))
            }
            Expr::Amount {
                base,
                amount,
                ceiling,
                ..
            } => {
                let (own, by) = (self.side(base)?, self.side(amount)?);
                match ceiling {
                    Some(c) => (0..=c.top).contains(&(own + by)),
                    None => (0..=own).contains(&by),
                }
            }
            Expr::Ceiling {
                row,
                field,
                k,
                ceiling,
            } => {
                let (var, v) = self.get(*row, &field.wire)?;
                self.ts.var(var).domain.number(v)? <= ceiling.top - k
            }
        })
    }

    /// The number `o` holds, and `None` in it for null; `None` when it is not known.
    fn number(&self, o: &Operand) -> Option<Option<i64>> {
        match o {
            Operand::Field { row, field } if matches!(field.ty, FieldType::Id(_)) => {
                let (owner, slot) = self.owner(*row, &field.wire)?;
                let slot = self.state.get(self.ts, owner, slot);
                Some(self.ts.var(owner).domain.slot(slot).map(i64::from))
            }
            Operand::Field { row, field } => self.held(*row, &field.wire),
            Operand::Input { input, .. } => self.given_number(*input),
            Operand::Number { n, .. } => Some(Some(*n)),
            Operand::Sum {
                base,
                amount,
                minus,
            } => {
                let (base, by) = (self.side(base)?, self.side(amount)?);
                Some(Some(if *minus { base - by } else { base + by }))
            }
            Operand::Local { name, .. } => self.local(name),
            Operand::Choice { .. } => None,
        }
    }

    /// The number the function calculates as `name`. The model's numbers are whole, so none is
    /// rounded.
    fn local(&self, name: &str) -> Option<Option<i64>> {
        if let Some(d) = self.dates.iter().find(|d| d.name == name) {
            let (line, mark) = self.date(d)?;
            return Some(mark.map(|n| n + line.marks));
        }
        let Some(l) = self.locals.iter().find(|l| l.name == name) else {
            return self.total(name).map(Some);
        };
        let (left, right) = (self.number(&l.left)?, self.number(&l.right)?);
        Some(left.zip(right).map(|(a, b)| calculate(l.op, a, b)))
    }

    /// The number row `row` holds in `column`: its var's, or what the expression of a `@derived`
    /// one gives.
    fn held(&self, row: usize, column: &str) -> Option<Option<i64>> {
        if let Some((var, v)) = self.get(row, column) {
            return Some(self.ts.var(var).domain.number(v));
        }
        let (entity, _) = self.at(row);
        let (_, entity) = self.model.entities.iter().find(|(_, e)| e.id == entity)?;
        let column = entity.columns.iter().find(|c| c.name == column)?;
        if column.is_version {
            return Some(Some(*self.versions.get(&row)?));
        }
        let expr = match column.derived_expr.as_ref()? {
            DerivedExpr::Arith(expr) => expr,
            DerivedExpr::Moved(date) => {
                let marks = self.ts.clock_marks()?.of_duration(&date.shift);
                return Some(self.held(row, &date.column)?.map(|n| n + marks));
            }
            DerivedExpr::Logical(_) => return None,
        };
        let side = |o: &ArithOperand| match o {
            ArithOperand::Int(n) => Some(Some(*n)),
            ArithOperand::Column(c) => self.held(row, c),
        };
        let (left, right) = (side(&expr.lhs)?, side(&expr.rhs)?);
        Some(left.zip(right).map(|(a, b)| calculate(expr.op, a, b)))
    }

    /// The number a side of a sum holds.
    fn side(&self, side: &Amount) -> Option<i64> {
        match side {
            Amount::Field { row, field } => self.held(*row, &field.wire)?,
            Amount::Input(input) => self.given_number(*input)?,
            Amount::Number(n) => Some(*n),
            Amount::Local(name) => self.local(name)?,
        }
    }

    /// The owner var of the key column `wire` of function row `row`, and the row's slot.
    fn owner(&self, row: usize, wire: &str) -> Option<(VarId, usize)> {
        let (entity, slot) = self.at(row);
        let e = (self.ts.entity_ids()).find(|e| self.ts.entity(*e).id == entity)?;
        let owner = self.ts.var_ids().find(|v| match &self.ts.var(*v).kind {
            VarKind::Owner { child, fk, .. } => {
                let columns = &self.model.foreign_key(*fk).columns;
                *child == e && columns.iter().any(|(c, _)| c == wire)
            }
            _ => false,
        })?;
        Some((owner, slot))
    }

    /// Whether the function's argument checks pass on these rows.
    pub fn checks_pass(&self, f: &FnDecl) -> bool {
        f.checks.iter().all(|c| match c {
            ArgCheck::MustBeNull { row, field, .. } => self
                .get(*row, &field.wire)
                .is_none_or(|(_, v)| v == Value::NULL),
            // A link is the binding BFS chose; the owner var is not a column.
            ArgCheck::Link { .. } | ArgCheck::EventRow { .. } | ArgCheck::MarkRow { .. } => true,
        })
    }

    /// Whether the rows that `f` writes by two roles are two.
    pub fn distinct(&self, f: &FnDecl) -> bool {
        (f.distinct.iter()).all(|d| self.at(d.rows.0) != self.at(d.rows.1))
    }

    /// Whether `f` runs on these rows: no condition is false and every check passes.
    pub fn allows(&self, f: &FnDecl) -> bool {
        self.failed(f).is_empty() && self.checks_pass(f) && self.distinct(f)
    }
}

/// The functions of `action` whose source states are the rows' states.
pub fn matching<'f>(fns: &'f [FnDecl], action: &str, rows: &Rows<'_>) -> Vec<&'f FnDecl> {
    fns.iter()
        .filter(|f| f.action == action)
        .filter(|f| {
            f.rows.iter().enumerate().all(|(r, row)| match &row.state {
                None => true,
                Some((tag, value)) => rows
                    .get(r, tag)
                    .and_then(|(var, v)| enum_name(rows.ts, var, v))
                    .is_some_and(|name| name == *value),
            })
        })
        .collect()
}
