//! The functions of the use cases, run on whole rows as the traces spell them. The model's states
//! hold the columns the rules read; an HTTP request and its answer hold the others too, so the
//! check of the handlers needs what a call leaves in every column.

use std::collections::BTreeMap;

use rdra_ish_syntax::ast::ArithOp;

use super::super::ir::{
    Addend, Against, Amount, ArgCheck, Assigned, ChangedRows, CmpOp, DateLocal, DomainModel, Expr,
    Field, FnDecl, InputType, Lit, Local, Operand, OutKind, PortDecl, PortMethod, RowKey, Scalar,
    Tally, TimeOperand,
};
use super::super::service::computed::{self, Number};

pub(super) const NULL: &str = "~";
/// A value that is not null, which the service picks itself.
pub(super) const SOME: &str = "+";
/// A value of the service's own, or none.
pub(super) const ANY: &str = "?";

/// Whether `text` stands for a value the model does not know.
pub(super) fn open(text: &str) -> bool {
    text == SOME || text == ANY
}

/// A stored row: a text per column of `port.entities[entity]`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Row {
    pub entity: usize,
    pub texts: Vec<String>,
}

/// An argument of a call.
#[derive(Clone, Debug)]
pub(super) struct Arg {
    /// What the conditions read; `None` for a value the service picks itself.
    pub read: Option<String>,
    /// What a column written with it holds.
    pub stored: String,
}

impl Arg {
    pub fn known(text: &str) -> Self {
        Arg {
            read: Some(text.to_string()),
            stored: text.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    /// The rows the store then holds.
    Runs(Vec<Row>),
    Refused(Refusal),
    /// It reads a value that a row or an argument leaves open.
    Unknown,
}

/// Why a call is refused, as the `dto` file words the default answer.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Refusal {
    pub kind: &'static str,
    pub status: u16,
    /// The kind, or the id of the condition.
    pub code: String,
    pub detail: String,
}

impl Refusal {
    fn of(kind: &'static str, status: u16, detail: String) -> Self {
        Refusal {
            kind,
            status,
            code: kind.to_string(),
            detail,
        }
    }
}

/// The value of an expression's operand.
#[derive(Clone, Debug, PartialEq)]
enum Val {
    Unknown,
    Null,
    Is(String),
}

pub(super) struct Machine<'a> {
    pub domain: &'a DomainModel,
    pub port: &'a PortDecl,
}

