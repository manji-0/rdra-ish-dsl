//! A `RefModel` as the Lean deep embedding's `Deep.Model` (proofs/lean/RdraIsh/Deep/Syntax.lean),
//! in the JSON that Lean's derived `FromJson` reads (`Deep/Json.lean`), so that `lake exe
//! deep-check` can explore the model by `Model.succ` and hold the builder's run to it
//! (docs/design/lean-deep-embedding.md, "Comparing with the Rust builder").
//!
//! The rules the keys add are not written: Lean derives them from each key's shape
//! (`Model.keyRules`), and the comparison of the violated sets checks the two derivations agree.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::{
    Act, After, At, Bind, Body, Choice, Col, Count, Ent, Expr, Hop, Kind, Linked, Node, Op,
    PathRow, Quant, Read, RefModel, Rhs, Ty, Val,
};
use crate::model::{
    along_hops, CmpOpModel, CrossConstraintScope, EffectValue, EntityKey, Max, Min, SemanticModel,
    TemporalExpr, TemporalFormula, TemporalProperty, TemporalRhs,
};

/// The binder of entity `e` among a property's `binders`, added when none binds it yet.
fn bind(binders: &mut Vec<usize>, e: usize) -> usize {
    match binders.iter().position(|b| *b == e) {
        Some(k) => k,
        None => {
            binders.push(e);
            binders.len() - 1
        }
    }
}

/// A value of a comparison in the deep model's JSON, read against the column's type.
fn deep_val(c: &Col, v: &EffectValue) -> Result<Value, String> {
    Ok(match (&c.ty, v) {
        (_, EffectValue::Null) => json!("null"),
        (_, EffectValue::Present) => json!("present"),
        (_, EffectValue::Bool(b)) => json!({ "bool": { "b": b } }),
        (_, EffectValue::Int(n)) => json!({ "int": { "n": n } }),
        (Ty::Enum(vs) | Ty::Variation(vs), EffectValue::EnumVariant(name)) => {
            let found = (vs.iter().find(|v| *v == name))
                .or_else(|| vs.iter().find(|v| v.eq_ignore_ascii_case(name)))
                .ok_or("a value outside its column")?;
            json!({ "enum": { "name": found } })
        }
        _ => return Err("a value of another type".into()),
    })
}

/// A condition on rows with the columns `cols` as the deep model's `Expr`, written apart from
/// the build, from the condition as the model reads it: a term of a `refines` block's
/// `.variant(...)`, or an atom of a property.
pub(crate) fn deep_cond(cols: &[Col], x: &TemporalExpr) -> Result<Value, String> {
    Ok(match x {
        TemporalExpr::Not(e) => json!({ "not": { "e": deep_cond(cols, e)? } }),
        TemporalExpr::And(a, b) => {
            json!({ "and": { "a": deep_cond(cols, a)?, "b": deep_cond(cols, b)? } })
        }
        TemporalExpr::Or(a, b) => {
            json!({ "or": { "a": deep_cond(cols, a)?, "b": deep_cond(cols, b)? } })
        }
        TemporalExpr::Atom(a) => {
            let index = |name: &str| {
                (cols.iter())
                    .position(|c| c.name == name && c.ty != Ty::Unread)
                    .ok_or_else(|| format!("a column {name} with no variable"))
            };
            let col = index(&a.column)?;
            let op = match a.op {
                CmpOpModel::Eq | CmpOpModel::In => "eq",
                CmpOpModel::Ne | CmpOpModel::NotIn => "ne",
                CmpOpModel::Lt => "lt",
                CmpOpModel::Le => "le",
                CmpOpModel::Gt => "gt",
                CmpOpModel::Ge => "ge",
            };
            let rhs = match &a.rhs {
                TemporalRhs::Value(v) => json!({ "lit": { "v": deep_val(&cols[col], v)? } }),
                TemporalRhs::IntLit(n) => json!({ "lit": { "v": { "int": { "n": n } } } }),
                TemporalRhs::Values(vs) => {
                    let vs: Vec<Value> = (vs.iter())
                        .map(|v| deep_val(&cols[col], v))
                        .collect::<Result<_, _>>()?;
                    json!({ "set": { "isIn": a.op == CmpOpModel::In, "vs": vs } })
                }
                TemporalRhs::Column { column, .. } => json!({ "col": { "i": index(column)? } }),
            };
            json!({ "atom": { "a": { "col": col, "op": op, "rhs": rhs } } })
        }
    })
}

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

