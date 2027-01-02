//! The transition system in SMT-LIB 2, for any number of rows.
//!
//! Each entity's slots become an uninterpreted sort `E<i>` with two named elements: `nil<i>`,
//! which stands for an unlinked optional key and is never a row, and `zero<i>`, the slot a
//! non-optional key holds at base (slot 0). Every var but `now` is a function from its
//! entity's sort to an `Int` (a domain index, as `Value` holds it) or, for a key, to the
//! parent's sort. `now` is an `Int` constant. An Int column and `now` range over every
//! non-negative integer, not the bounds' `0..=int_max`: the clock ticks without a top, and a
//! choice of every value of an Int domain (`sets(.., col == present)`, a copy) takes any
//! number. Enum domains are finite and keep their values.
//!
//! The encoding over-approximates the explorer in four ways: a `New` param takes any absent
//! slot, not the lowest one; numbers have no top, so a step leaves out the guards that read
//! the bound's top (the clock's, an addition's `Room`); a guard the encoding cannot express is
//! dropped; and a write it cannot state is havocked (`Step::loose` names the last two). Each
//! only adds steps. Every state and step the explorer reaches, at any slot count and any Int
//! range, is then a model of the encoding, so a property proved here holds at every bound.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use super::smt::{self, and, eq, not, or, Command, Expr, Fun, Rel, Script, Sort};
use crate::lifecycle::types::{
    Action, ArithOp, At, Birth, CmpOp, Domain, Each, EachTo, Effect, EntId, Guard, Numbers,
    ParamRole, Pred, Rhs, Start, SumRow, Term, Value, VarId, VarKind,
};
use crate::lifecycle::TransitionSystem;

#[cfg(not(kani))]
mod compare_tv;
mod totals;
#[cfg(not(kani))]
pub(super) use compare_tv::{compare_faults, Encoded};
#[cfg(not(kani))]
mod step_tv;
#[cfg(not(kani))]
pub(super) use step_tv::{step_faults, Model, DEEP_MOVE_CAP, MOVE_CAP};
#[cfg(not(kani))]
mod inductive_tv;
#[cfg(not(kani))]
pub(super) use inductive_tv::{inductive_faults, INDUCTIVE_NODES};

/// Whether a test planted the fault `name` in the encoding, for the tests of `step_tv`. A
/// release build plants nothing.
#[cfg(not(kani))]
fn planted(name: &str) -> bool {
    crate::lifecycle::planted::dropped(name)
}

#[cfg(kani)]
fn planted(_: &str) -> bool {
    false
}

/// Which state a function name reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Frame {
    Pre,
    Post,
}

/// A construct the encoding does not express. The prover reports a rule that needs one as
/// out of scope; it never approximates a rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unsupported(pub String);

type R<T> = Result<T, Unsupported>;

/// The most witnesses a count unrolls into: `.at_most(7, ..)` needs 8.
const COUNT_WITNESSES: u16 = 8;

/// A state formula: `body` over every present row of `binders` (every row but `nil`, with
/// `all_rows`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Formula {
    pub binders: Vec<EntId>,
    pub body: Pred,
    pub all_rows: bool,
}

/// One action as SMT-LIB: the commands that declare its params and choices, define the
/// successor, and constrain both. `loose` names the guards and effects it could not express;
/// a dropped guard and a havocked write only add steps, so a proof stays sound.
pub(super) struct Step {
    pub commands: Script,
    pub loose: Vec<String>,
}

/// A step's commands before they are printed, for `step_tv` to read: what `Step` prints, and
/// the var and param of each fresh constant (`c<k>` is entry `k`).
pub(super) struct StepTerms {
    pub commands: Vec<Command>,
    pub loose: Vec<String>,
    pub fresh: Vec<(VarId, u8)>,
}

pub(super) struct Enc<'a> {
    pub ts: &'a TransitionSystem,
    /// The part of the system it declares, starts and steps; `None` for all of it.
    part: Option<&'a Nodes>,
    /// `totals::addends`, once something asks.
    addends: OnceLock<Vec<totals::Addend>>,
}

/// The entities of a part of the system (`super::parts`), with `None` for the clock.
pub(super) type Nodes = BTreeSet<Option<EntId>>;

enum Op {
    /// A var read: its SMT term and domain.
    Var(Expr, Domain),
    Lit(Value),
    /// An integer term (a literal, `now`, or arithmetic that is never null).
    Num(Expr),
    /// Arithmetic that is null where the first term holds, and otherwise the second.
    NullNum(Expr, Expr),
    /// A row of an entity (`Term::Index`).
    Row(Expr, EntId),
}

/// What a predicate's slot references resolve to.
struct Scope<'s> {
    /// The state `Bound` reads, quantifiers range over, and `now` comes from.
    frame: Frame,
    /// Each param's entity; `At::Param` reads the pre-state, `At::Next` the successor.
    params: &'s [EntId],
    /// The entity of each bound row, outermost first.
    bound: Vec<EntId>,
    /// `.each()`: the outermost bound row is the row `x` a successor function ranges
    /// over, and not `b0`.
    at_x: bool,
}

pub(super) fn nil(e: EntId) -> Expr {
    Expr::sym(format!("nil{}", e.index()), Sort::Ent(e))
}

pub(super) fn zero(e: EntId) -> Expr {
    Expr::sym(format!("zero{}", e.index()), Sort::Ent(e))
}

fn now(frame: Frame) -> Expr {
    let name = match frame {
        Frame::Pre => "now",
        Frame::Post => "now_n",
    };
    Expr::sym(name, Sort::Int)
}

/// A value of `domain` as a term: its index for every domain but a key's, and for a key `nil`
/// (an unlinked optional key) or `zero` (slot 0 of a non-optional one); any other slot is a
/// row the encoding does not name. `Enc::value` and `Enc::compare` write values through it,
/// and `compare_tv` holds it to the value it stands for.
fn value_term(domain: &Domain, v: Value) -> R<Expr> {
    match *domain {
        Domain::Instance {
            parent,
            optional: true,
        } if v == Value::NULL => Ok(nil(parent)),
        Domain::Instance {
            parent,
            optional: false,
        } if v.0 == 0 => Ok(zero(parent)),
        Domain::Instance { .. } => Err(Unsupported("a fixed slot as a value".to_string())),
        _ => Ok(Expr::int(domain.code(v))),
    }
}

/// The row of entity `e` that a step's param `p` names.
pub(super) fn param(p: usize, e: EntId) -> Expr {
    Expr::sym(format!("p{p}"), Sort::Ent(e))
}

/// The row of entity `e` that a formula's binder `b` names.
pub(super) fn bound(b: usize, e: EntId) -> Expr {
    Expr::sym(format!("b{b}"), Sort::Ent(e))
}