impl<'a> Machine<'a> {
    pub fn fns(&self, m: &PortMethod) -> Vec<&'a FnDecl> {
        (self.domain.fns.iter())
            .filter(|f| f.action == m.action)
            .collect()
    }

    pub fn entity(&self, id: &str) -> Option<usize> {
        self.port.entities.iter().position(|e| e.entity == id)
    }

    /// The text of the columns of `key`, as a call names the row.
    pub fn key(&self, row: &Row) -> String {
        let e = &self.port.entities[row.entity];
        key_text(&e.key, &e.columns, &row.texts)
    }

    pub fn find(&self, rows: &[Row], entity: &str, key: &str) -> Option<usize> {
        let e = self.entity(entity)?;
        rows.iter()
            .position(|r| r.entity == e && self.key(r) == key)
    }

    /// What the call of `m` with `args` (in the order of [`PortMethod::args`], an event as one per
    /// field) does in a store that holds `rows`. `late` takes the clock to be a little past the
    /// time the call names.
    pub fn run(&self, m: &PortMethod, rows: &[Row], args: &[Arg], late: bool) -> Verdict {
        self.run_open(m, rows, args, late).0
    }

    /// [`Self::run`], with the refusals by conditions that hang on a value of the service's own: a
    /// correct service may answer one of them in place of the verdict.
    pub fn run_open(
        &self,
        m: &PortMethod,
        rows: &[Row],
        args: &[Arg],
        late: bool,
    ) -> (Verdict, Vec<Refusal>) {
        let mut open = Vec::new();
        (self.follow(m, rows, args, late, &mut open), open)
    }

    fn follow(
        &self,
        m: &PortMethod,
        rows: &[Row],
        args: &[Arg],
        late: bool,
        maybe: &mut Vec<Refusal>,
    ) -> Verdict {
        let fns = self.fns(m);
        let Some(first) = fns.first() else {
            return Verdict::Unknown;
        };
        let known = |a: Option<&Arg>| a.and_then(|a| a.read.clone());
        let mut found = Vec::new();
        for (r, row) in first.rows.iter().enumerate() {
            let Some(key) = known(args.get(r)) else {
                return Verdict::Unknown;
            };
            let Some(at) = self.find(rows, &row.entity, &key) else {
                let detail = format!("no {} has this id", row.entity);
                return Verdict::Refused(Refusal::of("NotFound", 404, detail));
            };
            found.push(at);
        }
        let from_state: Vec<&FnDecl> = (fns.iter().copied())
            .filter(|f| {
                f.rows.iter().zip(&found).all(|(row, at)| {
                    (row.state.as_ref())
                        .is_none_or(|(tag, value)| self.column(&rows[*at], tag) == Some(value))
                })
            })
            .collect();
        let choices = args.len() - m.choices.len();
        let picked: Vec<&FnDecl> = (from_state.into_iter())
            .filter(|f| {
                f.chosen.iter().all(|c| {
                    let name = f.choice_name(c);
                    let at = m.choices.iter().position(|x| x.name == name);
                    let value = at.and_then(|i| known(args.get(choices + i)));
                    value.is_none_or(|v| v == c.value.wire)
                })
            })
            .collect();
        let f = match picked.as_slice() {
            [] => {
                let detail = self.unmet(m, first, rows, &found);
                return Verdict::Refused(Refusal::of("NotEnabled", 409, detail));
            }
            [f] => *f,
            _ => return Verdict::Unknown,
        };
        let marks = first.rows.len();
        let event = marks + m.marks.len();
        let inputs = choices - m.inputs.len();
        let given = |i: usize| {
            let at = m.inputs.iter().position(|x| x.name == f.inputs[i].name)?;
            args.get(inputs + at)
        };
        let call = Call {
            machine: self,
            f,
            rows,
            found,
            inputs: (0..f.inputs.len()).map(|i| given(i).cloned()).collect(),
            marks: args[marks..event].to_vec(),
            event: self.event(f, &args[event..inputs]),
            late,
            elems: std::cell::RefCell::new(vec![0; f.elems.len()]),
            own: std::cell::Cell::default(),
        };
        call.run(maybe)
    }

    fn event(&self, f: &FnDecl, args: &[Arg]) -> BTreeMap<String, Arg> {
        let decl =
            (f.event_in.as_ref()).and_then(|e| self.domain.events.iter().find(|d| d.name == e.ty));
        (decl.into_iter().flat_map(|d| &d.fields))
            .zip(args)
            .map(|(field, arg)| (field.name.clone(), arg.clone()))
            .collect()
    }

    /// The conditions that the states of the rows break, as the generated error words them.
    fn unmet(&self, m: &PortMethod, first: &FnDecl, rows: &[Row], found: &[usize]) -> String {
        let dispatcher =
            (self.domain.dispatchers.iter()).find(|d| d.name == format!("Run{}", m.name));
        let labels: Vec<&str> = (dispatcher.into_iter().flat_map(|d| &d.unmet))
            .filter(|c| {
                c.states.iter().any(|(r, value)| {
                    let tag = (first.rows.get(*r)).and_then(|row| row.state.as_ref());
                    let holds = tag.and_then(|(tag, _)| self.column(&rows[found[*r]], tag));
                    holds == Some(&value.wire)
                })
            })
            .map(|c| c.label.as_str())
            .collect();
        if labels.is_empty() {
            IMPOSSIBLE.to_string()
        } else {
            labels.join("; ")
        }
    }

    pub fn column<'r>(&self, row: &'r Row, wire: &str) -> Option<&'r String> {
        let columns = &self.port.entities[row.entity].columns;
        row.texts.get(columns.iter().position(|c| c.wire == wire)?)
    }
}

pub(super) fn key_text(key: &RowKey, columns: &[Field], texts: &[String]) -> String {
    let parts = key.parts.iter().map(|p| {
        let at = columns.iter().position(|c| c.wire == p.wire);
        at.map_or("", |i| texts[i].as_str())
    });
    parts.collect::<Vec<_>>().join(",")
}

