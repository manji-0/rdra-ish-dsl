//! A built system in the slot syntax of `proofs/lean/RdraIsh/SymActions.lean`, as one
//! certificate for the Lean checker of proofs/lean (`lake exe syntax-check`,
//! `RdraIsh/SyntaxCert.lean`, sound by `RdraIsh/SyntaxCheck.lean::check_sound`): what
//! `slot_syntax_faults` reads (each action's params, guards and effects) and what `Hyp` reads
//! (the classes `Group::of` forms and lets move, each entity's class and birth, each owner's
//! parent, base and start). The test `dump_syntax_certificates` writes one per built system.
//!
//! The dump renames and does not judge: it calls none of `slot_syntax_faults`' helpers, and
//! the Lean checker computes each reference's entity itself. Ids are positions: an entity
//! by `EntId::index`, a class by its index in `Group::classes`, an action by its index, a
//! column by its position among the vars of a row that are not its existence (`Column`,
//! `Prop`, `Run`, `Raised`, in var order), an owner by its position among the `Owner` vars.
//! What it renames:
//!
//! - `At::Bound(b)` under `depth` quantifiers becomes `["b", depth - 1 - b]` (the code counts
//!   outermost first, Lean's `refEnt` innermost first); a `b` past `depth` stays as it is,
//!   which no quantifier has in Lean either;
//! - `And` and `Or` of a list become right-nested binary ones, `True` and `False` when empty;
//! - `Gt` and `Ge` become `Lt` and `Le` with the operands swapped; a `Count` with `Ge` or `Gt`
//!   becomes `Not` of one with `Lt` or `Le`;
//! - `Term::Index(at)` becomes `index e at` with `e` the entity of the param or quantifier
//!   `at` names (one past the last entity when there is none, which `twf` then rejects);
//! - an optional owner holds `null` as value 0 and slot `k` as `k + 1` (`Domain::Instance`):
//!   its base, a literal compared with it, a literal written to it and a value chosen for it
//!   become `null` or `k`; any other literal and an `Int` stay as they are;
//! - `Assign` becomes `setCol` (a literal to a column), `copyCol` (a param's slot to a
//!   column), `setOwnLit` or `setOwn`; `Choose` becomes `chooseCol` or `chooseOwn` over its
//!   values; `Transition` becomes `trans` over its arms.
//!
//! What the syntax has no form for goes to `outside`, which the checker rejects: a slot term
//! or a write of an existence or the clock, an owner `Transition`, a negative `Int`.

use serde_json::{json, Value as Json};

use crate::lifecycle::explore::symmetry::Group;
use crate::lifecycle::types::{
    At, Birth, CmpOp, Domain, Effect, EntId, Param, ParamRole, Pred, Rhs, Start, Term, VarId,
    VarKind,
};
use crate::lifecycle::TransitionSystem;

/// What a var is in the slot syntax.
#[derive(Clone, Copy)]
enum Slot {
    Col(usize),
    /// An owner, and whether it is optional.
    Own(usize, bool),
    /// An existence or the clock.
    None,
}

struct Dump<'a> {
    ts: &'a TransitionSystem,
    slot: Vec<Slot>,
    outside: Vec<String>,
    /// For a check: the first binder's param, and how many binders there are. A guard has
    /// none.
    base: usize,
    top: usize,
    /// The checks the syntax has no form for (a slot term of an existence, as a presence
    /// goal reads): they are left out of `checks`, and their reads stay read.
    unchecked: Vec<String>,
}

fn op(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "eq",
        CmpOp::Ne => "ne",
        CmpOp::Lt | CmpOp::Gt => "lt",
        CmpOp::Le | CmpOp::Ge => "le",
    }
}

/// A right-nested binary `and` or `or`, `unit` when empty.
fn nest(tag: &str, unit: Json, mut parts: Vec<Json>) -> Json {
    let Some(mut out) = parts.pop() else {
        return unit;
    };
    while let Some(p) = parts.pop() {
        out = json!([tag, p, out]);
    }
    out
}