impl<'a> Enc<'a> {
    pub(super) fn of(ts: &'a TransitionSystem) -> Enc<'a> {
        Enc {
            ts,
            part: None,
            addends: OnceLock::new(),
        }
    }

    /// The encoding of one part: `declarations`, `initial` and `step` speak of its entities
    /// and their vars alone. A formula or an action that reads another part's names what the
    /// part never declares, which z3 answers with an error, not a verdict.
    pub(super) fn within(ts: &'a TransitionSystem, part: &'a Nodes) -> Enc<'a> {
        Enc {
            part: Some(part),
            ..Enc::of(ts)
        }
    }

    /// The encoding with no total: a rule on one is `Unsupported`, and a guard on one is left
    /// out of its step and named in `StepTerms::loose`. For the refined model, whose functions
    /// are read as those of another system.
    #[cfg(not(kani))]
    pub(super) fn without_totals(ts: &'a TransitionSystem) -> Enc<'a> {
        Enc {
            addends: OnceLock::from(Vec::new()),
            ..Enc::of(ts)
        }
    }

    fn addends(&self) -> &[totals::Addend] {
        self.addends.get_or_init(|| totals::addends(self.ts))
    }

    /// The entities it declares.
    fn entities(&self) -> impl Iterator<Item = EntId> + '_ {
        let within = |e: &EntId| self.part.is_none_or(|p| p.contains(&Some(*e)));
        self.ts.entity_ids().filter(within)
    }

