//! A built system as data, losing nothing its step reads: every var's kind, domain, base and
//! start, every entity's slots and vars, and every action's params, guards and effects as
//! `lifecycle/types.rs` holds them. The JSON is the one Lean's derived `FromJson` reads for
//! the model of the built system in `proofs/lean/RdraIsh/Deep/Built.lean`, which
//! `lake exe deep-compile-check` replays by the Lean model of the explorer's step and holds to
//! the model by the local checks of `Deep/Local*.lean` (docs/design/lean-deep-compile.md). Ids are indices:
//! an entity by `EntId::index`, a var by `VarId::index`, an action by its index.

use serde_json::{json, Value as Json};

use super::types::{
    ArithOp, At, Birth, CmpOp, Domain, Effect, ParamRole, Pred, Rhs, Start, Term, VarKind,
};
use super::TransitionSystem;

fn domain(d: &Domain) -> Json {
    match d {
        Domain::Existence => json!("existence"),
        Domain::Enum(vs) => json!({ "enum": { "values": vs } }),
        Domain::NullableEnum(vs) => json!({ "nenum": { "values": vs } }),
        Domain::Bool => json!("bool"),
        Domain::NullableBool => json!("nbool"),
        Domain::Nullable => json!("nullable"),
        Domain::Int(_) => json!("int"),
        Domain::NullableInt(_) => json!("nint"),
        Domain::Instance { parent, optional } => {
            json!({ "inst": { "parent": parent.index(), "optional": optional } })
        }
    }
}

fn at(a: &At) -> Json {
    match a {
        At::Param(p) => json!({ "param": { "p": p } }),
        At::Bound(b) => json!({ "bound": { "b": b } }),
        At::Next(p) => json!({ "next": { "p": p } }),
    }
}

fn term(t: &Term) -> Json {
    match t {
        Term::Slot { var, at: a } => json!({ "slot": { "var": var.index(), "at": at(a) } }),
        Term::Lit(v) => json!({ "lit": { "v": v.0 } }),
        Term::Int(n) => json!({ "int": { "n": n } }),
        Term::Index(a) => json!({ "index": { "at": at(a) } }),
        Term::Now => json!("now"),
        Term::Arith(a) => {
            json!({ "arith": { "l": term(&a.lhs), "op": arith_op(a.op), "r": term(&a.rhs) } })
        }
    }
}

fn arith_op(o: ArithOp) -> Json {
    json!(match o {
        ArithOp::Add => "add",
        ArithOp::Sub => "sub",
        ArithOp::Mul => "mul",
    })
}

fn op(o: CmpOp) -> Json {
    json!(match o {
        CmpOp::Eq => "eq",
        CmpOp::Ne => "ne",
        CmpOp::Lt => "lt",
        CmpOp::Le => "le",
        CmpOp::Gt => "gt",
        CmpOp::Ge => "ge",
    })
}

fn pred(p: &Pred) -> Json {
    match p {
        Pred::True => json!("tt"),
        Pred::False => json!("ff"),
        Pred::Cmp(l, o, r) => json!({ "cmp": { "l": term(l), "op": op(*o), "r": term(r) } }),
        Pred::In(t, ts) => {
            json!({ "inn": { "t": term(t), "ts": ts.iter().map(term).collect::<Vec<_>>() } })
        }
        Pred::Not(q) => json!({ "not": { "p": pred(q) } }),
        Pred::And(ps) => json!({ "and": { "ps": ps.iter().map(pred).collect::<Vec<_>>() } }),
        Pred::Or(ps) => json!({ "or": { "ps": ps.iter().map(pred).collect::<Vec<_>>() } }),
        Pred::Forall { entity, body } => {
            json!({ "all": { "ent": entity.index(), "body": pred(body) } })
        }
        Pred::Exists { entity, body } => {
            json!({ "any": { "ent": entity.index(), "body": pred(body) } })
        }
        Pred::Count {
            entity,
            body,
            op: o,
            n,
        } => {
            json!({ "count": { "ent": entity.index(), "body": pred(body), "op": op(*o), "n": n } })
        }
        // No Lean check reads one (`syntax_dump.rs` leaves the system out); it is here for the
        // tests that compare two dumps.
        Pred::Total(t) => {
            let addends: Vec<Json> = (t.addends.iter())
                .map(|a| json!([pred(&a.of), a.amount.as_ref().map(term), a.minus]))
                .collect();
            json!({ "tally": { "ent": t.entity.index(), "of": addends, "op": op(t.op), "than": term(&t.than) } })
        }
    }
}