/// An `.along(..)` path of `act` as Lean's `PathGuard`: per node its row (`bound`, read as
/// the guard reads it, or a `witness`), its atoms, and the node it hangs off with the hop to
/// it, which names the entity it reaches. A parent row is the step's row's (`parent`) or the
/// other row's (`otherParent`, which names the parent's entity). `Err` for a node Lean's
/// `Bound` has no place for in a guard: an earlier row.
fn path(ents: &[Ent], act: &Act, nodes: &[Node]) -> Result<Value, String> {
    let bound = |b: Bind| -> Result<(Value, usize), String> {
        Ok(match b {
            Bind::Param(i) => (
                json!(if i == 0 { "param" } else { "other" }),
                act.params[i].ent,
            ),
            Bind::Parent(j) => {
                let pp = &act.parents[j];
                let parent = ents[act.params[pp.param].ent].keys[pp.key].parent;
                let place = match pp.param {
                    0 => json!({ "parent": { "key": pp.key } }),
                    _ => json!({ "otherParent": { "key": pp.key, "parent": parent } }),
                };
                (place, parent)
            }
            Bind::Earlier(_) => return Err("a guard's .along path through an earlier row".into()),
        })
    };
    let mut out = Vec::new();
    for n in nodes {
        let (row, ent) = match n.row {
            PathRow::Bound(b) => {
                let (v, e) = bound(b)?;
                (json!({ "bound": { "b": v } }), e)
            }
            PathRow::Witness(e) => (json!({ "witness": { "ent": e } }), e),
        };
        let link = match n.link {
            None => Value::Null,
            Some((from, Hop::Up(k))) => json!([from, { "up": { "key": k, "ent": ent } }]),
            Some((from, Hop::Down(k))) => json!([from, { "down": { "ent": ent, "key": k } }]),
        };
        out.push(json!({ "row": row, "body": expr(&n.body), "link": link }));
    }
    Ok(Value::Array(out))
}

/// The reads Lean's `Act.readsParent` needs for the parents `act`'s paths bind: a created
/// row's parent on an `.optional()` key, which the step binds only when a guard reads it
/// (D7), as a read of the parent with no atoms.
fn path_parents(ents: &[Ent], act: &Act) -> Vec<Value> {
    let mut keys = Vec::new();
    for n in act.paths.iter().flatten() {
        let PathRow::Bound(Bind::Parent(j)) = n.row else {
            continue;
        };
        let pp = &act.parents[j];
        let p = &act.params[pp.param];
        if pp.param == 0 && p.kind == Kind::Create && ents[p.ent].keys[pp.key].optional {
            keys.push(pp.key);
        }
    }
    keys.sort_unstable();
    keys.dedup();
    (keys.into_iter())
        .map(|k| json!({ "place": { "parent": { "key": k } }, "body": "tt", "quants": [] }))
        .collect()
}

/// Where the `.along(..)` paths of the `.when` guards of one action's writes go: Lean's
/// `Model.paths`, each marked `onWrite` and naming the action as `act` and `step` do, once per
/// path of `Act::paths`.
struct WritePaths<'a> {
    ents: &'a [Ent],
    paths: &'a mut Vec<Value>,
    act: Value,
    step: Value,
    written: BTreeMap<usize, usize>,
}

impl WritePaths<'_> {
    /// The index in `Model.paths` of the path `act.paths[p]`, written on first use.
    fn index(&mut self, act: &Act, p: usize) -> Result<usize, String> {
        if let Some(&i) = self.written.get(&p) {
            return Ok(i);
        }
        let nodes = path(self.ents, act, &act.paths[p])?;
        self.paths.push(json!({
            "act": self.act, "step": self.step, "nodes": nodes, "onWrite": true,
        }));
        self.written.insert(p, self.paths.len() - 1);
        Ok(self.paths.len() - 1)
    }
}