impl Dump<'_> {
    fn reference(&self, at: At, depth: usize) -> Json {
        match at {
            At::Param(p) => json!(["p", p]),
            At::Next(p) => json!(["n", p]),
            At::Bound(b) if usize::from(b) < self.top => json!(["p", self.base + usize::from(b)]),
            At::Bound(b) => {
                let b = usize::from(b);
                json!(["b", if b < depth { depth - 1 - b } else { b }])
            }
        }
    }

    /// Whether `t` is a slot of an optional owner.
    fn optional_owner(&self, t: Option<&Term>) -> bool {
        matches!(t, Some(Term::Slot { var, .. }) if matches!(self.slot[var.index()], Slot::Own(_, true)))
    }

    /// A term; `other` is the term it is compared with, which says how a literal reads.
    fn term(&mut self, t: &Term, other: Option<&Term>, params: &[Param], ctx: &[EntId]) -> Json {
        let depth = ctx.len();
        match *t {
            Term::Slot { var, at } => match self.slot[var.index()] {
                Slot::Col(c) => json!(["col", c, self.reference(at, depth)]),
                Slot::Own(o, _) => json!(["own", o, self.reference(at, depth)]),
                Slot::None => {
                    let what = format!("a slot term of {}", self.ts.var_name(var));
                    self.outside.push(what);
                    json!(["null"])
                }
            },
            Term::Lit(v) if self.optional_owner(other) => match v.0 {
                0 => json!(["null"]),
                k => json!(["lit", k - 1]),
            },
            Term::Lit(v) => json!(["lit", v.0]),
            Term::Int(i) => match u64::try_from(i) {
                Ok(i) => json!(["lit", i]),
                Err(_) => {
                    self.outside.push(format!("the Int literal {i}"));
                    json!(["null"])
                }
            },
            Term::Index(at) => {
                let entity = match at {
                    At::Param(p) | At::Next(p) => params.get(usize::from(p)).map(|q| q.entity),
                    At::Bound(b) => ctx.get(usize::from(b)).copied(),
                };
                let e = entity.map_or(self.ts.entities().len(), EntId::index);
                json!(["index", e, self.reference(at, depth)])
            }
            Term::Now => json!(["now"]),
        }
    }

    /// A predicate under the quantifiers `ctx`, outermost first.
    fn pred(&mut self, p: &Pred, params: &[Param], ctx: &mut Vec<EntId>) -> Json {
        match p {
            Pred::True => json!(["tt"]),
            Pred::False => json!(["ff"]),
            Pred::Cmp(x, o, y) => {
                let (x, y) = match o {
                    CmpOp::Gt | CmpOp::Ge => (y, x),
                    _ => (x, y),
                };
                let tx = self.term(x, Some(y), params, ctx);
                let ty = self.term(y, Some(x), params, ctx);
                json!(["cmp", tx, op(*o), ty])
            }
            Pred::In(x, ys) => {
                let tx = self.term(x, ys.first(), params, ctx);
                let tys: Vec<Json> = ys
                    .iter()
                    .map(|y| self.term(y, Some(x), params, ctx))
                    .collect();
                json!(["in", tx, tys])
            }
            Pred::Not(q) => json!(["not", self.pred(q, params, ctx)]),
            Pred::And(ps) => {
                let parts = ps.iter().map(|q| self.pred(q, params, ctx)).collect();
                nest("and", json!(["tt"]), parts)
            }
            Pred::Or(ps) => {
                let parts = ps.iter().map(|q| self.pred(q, params, ctx)).collect();
                nest("or", json!(["ff"]), parts)
            }
            Pred::Forall { entity, body }
            | Pred::Exists { entity, body }
            | Pred::Count { entity, body, .. } => {
                ctx.push(*entity);
                let b = self.pred(body, params, ctx);
                ctx.pop();
                let e = entity.index();
                match p {
                    Pred::Forall { .. } => json!(["all", e, b]),
                    Pred::Exists { .. } => json!(["any", e, b]),
                    Pred::Count { op: o, n, .. } => match o {
                        CmpOp::Ge | CmpOp::Gt => json!([
                            "not",
                            [
                                "count",
                                e,
                                b,
                                op(match o {
                                    CmpOp::Ge => CmpOp::Lt,
                                    _ => CmpOp::Le,
                                }),
                                n
                            ]
                        ]),
                        _ => json!(["count", e, b, op(*o), n]),
                    },
                    _ => unreachable!("a quantifier"),
                }
            }
        }
    }

    /// A value of an owner: `null` or a slot.
    fn owner_value(optional: bool, v: u8) -> Json {
        match (optional, v) {
            (true, 0) => Json::Null,
            (true, k) => json!(k - 1),
            (false, k) => json!(k),
        }
    }

    fn effect(&mut self, e: &Effect) -> Json {
        let outside = |dump: &mut Self, what: String| {
            dump.outside.push(what);
            json!(["tick"])
        };
        match e {
            Effect::Create { param } => json!(["create", param]),
            Effect::Delete { param } => json!(["delete", param]),
            Effect::Tick => json!(["tick"]),
            Effect::Assign {
                var, param, rhs, ..
            } => match (self.slot[var.index()], rhs) {
                (Slot::Col(c), Rhs::Lit(v)) => json!(["setCol", c, param, v.0]),
                (Slot::Col(c), Rhs::Param(q)) => json!(["copyCol", c, param, q]),
                (Slot::Own(o, opt), Rhs::Lit(v)) => {
                    json!(["setOwnLit", o, param, Self::owner_value(opt, v.0)])
                }
                (Slot::Own(o, _), Rhs::Param(q)) => json!(["setOwn", o, param, q]),
                (Slot::None, _) => {
                    let what = format!("a write of {}", self.ts.var_name(*var));
                    outside(self, what)
                }
            },
            Effect::Transition {
                var, param, arms, ..
            } => match self.slot[var.index()] {
                Slot::Col(c) => {
                    let arms: Vec<Json> = arms.iter().map(|a| json!([a.from.0, a.to.0])).collect();
                    json!(["trans", c, param, arms])
                }
                Slot::Own(..) | Slot::None => {
                    let what = format!("a Transition of {}", self.ts.var_name(*var));
                    outside(self, what)
                }
            },
            Effect::Choose {
                var, param, values, ..
            } => match self.slot[var.index()] {
                Slot::Col(c) => {
                    let vs: Vec<u8> = values.iter().map(|v| v.value.0).collect();
                    json!(["chooseCol", c, param, vs])
                }
                Slot::Own(o, opt) => {
                    let vs: Vec<Json> = (values.iter())
                        .map(|v| Self::owner_value(opt, v.value.0))
                        .collect();
                    json!(["chooseOwn", o, param, vs])
                }
                Slot::None => {
                    let what = format!("a choice of {}", self.ts.var_name(*var));
                    outside(self, what)
                }
            },
        }
    }
}

