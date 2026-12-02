//! A `RefModel` as the Lean deep embedding's `Deep.Model` (proofs/lean/RdraIsh/Deep/Syntax.lean),
//! in the JSON that Lean's derived `FromJson` reads (`Deep/Json.lean`), so that `lake exe
//! deep-check` can explore the model by `Model.succ` and hold the builder's run to it
//! (docs/design/lean-deep-embedding.md, "Comparing with the Rust builder").
//!
//! The rules the keys add are not written: Lean derives them from each key's shape
//! (`Model.keyRules`), and the comparison of the violated sets checks the two derivations agree.

use serde_json::{json, Value};

use super::{
    Act, At, Body, Choice, Count, Expr, Kind, Linked, Op, Quant, Read, RefModel, Rhs, Ty, Val,
};
use crate::model::{Max, Min, SemanticModel};

fn val(v: &Val) -> Value {
    match v {
        Val::Null => json!("null"),
        Val::Present => json!("present"),
        Val::Bool(b) => json!({ "bool": { "b": b } }),
        Val::Enum(s) => json!({ "enum": { "name": s } }),
        Val::Int(n) => json!({ "int": { "n": n } }),
    }
}

fn expr(x: &Expr) -> Value {
    match x {
        Expr::Atom(a) => {
            let op = match a.op {
                Op::Eq => "eq",
                Op::Ne => "ne",
                Op::Lt => "lt",
                Op::Le => "le",
                Op::Gt => "gt",
                Op::Ge => "ge",
            };
            let rhs = match &a.rhs {
                Rhs::Lit(v) => json!({ "lit": { "v": val(v) } }),
                Rhs::Set(is_in, vs) => {
                    json!({ "set": { "isIn": is_in, "vs": vs.iter().map(val).collect::<Vec<_>>() } })
                }
                Rhs::Col(i) => json!({ "col": { "i": i } }),
            };
            json!({ "atom": { "a": { "col": a.col, "op": op, "rhs": rhs } } })
        }
        Expr::Not(e) => json!({ "not": { "e": expr(e) } }),
        // `and` of none is `tt`; `or` of none is `not tt`.
        Expr::And(xs) => (xs.iter().rev())
            .fold(None, |acc: Option<Value>, x| match acc {
                None => Some(expr(x)),
                Some(b) => Some(json!({ "and": { "a": expr(x), "b": b } })),
            })
            .unwrap_or(json!("tt")),
        Expr::Or(xs) => (xs.iter().rev())
            .fold(None, |acc: Option<Value>, x| match acc {
                None => Some(expr(x)),
                Some(b) => Some(json!({ "or": { "a": expr(x), "b": b } })),
            })
            .unwrap_or(json!({ "not": { "e": "tt" } })),
    }
}

fn quant(q: &Quant) -> Value {
    let count = match q.count {
        Count::Has => json!("has"),
        Count::None => json!("none"),
        Count::AtMost(n) => json!({ "atMost": { "n": n } }),
        Count::AtLeast(n) => json!({ "atLeast": { "n": n } }),
        Count::Exactly(n) => json!({ "exactly": { "n": n } }),
    };
    let linked = match q.linked {
        Linked::Down(k) => json!({ "down": { "key": k } }),
        Linked::Up(k) => json!({ "up": { "key": k } }),
        Linked::Every => json!("every"),
    };
    json!({ "count": count, "ent": q.ent, "linked": linked, "body": expr(&q.body) })
}

fn kind(k: Kind) -> Value {
    json!(match k {
        Kind::Create => "create",
        Kind::Update => "update",
        Kind::Delete => "delete",
    })
}

/// A guard of `act`; `Err` for a read Lean's `At` has no place for: the parent or a child of
/// the other row.
fn guard(act: &Act, g: &[Read]) -> Result<Value, String> {
    let mut out = Vec::new();
    for r in g {
        let Read::Row { at, body, quants } = r else {
            return Err("a guard along an .along path, for which Lean's `At` has no place".into());
        };
        let place = match at {
            At::Param(0) => json!("param"),
            At::Param(_) => json!("other"),
            At::Parent(j) => {
                let pp = &act.parents[*j];
                if pp.param != 0 {
                    return Err("a guard on the parent of the other row".into());
                }
                json!({ "parent": { "key": pp.key } })
            }
            At::Child { ent, key, param: 0 } => json!({ "child": { "ent": ent, "key": key } }),
            At::Child { .. } => return Err("a guard on a child of the other row".into()),
            At::Free(e) => json!({ "free": { "ent": e } }),
        };
        out.push(json!({
            "place": place,
            "body": expr(body),
            "quants": quants.iter().map(quant).collect::<Vec<_>>(),
        }));
    }
    Ok(Value::Array(out))
}

fn choice(act: &Act, param: usize, c: &Choice) -> Result<Value, String> {
    let copy = match (&c.copy, param) {
        (None, _) => Value::Null,
        (Some((At::Param(0), col)), 0) => json!({ "own": { "col": col } }),
        (Some((At::Parent(j), col)), 0) if act.parents[*j].param == 0 => {
            json!({ "parent": { "key": act.parents[*j].key, "col": col } })
        }
        _ => return Err("a copy into or from the other row".into()),
    };
    Ok(json!({
        "val": val(&c.val),
        "isPresent": false,
        "guard": c.guard.as_ref().map(|g| guard(act, g)).transpose()?,
        "source": c.from.as_ref().map(val),
        "copy": copy,
    }))
}