/// A guard of `act`; `Err` for a read Lean's `At` has no place for: the parent or a child of
/// the other row. An `.along(..)` path of the action's own guard is not a read: `to_deep_json`
/// writes it to `Model.paths` (`paths` is `None`). One of a write's `.when` guard is a read
/// (`At.along`) of the path `paths` writes there.
fn guard(act: &Act, g: &[Read], mut paths: Option<&mut WritePaths>) -> Result<Value, String> {
    let mut out = Vec::new();
    for r in g {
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
            At::Along(p) => match paths.as_deref_mut() {
                None => continue,
                Some(w) => json!({ "along": { "i": w.index(act, *p)? } }),
            },
        };
        out.push(json!({
            "place": place,
            "body": expr(&r.body),
            "quants": r.quants.iter().map(quant).collect::<Vec<_>>(),
        }));
    }
    Ok(Value::Array(out))
}

fn choice(act: &Act, param: usize, c: &Choice, paths: &mut WritePaths) -> Result<Value, String> {
    if c.sum.is_some() {
        return Err("an addition of two columns".into());
    }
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
        "guard": c.guard.as_ref().map(|g| guard(act, g, Some(paths))).transpose()?,
        "source": c.from.as_ref().map(val),
        "copy": copy,
    }))
}

/// The writes of `act`'s row `param`, one per column in the order they come.
fn writes(act: &Act, param: usize, paths: &mut WritePaths) -> Result<Value, String> {
    let mut out = Vec::new();
    for (p, col, choices) in &act.writes {
        if *p != param {
            continue;
        }
        let choices = (choices.iter())
            .map(|c| choice(act, param, c, paths))
            .collect::<Result<Vec<_>, _>>()?;
        out.push(json!({ "col": col, "choices": choices }));
    }
    Ok(Value::Array(out))
}

fn act(ents: &[Ent], a: &Act, paths: &mut WritePaths) -> Result<Value, String> {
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
                "writes": writes(a, 1, paths)?,
                "link": link,
            })
        }
        n => return Err(format!("a use case that writes {n} rows")),
    };
    let mut reads = guard(a, &a.guard, None)?;
    (reads.as_array_mut().expect("reads")).extend(path_parents(ents, a));
    Ok(json!({
        "name": a.name,
        "ent": a.params[0].ent,
        "kind": kind(a.params[0].kind),
        "guard": reads,
        "writes": writes(a, 0, paths)?,
        "other": other,
    }))
}