/// The detail of a `NotEnabled` that no condition is behind.
const IMPOSSIBLE: &str = "not possible in the current state";

/// One call of one function.
struct Call<'c, 'a> {
    machine: &'c Machine<'a>,
    f: &'c FnDecl,
    rows: &'c [Row],
    /// The place in `rows` of each row of the function.
    found: Vec<usize>,
    /// `None` for a list of rows.
    inputs: Vec<Option<Arg>>,
    marks: Vec<Arg>,
    event: BTreeMap<String, Arg>,
    late: bool,
    /// The place in `rows` of each row a quantifier binds, while its body is evaluated.
    elems: std::cell::RefCell<Vec<usize>>,
    /// Whether the condition under evaluation has read a value that the service picks itself.
    own: std::cell::Cell<bool>,
}

impl Call<'_, '_> {
    fn run(&self, maybe: &mut Vec<Refusal>) -> Verdict {
        let invalid = || {
            let detail = "the arguments do not fit together".to_string();
            Verdict::Refused(Refusal::of("InvalidArgument", 400, detail))
        };
        for check in &self.f.checks {
            match self.passes(check) {
                Some(true) => {}
                Some(false) => return invalid(),
                None => return Verdict::Unknown,
            }
        }
        if (self.f.distinct.iter()).any(|d| self.found[d.rows.0] == self.found[d.rows.1]) {
            return Verdict::Refused(Refusal::of("NotEnabled", 409, IMPOSSIBLE.to_string()));
        }
        for c in &self.f.conditions {
            self.own.set(false);
            let holds = self.eval(&c.expr);
            let refusal = || Refusal {
                kind: "Rejected",
                status: 422,
                code: c.id.clone(),
                detail: c.label.clone(),
            };
            if holds == Some(false) {
                return Verdict::Refused(refusal());
            }
            if holds.is_none() && self.own.get() {
                maybe.push(refusal());
            }
        }
        // What the use case asks of each row that the matching ones add to.
        for n in self.f.each.iter().flat_map(|e| &e.named) {
            let Some(rows) = self.changed(&n.rows) else {
                return Verdict::Unknown;
            };
            for at in rows {
                self.bind(n.rows.elem, at);
                for c in &n.conditions {
                    match self.eval(&c.expr) {
                        Some(true) => {}
                        Some(false) => {
                            return Verdict::Refused(Refusal {
                                kind: "Rejected",
                                status: 422,
                                code: c.id.clone(),
                                detail: c.label.clone(),
                            })
                        }
                        None => return Verdict::Unknown,
                    }
                }
            }
        }
        if self.f.locals.iter().any(|l| self.local(l).is_none())
            || self.f.dates.iter().any(|d| self.date(d).is_none())
        {
            return invalid();
        }
        self.outputs()
    }

    fn row(&self, r: usize) -> &Row {
        let at = match self.found.get(r) {
            Some(at) => *at,
            None => self.elems.borrow()[r - self.found.len()],
        };
        &self.rows[at]
    }

    /// Has the row `elem` of a list stand for the one at `at`.
    fn bind(&self, elem: usize, at: usize) {
        self.elems.borrow_mut()[elem - self.found.len()] = at;
    }

