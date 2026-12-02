//! A `RefModel` as the Lean deep embedding's `Deep.Model` (proofs/lean/RdraIsh/Deep/Syntax.lean),
//! in the JSON that Lean's derived `FromJson` reads (`Deep/Json.lean`), so that `lake exe
//! deep-check` can explore the model by `Model.succ` and hold the builder's run to it
//! (docs/design/lean-deep-embedding.md, "Comparing with the Rust builder").
//!
//! The rules the keys add are not written: Lean derives them from each key's shape
//! (`Model.keyRules`), and the comparison of the violated sets checks the two derivations agree.

use serde_json::{json, Value};

use super::{
    Act, After, At, Bind, Body, Choice, Count, Expr, Hop, Kind, Linked, Node, Op, PathRow, Quant,
    Read, RefModel, Rhs, Ty, Val,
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

/// An `.along(..)` path of `act` as Lean's reads: a path of one hop from the step's row, whose
/// other end is a witness its key names (`parent`) or that names it (`child`), the parent a
/// created row binds, or the other row. `Err` for a longer path, which Lean's `At` has no
/// place for.
fn along(act: &Act, nodes: &[Node]) -> Result<Vec<Value>, String> {
    let read =
        |place: Value, body: &Expr| json!({ "place": place, "body": expr(body), "quants": [] });
    let [a, b] = nodes else {
        return Err("an .along path of more than one hop".into());
    };
    let Some((0, hop)) = b.link else {
        return Err("an .along path that is not a chain".into());
    };
    // The step's row first, and the hop from it.
    let (row, far, hop) = match (a.row, b.row, hop) {
        (PathRow::Bound(Bind::Param(0)), _, h) => (a, b, h),
        (_, PathRow::Bound(Bind::Param(0)), Hop::Up(k)) => (b, a, Hop::Down(k)),
        (_, PathRow::Bound(Bind::Param(0)), Hop::Down(k)) => (b, a, Hop::Up(k)),
        _ => return Err("an .along path that does not start at the step's row".into()),
    };
    let place = match (far.row, hop) {
        (PathRow::Witness(_), Hop::Up(k)) => json!({ "parent": { "key": k } }),
        (PathRow::Witness(e), Hop::Down(k)) => json!({ "child": { "ent": e, "key": k } }),
        (PathRow::Bound(Bind::Parent(j)), _) if act.parents[j].param == 0 => {
            json!({ "parent": { "key": act.parents[j].key } })
        }
        (PathRow::Bound(Bind::Param(1)), _) => json!("other"),
        _ => return Err("an .along hop to a row Lean's At has no place for".into()),
    };
    Ok(vec![
        read(json!("param"), &row.body),
        read(place, &far.body),
    ])
}

/// A guard of `act`; `Err` for a read Lean's `At` has no place for: the parent or a child of
/// the other row.
fn guard(act: &Act, g: &[Read]) -> Result<Value, String> {
    let mut out = Vec::new();
    for r in g {
        if let At::Along(p) = r.at {
            out.extend(along(act, &act.paths[p])?);
            continue;
        }
        let place = match &r.at {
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
            At::Along(_) => unreachable!("read above"),
        };
        out.push(json!({
            "place": place,
            "body": expr(&r.body),
            "quants": r.quants.iter().map(quant).collect::<Vec<_>>(),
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
        let afters = (self.afters.iter())
            .map(|x| self.after_json(x))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(json!({
            "ents": ents, "acts": acts, "rules": rules, "splits": splits, "afters": afters,
        }))
    }

    /// An `after` assertion as Lean's `After`: its anchor, the index of its use case among
    /// the use cases that are not split or of its split use case; a `row` read per bound node,
    /// an `along` read per chain of witnesses from one, and an `every` read per entity read on
    /// every present row. `Err` for a witness two others hang off, and for a row Lean's
    /// `Bound` has no place for: the parent of the other row.
    fn after_json(&self, x: &After) -> Result<Value, String> {
        let a = &self.acts[x.act];
        let anchor = match &a.run {
            None => {
                let i = (self.acts[..x.act].iter())
                    .filter(|b| b.run.is_none())
                    .count();
                json!({ "act": { "i": i } })
            }
            Some(r) => json!({ "split": { "u": r.split } }),
        };
        let bound = |b: Bind| -> Result<Value, String> {
            Ok(match b {
                Bind::Param(0) => json!("param"),
                Bind::Param(_) => json!("other"),
                Bind::Parent(j) if a.parents[j].param == 0 => {
                    json!({ "parent": { "key": a.parents[j].key } })
                }
                Bind::Parent(_) => return Err("an after read of the other row's parent".into()),
                Bind::Earlier(i) => {
                    let r = a.run.as_ref().expect("an earlier row of a split step");
                    json!({ "earlier": { "ent": r.earlier[i] } })
                }
            })
        };
        let children = |n: usize| {
            (x.nodes.iter().enumerate()).filter(move |(_, c)| c.link.is_some_and(|(p, _)| p == n))
        };
        let mut reads = Vec::new();
        for (n, node) in x.nodes.iter().enumerate() {
            let PathRow::Bound(b) = node.row else {
                continue;
            };
            reads.push(json!({ "row": { "place": bound(b)?, "body": expr(&node.body) } }));
            for (mut c, mut child) in children(n) {
                let mut hops = Vec::new();
                loop {
                    let (PathRow::Witness(e), Some((_, h))) = (child.row, child.link) else {
                        return Err("a bound row past a witness".into());
                    };
                    let hop = match h {
                        Hop::Up(k) => json!({ "up": { "key": k, "ent": e } }),
                        Hop::Down(k) => json!({ "down": { "ent": e, "key": k } }),
                    };
                    hops.push(json!([hop, expr(&child.body)]));
                    let mut next = children(c);
                    match (next.next(), next.next()) {
                        (None, _) => break,
                        (Some(d), None) => (c, child) = d,
                        (Some(_), Some(_)) => return Err("a witness two others hang off".into()),
                    }
                }
                reads.push(json!({ "along": { "start": bound(b)?, "hops": hops } }));
            }
        }
        for (e, body) in &x.every {
            reads.push(json!({ "every": { "ent": e, "body": expr(body) } }));
        }
        Ok(json!({ "name": x.name, "anchor": anchor, "reads": reads }))
    }

    /// A state as Lean's `State`: per entity, per slot, a `Row`.
    pub fn state_json(s: &super::RState) -> Value {
        Self::rows_json(s)
    }

    /// Whether a guard of some action reads an `.along(..)` path, which `to_deep_json` writes
    /// as Lean's parent or child read: the build reads it as a witness the key links, which
    /// Lean's local checks of the built system do not restate.
    pub fn reads_along(&self) -> bool {
        self.acts.iter().any(|a| !a.paths.is_empty())
    }

    fn rows_json(s: &super::RState) -> Value {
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