impl RefModel {
    /// This model as Lean's `Deep.Model`; `model` is the `SemanticModel` it was read from,
    /// for each key's shape and role, at the bound `int_max` it was read at.
    /// `Err` names a construct Lean's fragment does not hold.
    pub fn to_deep_json(&self, model: &SemanticModel, int_max: i64) -> Result<Value, String> {
        if (self.ents.iter()).any(|e| e.cols.iter().any(|c| c.range.is_some())) {
            return Err("a column with a @range".into());
        }
        // `Ty.vals` of the Lean model is `0..=intMax`.
        let past = |c: &Col| c.numbers.last().is_some_and(|n| *n > int_max);
        if (self.ents.iter()).any(|e| e.cols.iter().any(past)) {
            return Err("a column with constants past the bound".into());
        }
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
        // Each action's `.along(..)` paths, as Lean's `GuardPath`s naming it: its guard's,
        // then its writes' (`WritePaths`).
        let mut paths = Vec::new();
        let ref_ents = &self.ents;
        let mut deep_act = |a: &Act, at: Value, step: Value| -> Result<Value, String> {
            for r in &a.guard {
                if let At::Along(p) = r.at {
                    let nodes = path(ref_ents, a, &a.paths[p])?;
                    paths
                        .push(json!({ "act": at, "step": step, "nodes": nodes, "onWrite": false }));
                }
            }
            let mut w = WritePaths {
                ents: ref_ents,
                paths: &mut paths,
                act: at,
                step,
                written: BTreeMap::new(),
            };
            act(ref_ents, a, &mut w)
        };
        for a in &self.acts {
            let Some(r) = &a.run else {
                let deep = deep_act(a, json!(acts.len()), Value::Null)?;
                acts.push(deep);
                continue;
            };
            // Lean's `Split` steps each write one entity.
            if a.params.len() != 1 {
                return Err("a step of a split use case that writes two entities".into());
            }
            // The Lean model's steps each write an entity of their own.
            let ent = a.params[0].ent;
            if a.params[0].again || r.earlier.contains(&ent) {
                return Err("a split use case that writes one entity in two steps".into());
            }
            let steps = splits[r.split]["steps"].as_array_mut().expect("steps");
            if steps.len() != r.step {
                return Err("split steps out of order".into());
            }
            steps.push(deep_act(a, json!(r.split), json!(r.step))?);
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
        let props: Vec<Value> = (model.temporal_properties.iter())
            .filter_map(|p| self.prop_json(model, p).ok())
            .collect();
        Ok(json!({
            "ents": ents, "acts": acts, "rules": rules, "splits": splits, "afters": afters,
            "paths": paths, "props": props,
        }))
    }

    /// The temporal properties of `model` that Lean's `Property` cannot hold, each with the
    /// reason; `to_deep_json` leaves them out of `props`.
    pub fn props_left_out(&self, model: &SemanticModel) -> Vec<(String, String)> {
        (model.temporal_properties.iter())
            .filter_map(|p| self.prop_json(model, p).err().map(|e| (p.id.clone(), e)))
            .collect()
    }

    /// A temporal property as Lean's `Property` (D18), read from the property as the model
    /// states it, apart from the build: its binders the entities of its scope, then those of
    /// its `.along(..)` path, then those its operands read, one per entity; its link an owner
    /// equality per hop of the path, on the key the path resolved for it; each atom of an
    /// operand on the binder of its entity. Its `.fair(..)` is left out: Lean decides a
    /// property under `WF_vars(Next)` alone. `Err` names what Lean's fragment does not hold: a
    /// comparison of two entities' columns, a comparison of a column no variable holds, or a
    /// key column in `unchanged`.
    fn prop_json(&self, model: &SemanticModel, p: &TemporalProperty) -> Result<Value, String> {
        let ent = |ek: EntityKey| -> Result<usize, String> {
            let id = &model.entities[ek].id;
            (self.ents.iter())
                .position(|e| e.name == *id)
                .ok_or_else(|| format!("an entity {id} outside the deep model"))
        };
        let mut binders: Vec<usize> = Vec::new();
        for &ek in &p.scope {
            bind(&mut binders, ent(ek)?);
        }
        let mut links = Vec::new();
        if let CrossConstraintScope::RelationPath {
            path,
            branches,
            links: keys,
            ..
        } = &p.scope_semantics
        {
            let on_path: Vec<usize> = path.iter().map(|ek| ent(*ek)).collect::<Result<_, _>>()?;
            for &e in &on_path {
                bind(&mut binders, e);
            }
            for (h, (i, j)) in along_hops(path.len(), *branches).enumerate() {
                let fk = keys.get(h).copied().flatten().ok_or("a hop no key joins")?;
                let (a, b) = (on_path[i], on_path[j]);
                let key_of = |c: usize, parent: usize| {
                    (self.ents[c].keys.iter())
                        .position(|k| k.fk == fk.index() && k.parent == parent)
                };
                let (child, key, parent) = match (key_of(a, b), key_of(b, a)) {
                    (Some(k), _) => (a, k, b),
                    (None, Some(k)) => (b, k, a),
                    (None, None) => return Err("a hop whose key joins neither way".into()),
                };
                let (c, q) = (bind(&mut binders, child), bind(&mut binders, parent));
                links.push(json!({ "child": c, "key": key, "parent": q }));
            }
        }
        let operand = |x: &TemporalExpr, binders: &mut Vec<usize>| -> Result<Value, String> {
            self.pexpr(x, &ent, binders)
        };
        let kind = match &p.formula {
            TemporalFormula::Always(x) => json!({ "always": { "x": operand(x, &mut binders)? } }),
            TemporalFormula::Eventually(x) => {
                json!({ "eventually": { "x": operand(x, &mut binders)? } })
            }
            TemporalFormula::LeadsTo {
                antecedent,
                consequent,
            } => {
                let x = operand(antecedent, &mut binders)?;
                let y = operand(consequent, &mut binders)?;
                json!({ "leadsTo": { "x": x, "y": y } })
            }
            TemporalFormula::Stable(x) => json!({ "stable": { "p": operand(x, &mut binders)? } }),
            TemporalFormula::Unchanged { columns, when } => {
                let mut cols = Vec::new();
                for c in columns {
                    let e = ent(c.entity)?;
                    let k = bind(&mut binders, e);
                    // D2: a plain column no variable holds is one no effect writes (the reader
                    // refuses `drives`), so no step changes it: it adds nothing. A key column
                    // has no variable either; the build reads its owner, which Lean's
                    // `unchanged` (columns only) does not name, so the property is left out.
                    if model.column_fk(c.entity, &c.column).is_some() {
                        return Err(format!("a key column {}", c.column));
                    }
                    if let Some(i) = (self.ents[e].cols.iter())
                        .position(|x| x.name == c.column && x.ty != Ty::Unread)
                    {
                        cols.push(json!([k, i]));
                    }
                }
                let when = match when {
                    Some(x) => operand(x, &mut binders)?,
                    None => json!("tt"),
                };
                json!({ "unchanged": { "cols": cols, "when": when } })
            }
            TemporalFormula::Precedes { first, then } => {
                let x = operand(first, &mut binders)?;
                let y = operand(then, &mut binders)?;
                json!({ "precedes": { "p": x, "q": y } })
            }
            TemporalFormula::CanReach(x) => {
                json!({ "canReach": { "g": operand(x, &mut binders)? } })
            }
        };
        Ok(json!({
            "name": p.id,
            "binders": binders,
            "links": links,
            "kind": kind,
            "present": p.present_goal,
        }))
    }

    /// An operand as Lean's `PExpr`: each atom on the binder of its entity, bound when no
    /// binder has it yet.
    fn pexpr(
        &self,
        x: &TemporalExpr,
        ent: &dyn Fn(EntityKey) -> Result<usize, String>,
        binders: &mut Vec<usize>,
    ) -> Result<Value, String> {
        Ok(match x {
            TemporalExpr::Not(e) => json!({ "not": { "e": self.pexpr(e, ent, binders)? } }),
            TemporalExpr::And(a, b) => {
                let (a, b) = (self.pexpr(a, ent, binders)?, self.pexpr(b, ent, binders)?);
                json!({ "and": { "a": a, "b": b } })
            }
            TemporalExpr::Or(a, b) => {
                let (a, b) = (self.pexpr(a, ent, binders)?, self.pexpr(b, ent, binders)?);
                json!({ "or": { "a": a, "b": b } })
            }
            TemporalExpr::Atom(a) => {
                if matches!(&a.rhs, TemporalRhs::Column { entity, .. } if *entity != a.entity) {
                    return Err("a comparison of two entities' columns".into());
                }
                let e = ent(a.entity)?;
                let k = bind(binders, e);
                json!({ "atom": { "binder": k, "x": deep_cond(&self.ents[e].cols, x)? } })
            }
        })
    }

    /// An `after` assertion as Lean's `After`: its anchor, the index of its use case among
    /// the use cases that are not split or of its split use case; a `row` read per bound node,
    /// an `along` read per chain of witnesses from one, and an `every` read per entity read on
    /// every present row. `Err` for a witness two others hang off.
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
                Bind::Parent(j) => {
                    let pp = &a.parents[j];
                    let parent = self.ents[a.params[pp.param].ent].keys[pp.key].parent;
                    json!({ "otherParent": { "key": pp.key, "parent": parent } })
                }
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

    /// Whether a guard of some action or of one of its writes reads an `.along(..)` path,
    /// which `to_deep_json` writes as Lean's `Model.paths`: outside the local checks of the
    /// built system (`Model.pathFree`), which `deep-compile-check` counts apart.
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