    /// The places in `rows` of those that `body` holds for, as the row `elem`.
    fn places(&self, elem: usize, body: &Expr) -> Option<Vec<usize>> {
        let entity = self.machine.entity(&self.f.row(elem).entity)?;
        let of = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.entity == entity);
        let held = self.over(elem, body)?;
        Some(
            (of.zip(held))
                .filter(|(_, v)| *v)
                .map(|((at, _), _)| at)
                .collect(),
        )
    }

    /// The places in `rows` of the rows of `list` that the function changes.
    fn changed(&self, list: &ChangedRows) -> Option<Vec<usize>> {
        let each = self.f.each.as_ref()?;
        match each.named.iter().find(|n| n.rows.elem == list.elem) {
            None => self.places(each.rows.elem, &each.matches),
            Some(n) => {
                let named = Expr::Exists {
                    input: each.rows.input,
                    elem: each.rows.elem,
                    body: Box::new(Expr::And(vec![each.matches.clone(), n.key.clone()])),
                };
                self.places(n.rows.elem, &named)
            }
        }
    }

    /// The sum `name` of a number of each matching row, or of those that name the row at hand.
    fn total(&self, name: &str) -> Option<Val> {
        let each = self.f.each.as_ref()?;
        let (total, body) = match each.totals.iter().find(|t| t.name == name) {
            Some(t) => (t, each.matches.clone()),
            None => each.named.iter().find_map(|n| {
                let t = n.totals.iter().find(|t| t.name == name)?;
                Some((t, Expr::And(vec![each.matches.clone(), n.key.clone()])))
            })?,
        };
        let mut sum = 0_i64;
        for at in self.places(each.rows.elem, &body)? {
            self.bind(each.rows.elem, at);
            let Val::Is(text) = self.field(each.rows.elem, &total.amount) else {
                return None;
            };
            sum = sum.saturating_add(text.parse().ok()?);
        }
        Some(Val::Is(sum.to_string()))
    }

    fn field(&self, r: usize, field: &Field) -> Val {
        self.noted(match self.machine.column(self.row(r), &field.wire) {
            None => Val::Unknown,
            Some(text) if open(text) => Val::Unknown,
            Some(text) if text == NULL => Val::Null,
            Some(text) => Val::Is(text.clone()),
        })
    }

    fn noted(&self, value: Val) -> Val {
        self.own.set(self.own.get() || value == Val::Unknown);
        value
    }

    fn input(&self, i: usize) -> Val {
        let Some(read) = self.inputs[i].as_ref().and_then(|a| a.read.as_ref()) else {
            return self.noted(Val::Unknown);
        };
        self.noted(if read == NULL {
            Val::Null
        } else if self.late && self.f.clock() == Some(i) {
            Val::Is((read.strip_suffix(":00Z")).map_or(read.clone(), |t| format!("{t}:01Z")))
        } else {
            Val::Is(read.clone())
        })
    }

    /// `None` where the number does not fit its column.
    fn local(&self, l: &Local) -> Option<Val> {
        let (Val::Is(a), Val::Is(b)) = (self.operand(&l.left), self.operand(&l.right)) else {
            let null = [&l.left, &l.right].map(|o| self.operand(o) == Val::Null);
            return Some(if null.contains(&true) {
                Val::Null
            } else {
                Val::Unknown
            });
        };
        let (Some(a), Some(b)) = (Number::parse(&a), Number::parse(&b)) else {
            return Some(Val::Unknown);
        };
        let scale = if l.ty == Scalar::Int {
            Some(0)
        } else {
            l.scale
        };
        a.calculate(l.op, b).stored(l.precision, scale).map(Val::Is)
    }

    fn operand(&self, o: &Operand) -> Val {
        match o {
            Operand::Field { row, field } => self.field(*row, field),
            Operand::Input { input, .. } | Operand::Choice { input, .. } => self.input(*input),
            Operand::Number { n, .. } => Val::Is(n.to_string()),
            Operand::Local { name, .. } => self.held(name),
            Operand::Sum {
                base,
                amount,
                minus,
            } => self.sum(base, amount, *minus),
        }
    }

    /// What the function calculates as `name`.
    fn held(&self, name: &str) -> Val {
        let date = self.f.dates.iter().find(|d| d.name == name);
        (self.f.locals.iter())
            .find(|l| l.name == name)
            .and_then(|l| self.local(l))
            .or_else(|| date.and_then(|d| self.date(d)))
            .or_else(|| self.total(name))
            .unwrap_or(Val::Unknown)
    }

    /// The date `d`; `None` where it leaves the years a date holds. One that counts from the
    /// clock of the service is unknown.
    fn date(&self, d: &DateLocal) -> Option<Val> {
        let mut unsure = false;
        let line = d.lines.iter().find(|l| {
            let holds = l.when.as_ref().map_or(Some(true), |e| self.eval(e));
            unsure |= holds.is_none();
            holds != Some(false)
        });
        let (Some(line), false) = (line, unsure) else {
            return Some(Val::Unknown);
        };
        let base = match &line.base {
            None => return Some(Val::Null),
            Some(Operand::Input { input, .. }) if self.f.clock() == Some(*input) => {
                match self.inputs[*input].as_ref().map(|a| a.stored.as_str()) {
                    Some(text) if !open(text) => Val::Is(text.to_string()),
                    _ => Val::Unknown,
                }
            }
            Some(base) => self.operand(base),
        };
        match base {
            Val::Is(text) if line.minutes != 0 => {
                crate::codegen::dates::moved(&text, line.minutes).map(Val::Is)
            }
            other => Some(other),
        }
    }

    fn amount(&self, a: &Amount) -> Val {
        match a {
            Amount::Field { row, field } => self.field(*row, field),
            Amount::Input(i) => self.input(*i),
            Amount::Local(name) => self.held(name),
            Amount::Number(n) => Val::Is(n.to_string()),
        }
    }

    fn sum(&self, base: &Amount, amount: &Amount, minus: bool) -> Val {
        let op = if minus { ArithOp::Sub } else { ArithOp::Add };
        match (self.amount(base), self.amount(amount)) {
            (Val::Is(a), Val::Is(b)) => match (Number::parse(&a), Number::parse(&b)) {
                (Some(a), Some(b)) => {
                    (a.calculate(op, b).stored(None, None)).map_or(Val::Unknown, Val::Is)
                }
                _ => Val::Unknown,
            },
            (Val::Null, _) | (_, Val::Null) => Val::Null,
            _ => Val::Unknown,
        }
    }

    fn passes(&self, check: &ArgCheck) -> Option<bool> {
        let same = |a: &Val, b: &Val| match (a, b) {
            (Val::Unknown, _) | (_, Val::Unknown) => None,
            (a, b) => Some(a == b),
        };
        let keyed = |row: usize, arg: Option<&Arg>| {
            let key = self.machine.key(self.row(row));
            arg?.read.as_ref().map(|id| *id == key)
        };
        match check {
            ArgCheck::Link {
                child,
                child_field,
                parent,
                parent_field,
                ..
            } => same(
                &self.field(*child, child_field),
                &self.field(*parent, parent_field),
            ),
            ArgCheck::EventRow {
                row, event_field, ..
            } => keyed(*row, self.event.get(event_field)),
            ArgCheck::MarkRow { row, mark, .. } => keyed(*row, self.marks.get(*mark)),
            ArgCheck::MustBeNull { row, field, .. } => {
                let value = self.field(*row, field);
                (value != Val::Unknown).then_some(value == Val::Null)
            }
        }
    }

    /// `body` on every row a quantifier's row `elem` ranges over.
    fn over(&self, elem: usize, body: &Expr) -> Option<Vec<bool>> {
        let k = elem - self.found.len();
        let entity = self.machine.entity(&self.f.elems[k].entity)?;
        let mut out = Vec::new();
        for (at, row) in self.rows.iter().enumerate() {
            if row.entity == entity {
                self.elems.borrow_mut()[k] = at;
                out.push(self.eval(body)?);
            }
        }
        Some(out)
    }

    /// What the rows of `t` come to; `None` where that hangs on a value it does not know.
    fn tally(&self, t: &Tally) -> Option<Val> {
        let held = self.over(t.elem, &t.of)?;
        let k = t.elem - self.found.len();
        let entity = self.machine.entity(&self.f.elems[k].entity)?;
        let rows = (self.rows.iter().enumerate()).filter(|(_, row)| row.entity == entity);
        let mut sum = Number::parse("0")?;
        for ((at, _), _) in rows.zip(held).filter(|(_, held)| *held) {
            self.elems.borrow_mut()[k] = at;
            let worth = match &t.amount {
                None => Number::parse("1"),
                Some(f) => match self.field(t.elem, f) {
                    Val::Is(text) => Number::parse(&text),
                    Val::Unknown | Val::Null => None,
                },
            };
            sum = sum.calculate(ArithOp::Add, worth?);
        }
        sum.stored(None, None).map(Val::Is)
    }

    /// `None` where the answer hangs on a value it does not know. A null meets `!=` and nothing
    /// else, as in the generated functions.
    fn eval(&self, e: &Expr) -> Option<bool> {
        let is = |value: Val, wanted: &str| match value {
            Val::Unknown => None,
            Val::Null => Some(false),
            Val::Is(text) => Some(text == wanted),
        };
        let null = |value: Val| (value != Val::Unknown).then_some(value == Val::Null);
        let whole = |value: Val, holds: &dyn Fn(i64) -> bool| match value {
            Val::Is(text) => text.parse().ok().map(holds),
            _ => None,
        };
        match e {
            Expr::True => Some(true),
            Expr::False => Some(false),
            Expr::Not(inner) => self.eval(inner).map(|v| !v),
            Expr::And(items) => {
                let each: Vec<_> = items.iter().map(|i| self.eval(i)).collect();
                decided(&each, false)
            }
            Expr::Or(items) => {
                let each: Vec<_> = items.iter().map(|i| self.eval(i)).collect();
                decided(&each, true)
            }
            Expr::IsNull { row, field } => null(self.field(*row, field)),
            Expr::InputIsNull { input } => null(self.input(*input)),
            Expr::LocalIsNull { name } => {
                let l = self.f.locals.iter().find(|l| l.name == *name);
                null(l.map_or_else(|| Some(self.held(name)), |l| self.local(l))?)
            }
            Expr::EnumEq { row, field, value } => is(self.field(*row, field), &value.wire),
            Expr::InputEnumEq { input, value, .. } => is(self.input(*input), &value.wire),
            Expr::BoolEq { row, field, value } => is(self.field(*row, field), &value.to_string()),
            Expr::InputBoolEq { input, value, .. } => is(self.input(*input), &value.to_string()),
            Expr::IntCmp {
                row,
                field,
                op,
                value,
            } => compare(
                &self.field(*row, field),
                *op,
                &Val::Is(value.to_string()),
                true,
            ),
            Expr::Ceiling {
                row,
                field,
                k,
                ceiling,
            } => whole(self.field(*row, field), &|n| n <= ceiling.value() - k),
            Expr::ValueCeiling { value, ceiling } => match self.operand(value) {
                Val::Null => Some(true),
                value => whole(value, &|n| (0..=ceiling.value()).contains(&n)),
            },
            Expr::Amount {
                base,
                amount,
                ceiling,
                ..
            } => match ceiling {
                Some(c) => whole(self.sum(base, amount, false), &|n| {
                    (0..=c.value()).contains(&n)
                }),
                None => {
                    let zero = Val::Is("0".to_string());
                    let (own, by) = (self.amount(base), self.amount(amount));
                    decided(
                        &[
                            compare(&by, CmpOp::Ge, &zero, true),
                            compare(&by, CmpOp::Le, &own, true),
                        ],
                        false,
                    )
                }
            },
            Expr::Takes { value, column, .. } => match self.operand(value) {
                Val::Unknown => None,
                Val::Null => Some(true),
                Val::Is(text) => Some(column.limit.takes(&text)),
            },
            Expr::SumTaken { base, add, column } => {
                let sum = match add {
                    Addend::Number(k) => self.sum(base, &Amount::Number(*k), false),
                    Addend::Amount { amount, minus, .. } => self.sum(base, amount, *minus),
                };
                match sum {
                    Val::Is(text) => Some(column.limit.takes(&text)),
                    _ => None,
                }
            }
            Expr::TimeCmp { left, op, now } => {
                let left = match left {
                    TimeOperand::Field { row, field } => self.field(*row, field),
                    TimeOperand::Input { input, .. } => self.input(*input),
                    TimeOperand::Local { name, .. } => self.held(name),
                };
                compare(&left, *op, &self.input(*now), false)
            }
            Expr::Compare { left, op, right } => {
                let numbers = [left, right].iter().any(|o| {
                    let ty = o.compared(self.machine.domain);
                    ty.is_some_and(Scalar::is_number)
                });
                compare(&self.operand(left), *op, &self.operand(right), numbers)
            }
            Expr::KeyEq {
                child,
                child_field,
                parent,
                parent_field,
            } => compare(
                &self.field(*child, child_field),
                CmpOp::Eq,
                &self.field(*parent, parent_field),
                false,
            ),
            Expr::Exists { elem, body, .. } => Some(self.over(*elem, body)?.contains(&true)),
            Expr::Forall { elem, body, .. } => Some(!self.over(*elem, body)?.contains(&false)),
            Expr::Count {
                elem, body, op, n, ..
            } => {
                let count = self.over(*elem, body)?.iter().filter(|v| **v).count();
                Some(op.holds(i64::try_from(count).ok()?, i64::from(*n)))
            }
            Expr::Total(t) => {
                let right = match &t.right {
                    Against::Rows(other) => self.tally(other)?,
                    Against::Value(v) => self.operand(v),
                };
                compare(&self.tally(&t.left)?, t.op, &right, true)
            }
        }
    }

    /// The rows after the call.
    fn outputs(&self) -> Verdict {
        let machine = self.machine;
        let mut next: Vec<Option<Row>> = self.rows.iter().cloned().map(Some).collect();
        let mut created = Vec::new();
        for o in &self.f.outputs {
            let own = (self.f.rows.iter()).position(|r| r.param == Some(o.param));
            match &o.kind {
                OutKind::Deleted { row, .. } => next[self.found[*row]] = None,
                OutKind::Row {
                    ty,
                    tag,
                    fields,
                    always_null,
                } => {
                    let entity = match own {
                        Some(r) => self.rows[self.found[r]].entity,
                        None => {
                            let of = (machine.port.entities.iter())
                                .position(|e| super::is_row_type(machine.domain, e, ty));
                            match of {
                                Some(e) => e,
                                None => return Verdict::Unknown,
                            }
                        }
                    };
                    let mut values = BTreeMap::new();
                    for (field, assigned) in fields {
                        let Some(text) = self.assigned(assigned) else {
                            return Verdict::Unknown;
                        };
                        values.insert(field.wire.as_str(), text);
                    }
                    if let Some((column, value)) = tag {
                        values.insert(column, value.wire.clone());
                    }
                    for column in always_null {
                        values.insert(column, NULL.to_string());
                    }
                    let columns = &machine.port.entities[entity].columns;
                    let texts: Option<Vec<String>> = (columns.iter())
                        .map(|c| values.get(c.wire.as_str()).cloned())
                        .collect();
                    let texts = texts.and_then(|t| derive(machine.domain, columns, t));
                    let Some(texts) = texts else {
                        return Verdict::Unknown;
                    };
                    let row = Row { entity, texts };
                    match own {
                        Some(r) => next[self.found[r]] = Some(row),
                        None => created.push(row),
                    }
                }
            }
        }
        for list in self.f.each.iter().flat_map(|e| e.lists()) {
            let Some(rows) = self.changed(list) else {
                return Verdict::Unknown;
            };
            for at in rows {
                self.bind(list.elem, at);
                let mut row = self.rows[at].clone();
                let columns = &machine.port.entities[row.entity].columns;
                for (field, assigned) in &list.writes {
                    let at = columns.iter().position(|c| c.wire == field.wire);
                    let (Some(at), Some(text)) = (at, self.assigned(assigned)) else {
                        return Verdict::Unknown;
                    };
                    row.texts[at] = text;
                }
                next[at] = Some(row);
            }
        }
        let mut next: Vec<Row> = next.into_iter().flatten().collect();
        for row in created {
            let key = machine.key(&row);
            let taken = !key.split(',').any(open)
                && (next.iter()).any(|r| r.entity == row.entity && machine.key(r) == key);
            if taken {
                let detail = "not possible in the current state".to_string();
                return Verdict::Refused(Refusal::of("NotEnabled", 409, detail));
            }
            next.push(row);
        }
        Verdict::Runs(next)
    }

    /// The text of a column, `None` where the function would not get this far with these rows.
    fn assigned(&self, assigned: &Assigned) -> Option<String> {
        let sum = |value: Val| match value {
            Val::Is(text) => Some(text),
            Val::Null => None,
            Val::Unknown => Some(SOME.to_string()),
        };
        Some(match assigned {
            Assigned::From { row, field, .. } => {
                // A state that holds no such field has it null.
                let text = self.machine.column(self.row(*row), &field.wire)?;
                text.clone()
            }
            Assigned::ParentId { row, field, .. } => {
                self.machine.column(self.row(*row), &field.wire)?.clone()
            }
            Assigned::Lit { lit, .. } => match lit {
                Lit::Enum { value, .. } => value.wire.clone(),
                Lit::Bool(b) => b.to_string(),
                Lit::Int(n) => n.to_string(),
            },
            Assigned::Input { input, .. } => match &self.f.inputs[*input].ty {
                InputType::Value(_) => self.inputs[*input].as_ref()?.stored.clone(),
                InputType::Rows(_) => return None,
            },
            Assigned::Sum { row, field, k } => {
                let base = Amount::Field {
                    row: *row,
                    field: field.clone(),
                };
                sum(self.sum(&base, &Amount::Number(*k), false))?
            }
            Assigned::SumOf {
                base,
                amount,
                minus,
            } => sum(self.sum(base, amount, *minus))?,
            Assigned::Switch {
                row, field, arms, ..
            } => {
                let from = self.machine.column(self.row(*row), &field.wire)?;
                let arm = arms.iter().find(|(a, _)| a.wire == *from)?;
                arm.1.wire.clone()
            }
            Assigned::EventId { field, .. } => self.event.get(field)?.stored.clone(),
            Assigned::MarkId { mark, .. } => self.marks.get(*mark)?.stored.clone(),
            Assigned::Null => NULL.to_string(),
            Assigned::Derived { expr, fails, .. } => {
                match (self.eval(expr), fails.as_ref().map(|e| self.eval(e))) {
                    (Some(true), _) => "true".to_string(),
                    (Some(false), None | Some(Some(true))) => "false".to_string(),
                    (Some(false), Some(Some(false))) => NULL.to_string(),
                    _ => ANY.to_string(),
                }
            }
            Assigned::Local { name, .. } => {
                let l = self.f.locals.iter().find(|l| l.name == *name);
                let date = self.f.dates.iter().find(|d| d.name == *name);
                match l.map_or_else(|| Some(self.held(name)), |l| self.local(l))? {
                    Val::Is(text) => text,
                    Val::Null => NULL.to_string(),
                    Val::Unknown if date.is_some_and(|d| !d.nullable) => SOME.to_string(),
                    Val::Unknown => ANY.to_string(),
                }
            }
        })
    }
}

