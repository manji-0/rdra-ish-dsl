//! A built system in the slot syntax of `proofs/lean/RdraIsh/SymActions.lean`, as one
//! certificate for the Lean checker of proofs/lean (`lake exe syntax-check`,
//! `RdraIsh/SyntaxCert.lean`, sound by `RdraIsh/SyntaxCheck.lean::check_sound`): what
//! `slot_syntax_faults` reads (each action's params, guards and effects) and the declarations they
//! name (each entity's slots and birth, each owner's parent, base and start). The test
//! `dump_syntax_certificates` writes one per built system.
//!
//! The dump renames and does not judge: it calls none of `slot_syntax_faults`' helpers, and
//! the Lean checker computes each reference's entity itself. Ids are positions: an entity
//! by `EntId::index`, which is its class of slots too, an action by its index, a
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
//! - a comparison with arithmetic in it (`Term::Arith`) becomes `calc` of the slots, rows and
//!   clock its two sides read: Lean takes its value to be some function of what they hold,
//!   so the numbers and the operators, which no proof reads, are not in the certificate;
//! - a total (`Pred::Total`) becomes `total` of its one or two addends' conditions (the second `ff` when
//!   it has one), the slots its amounts read, and those of the term it is compared with. Lean takes
//!   what a row is worth, and the comparison, to be some functions of these;
//! - an optional owner holds `null` as value 0 and slot `k` as `k + 1` (`Domain::Instance`):
//!   its base, a literal compared with it, a literal written to it and a value chosen for it
//!   become `null` or `k`; any other literal and an `Int` stay as they are;
//! - `Assign` becomes `setCol` (a literal to a column), `copyCol` (a param's slot to a
//!   column), `setOwnLit` or `setOwn`; `Choose` becomes `chooseCol` or `chooseOwn` over its
//!   values; `Transition` becomes `trans` over its arms;
//! - `Each` becomes one `each` for each column it sets or adds to. Lean's match relates the row
//!   written, the inner quantifier, to the row that gives it a value, the outer one: they are
//!   the same row for a column it sets, and the row that the param or the key names for a sum.
//!   Lean takes the new value to be some function of the old one and the amounts.
//!
//! What the syntax has no form for goes to `outside`, which the checker rejects: a slot term
//! or a write of an existence or the clock, an owner `Transition`, a negative `Int`.

use serde_json::{json, Value as Json};

use crate::lifecycle::types::{
    At, Birth, CmpOp, Domain, Each, Effect, EntId, Param, ParamRole, Pred, Rhs, Start, SumRow,
    Term, VarId, VarKind,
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
            Term::Arith(_) => {
                self.outside
                    .push("arithmetic outside a comparison".to_string());
                json!(["null"])
            }
        }
    }

    /// A comparison with arithmetic among `terms`, as the terms its value is a function of.
    fn calc(&mut self, terms: &[&Term], params: &[Param], ctx: &[EntId]) -> Json {
        json!(["calc", self.leaves(terms, params, ctx)])
    }

    /// The slots, rows and clock that `terms` read.
    fn leaves(&mut self, terms: &[&Term], params: &[Param], ctx: &[EntId]) -> Vec<Json> {
        (terms.iter())
            .flat_map(|t| t.leaves())
            .filter(|t| !matches!(t, Term::Int(_) | Term::Lit(_)))
            .map(|t| self.term(t, None, params, ctx))
            .collect()
    }

    /// A predicate under the quantifiers `ctx`, outermost first.
    fn pred(&mut self, p: &Pred, params: &[Param], ctx: &mut Vec<EntId>) -> Json {
        let calculated = |t: &Term| matches!(t, Term::Arith(_));
        match p {
            Pred::Cmp(x, _, y) if calculated(x) || calculated(y) => self.calc(&[x, y], params, ctx),
            Pred::In(x, ys) if calculated(x) || ys.iter().any(calculated) => {
                let terms: Vec<&Term> = std::iter::once(x).chain(ys).collect();
                self.calc(&terms, params, ctx)
            }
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
            Pred::Total(total) => {
                let than = self.leaves(&[&total.than], params, ctx);
                ctx.push(total.entity);
                let mut of: Vec<Json> = (total.addends.iter())
                    .map(|a| self.pred(&a.of, params, ctx))
                    .collect();
                let amounts: Vec<&Term> = (total.addends.iter())
                    .filter_map(|a| a.amount.as_ref())
                    .collect();
                let amounts = self.leaves(&amounts, params, ctx);
                ctx.pop();
                if of.len() > 2 {
                    self.outside
                        .push(format!("a total of {} addends", of.len()));
                }
                of.resize(2, json!(["ff"]));
                json!(["total", total.entity.index(), of[0], of[1], amounts, than])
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

    /// The columns of a step on every matching row, one effect each.
    fn each(&mut self, each: &Each, params: &[Param]) -> Vec<Json> {
        let child = each.child;
        let mut out = Vec::new();
        for (var, amount, joined) in (each.sets.iter().map(|s| (s.var, s.var, None)))
            .chain(each.sums.iter().map(|s| (s.var, s.amount, Some(s.of))))
        {
            let (Slot::Col(to), Slot::Col(from)) =
                (self.slot[var.index()], self.slot[amount.index()])
            else {
                let what = format!(
                    "a step on every matching row that writes {}",
                    self.ts.var_name(var)
                );
                self.outside.push(what);
                continue;
            };
            let of = self.ts.var_entity(var).expect("a column").index();
            let (row, giver) = (json!(["b", 0]), json!(["b", 1]));
            let join = match joined {
                None => json!(["cmp", ["index", of, row], "eq", ["index", of, giver]]),
                Some(SumRow::Param(p)) => {
                    json!(["cmp", ["index", of, row], "eq", ["index", of, ["p", p]]])
                }
                Some(SumRow::Key(key)) => match self.slot[key.index()] {
                    Slot::Own(o, _) => {
                        json!(["cmp", ["own", o, giver], "eq", ["index", of, row]])
                    }
                    _ => unreachable!("a key is an owner"),
                },
            };
            let mut ctx = vec![child, EntId::at(of)];
            let matches = self.pred(&each.matches, params, &mut ctx);
            out.push(json!([
                "each",
                to,
                child.index(),
                ["and", matches, join],
                from
            ]));
        }
        out
    }

    fn effects(&mut self, e: &Effect, params: &[Param]) -> Vec<Json> {
        match e {
            Effect::Each(each) => self.each(each, params),
            _ => vec![self.effect(e)],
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
            Effect::Each(_) => unreachable!("`effects` writes a step on every matching row"),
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
            let es: Vec<Json> = (a.effects.iter())
                .flat_map(|e| dump.effects(e, &a.params))
                .collect();
            effs.push(es);
        }
        let entities = (0..self.entities().len()).map(EntId::at);
        json!({
            "n": entities.clone().map(|e| self.slots(e)).collect::<Vec<_>>(),
            "cls": entities.map(EntId::index).collect::<Vec<_>>(),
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