impl Dump<'_> {
    /// A predicate outside guards, read on one state with the rows `params` and then
    /// `binders` bound: a binder becomes the param after the last of `params`.
    fn check(
        &mut self,
        what: &str,
        pred: &Pred,
        params: &[Param],
        binders: &[EntId],
    ) -> Option<Json> {
        (self.base, self.top) = (params.len(), binders.len());
        let met = self.outside.len();
        let p = self.pred(pred, params, &mut binders.to_vec());
        (self.base, self.top) = (0, 0);
        if self.outside.len() > met {
            let why = self.outside.split_off(met).join(", ");
            self.unchecked.push(format!("{what}: {why}"));
            return None;
        }
        let rows: Vec<usize> = (params.iter().map(|q| q.entity.index()))
            .chain(binders.iter().map(|e| e.index()))
            .collect();
        Some(json!([rows, p]))
    }

    /// Every predicate outside guards that a verdict reads: invariants and their premises,
    /// `after` assertions, and the predicates of properties and `can_reach`.
    fn checks(&mut self) -> Vec<Json> {
        let ts = self.ts;
        let mut out = Vec::new();
        for inv in ts.invariants() {
            out.extend(self.check(&inv.name, &inv.body, &[], &inv.binders));
            for premise in &inv.premises {
                out.extend(self.check(&inv.name, &premise.pred, &[], &inv.binders));
            }
        }
        for a in ts.after_asserts() {
            for step in &a.steps {
                let params = &ts.actions()[step.act.index()].params;
                out.extend(self.check(&a.name, &step.post, params, &step.binders));
            }
        }
        for p in ts.properties() {
            for pred in p.preds() {
                out.extend(self.check(&p.name, pred, &[], &p.binders));
            }
        }
        for r in ts.reach_properties() {
            for pred in r.preds() {
                out.extend(self.check(&r.name, pred, &[], &r.binders));
            }
        }
        out
    }
}