/// `texts` with the value of each column the database computes, left open where it reads one that
/// is; `None` where a column does not hold its value.
fn derive(domain: &DomainModel, columns: &[Field], texts: Vec<String>) -> Option<Vec<String>> {
    if columns.iter().all(|c| c.derived.is_none()) {
        return Some(texts);
    }
    let given = |text: &String| match open(text) {
        true => NULL.to_string(),
        false => text.clone(),
    };
    let values = computed::compute(domain, columns, texts.iter().map(given).collect())?;
    let value = |(i, value): (usize, String)| {
        let sources = computed::sources(columns, i);
        if sources == [i] {
            return texts[i].clone();
        }
        match sources.iter().any(|s| open(&texts[*s])) {
            true => ANY.to_string(),
            false => value,
        }
    };
    Some(values.into_iter().enumerate().map(value).collect())
}

/// Whether one of `each` is `wanted`; `None` where the unknown ones decide it. The answer is
/// `wanted` then, and its opposite where none is.
fn decided(each: &[Option<bool>], wanted: bool) -> Option<bool> {
    if each.contains(&Some(wanted)) {
        Some(wanted)
    } else if each.contains(&None) {
        None
    } else {
        Some(!wanted)
    }
}

fn compare(left: &Val, op: CmpOp, right: &Val, numbers: bool) -> Option<bool> {
    let (l, r) = match (left, right) {
        (Val::Unknown, _) | (_, Val::Unknown) => return None,
        (Val::Null, _) | (_, Val::Null) => return Some(op == CmpOp::Ne),
        (Val::Is(l), Val::Is(r)) => (l, r),
    };
    let order = if numbers {
        Number::parse(l)?.partial_cmp(&Number::parse(r)?)?
    } else {
        l.cmp(r)
    };
    Some(op.holds(order as i64, 0))
}