    /// The vars it declares.
    fn vars(&self) -> impl Iterator<Item = VarId> + '_ {
        let within = |v: &VarId| self.part.is_none_or(|p| p.contains(&self.owner(*v)));
        self.ts.var_ids().filter(within)
    }

    /// `term` lies in `var`'s domain: `0..size` for a finite domain, any non-negative number
    /// for an Int domain.
    fn in_domain(&self, var: VarId, term: &Expr) -> Expr {
        let domain = &self.ts.var(var).domain;
        let from_zero = smt::rel(Rel::Le, Expr::int(0), term.clone());
        match domain.is_numeric() {
            true => from_zero,
            false => {
                // A planted fault for `step_tv`: a finite domain one value short.
                let short = i64::from(planted("prove_domain"));
                let size = Expr::int(domain.size(self.ts) as i64 - short);
                and(vec![from_zero, smt::rel(Rel::Lt, term.clone(), size)])
            }
        }
    }

    /// The parent and optionality of a key var.
    fn key(&self, var: VarId) -> Option<(EntId, bool)> {
        match self.ts.var(var).domain {
            Domain::Instance { parent, optional } => Some((parent, optional)),
            _ => None,
        }
    }

    fn var_sort(&self, var: VarId) -> Sort {
        match self.key(var) {
            Some((parent, _)) => Sort::Ent(parent),
            None => Sort::Int,
        }
    }

    /// The entity whose rows a var is a function of.
    pub(super) fn owner(&self, var: VarId) -> Option<EntId> {
        self.ts.var_entity(var)
    }

    /// The function that holds a row var in `frame`.
    fn func(&self, var: VarId, frame: Frame) -> Fun {
        let e = self.owner(var).expect("a row var has an entity");
        let name = match frame {
            Frame::Pre => format!("v{}", var.index()),
            Frame::Post => format!("v{}_n", var.index()),
        };
        Fun {
            name,
            args: vec![Sort::Ent(e)],
            ret: self.var_sort(var),
        }
    }

    /// The row `x` of `var`'s entity that a fact or a successor function ranges over.
    fn x(&self, var: VarId) -> Expr {
        let e = self.owner(var).expect("a row var has an entity");
        Expr::sym("x", Sort::Ent(e))
    }

    /// `var` of `row` in `frame`.
    pub(super) fn read(&self, var: VarId, frame: Frame, row: &Expr) -> Expr {
        match self.ts.var(var).kind {
            VarKind::Now => now(frame),
            _ => self.func(var, frame).apply(vec![row.clone()]),
        }
    }

    fn exists(&self, e: EntId, frame: Frame, row: &Expr) -> Expr {
        self.read(self.ts.entity(e).exists, frame, row)
    }

    fn present(&self, e: EntId, frame: Frame, row: &Expr) -> Expr {
        eq(self.exists(e, frame, row), Expr::int(1))
    }

    /// A value of `var`'s domain as a term of its sort (`value_term`).
    fn value(&self, var: VarId, v: Value) -> R<Expr> {
        value_term(&self.ts.var(var).domain, v).map_err(|_| {
            Unsupported(format!(
                "a fixed slot of {} as a value",
                self.ts.var_name(var)
            ))
        })
    }

    /// The sorts, the pre-state functions, and the facts every state of the system has: each
    /// var stays in its domain, `nil` is never a row, and a non-optional key is never `nil`.
    pub(super) fn declarations(&self) -> Script {
        self.declaration_terms().into_iter().collect()
    }

    /// `declarations`, before it is printed.
    pub(super) fn declaration_terms(&self) -> Vec<Command> {
        let ts = self.ts;
        let mut out = Vec::new();
        for e in self.entities() {
            out.push(Command::DeclareSort(e));
            out.push(Command::DeclareConst(nil(e)));
            out.push(Command::DeclareConst(zero(e)));
            out.push(Command::Assert(smt::distinct(vec![nil(e), zero(e)])));
        }
        for v in self.vars() {
            let decl = ts.var(v);
            if let VarKind::Now = decl.kind {
                let now = now(Frame::Pre);
                out.push(Command::DeclareConst(now.clone()));
                out.push(Command::Assert(smt::rel(Rel::Le, Expr::int(0), now)));
                continue;
            }
            let (f, x) = (self.func(v, Frame::Pre), self.x(v));
            let fx = f.apply(vec![x.clone()]);
            out.push(Command::DeclareFun(f));
            match self.key(v) {
                None => {
                    let fact = smt::forall(vec![x], self.in_domain(v, &fx));
                    out.push(Command::Assert(fact));
                }
                Some((parent, false)) => {
                    let fact = smt::forall(vec![x], not(eq(fx, nil(parent))));
                    out.push(Command::Assert(fact));
                }
                Some((_, true)) => {}
            }
        }
        for e in self.entities() {
            let absent = eq(self.exists(e, Frame::Pre, &nil(e)), Expr::int(0));
            out.push(Command::Assert(absent));
        }
        out.extend(self.sum_declarations());
        out
    }

    /// The initial states: every var at base, except that each slot of a pre-existing entity
    /// is present and its columns and keys start as `Start` says.
    pub(super) fn initial(&self) -> R<Script> {
        Ok(self.initial_terms()?.into_iter().collect())
    }

    /// `initial`, before it is printed.
    pub(super) fn initial_terms(&self) -> R<Vec<Command>> {
        let ts = self.ts;
        let mut out = Vec::new();
        for v in self.vars() {
            let decl = ts.var(v);
            let base = self.value(v, decl.base)?;
            let Some(e) = self.owner(v) else {
                out.push(Command::Assert(eq(now(Frame::Pre), base)));
                continue;
            };
            let ent = ts.entity(e);
            let (f, x) = (self.func(v, Frame::Pre), self.x(v));
            let fx = f.apply(vec![x.clone()]);
            let at_base = eq(fx.clone(), base);
            let start = match (ent.birth, &decl.kind) {
                (Birth::Created, _) => None,
                (Birth::PreExisting, VarKind::Exists(_)) => Some(eq(fx, Expr::int(1))),
                (Birth::PreExisting, _) if ent.columns.contains(&v) || ent.owners.contains(&v) => {
                    match decl.start {
                        Start::Base => None,
                        // A planted fault for `step_tv`: a column that starts at any value
                        // starts at base.
                        Start::Any if planted("prove_initial") => None,
                        Start::Any => Some(Expr::bool(true)),
                        Start::Identity => {
                            let (parent, _) = self.key(v).ok_or_else(|| {
                                Unsupported("an identity start of a non-key".to_string())
                            })?;
                            let y = Expr::sym("y", Sort::Ent(e));
                            let fy = f.apply(vec![y.clone()]);
                            let same = and(vec![
                                not(eq(x.clone(), nil(e))),
                                not(eq(y.clone(), nil(e))),
                                eq(fx.clone(), fy),
                            ]);
                            let injective = smt::implies(same, eq(x.clone(), y.clone()));
                            out.push(Command::Assert(smt::forall(vec![x.clone(), y], injective)));
                            Some(not(eq(fx, nil(parent))))
                        }
                    }
                }
                (Birth::PreExisting, _) => None,
            };
            let fact = match start {
                None => at_base,
                Some(start) => smt::ite(eq(x.clone(), nil(e)), at_base, start),
            };
            out.push(Command::Assert(smt::forall(vec![x], fact)));
        }
        Ok(out)
    }

    /// The formula in `frame`, closed over its binders.
    pub(super) fn holds(&self, f: &Formula, frame: Frame) -> R<Expr> {
        let scope = Scope {
            frame,
            params: &[],
            bound: f.binders.clone(),
            at_x: false,
        };
        let mut body = self.pred(&f.body, &scope)?;
        for (i, e) in f.binders.iter().enumerate().rev() {
            let b = bound(i, *e);
            let row = match f.all_rows {
                true => not(eq(b.clone(), nil(*e))),
                false => self.present(*e, frame, &b),
            };
            body = smt::forall(vec![b], smt::implies(row, body));
        }
        Ok(body)
    }

    /// Commands that declare one row per binder (`b0`, ..) and assert that they violate the
    /// formula in `frame`.
    pub(super) fn violation(&self, f: &Formula, frame: Frame) -> R<Script> {
        self.violates_any(&[f], frame)
    }

    /// Commands that declare one row per binder (`b0`, ..) and assert that they violate one of
    /// `fs` in `frame`, formulas over the same binders. Rows that violate some formula exist
    /// just when rows that violate one of them do, so no formula needs rows of its own.
    pub(super) fn violates_any(&self, fs: &[&Formula], frame: Frame) -> R<Script> {
        let binders = &fs[0].binders;
        let rows: Vec<Expr> = (binders.iter().enumerate())
            .map(|(i, e)| bound(i, *e))
            .collect();
        let mut any = Vec::new();
        for f in fs {
            assert_eq!(&f.binders, binders, "formulas over other rows");
            let scope = Scope {
                frame,
                params: &[],
                bound: f.binders.clone(),
                at_x: false,
            };
            let body = self.pred(&f.body, &scope)?;
            let mut parts = Vec::new();
            for (b, e) in rows.iter().zip(binders) {
                parts.push(not(eq(b.clone(), nil(*e))));
                if !f.all_rows {
                    parts.push(self.present(*e, frame, b));
                }
            }
            parts.push(not(body));
            any.push(and(parts));
        }
        let mut out: Script = rows.into_iter().map(Command::DeclareConst).collect();
        out.push(Command::Assert(match any.len() {
            1 => any.remove(0),
            _ => or(any),
        }));
        Ok(out)
    }

    /// One step of `action` from the pre-state to the successor (`moves.rs`): params bound
    /// by role, guards on both states, effects in order, deletes, then the choices.
    pub(super) fn step(&self, action: &Action) -> Step {
        let terms = self.step_terms(action);
        Step {
            commands: terms.commands.into_iter().collect(),
            loose: terms.loose,
        }
    }

    /// `step`, before it is printed, with the var and param each fresh constant is for.
    pub(super) fn step_terms(&self, action: &Action) -> StepTerms {
        let ts = self.ts;
        let mut cmds: Vec<Command> = Vec::new();
        let mut loose = Vec::new();
        let entities: Vec<EntId> = action.params.iter().map(|p| p.entity).collect();
        let row = |p: u8| param(usize::from(p), entities[usize::from(p)]);
        for (i, p) in action.params.iter().enumerate() {
            let (name, e) = (param(i, p.entity), p.entity);
            cmds.push(Command::DeclareConst(name.clone()));
            cmds.push(Command::Assert(not(eq(name.clone(), nil(e)))));
            let exists = self.exists(e, Frame::Pre, &name);
            match p.role {
                ParamRole::New => cmds.push(Command::Assert(eq(exists, Expr::int(0)))),
                ParamRole::Existing | ParamRole::Parent { .. } | ParamRole::Triggered => {
                    cmds.push(Command::Assert(eq(exists, Expr::int(1))))
                }
                ParamRole::Earlier { .. } => {}
            }
        }

        // The successor of each var, as a term over the row `x`, built in effect order.
        let mut next: BTreeMap<VarId, Expr> = BTreeMap::new();
        let mut fresh_of: Vec<(VarId, u8)> = Vec::new();
        let mut fresh = |cmds: &mut Vec<Command>, var: VarId, p: u8| {
            let c = Expr::sym(format!("c{}", fresh_of.len()), self.var_sort(var));
            fresh_of.push((var, p));
            cmds.push(Command::DeclareConst(c.clone()));
            c
        };
        let cur = |next: &BTreeMap<VarId, Expr>, v: VarId| {
            next.get(&v)
                .cloned()
                .unwrap_or_else(|| self.func(v, Frame::Pre).apply(vec![self.x(v)]))
        };
        let set =
            |next: &mut BTreeMap<VarId, Expr>, v: VarId, p: u8, cond: Option<Expr>, val: Expr| {
                let old = cur(next, v);
                let at = eq(self.x(v), row(p));
                let when = match cond {
                    None => at,
                    Some(c) => and(vec![at, c]),
                };
                next.insert(v, smt::ite(when, val, old));
            };
        // A deleted row's columns go to base and its existence to `deleted`; it keeps its
        // keys, as in the native step.
        let delete = |next: &mut BTreeMap<VarId, Expr>, p: u8| {
            let decl = ts.entity(entities[usize::from(p)]);
            for &v in &decl.columns {
                match self.value(v, ts.var(v).base) {
                    Ok(base) => set(next, v, p, None, base),
                    Err(_) => unreachable!("a base value is always expressible"),
                }
            }
            set(next, decl.exists, p, None, Expr::int(2));
        };
        // Planted faults for `step_tv`: deletes dropped, or applied before the other effects.
        let (no_deletes, deletes_first) = (planted("prove_delete"), planted("prove_order"));
        if deletes_first {
            for eff in &action.effects {
                if let Effect::Delete { param: p } = eff {
                    delete(&mut next, *p);
                }
            }
        }
        let mut now_next = now(Frame::Pre);
        let mut deleted: Vec<u8> = Vec::new();
        // Choices fork after the other effects: (var, param, condition, choice).
        let mut forks: Vec<(VarId, u8, Option<Expr>, Expr)> = Vec::new();
        for eff in &action.effects {
            match eff {
                Effect::Create { param: p } => {
                    let e = entities[usize::from(*p)];
                    set(&mut next, ts.entity(e).exists, *p, None, Expr::int(1));
                }
                Effect::Delete { param: p } => deleted.push(*p),
                Effect::Assign {
                    var, param: p, rhs, ..
                } => {
                    let val = match rhs {
                        Rhs::Lit(v) => self.value(*var, *v),
                        Rhs::Param(q) => match self.key(*var) {
                            Some(_) => Ok(row(*q)),
                            None => Err(Unsupported("a slot index into a non-key".to_string())),
                        },
                    };
                    match val {
                        Ok(val) => set(&mut next, *var, *p, None, val),
                        Err(Unsupported(why)) => {
                            loose.push(format!("{} of {}: {why}", ts.var_name(*var), action.name));
                            let h = self.havoc(&mut cmds, &mut fresh, *var, *p);
                            set(&mut next, *var, *p, None, h);
                        }
                    }
                }
                // An addition reads its column plus `k`, at every Int range: the arms are its
                // expansion at the run's top, which the step's `Room` guard reads.
                Effect::Transition {
                    var,
                    param: p,
                    offset: Some(k),
                    ..
                } => {
                    let pre = self.read(*var, Frame::Pre, &row(*p));
                    set(&mut next, *var, *p, None, smt::add(pre, Expr::int(*k)));
                }
                Effect::Transition {
                    var,
                    param: p,
                    arms,
                    ..
                } => {
                    let from = self.read(*var, Frame::Pre, &row(*p));
                    let mut tos: BTreeMap<Value, Vec<Value>> = BTreeMap::new();
                    for arm in arms {
                        tos.entry(arm.from).or_default().push(arm.to);
                    }
                    let mut multi = Vec::new();
                    for (f, ts_) in &tos {
                        let (Ok(fv), Ok(mut tvs)) = (
                            self.value(*var, *f),
                            ts_.iter()
                                .map(|t| self.value(*var, *t))
                                .collect::<R<Vec<_>>>(),
                        ) else {
                            loose.push(format!("{} of {}", ts.var_name(*var), action.name));
                            let h = self.havoc(&mut cmds, &mut fresh, *var, *p);
                            set(&mut next, *var, *p, None, h);
                            continue;
                        };
                        let cond = eq(from.clone(), fv);
                        // A planted fault for `step_tv`: a fork loses its last target.
                        if tvs.len() > 1 && planted("prove_fork") {
                            tvs.pop();
                        }
                        match &tvs[..] {
                            [to] if ts_.len() == 1 => {
                                set(&mut next, *var, *p, Some(cond), to.clone())
                            }
                            _ => multi.push((cond, tvs)),
                        }
                    }
                    if !multi.is_empty() {
                        let c = fresh(&mut cmds, *var, *p);
                        let when = or(multi.iter().map(|(cond, _)| cond.clone()).collect());
                        let pick = multi
                            .into_iter()
                            .map(|(cond, tvs)| {
                                let any = tvs.into_iter().map(|t| eq(c.clone(), t)).collect();
                                and(vec![cond, or(any)])
                            })
                            .collect();
                        cmds.push(Command::Assert(smt::implies(when.clone(), or(pick))));
                        forks.push((*var, *p, Some(when), c));
                    }
                }
                Effect::Choose {
                    var,
                    param: p,
                    values,
                    numbers,
                } => match values
                    .iter()
                    .map(|c| Ok((c.value, self.value(*var, c.value)?)))
                    .collect::<R<Vec<_>>>()
                {
                    Ok(vals) => {
                        let c = fresh(&mut cmds, *var, *p);
                        cmds.push(Command::Assert(Self::one_of(numbers, vals, &c)));
                        forks.push((*var, *p, None, c));
                    }
                    Err(Unsupported(why)) => {
                        loose.push(format!("{} of {}: {why}", ts.var_name(*var), action.name));
                        let h = self.havoc(&mut cmds, &mut fresh, *var, *p);
                        forks.push((*var, *p, None, h));
                    }
                },
                Effect::Tick => now_next = smt::add(now(Frame::Pre), Expr::int(1)),
                Effect::Each(e) => self.each(e, &entities, &mut cmds, &mut next),
            }
        }
        if !no_deletes && !deletes_first {
            for &p in &deleted {
                delete(&mut next, p);
            }
        }
        for (v, p, cond, c) in forks {
            if !deleted.contains(&p) {
                set(&mut next, v, p, cond, c);
            }
        }

        for v in self.vars() {
            if self.owner(v).is_none() {
                let f = Fun {
                    name: "now_n".to_string(),
                    args: Vec::new(),
                    ret: Sort::Int,
                };
                cmds.push(Command::DefineFun(f, Vec::new(), now_next.clone()));
                continue;
            }
            cmds.push(Command::DefineFun(
                self.func(v, Frame::Post),
                vec![self.x(v)],
                cur(&next, v),
            ));
        }
        cmds.extend(self.sum_step(action));

        let scope = Scope {
            frame: Frame::Pre,
            params: &entities,
            bound: Vec::new(),
            at_x: false,
        };
        // A sum of two columns holds in every Int range, so its equation stands for its cases.
        let in_cases = action.guards.iter().filter(|g| g.reads_bound());
        for sum in in_cases.filter_map(Guard::sum) {
            let read = |t: &Term| match t {
                Term::Slot { var, at } => {
                    let (row, _, frame) = self.row(*at, &scope);
                    self.read(*var, frame, &row)
                }
                _ => unreachable!("a sum reads slots"),
            };
            let (before, amount, after) = (read(&sum.before), read(&sum.amount), read(&sum.after));
            let (whole, part) = match sum.minus {
                true => (before, after),
                false => (after, before),
            };
            cmds.push(Command::Assert(eq(whole, smt::add(part, amount))));
        }
        // The clock's guard and an addition's `Room` read the bound's top; without a top, `Tick`
        // and the addition always run.
        for g in action.guards.iter().filter(|g| !g.reads_bound()) {
            match self.pred(&g.pred, &scope) {
                Ok(p) => cmds.push(Command::Assert(p)),
                Err(Unsupported(why)) => loose.push(format!("a guard of {}: {why}", action.name)),
            }
        }
        StepTerms {
            commands: cmds,
            loose,
            fresh: fresh_of,
        }
    }

    /// `.each()`: what the step gives the rows that match, for any number of them. What
    /// a row gains from several is some number, `g<var>` of it, no less than it had (no more, for
    /// a subtraction): a sum over the rows is no term here.
    fn each(
        &self,
        each: &Each,
        params: &[EntId],
        cmds: &mut Vec<Command>,
        next: &mut BTreeMap<VarId, Expr>,
    ) {
        let matching = |row: &Expr, at_x: bool| {
            let scope = Scope {
                frame: Frame::Pre,
                params,
                bound: vec![each.child],
                at_x,
            };
            let present = self.present(each.child, Frame::Pre, row);
            // A match the encoding lacks could be of any row: the step would then have to leave
            // the value open, which no match the builder makes needs.
            match self.pred(&each.matches, &scope) {
                Ok(p) => and(vec![present, p]),
                Err(Unsupported(why)) => unreachable!("a match of `.each()`: {why}"),
            }
        };
        let old = |v: VarId| self.func(v, Frame::Pre).apply(vec![self.x(v)]);
        let value = |v: VarId, to: Value| match self.value(v, to) {
            Ok(t) => t,
            Err(Unsupported(why)) => unreachable!("a value `.each()` sets: {why}"),
        };
        for set in &each.sets {
            let from = old(set.var);
            let to = match &set.to {
                EachTo::Lit(v) => value(set.var, *v),
                EachTo::Arms(arms) => arms.iter().fold(from.clone(), |other, arm| {
                    smt::ite(
                        eq(from.clone(), value(set.var, arm.from)),
                        value(set.var, arm.to),
                        other,
                    )
                }),
            };
            let mut all = matching(&self.x(set.var), true);
            if planted("prove_each_rows") {
                all = not(all);
            }
            next.insert(set.var, smt::ite(all, to, from));
        }
        for sum in &each.sums {
            let of = self.owner(sum.var).expect("a row var has an entity");
            let declare = |name: &str, ret: Sort| Fun {
                name: format!("{name}{}", sum.var.index()),
                args: vec![Sort::Ent(of)],
                ret,
            };
            let (gains, witness) = (declare("g", Sort::Int), declare("w", Sort::Ent(each.child)));
            // The row a sum goes to is `row`, or any that a matching child names. It holds what it
            // did, or some child, its witness, matches: a function in place of "some row" under
            // the definition of the successor, where z3 would have to look for one at each read.
            let fact = |row: &Expr, named: &dyn Fn(&Expr) -> Option<Expr>| {
                let (from, to) = (
                    self.func(sum.var, Frame::Pre).apply(vec![row.clone()]),
                    gains.apply(vec![row.clone()]),
                );
                let (less, more) = match sum.minus ^ planted("prove_each_sum") {
                    true => (to.clone(), from.clone()),
                    false => (from.clone(), to.clone()),
                };
                let child = bound(0, each.child);
                let all = std::iter::once(matching(&child, false))
                    .chain(named(&child))
                    .collect();
                let some = smt::let_in(vec![(child, witness.apply(vec![row.clone()]))], and(all));
                and(vec![
                    self.in_domain(sum.var, &to),
                    smt::rel(Rel::Le, less, more),
                    or(vec![eq(to, from), some]),
                ])
            };
            let x = self.x(sum.var);
            let to = gains.apply(vec![x.clone()]);
            let (fact, to) = match sum.of {
                SumRow::Param(p) => {
                    let row = param(usize::from(p), params[usize::from(p)]);
                    let fact = fact(&row, &|_| None);
                    (fact, smt::ite(eq(x, row), to, old(sum.var)))
                }
                SumRow::Key(key) => {
                    let named =
                        |child: &Expr| Some(eq(self.read(key, Frame::Pre, child), x.clone()));
                    (smt::forall(vec![x.clone()], fact(&x, &named)), to)
                }
            };
            cmds.extend([
                Command::DeclareFun(gains),
                Command::DeclareFun(witness),
                Command::Assert(fact),
            ]);
            next.insert(sum.var, to);
        }
    }

    /// `c` is one of the values a choice lists (each with its term), or, for a choice of
    /// every number (`Numbers`), any index from its `from` or one of the listed values below
    /// it: the list holds the numbers only up to the run's top, and a proof holds for every
    /// Int range. A value below `from` is one a `.when`-guarded line of the same column
    /// asks for beside the numbers, as `null` beside `present` (`build/sets.rs::guarded_set`),
    /// which the step must still be able to write.
    fn one_of(numbers: &Option<Numbers>, mut listed: Vec<(Value, Expr)>, c: &Expr) -> Expr {
        let is = |t: Expr| eq(c.clone(), t);
        // A planted fault for `step_tv`: a choice loses its last value, or its numbers start
        // one higher.
        let narrow = planted("prove_one_of");
        match numbers {
            Some(n) => {
                let from = i64::from(n.from.0) + i64::from(narrow);
                let every = smt::rel(Rel::Le, Expr::int(from), c.clone());
                let below = listed.into_iter().filter(|(v, _)| *v < n.from);
                any(std::iter::once(every)
                    .chain(below.map(|(_, t)| is(t)))
                    .collect())
            }
            None => {
                if narrow {
                    listed.pop();
                }
                any(listed.into_iter().map(|(_, t)| is(t)).collect())
            }
        }
    }

    /// A fresh constant of `var`'s domain, for param `p`'s row.
    fn havoc(
        &self,
        cmds: &mut Vec<Command>,
        fresh: &mut impl FnMut(&mut Vec<Command>, VarId, u8) -> Expr,
        var: VarId,
        p: u8,
    ) -> Expr {
        let h = fresh(cmds, var, p);
        match self.key(var) {
            None => cmds.push(Command::Assert(self.in_domain(var, &h))),
            Some((parent, false)) => cmds.push(Command::Assert(not(eq(h.clone(), nil(parent))))),
            Some((_, true)) => {}
        }
        // A planted fault for `step_tv`: a havocked write held to the var's base.
        if planted("prove_havoc") {
            if let Ok(base) = self.value(var, self.ts.var(var).base) {
                cmds.push(Command::Assert(eq(h.clone(), base)));
            }
        }
        h
    }

    fn pred(&self, pred: &Pred, scope: &Scope) -> R<Expr> {
        Ok(match pred {
            Pred::True => Expr::bool(true),
            Pred::False => Expr::bool(false),
            Pred::Cmp(a, op, b) => {
                let (a, b) = (self.term(a, scope)?, self.term(b, scope)?);
                self.compare(&a, *op, &b)?
            }
            Pred::In(a, vs) => {
                let a = self.term(a, scope)?;
                let parts = vs
                    .iter()
                    .map(|v| self.compare(&a, CmpOp::Eq, &self.term(v, scope)?))
                    .collect::<R<Vec<_>>>()?;
                any(parts)
            }
            Pred::Not(p) => not(self.pred(p, scope)?),
            Pred::And(ps) => all(ps.iter().map(|p| self.pred(p, scope)).collect::<R<_>>()?),
            Pred::Or(ps) => any(ps.iter().map(|p| self.pred(p, scope)).collect::<R<_>>()?),
            Pred::Forall { entity, body } | Pred::Exists { entity, body } => {
                let b = bound(scope.bound.len(), *entity);
                let mut inner = Scope {
                    frame: scope.frame,
                    params: scope.params,
                    bound: scope.bound.clone(),
                    at_x: scope.at_x,
                };
                inner.bound.push(*entity);
                let body = self.pred(body, &inner)?;
                let present = self.present(*entity, scope.frame, &b);
                match pred {
                    Pred::Forall { .. } => smt::forall(vec![b], smt::implies(present, body)),
                    _ => smt::exists(vec![b], and(vec![present, body])),
                }
            }
            Pred::Total(total) => self.total(total, scope)?,
            Pred::Count {
                entity,
                body,
                op,
                n,
            } => {
                let at_least = |k: u16| self.at_least(*entity, body, k, scope);
                let n = u16::from(*n);
                match op {
                    CmpOp::Ge => at_least(n)?,
                    CmpOp::Gt => at_least(n + 1)?,
                    CmpOp::Le => not(at_least(n + 1)?),
                    CmpOp::Lt => not(at_least(n)?),
                    CmpOp::Eq => and(vec![at_least(n)?, not(at_least(n + 1)?)]),
                    CmpOp::Ne => not(and(vec![at_least(n)?, not(at_least(n + 1)?)])),
                }
            }
        })
    }

    /// "At least `k` present rows of `entity` satisfy `body`": `k` distinct rows, each
    /// present and satisfying it. The body reads its row as `b<depth>`; each witness binds that
    /// name with `let`. That is the count, not an approximation of it, in either polarity.
    /// Past `COUNT_WITNESSES` witnesses the formula is out of scope.
    fn at_least(&self, entity: EntId, body: &Pred, k: u16, scope: &Scope) -> R<Expr> {
        if k == 0 {
            return Ok(Expr::bool(true));
        }
        if k > COUNT_WITNESSES {
            return Err(Unsupported(format!(
                "a count of {k} or more rows (at most {COUNT_WITNESSES} unroll)"
            )));
        }
        let depth = scope.bound.len();
        let b = bound(depth, entity);
        let mut inner = Scope {
            frame: scope.frame,
            params: scope.params,
            bound: scope.bound.clone(),
            at_x: scope.at_x,
        };
        inner.bound.push(entity);
        let body = self.pred(body, &inner)?;
        let present = self.present(entity, scope.frame, &b);
        let witnesses: Vec<Expr> = (0..k)
            .map(|i| Expr::sym(format!("b{depth}_{i}"), Sort::Ent(entity)))
            .collect();
        let mut parts: Vec<Expr> = Vec::new();
        if k > 1 {
            parts.push(smt::distinct(witnesses.clone()));
        }
        let witnessed = and(vec![present, body]);
        parts.extend(
            witnesses
                .iter()
                .map(|w| smt::let_in(vec![(b.clone(), w.clone())], witnessed.clone())),
        );
        Ok(smt::exists(witnesses, all(parts)))
    }

    fn row(&self, at: At, scope: &Scope) -> (Expr, EntId, Frame) {
        let (name, e, frame) = match at {
            At::Param(p) => (usize::from(p), scope.params[usize::from(p)], Frame::Pre),
            At::Next(p) => (usize::from(p), scope.params[usize::from(p)], Frame::Post),
            At::Bound(b) => {
                let e = scope.bound[usize::from(b)];
                if scope.at_x && b == 0 {
                    return (Expr::sym("x", Sort::Ent(e)), e, scope.frame);
                }
                return (bound(usize::from(b), e), e, scope.frame);
            }
        };
        (param(name, e), e, frame)
    }

    fn term(&self, term: &Term, scope: &Scope) -> R<Op> {
        Ok(match term {
            Term::Slot { var, at } => {
                let (row, _, frame) = self.row(*at, scope);
                Op::Var(
                    self.read(*var, frame, &row),
                    self.ts.var(*var).domain.clone(),
                )
            }
            Term::Lit(v) => Op::Lit(*v),
            Term::Int(n) => Op::Num(Expr::int(*n)),
            Term::Index(at) => {
                let (row, e, _) = self.row(*at, scope);
                Op::Row(row, e)
            }
            Term::Now => Op::Num(now(scope.frame)),
            Term::Arith(a) => {
                Enc::arith(&self.term(&a.lhs, scope)?, a.op, &self.term(&a.rhs, scope)?)?
            }
        })
    }

    /// `expr::calculated` over terms: null when either operand is, and otherwise the number
    /// they make, with no top.
    fn arith(lhs: &Op, op: ArithOp, rhs: &Op) -> R<Op> {
        // (is null, when it can be; number)
        let num = |o: &Op| match o {
            Op::Num(n) => Ok((None, n.clone())),
            Op::NullNum(null, n) => Ok((Some(null.clone()), n.clone())),
            Op::Var(v, Domain::Int(_)) => Ok((None, v.clone())),
            Op::Var(v, Domain::NullableInt(_)) => Ok((
                Some(eq(v.clone(), Expr::int(0))),
                smt::sub(v.clone(), Expr::int(1)),
            )),
            Op::Var(..) | Op::Lit(_) | Op::Row(..) => {
                Err(Unsupported("arithmetic over no number".to_string()))
            }
        };
        let ((ln, l), (rn, r)) = (num(lhs)?, num(rhs)?);
        // A planted fault for the tests of `compare_tv`: `-` written as `+`.
        #[cfg(not(kani))]
        let op = match op {
            ArithOp::Sub if crate::lifecycle::planted::dropped("prove_arith") => ArithOp::Add,
            op => op,
        };
        let n = match op {
            ArithOp::Add => smt::add(l, r),
            ArithOp::Sub => smt::sub(l, r),
            ArithOp::Mul => smt::mul(l, r),
        };
        let mut nulls: Vec<Expr> = ln.into_iter().chain(rn).collect();
        Ok(match nulls.len() {
            0 => Op::Num(n),
            1 => Op::NullNum(nulls.remove(0), n),
            _ => Op::NullNum(or(nulls), n),
        })
    }

    /// `expr::compare` over terms: a key against a row, then numbers (where `null` equals only
    /// `null` and is never ordered), then domain indices.
    fn compare(&self, lhs: &Op, op: CmpOp, rhs: &Op) -> R<Expr> {
        fn unsupported<T>(what: &str) -> R<T> {
            Err(Unsupported(what.to_string()))
        }
        // A planted fault for the tests of `compare_tv`: `<` written as `<=`.
        #[cfg(not(kani))]
        if op == CmpOp::Lt && crate::lifecycle::planted::dropped("prove_compare") {
            return self.compare(lhs, CmpOp::Le, rhs);
        }
        if let (Op::Row(row, e), Op::Var(v, d)) | (Op::Var(v, d), Op::Row(row, e)) = (lhs, rhs) {
            return match d {
                Domain::Instance { parent, .. } if parent == e => {
                    let same = eq(v.clone(), row.clone());
                    Ok(match op {
                        CmpOp::Eq => same,
                        CmpOp::Ne => not(same),
                        _ => Expr::bool(false),
                    })
                }
                _ => unsupported("a row compared with a value that is not its key"),
            };
        }
        // The build asks whether arithmetic is null of the columns it reads, and compares it
        // with numbers alone.
        if let (Op::NullNum(..), o) | (o, Op::NullNum(..)) = (lhs, rhs) {
            let number = match o {
                Op::Num(_) | Op::NullNum(..) => true,
                Op::Var(_, d) => d.is_numeric(),
                Op::Lit(_) | Op::Row(..) => false,
            };
            if !number {
                return unsupported("arithmetic compared with a value of a domain");
            }
        }
        let numeric = |o: &Op| match o {
            Op::Var(_, d) if d.is_numeric() => Some(d.clone()),
            _ => None,
        };
        let domain = numeric(lhs).or_else(|| numeric(rhs));
        let is_num = |o: &Op| matches!(o, Op::Num(_) | Op::NullNum(..));
        if domain.is_some() || is_num(lhs) || is_num(rhs) {
            // (is null, number)
            let num = |o: &Op| -> R<(Expr, Expr)> {
                let no = Expr::bool(false);
                Ok(match o {
                    Op::Num(n) => (no, n.clone()),
                    Op::NullNum(null, n) => (null.clone(), n.clone()),
                    Op::Row(..) => return unsupported("a row compared as a number"),
                    // A var reads through its own numeric domain, else the other side's.
                    Op::Var(_, Domain::Instance { .. }) => {
                        return unsupported("a key compared as a number")
                    }
                    Op::Var(v, _) => match numeric(o).or(domain.clone()) {
                        Some(Domain::NullableInt(_)) => (
                            eq(v.clone(), Expr::int(0)),
                            smt::sub(v.clone(), Expr::int(1)),
                        ),
                        _ => (no, v.clone()),
                    },
                    Op::Lit(v) => match &domain {
                        Some(d) => match d.number(*v) {
                            Some(n) => (no, Expr::int(n)),
                            None => (Expr::bool(true), Expr::int(0)),
                        },
                        None => (no, Expr::int(i64::from(v.0))),
                    },
                })
            };
            let ((ln, l), (rn, r)) = (num(lhs)?, num(rhs)?);
            let both = and(vec![not(ln.clone()), not(rn.clone())]);
            let equal = || {
                let nulls = and(vec![ln.clone(), rn.clone()]);
                or(vec![
                    nulls,
                    and(vec![both.clone(), eq(l.clone(), r.clone())]),
                ])
            };
            return Ok(match op {
                CmpOp::Eq => equal(),
                CmpOp::Ne => not(equal()),
                _ => and(vec![both.clone(), ordered(op, l.clone(), r.clone())]),
            });
        }
        // Domain indices; a key's values are rows of its parent.
        let key = |o: &Op| match o {
            Op::Var(_, Domain::Instance { parent, optional }) => Some((*parent, *optional)),
            _ => None,
        };
        let id = |o: &Op, other: Option<(EntId, bool)>| -> R<Option<(Expr, EntId, bool)>> {
            Ok(match (o, other) {
                (Op::Var(v, Domain::Instance { parent, optional }), _) => {
                    Some((v.clone(), *parent, *optional))
                }
                (Op::Row(r, e), _) => Some((r.clone(), *e, false)),
                (Op::Lit(v), Some((parent, optional))) => {
                    let key = Domain::Instance { parent, optional };
                    Some((value_term(&key, *v)?, parent, optional))
                }
                _ => None,
            })
        };
        let (li, ri) = (id(lhs, key(rhs))?, id(rhs, key(lhs))?);
        match (li, ri) {
            // An unlinked key is `nil` of its parent, whether or not the other is optional.
            (Some((l, le, _)), Some((r, re, _))) => {
                if le != re {
                    return unsupported("keys to different parents compared");
                }
                let same = eq(l, r);
                match op {
                    CmpOp::Eq => Ok(same),
                    CmpOp::Ne => Ok(not(same)),
                    _ => unsupported("rows compared by order"),
                }
            }
            (None, None) => {
                let index = |o: &Op| match o {
                    Op::Var(v, _) => v.clone(),
                    Op::Lit(v) => Expr::int(i64::from(v.0)),
                    Op::Num(n) | Op::NullNum(_, n) => n.clone(),
                    Op::Row(r, _) => r.clone(),
                };
                Ok(match op {
                    CmpOp::Ne => not(eq(index(lhs), index(rhs))),
                    _ => ordered(op, index(lhs), index(rhs)),
                })
            }
            _ => unsupported("a key compared with a plain value"),
        }
    }
}