fn role(r: ParamRole) -> Json {
    match r {
        ParamRole::New => json!("new"),
        ParamRole::Existing => json!("existing"),
        ParamRole::Parent { .. } => json!("parent"),
        ParamRole::Triggered => json!("triggered"),
        ParamRole::Earlier { step } => json!(["earlier", step]),
    }
}

impl TransitionSystem {
    /// The state's layout (where each entity's existence, each column of `cols` and each
    /// owner of `owners` starts, the bytes of no entity, the state's length), and
    /// `Group::apply` on four states of each row's domain, each under a permutation of every
    /// class's slots drawn at random and under the rotation of every class by one slot.
    #[allow(clippy::type_complexity)]
    fn apply_samples(
        &self,
        group: &Group,
        cols: &[VarId],
        owners: &[VarId],
    ) -> (
        (Vec<usize>, Vec<usize>, Vec<usize>, Vec<usize>, usize),
        Vec<Json>,
    ) {
        let exoff: Vec<usize> = self
            .entities()
            .iter()
            .map(|e| self.offset(e.exists))
            .collect();
        let coff: Vec<usize> = cols.iter().map(|v| self.offset(*v)).collect();
        let ooff: Vec<usize> = owners.iter().map(|v| self.offset(*v)).collect();
        let free: Vec<usize> = (self.var_ids())
            .filter(|v| self.var(*v).kind.entity().is_none())
            .map(|v| self.offset(v))
            .collect();
        let len: usize = self
            .var_ids()
            .map(|v| self.slots_of(&self.var(v).kind))
            .sum();
        // A fixed linear congruential sequence, so the dump is the same on every run.
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d ^ len as u64;
        let mut next = |m: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % m.max(1)
        };
        let mut samples = Vec::new();
        for _ in 0..4 {
            let mut s = vec![0u8; len];
            for v in self.var_ids() {
                let size = self.var(v).domain.size(self);
                for k in 0..self.slots_of(&self.var(v).kind) {
                    s[self.offset(v) + k] = u8::try_from(next(size)).expect("a byte");
                }
            }
            let mut drawn = Vec::new();
            let mut rotated = Vec::new();
            for class in &group.classes {
                let mut p: Vec<u8> = (0..class.slots)
                    .map(|k| u8::try_from(k).expect("a slot"))
                    .collect();
                for i in (1..p.len()).rev() {
                    p.swap(i, next(i + 1));
                }
                drawn.extend(p);
                rotated.extend(
                    (0..class.slots).map(|k| u8::try_from((k + 1) % class.slots).expect("a slot")),
                );
            }
            for perm in [drawn, rotated] {
                let mut out = vec![0u8; len];
                group.apply(&perm, &s, &mut out);
                samples.push(json!([perm, s, out]));
            }
        }
        ((exoff, coff, ooff, free, len), samples)
    }

    /// The system's certificate for `lake exe syntax-check` (see the module's doc).
    pub(crate) fn syntax_certificate(&self) -> Json {
        let (mut cols, mut owners) = (Vec::new(), Vec::new());
        let slot: Vec<Slot> = (self.var_ids())
            .map(|v| match self.var(v).kind {
                VarKind::Column { .. }
                | VarKind::Prop { .. }
                | VarKind::Run { .. }
                | VarKind::Raised { .. } => {
                    cols.push(v);
                    Slot::Col(cols.len() - 1)
                }
                VarKind::Owner { .. } => {
                    owners.push(v);
                    let optional =
                        matches!(self.var(v).domain, Domain::Instance { optional: true, .. });
                    Slot::Own(owners.len() - 1, optional)
                }
                VarKind::Exists(_) | VarKind::Now => Slot::None,
            })
            .collect();
        let group = Group::of(self);
        let entity_of = |v: &VarId| match self.var(*v).kind {
            VarKind::Column { entity, .. }
            | VarKind::Prop { entity, .. }
            | VarKind::Run { entity, .. }
            | VarKind::Raised { entity, .. } => entity.index(),
            _ => unreachable!("a column"),
        };
        let owner = |v: &VarId| match (&self.var(*v).kind, &self.var(*v).domain) {
            (VarKind::Owner { child, parent, .. }, Domain::Instance { optional, .. }) => {
                (child.index(), parent.index(), *optional)
            }
            _ => unreachable!("an owner"),
        };
        let mut dump = Dump {
            ts: self,
            slot,
            outside: Vec::new(),
            base: 0,
            top: 0,
            unchecked: Vec::new(),
        };
        let (mut params, mut guards, mut effs) = (Vec::new(), Vec::new(), Vec::new());
        for a in &self.actions {
            let ps: Vec<Json> = (a.params.iter())
                .map(|p| json!([p.entity.index(), role(p.role)]))
                .collect();
            params.push(ps);
            let gs: Vec<Json> = (a.guards.iter())
                .map(|g| dump.pred(&g.pred, &a.params, &mut Vec::new()))
                .collect();
            guards.push(gs);
            let es: Vec<Json> = a.effects.iter().map(|e| dump.effect(e)).collect();
            effs.push(es);
        }
        let checks = dump.checks();
        let (layout, samples) = self.apply_samples(&group, &cols, &owners);
        json!({
            "exoff": layout.0,
            "coff": layout.1,
            "ooff": layout.2,
            "free": layout.3,
            "len": layout.4,
            "samples": samples,
            "checks": checks,
            "unchecked": dump.unchecked,
            "n": group.classes.iter().map(|c| c.slots).collect::<Vec<_>>(),
            "moves": group.classes.iter().map(|c| c.moves).collect::<Vec<_>>(),
            "cls": group.class_of,
            "pre": self.entities().iter().map(|e| e.birth == Birth::PreExisting).collect::<Vec<_>>(),
            "cent": cols.iter().map(entity_of).collect::<Vec<_>>(),
            "cbase": cols.iter().map(|v| self.var(*v).base.0).collect::<Vec<_>>(),
            "child": owners.iter().map(|v| owner(v).0).collect::<Vec<_>>(),
            "par": owners.iter().map(|v| owner(v).1).collect::<Vec<_>>(),
            "opt": owners.iter().map(|v| owner(v).2).collect::<Vec<_>>(),
            "obase": owners.iter().map(|v| Dump::owner_value(owner(v).2, self.var(*v).base.0)).collect::<Vec<_>>(),
            "ostart": owners.iter().map(|v| match self.var(*v).start {
                Start::Base => "base",
                Start::Any => "any",
                Start::Identity => "identity",
            }).collect::<Vec<_>>(),
            "params": params,
            "guards": guards,
            "effs": effs,
            "outside": dump.outside,
        })
    }
}