fn effect(e: &Effect) -> Json {
    match e {
        Effect::Create { param } => json!({ "create": { "p": param } }),
        Effect::Delete { param } => json!({ "delete": { "p": param } }),
        Effect::Assign {
            var, param, rhs, ..
        } => {
            let rhs = match rhs {
                Rhs::Lit(v) => json!({ "lit": { "v": v.0 } }),
                Rhs::Param(q) => json!({ "param": { "q": q } }),
            };
            json!({ "assign": { "var": var.index(), "p": param, "rhs": rhs } })
        }
        Effect::Transition {
            var, param, arms, ..
        } => {
            let arms: Vec<Json> = (arms.iter())
                .map(|a| json!({ "src": a.from.0, "dst": a.to.0 }))
                .collect();
            json!({ "trans": { "var": var.index(), "p": param, "arms": arms } })
        }
        Effect::Choose {
            var, param, values, ..
        } => {
            let vs: Vec<u8> = values.iter().map(|c| c.value.0).collect();
            json!({ "choose": { "var": var.index(), "p": param, "values": vs } })
        }
        Effect::Tick => json!("tick"),
        // `Deep/Built.lean` has no such effect, so the dump does not read there.
        Effect::Each(_) => json!("each"),
    }
}

impl TransitionSystem {
    /// This system as the data of `Deep/Built.lean`'s `TS`.
    pub(crate) fn ts_dump(&self) -> Json {
        let vars: Vec<Json> = (self.var_ids())
            .map(|v| {
                let d = self.var(v);
                let kind = match &d.kind {
                    VarKind::Exists(e) => json!({ "exists": { "ent": e.index() } }),
                    VarKind::Column {
                        entity,
                        column,
                        variation,
                        ..
                    } => json!({ "column": {
                        "ent": entity.index(), "name": column, "variation": variation } }),
                    VarKind::Owner { child, parent, .. } => {
                        json!({ "owner": { "child": child.index(), "parent": parent.index() } })
                    }
                    VarKind::Run { entity, usecase } => {
                        json!({ "run": { "ent": entity.index(), "uc": usecase } })
                    }
                    VarKind::Prop { .. } | VarKind::Raised { .. } | VarKind::Now => json!("other"),
                };
                let start = match d.start {
                    Start::Base => "base",
                    Start::Any => "any",
                    Start::Identity => "identity",
                };
                json!({ "kind": kind, "dom": domain(&d.domain), "base": d.base.0, "start": start })
            })
            .collect();
        let ents: Vec<Json> = (self.entity_ids())
            .map(|e| {
                let d = self.entity(e);
                json!({
                    "name": d.id,
                    "pre": d.birth == Birth::PreExisting,
                    "slots": d.slots.get(),
                    "exists": d.exists.index(),
                    "columns": d.columns.iter().map(|v| v.index()).collect::<Vec<_>>(),
                    "owners": d.owners.iter().map(|v| v.index()).collect::<Vec<_>>(),
                })
            })
            .collect();
        let acts: Vec<Json> = (self.actions().iter())
            .map(|a| {
                let params: Vec<Json> = (a.params.iter())
                    .map(|p| {
                        let role = match p.role {
                            ParamRole::New => json!("new"),
                            ParamRole::Existing => json!("existing"),
                            ParamRole::Parent { .. } => json!("parent"),
                            ParamRole::Earlier { step } => json!({ "earlier": { "step": step } }),
                            ParamRole::Triggered => json!("triggered"),
                        };
                        json!({ "ent": p.entity.index(), "role": role })
                    })
                    .collect();
                json!({
                    "name": a.name,
                    "params": params,
                    "guards": a.guards.iter().map(|g| pred(&g.pred)).collect::<Vec<_>>(),
                    "effects": a.effects.iter().map(effect).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "ents": ents,
            "vars": vars,
            "acts": acts,
            "intMax": self.bounds.int_max,
            // The numbers of an Int-typed domain past `intMax`. Lean's `Built.Sys` has no such field:
            // `to_deep_json` refuses a model with one.
            "beyond": (self.ints.iter())
                .filter(|n| *n > i64::from(self.bounds.int_max))
                .collect::<Vec<_>>(),
            "clock": self.now.is_some(),
        })
    }
}