fn ordered(op: CmpOp, a: Expr, b: Expr) -> Expr {
    match op {
        CmpOp::Eq => eq(a, b),
        CmpOp::Ne => smt::distinct(vec![a, b]),
        CmpOp::Lt => smt::rel(Rel::Lt, a, b),
        CmpOp::Le => smt::rel(Rel::Le, a, b),
        CmpOp::Gt => smt::rel(Rel::Gt, a, b),
        CmpOp::Ge => smt::rel(Rel::Ge, a, b),
    }
}

/// The conjunction of `parts`: `true` for none, the part itself for one.
fn all(parts: Vec<Expr>) -> Expr {
    match parts.len() {
        0 => Expr::bool(true),
        1 => parts.into_iter().next().unwrap(),
        _ => and(parts),
    }
}

/// The disjunction of `parts`: `false` for none, the part itself for one.
fn any(parts: Vec<Expr>) -> Expr {
    match parts.len() {
        0 => Expr::bool(false),
        1 => parts.into_iter().next().unwrap(),
        _ => or(parts),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::types::Bounds;

    #[test]
    fn a_key_against_a_nullable_number_is_unsupported() {
        let ts = TransitionSystem::empty(Bounds::VERIFY);
        let enc = Enc::of(&ts);
        let parent = EntId::at(0);
        let key = Op::Var(
            Expr::sym("k", Sort::Ent(parent)),
            Domain::Instance {
                parent,
                optional: true,
            },
        );
        let n = Op::Var(
            Expr::sym("n", Sort::Int),
            Domain::NullableInt(crate::lifecycle::types::Ints::up_to(5)),
        );
        for (l, r) in [(&key, &n), (&n, &key)] {
            assert!(enc.compare(l, CmpOp::Eq, r).is_err());
        }
    }

    /// Every count operator, and an Int literal below zero, which no sample reaches: the text
    /// the `format!` encoder wrote for them (#426).
    #[test]
    fn counts_and_negative_numbers_print_as_before() {
        let ts = crate::lifecycle::tests::system_from(
            "entity Member \"m\" {\n  id: Int @pk\n}\n\
             entity Loan \"l\" {\n  id: Int @pk\n  status: Enum(open, closed) @default(open)\n}\n\
             usecase Join \"j\"\nusecase Borrow \"b\"\n\
             creates(Join, Member)\ncreates(Borrow, Loan)\nupdates(Borrow, Member)\n\
             relate(Loan, Member, 0..3:1)\n\
             invariant(Member).at_most(3, Loan.status == open)\n",
            Bounds::VERIFY,
        );
        let inv = ts
            .invariants()
            .iter()
            .find(|i| matches!(i.body, Pred::Count { .. }))
            .expect("a count rule");
        let Pred::Count { entity, body, .. } = &inv.body else {
            unreachable!()
        };
        let enc = Enc::of(&ts);
        let scope = Scope {
            frame: Frame::Pre,
            params: &[],
            bound: inv.binders.clone(),
            at_x: false,
        };
        let al = |k| enc.at_least(*entity, body, k, &scope).unwrap().to_string();
        let count = |op| {
            let p = Pred::Count {
                entity: *entity,
                body: body.clone(),
                op,
                n: 2,
            };
            enc.pred(&p, &scope).unwrap().to_string()
        };
        assert_eq!(count(CmpOp::Ge), al(2));
        assert_eq!(count(CmpOp::Gt), al(3));
        assert_eq!(count(CmpOp::Le), format!("(not {})", al(3)));
        assert_eq!(count(CmpOp::Lt), format!("(not {})", al(2)));
        assert_eq!(count(CmpOp::Eq), format!("(and {} (not {}))", al(2), al(3)));
        assert_eq!(
            count(CmpOp::Ne),
            format!("(not (and {} (not {})))", al(2), al(3))
        );
        assert!(al(2).starts_with("(exists ((b1_0 E"), "{}", al(2));
        assert_eq!(al(0), "true");
        assert!(enc.at_least(*entity, body, 9, &scope).is_err());
        let Op::Num(n) = enc.term(&Term::Int(-5), &scope).unwrap() else {
            panic!()
        };
        assert_eq!(n.to_string(), "(- 5)");
    }

    #[test]
    fn an_empty_disjunction_is_false() {
        assert_eq!(any(Vec::new()).to_string(), "false");
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::lifecycle::types::{ModelRef, Site};

    /// The largest domain and the largest `from`.
    const SIZE: u8 = 4;
    const FROM: u8 = 3;

    /// What the step may write for a choice: within the run's domain the values the native
    /// step forks on (`explore/moves.rs::each_successor`, one successor per value listed), and
    /// past its top every number from `from` (`Numbers`), since a proof holds for every Int
    /// range.
    fn admitted(values: &[bool], numbers: &Option<Numbers>, size: u8, c: u8) -> bool {
        match c < size {
            true => values[usize::from(c)],
            false => numbers.as_ref().is_some_and(|n| Value(c) >= n.from),
        }
    }

    /// `one_of` holds of a candidate exactly when the choice admits it. The choice is one the
    /// builder makes for a non-key column of a domain up to `SIZE` values: any non-empty set of
    /// listed values and, for a choice of every number from `from` (`present` from 1, a copy from 0),
    /// beside them the expansion of the numbers from `from` to the top, as
    /// `build/sets.rs::guarded_set` joins a `.when`-guarded `null` and a `.when`-guarded
    /// `present` of one column. The `.when` conditions are guards of the action, not part of
    /// the choice, and a key column's values are not numbers.
    #[kani::proof]
    #[kani::unwind(6)]
    fn one_of_admits_what_the_step_forks_on() {
        let size: u8 = kani::any();
        kani::assume((1..=SIZE).contains(&size));
        let numbers = kani::any::<bool>().then(|| {
            let from: u8 = kani::any();
            kani::assume(from <= FROM);
            Numbers {
                from: Value(from),
                conds: Vec::new(),
                site: Site {
                    fact: ModelRef::ColumnEffect(0),
                    span: None,
                },
            }
        });
        // The list: `SIZE` values of the domain, so a set of up to `SIZE` values with
        // repeats, holding the expansion of the numbers. A list of fixed length keeps CBMC
        // from tracking a list of every length; a repeat changes no set `one_of` reads.
        let mut values = [false; SIZE as usize];
        let mut terms = Vec::with_capacity(usize::from(SIZE));
        for _ in 0..SIZE {
            let v: u8 = kani::any();
            kani::assume(v < size);
            values[usize::from(v)] = true;
            terms.push((Value(v), Expr::int(i64::from(v))));
        }
        if let Some(n) = &numbers {
            kani::assume((n.from.0..size).all(|v| values[usize::from(v)]));
        }
        let listed_below = numbers
            .as_ref()
            .is_some_and(|n| (0..n.from.0.min(size)).any(|v| values[usize::from(v)]));
        let encoded = Enc::one_of(&numbers, terms, &Expr::sym("c", Sort::Int));

        let c: u8 = kani::any();
        let holds = encoded.holds_at("c", i64::from(c));
        assert_eq!(holds, admitted(&values, &numbers, size, c));

        kani::cover!(listed_below && holds && numbers.as_ref().is_some_and(|n| Value(c) < n.from));
        kani::cover!(numbers.is_none() && holds);
        kani::cover!(numbers.is_none() && !holds);
        kani::cover!(c >= size && holds);
        kani::cover!(c < size && !holds);
        kani::cover!(true, "harness end");
    }
}