/// The writes of `act`'s row `param`, one per column in the order they come.
fn writes(act: &Act, param: usize) -> Result<Value, String> {
    let mut out = Vec::new();
    for (p, col, choices) in &act.writes {
        if *p != param {
            continue;
        }
        let choices = (choices.iter())
            .map(|c| choice(act, param, c))
            .collect::<Result<Vec<_>, _>>()?;
        out.push(json!({ "col": col, "choices": choices }));
    }
    Ok(Value::Array(out))
}

fn act(a: &Act) -> Result<Value, String> {
    let other = match a.params.len() {
        1 => Value::Null,
        2 => {
            let l = a.link.ok_or("two rows no key joins")?;
            let link = match l.child {
                0 => json!({ "childOf": { "key": l.key } }),
                _ => json!({ "parentOf": { "key": l.key } }),
            };
            json!({
                "ent": a.params[1].ent,
                "kind": kind(a.params[1].kind),
                "writes": writes(a, 1)?,
                "link": link,
            })
        }
        n => return Err(format!("a use case that writes {n} rows")),
    };
    Ok(json!({
        "name": a.name,
        "ent": a.params[0].ent,
        "kind": kind(a.params[0].kind),
        "guard": guard(a, &a.guard)?,
        "writes": writes(a, 0)?,
        "other": other,
    }))
}

impl RefModel {
    /// This model as Lean's `Deep.Model`; `model` is the `SemanticModel` it was read from,
    /// for each key's shape and role. `Err` names a construct Lean's fragment does not hold.
    pub fn to_deep_json(&self, model: &SemanticModel) -> Result<Value, String> {
        let mut ents = Vec::new();
        for e in &self.ents {
            let cols: Vec<Value> = (e.cols.iter())
                .map(|c| {
                    let ty = match &c.ty {
                        Ty::Enum(vs) => json!({ "enum": { "values": vs } }),
                        Ty::Variation(vs) => json!({ "variation": { "values": vs } }),
                        Ty::Bool => json!("bool"),
                        Ty::Int => json!("int"),
                        Ty::Opaque => json!("opaque"),
                        // Never read or written: no values, and its base as its default.
                        Ty::Unread => json!({ "enum": { "values": [] } }),
                    };
                    json!({ "name": c.name, "ty": ty, "nullable": c.nullable, "default": val(&c.base) })
                })
                .collect();
            let keys: Vec<Value> = (e.keys.iter())
                .map(|k| {
                    let fk = (model.foreign_keys())
                        .find(|(id, _)| id.index() == k.fk)
                        .map(|(_, fk)| fk)
                        .expect("a key the reader took from the model");
                    let most = match (fk.children.most, fk.children.max) {
                        (Some(m), Max::Many) => json!(m),
                        _ => Value::Null,
                    };
                    json!({
                        "parent": k.parent,
                        "optional": k.optional,
                        "unique": fk.unique(),
                        "minOne": fk.children.min == Min::One,
                        "most": most,
                        "restricts": k.restricts,
                        "role": model.key_role(fk),
                    })
                })
                .collect();
            ents.push(json!({ "name": e.name, "cols": cols, "keys": keys }));
        }
        let mut acts = Vec::new();
        let mut splits: Vec<Value> = (self.splits.iter())
            .map(|id| json!({ "name": id, "steps": [] }))
            .collect();
        for a in &self.acts {
            let Some(r) = &a.run else {
                acts.push(act(a)?);
                continue;
            };
            // Lean's `Split` steps each write one entity.
            if a.params.len() != 1 {
                return Err("a step of a split use case that writes two entities".into());
            }
            let steps = splits[r.split]["steps"].as_array_mut().expect("steps");
            if steps.len() != r.step {
                return Err("split steps out of order".into());
            }
            steps.push(act(a)?);
        }
        let rules: Vec<Value> = (self.rules.iter())
            .filter_map(|r| {
                let body = match &r.body {
                    Body::Row(e, x) => json!({ "row": { "ent": e, "body": expr(x) } }),
                    Body::Quant(e, g, q) => {
                        json!({ "quant": { "ent": e, "guard": expr(g), "q": quant(q) } })
                    }
                    _ => return None,
                };
                Some(json!({ "name": r.name, "body": body }))
            })
            .collect();
        Ok(json!({ "ents": ents, "acts": acts, "rules": rules, "splits": splits }))
    }

    /// A state as Lean's `State`: per entity, per slot, a `Row`.
    pub fn state_json(s: &super::RState) -> Value {
        let rows = |rows: &Vec<super::Row>| -> Value {
            (rows.iter())
                .map(|r| {
                    let ex = match r.ex {
                        super::Ex::Absent => "absent",
                        super::Ex::Present => "present",
                        super::Ex::Deleted => "deleted",
                    };
                    // Lean leaves trailing zeros out (`Row.setRun`).
                    let n = r.runs.iter().rposition(|&m| m != 0).map_or(0, |i| i + 1);
                    json!({
                        "ex": ex,
                        "vals": r.vals.iter().map(val).collect::<Vec<_>>(),
                        "owners": r.owners,
                        "runs": &r.runs[..n],
                    })
                })
                .collect()
        };
        s.iter().map(rows).collect()
    }
}
