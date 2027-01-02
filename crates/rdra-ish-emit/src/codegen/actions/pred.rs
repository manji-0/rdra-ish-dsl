//! A transition-system predicate as a codegen expression, and the simplifier over it.

use super::*;
use crate::codegen::ir::{Against, Tally, Total};
use rdra_ish_core::lifecycle::Addend as TsAddend;

/// Where a slot reference of a predicate points: a row, and its state when it has one.
pub(in crate::codegen) type Bind<'a, 'd> =
    &'a dyn Fn(At) -> Option<(usize, Option<&'d VariantDecl>)>;

/// The flat row type and fields of an entity, by its id.
pub(in crate::codegen) type RowTypeOf<'a> = &'a dyn Fn(&str) -> Option<(String, Vec<Field>)>;

/// What a quantifier (`.has` / `.none`) needs: the rows it binds and the lists they come from.
pub(in crate::codegen) struct Quant<'a> {
    pub model: &'a SemanticModel,
    /// The flat row type and fields of an entity.
    pub row_type: RowTypeOf<'a>,
    /// The input a written row's column was chosen into, by the column's var: a read of the
    /// successor `fold_next` leaves reads it.
    pub next_input: &'a dyn Fn(VarId) -> Option<(usize, FnInput)>,
    /// The number the function writes to a column of the row of a param.
    pub next_value: &'a dyn Fn(u8, &str) -> Option<Given>,
    /// The `Bound` index of the first quantifier's row.
    pub base: usize,
    /// The function's rows: a quantifier's row is numbered after them.
    pub n_rows: usize,
    pub elems: Vec<RowParam>,
    /// The row each enclosing quantifier binds, outermost first.
    pub stack: Vec<usize>,
    /// `(input name, row type)` per list a quantifier ranges over.
    pub lists: Vec<(String, String)>,
    /// The type of the current time the action's guards read.
    pub clock: Option<Scalar>,
}

/// A number a function writes, or gives a condition.
#[derive(Clone)]
pub(in crate::codegen) enum Given {
    Null,
    Number(i64),
    Value(Operand),
}

/// A predicate on the rows `bind` names. `quant` lets it range over related rows.
pub(in crate::codegen) fn expr(
    ts: &TransitionSystem,
    pred: &Pred,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &mut Option<&mut Quant<'_>>,
) -> Result<Expr, String> {
    Ok(match pred {
        Pred::True => Expr::True,
        Pred::False => Expr::False,
        Pred::Not(p) => Expr::Not(Box::new(expr(ts, p, rows, bind, quant)?)),
        Pred::And(ps) => {
            let mut out = Vec::new();
            for p in ps {
                out.push(expr(ts, p, rows, bind, quant)?);
            }
            Expr::And(out)
        }
        Pred::Or(ps) => {
            let mut out = Vec::new();
            for p in ps {
                out.push(expr(ts, p, rows, bind, quant)?);
            }
            Expr::Or(out)
        }
        Pred::In(term, values) => {
            let mut out = Vec::new();
            for v in values {
                out.push(atom(ts, term, TsCmp::Eq, v, rows, bind, quant)?);
            }
            Expr::Or(out)
        }
        Pred::Cmp(a, op, b) => atom(ts, a, *op, b, rows, bind, quant)?,
        Pred::Total(total) => {
            let tally = |addend: &TsAddend, quant: &mut Option<&mut Quant<'_>>| {
                let (input, elem) = bind_row(ts, total.entity, quant)?;
                let of = expr(ts, &addend.of, rows, bind, quant);
                let amount = (addend.amount.as_ref())
                    .map(|t| total_value(ts, t, rows, bind, quant))
                    .transpose();
                unbind_row(quant);
                let amount = match amount? {
                    None => None,
                    Some(Operand::Field { row, field }) if row == elem => Some(field),
                    Some(_) => return Err("a total of no column of its rows".to_string()),
                };
                Ok(Tally {
                    input,
                    elem,
                    of: of?,
                    amount,
                })
            };
            let [first, others @ ..] = total.addends.as_slice() else {
                return Err("a total of nothing".into());
            };
            let left = tally(first, quant)?;
            let right = match (others, &total.than) {
                ([], Term::Int(n)) => Against::Value(Operand::Number {
                    n: *n,
                    ty: Scalar::Int,
                }),
                ([], than) => Against::Value(total_value(ts, than, rows, bind, quant)?),
                ([other], Term::Int(0)) if other.minus => {
                    Against::Rows(Box::new(tally(other, quant)?))
                }
                _ => return Err("a total the generator does not print".into()),
            };
            Expr::Total(Box::new(Total {
                left,
                op: ir_op(total.op),
                right,
            }))
        }
        Pred::Forall { entity, body }
        | Pred::Exists { entity, body }
        | Pred::Count { entity, body, .. } => {
            let (input, elem) = bind_row(ts, *entity, quant)?;
            let inner = expr(ts, body, rows, bind, quant);
            unbind_row(quant);
            let body = Box::new(inner?);
            match pred {
                Pred::Exists { .. } => Expr::Exists { input, elem, body },
                Pred::Count { op, n, .. } => Expr::Count {
                    input,
                    elem,
                    body,
                    op: ir_op(*op),
                    n: *n,
                },
                _ => Expr::Forall { input, elem, body },
            }
        }
    })
}

/// Binds a row of the list of `entity`'s rows as the next one under the enclosing quantifiers: the
/// list, and the row's number.
fn bind_row(
    ts: &TransitionSystem,
    entity: EntId,
    quant: &mut Option<&mut Quant<'_>>,
) -> Result<(usize, usize), String> {
    let Some(q) = quant.as_deref_mut() else {
        return Err(
                "a condition over related rows (`.has`, `.none` or a count) outside a use case's guards".into(),
            );
    };
    let id = ts.entity(entity).id.clone();
    let (ty, fields) = (q.row_type)(&id)
        .ok_or_else(|| format!("related rows of {id}, which has no generated type"))?;
    let list = format!("{}_rows", snake(&id));
    let input = match q.lists.iter().position(|(n, _)| *n == list) {
        Some(i) => i,
        None => {
            q.lists.push((list, ty.clone()));
            q.lists.len() - 1
        }
    };
    let k = q.elems.len();
    q.elems.push(RowParam {
        name: format!("{}_{k}", snake(&id)),
        param: None,
        state: None,
        entity: id,
        ty,
        fields,
        always_null: Vec::new(),
        any_state: false,
        named_by: None,
    });
    let elem = q.n_rows + k;
    q.stack.push(elem);
    Ok((input, elem))
}

fn unbind_row(quant: &mut Option<&mut Quant<'_>>) {
    if let Some(q) = quant.as_deref_mut() {
        q.stack.pop();
    }
}

/// The number column `t` reads, in a total: one of the row added up, or the one beside it.
fn total_value(
    ts: &TransitionSystem,
    t: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &Option<&mut Quant<'_>>,
) -> Result<Operand, String> {
    match value_of(ts, t, rows, bind, quant)? {
        Given::Value(v)
            if !v.nullable()
                && matches!(
                    v.scalar(),
                    Some(Scalar::Int | Scalar::Money | Scalar::Decimal)
                ) =>
        {
            Ok(v)
        }
        _ => Err("a total of values that are no number, or may be null".into()),
    }
}

/// The row `at` names: a function row by `bind`, or the row of an enclosing quantifier.
pub(super) fn resolve<'d>(
    at: At,
    rows: &[RowParam],
    bind: Bind<'_, 'd>,
    quant: &Option<&mut Quant<'_>>,
) -> Option<(usize, Option<&'d VariantDecl>, RowParam)> {
    if let (At::Bound(k), Some(q)) = (at, quant.as_deref()) {
        let k = usize::from(k);
        if k >= q.base {
            let elem = *q.stack.get(k - q.base)?;
            return Some((elem, None, q.elems[elem - q.n_rows].clone()));
        }
    }
    let (r, state) = bind(at)?;
    Some((r, state, rows.get(r)?.clone()))
}

pub(super) fn atom(
    ts: &TransitionSystem,
    lhs: &Term,
    op: TsCmp,
    rhs: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &mut Option<&mut Quant<'_>>,
) -> Result<Expr, String> {
    let unsupported = || "a condition atom the generator does not print".to_string();
    match (lhs, rhs) {
        (time, Term::Now) => return time_atom(ts, time, ir_op(op), rows, bind, quant),
        (Term::Now, time) => return time_atom(ts, time, flipped(ir_op(op)), rows, bind, quant),
        _ => {}
    }
    let key_test = |same| match op {
        TsCmp::Ne => Expr::Not(Box::new(same)),
        _ => same,
    };
    // A key between two rows: the child's key names the parent.
    let key = match (lhs, op, rhs) {
        (Term::Slot { var, at }, TsCmp::Eq | TsCmp::Ne, Term::Index(parent))
        | (Term::Index(parent), TsCmp::Eq | TsCmp::Ne, Term::Slot { var, at }) => {
            match &ts.var(*var).kind {
                VarKind::Owner { fk, .. } => Some((*fk, *at, *parent)),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some((fk, child_at, parent_at)) = key {
        let q = quant.as_deref().ok_or_else(unsupported)?;
        let fk = q.model.foreign_key(fk);
        let [(child_col, parent_col)] = fk.columns.as_slice() else {
            return Err("a key over several columns".into());
        };
        let quant_ref: &Option<&mut Quant<'_>> = quant;
        let (c, _, crow) = resolve(child_at, rows, bind, quant_ref).ok_or_else(unsupported)?;
        let (p, _, prow) = resolve(parent_at, rows, bind, quant_ref).ok_or_else(unsupported)?;
        if crow.always_null.contains(child_col) {
            return Ok(key_test(Expr::False));
        }
        let child_field = crow.fields.iter().find(|f| f.wire == *child_col);
        let parent_field = prow.fields.iter().find(|f| f.wire == *parent_col);
        let (Some(child_field), Some(parent_field)) = (child_field, parent_field) else {
            return Err("a key on a column with no field".into());
        };
        return Ok(key_test(Expr::KeyEq {
            child: c,
            child_field: child_field.clone(),
            parent: p,
            parent_field: parent_field.clone(),
        }));
    }
    // Two roles of the same entity: compare their primary keys.
    if let (Term::Index(a), TsCmp::Eq | TsCmp::Ne, Term::Index(b)) = (lhs, op, rhs) {
        let q = quant.as_deref().ok_or_else(unsupported)?;
        let quant_ref: &Option<&mut Quant<'_>> = quant;
        let (ra, _, rowa) = resolve(*a, rows, bind, quant_ref).ok_or_else(unsupported)?;
        let (rb, _, rowb) = resolve(*b, rows, bind, quant_ref).ok_or_else(unsupported)?;
        let entity = q
            .model
            .entities
            .values()
            .find(|e| e.id == rowa.entity && rowa.entity == rowb.entity)
            .ok_or_else(unsupported)?;
        let [pk] = entity.primary_key.as_slice() else {
            return Err("a row over several key columns".into());
        };
        let field = |row: &RowParam| row.fields.iter().find(|f| f.wire == *pk).cloned();
        let (Some(fa), Some(fb)) = (field(&rowa), field(&rowb)) else {
            return Err("a key on a column with no field".into());
        };
        return Ok(key_test(Expr::KeyEq {
            child: ra,
            child_field: fa,
            parent: rb,
            parent_field: fb,
        }));
    }
    if let Some(e) = compare_atom(ts, lhs, op, rhs, rows, bind, quant)? {
        return Ok(e);
    }
    if let Some(e) = keys_atom(ts, lhs, op, rhs, rows, bind, quant)? {
        return Ok(e);
    }
    if let Some(e) = values_atom(ts, lhs, op, rhs, rows, bind, quant) {
        return Ok(e);
    }
    // Of two types, or the state a row is in: equal when one value is in both.
    if let Some(same) = same_value(ts, lhs, rhs) {
        let e = expr(ts, &same, rows, bind, quant)?;
        return match op {
            TsCmp::Eq => Ok(e),
            TsCmp::Ne => Ok(Expr::Not(Box::new(e))),
            _ => Err(unsupported()),
        };
    }
    let Term::Slot { var, at } = lhs else {
        return Err(unsupported());
    };
    // A key the step links or unlinks: `owner == null` / `owner != null`.
    if let (VarKind::Owner { fk, .. }, Term::Lit(v)) = (&ts.var(*var).kind, rhs) {
        if *v != Value::NULL {
            return Err(unsupported());
        }
        let q = quant.as_deref().ok_or_else(unsupported)?;
        let fk = q.model.foreign_key(*fk);
        let [(child_col, _)] = fk.columns.as_slice() else {
            return Err("a key over several columns".into());
        };
        let quant_ref: &Option<&mut Quant<'_>> = quant;
        let (r, _, row) = resolve(*at, rows, bind, quant_ref).ok_or_else(unsupported)?;
        let is_null = match row.fields.iter().find(|f| f.wire == *child_col) {
            Some(f) if f.nullable => Expr::IsNull {
                row: r,
                field: f.clone(),
            },
            Some(_) => Expr::False,
            None if row.always_null.contains(child_col) => Expr::True,
            None => return Err("a key on a column with no field".into()),
        };
        return match op {
            TsCmp::Eq => Ok(is_null),
            TsCmp::Ne => Ok(Expr::Not(Box::new(is_null))),
            _ => Err(unsupported()),
        };
    }
    let VarKind::Column { column, .. } = &ts.var(*var).kind else {
        return Err("a condition on a comparison proposition".into());
    };
    // A value the caller chooses for a written row: the condition reads the input.
    if let At::Next(p) = at {
        let q = quant.as_deref().ok_or_else(unsupported)?;
        let chosen = (q.next_input)(*var);
        // One it calculates: whether it is null, which is all a literal other than a number asks.
        if let (None, Domain::NullableInt(_), Term::Lit(v)) = (&chosen, &ts.var(*var).domain, rhs) {
            let is_null = match (q.next_value)(*p, column).ok_or_else(unsupported)? {
                Given::Null => Expr::True,
                Given::Value(Operand::Field { row, field }) if field.nullable => {
                    Expr::IsNull { row, field }
                }
                Given::Value(Operand::Input {
                    input,
                    nullable: true,
                    ..
                }) => Expr::InputIsNull { input },
                Given::Value(Operand::Local {
                    name,
                    nullable: true,
                    ..
                }) => Expr::LocalIsNull { name },
                Given::Number(_) | Given::Value(_) => Expr::False,
            };
            return match (op, *v == Value::NULL) {
                (TsCmp::Eq, true) | (TsCmp::Ne, false) => Ok(is_null),
                (TsCmp::Eq, false) | (TsCmp::Ne, true) => Ok(Expr::Not(Box::new(is_null))),
                _ => Err(unsupported()),
            };
        }
        let (input, decl) = chosen.ok_or_else(unsupported)?;
        return input_atom(&ts.var(*var).domain, op, rhs, input, &decl);
    }
    let quant_ref: &Option<&mut Quant<'_>> = quant;
    let (r, state, row) = resolve(*at, rows, bind, quant_ref).ok_or_else(unsupported)?;
    let domain = &ts.var(*var).domain;
    let negate = |e: Expr| match op {
        TsCmp::Eq => Ok(e),
        TsCmp::Ne => Ok(Expr::Not(Box::new(e))),
        _ => Err(unsupported()),
    };
    match (domain, rhs) {
        (Domain::Enum(_) | Domain::NullableEnum(_), Term::Lit(v)) if domain.name(*v).is_some() => {
            let wire = &domain.name(*v).ok_or_else(unsupported)?.to_string();
            // A column the source state keeps null satisfies no comparison (#359).
            if row.always_null.contains(column) {
                return negate(Expr::False);
            }
            // The tag of a state type is fixed by the source state.
            if let Some(variant) = state {
                if !row.fields.iter().any(|f| f.wire == *column) {
                    let holds = variant.value.wire == *wire;
                    return negate(if holds { Expr::True } else { Expr::False });
                }
            }
            let field = row
                .fields
                .iter()
                .find(|f| f.wire == *column)
                .ok_or_else(unsupported)?;
            let FieldType::Enum(_) = &field.ty else {
                return Err(unsupported());
            };
            // On a nullable field the printers compare with a present value: null satisfies
            // no `==`, and so every `!=` (#359).
            negate(Expr::EnumEq {
                row: r,
                field: field.clone(),
                value: EnumValue {
                    ident: type_ident(wire),
                    wire: wire.clone(),
                    label: None,
                },
            })
        }
        (Domain::Bool | Domain::NullableBool, Term::Lit(v)) if domain.truth(*v).is_some() => {
            if row.always_null.contains(column) {
                return negate(Expr::False);
            }
            let field = row
                .fields
                .iter()
                .find(|f| f.wire == *column)
                .ok_or_else(unsupported)?;
            negate(Expr::BoolEq {
                row: r,
                field: field.clone(),
                value: domain.truth(*v) == Some(true),
            })
        }
        // `col == null` / `col == present` on any nullable column.
        (
            Domain::Nullable
            | Domain::NullableEnum(_)
            | Domain::NullableBool
            | Domain::NullableInt(_),
            Term::Lit(v),
        ) => {
            let is_null = match row.fields.iter().find(|f| f.wire == *column) {
                None if row.always_null.contains(column) => Expr::True,
                None => return Err(unsupported()),
                Some(f) if !f.nullable => Expr::False,
                Some(f) => Expr::IsNull {
                    row: r,
                    field: f.clone(),
                },
            };
            let e = if *v == Value::NULL {
                is_null
            } else {
                Expr::Not(Box::new(is_null))
            };
            negate(e)
        }
        _ => Err(unsupported()),
    }
}

/// `lhs == rhs` or `lhs != rhs` of two columns of one enum, or two of `Bool`, each a field or
/// the value the caller gives. `None` for an atom of another form.
fn values_atom(
    ts: &TransitionSystem,
    lhs: &Term,
    op: TsCmp,
    rhs: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &Option<&mut Quant<'_>>,
) -> Option<Expr> {
    let side = |t: &Term| -> Option<(Operand, FieldType)> {
        let Term::Slot { var, at } = t else {
            return None;
        };
        let VarKind::Column { column, .. } = &ts.var(*var).kind else {
            return None;
        };
        let (operand, ty) = if let At::Next(_) = at {
            let (input, decl) = (quant.as_deref()?.next_input)(*var)?;
            let InputType::Value(ty) = decl.ty else {
                return None;
            };
            let nullable = decl.nullable;
            let operand = match ty {
                FieldType::Scalar(ty) => Operand::Input {
                    input,
                    nullable,
                    ty,
                },
                _ => Operand::Choice { input, nullable },
            };
            (operand, ty)
        } else {
            let (row, _, decl) = resolve(*at, rows, bind, quant)?;
            let field = decl.fields.iter().find(|f| f.wire == *column)?.clone();
            let ty = field.ty.clone();
            (Operand::Field { row, field }, ty)
        };
        let of_values = matches!(ty, FieldType::Enum(_) | FieldType::Scalar(Scalar::Bool));
        of_values.then_some((operand, ty))
    };
    let ((left, l), (right, r)) = (side(lhs)?, side(rhs)?);
    (l == r && matches!(op, TsCmp::Eq | TsCmp::Ne)).then(|| Expr::Compare {
        left,
        op: ir_op(op),
        right,
    })
}

/// `lhs == rhs` of two columns of names or `Bool`, as a comparison of both with each value, null
/// among them where both can be null. `None` for an atom of another form, or of two value sets.
fn same_value(ts: &TransitionSystem, lhs: &Term, rhs: &Term) -> Option<Pred> {
    let column = |t: &Term| match t {
        Term::Slot { var, .. } if matches!(ts.var(*var).kind, VarKind::Column { .. }) => {
            Some(&ts.var(*var).domain)
        }
        _ => None,
    };
    let (l, r) = (column(lhs)?, column(rhs)?);
    // The number each side holds for one value differs where one alone can be null.
    let numbers = |d: &Domain| -> Option<Vec<(Option<String>, Value)>> {
        let all = (0..d.size(ts)).map(Value::at);
        match d {
            Domain::Enum(_) | Domain::NullableEnum(_) => {
                Some(all.map(|v| (d.name(v).map(str::to_string), v)).collect())
            }
            Domain::Bool | Domain::NullableBool => Some(
                all.map(|v| (d.truth(v).map(|b| b.to_string()), v))
                    .collect(),
            ),
            _ => None,
        }
    };
    let (ls, rs) = (numbers(l)?, numbers(r)?);
    let is = |t: &Term, v: Value| Pred::Cmp(t.clone(), TsCmp::Eq, Term::Lit(v));
    let pairs = ls.iter().filter_map(|(name, v)| {
        let (_, w) = rs.iter().find(|(other, _)| other == name)?;
        Some(Pred::And(vec![is(lhs, *v), is(rhs, *w)]))
    });
    Some(Pred::Or(pairs.collect()))
}

/// `lhs == rhs` or `lhs != rhs` of two keys to one parent: a comparison of the two key
/// fields. `None` for an atom of another form.
fn keys_atom(
    ts: &TransitionSystem,
    lhs: &Term,
    op: TsCmp,
    rhs: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &Option<&mut Quant<'_>>,
) -> Result<Option<Expr>, String> {
    let key = |t: &Term| match t {
        Term::Slot { var, at } => match &ts.var(*var).kind {
            VarKind::Owner { fk, .. } => Some((*fk, *at)),
            _ => None,
        },
        _ => None,
    };
    let (Some(l), Some(r)) = (key(lhs), key(rhs)) else {
        return Ok(None);
    };
    let unsupported = || "a comparison of keys the generator does not print".to_string();
    let q = quant.as_deref().ok_or_else(unsupported)?;
    // `None` for a key its row's state keeps null.
    let side = |(fk, at)| -> Result<Option<Operand>, String> {
        let [(column, _)] = q.model.foreign_key(fk).columns.as_slice() else {
            return Err("a key over several columns".into());
        };
        let (row, _, decl) = resolve(at, rows, bind, quant).ok_or_else(unsupported)?;
        if decl.always_null.contains(column) {
            return Ok(None);
        }
        let field = decl.fields.iter().find(|f| f.wire == *column);
        let field = field.ok_or("a key on a column with no field")?.clone();
        Ok(Some(Operand::Field { row, field }))
    };
    let Some((left, right)) = side(l)?.zip(side(r)?) else {
        return Ok(Some(match op {
            TsCmp::Ne => Expr::True,
            _ => Expr::False,
        }));
    };
    let ty = |o: &Operand| match o {
        Operand::Field { field, .. } => Some(field.ty.clone()),
        _ => None,
    };
    if ty(&left) != ty(&right) {
        return Err(unsupported());
    }
    let op = ir_op(op);
    Ok(Some(Expr::Compare { left, op, right }))
}

/// `lhs op rhs` where a side is a column of numbers or times, or the value the caller chooses
/// for one, and the other is such a side or a number. `None` for an atom of another form.
fn compare_atom(
    ts: &TransitionSystem,
    lhs: &Term,
    op: TsCmp,
    rhs: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &Option<&mut Quant<'_>>,
) -> Result<Option<Expr>, String> {
    let ordered = |d: &Domain| matches!(d, Domain::Int(_) | Domain::NullableInt(_));
    let is_ordered = |t: &Term| match t {
        Term::Slot { var, .. } => {
            matches!(ts.var(*var).kind, VarKind::Column { .. }) && ordered(&ts.var(*var).domain)
        }
        Term::Arith(_) => true,
        _ => false,
    };
    let number = |t: &Term, of: &Term| match (t, of) {
        (Term::Int(n), _) => Some(*n),
        (Term::Lit(v), Term::Slot { var, .. }) => ts.var(*var).domain.number(*v),
        _ => None,
    };
    let fits = match (is_ordered(lhs), is_ordered(rhs)) {
        (true, true) => true,
        (true, false) => number(rhs, lhs).is_some(),
        (false, true) => number(lhs, rhs).is_some(),
        (false, false) => false,
    };
    if !fits {
        return Ok(None);
    }
    let unsupported = || "a comparison of columns the generator does not print".to_string();
    let side = |t: &Term| value_of(ts, t, rows, bind, quant);
    let literal = |n: i64, other: &Operand| match other.scalar() {
        Some(ty @ (Scalar::Int | Scalar::Money | Scalar::Decimal)) => Ok(Operand::Number { n, ty }),
        Some(ty) => Err(format!("a comparison of a {} with a number", ty.name())),
        None => Err(unsupported()),
    };
    let given = |n: Option<i64>, t: &Term| n.map_or_else(|| side(t), |n| Ok(Given::Number(n)));
    let holds = |is: bool| if is { Expr::True } else { Expr::False };
    let (left, right) = match (given(number(lhs, rhs), lhs)?, given(number(rhs, lhs), rhs)?) {
        (Given::Null, _) | (_, Given::Null) => return Ok(Some(holds(op == TsCmp::Ne))),
        (Given::Number(a), Given::Number(b)) => return Ok(Some(holds(ir_op(op).holds(a, b)))),
        (Given::Number(n), Given::Value(right)) => (literal(n, &right)?, right),
        (Given::Value(left), Given::Number(n)) => {
            let n = literal(n, &left)?;
            (left, n)
        }
        (Given::Value(left), Given::Value(right)) => (left, right),
    };
    if let (Operand::Field { row, field }, Operand::Number { n, ty: Scalar::Int }) = (&left, &right)
    {
        return Ok(Some(Expr::IntCmp {
            row: *row,
            field: field.clone(),
            op: ir_op(op),
            value: *n,
        }));
    }
    if left.scalar() != right.scalar() {
        let name = |o: &Operand| o.scalar().map_or("key", Scalar::name);
        return Err(format!(
            "a comparison of a {} with a {}",
            name(&left),
            name(&right)
        ));
    }
    let op = ir_op(op);
    Ok(Some(Expr::Compare { left, op, right }))
}

/// The value of a column of numbers or times, or the one written to it: null for a column its
/// row's state keeps null.
fn value_of(
    ts: &TransitionSystem,
    t: &Term,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &Option<&mut Quant<'_>>,
) -> Result<Given, String> {
    let unsupported = || "a comparison of columns the generator does not print".to_string();
    let (at, column, var) = match t {
        Term::Slot { var, at } => match &ts.var(*var).kind {
            VarKind::Column { column, .. } => (*at, column, Some(*var)),
            _ => return Err(unsupported()),
        },
        // The row holds the derived column, which its database keeps.
        Term::Arith(a) => (t.row().ok_or_else(unsupported)?, &a.column, None),
        _ => return Err(unsupported()),
    };
    if let At::Next(p) = at {
        let q = quant.as_deref().ok_or_else(unsupported)?;
        let chosen = var.and_then(|var| (q.next_input)(var));
        let Some((input, decl)) = chosen else {
            return (q.next_value)(p, column).ok_or_else(unsupported);
        };
        let InputType::Value(FieldType::Scalar(ty)) = decl.ty else {
            return Err(unsupported());
        };
        return Ok(Given::Value(Operand::Input {
            input,
            nullable: decl.nullable,
            ty,
        }));
    }
    let (row, _, decl) = resolve(at, rows, bind, quant).ok_or_else(unsupported)?;
    if decl.always_null.contains(column) {
        return Ok(Given::Null);
    }
    let field = (decl.fields.iter().find(|f| f.wire == *column))
        .ok_or_else(unsupported)?
        .clone();
    if !matches!(field.ty, FieldType::Scalar(_)) {
        return Err(unsupported());
    }
    Ok(Given::Value(Operand::Field { row, field }))
}

/// `time op now`, where `time` is a Date or DateTime column or the input written to one.
fn time_atom(
    ts: &TransitionSystem,
    time: &Term,
    op: CmpOp,
    rows: &[RowParam],
    bind: Bind<'_, '_>,
    quant: &mut Option<&mut Quant<'_>>,
) -> Result<Expr, String> {
    let unsupported = || "a comparison of `now` the generator does not print".to_string();
    let q = quant.as_deref().ok_or_else(unsupported)?;
    let clock = q.clock.ok_or_else(unsupported)?;
    let (at, column, var) = match time {
        Term::Slot { var, at } => match &ts.var(*var).kind {
            VarKind::Column { column, .. } => (*at, column, Some(*var)),
            _ => return Err(unsupported()),
        },
        // The row holds the derived column.
        Term::Arith(a) => (time.row().ok_or_else(unsupported)?, &a.column, None),
        _ => return Err(unsupported()),
    };
    // No time is later than no time, nor earlier.
    let null = || match op {
        CmpOp::Ne => Expr::True,
        _ => Expr::False,
    };
    let left = if let At::Next(p) = at {
        match var.and_then(|var| (q.next_input)(var)) {
            Some((input, decl)) => TimeOperand::Input {
                input,
                nullable: decl.nullable,
                ty: clock,
            },
            None => match (q.next_value)(p, column).ok_or_else(unsupported)? {
                Given::Null => return Ok(null()),
                Given::Value(of) if of.scalar() == Some(clock) => match of {
                    Operand::Field { row, field } => TimeOperand::Field { row, field },
                    Operand::Input {
                        input,
                        nullable,
                        ty,
                    } => TimeOperand::Input {
                        input,
                        nullable,
                        ty,
                    },
                    Operand::Local { name, nullable, ty } => {
                        TimeOperand::Local { name, nullable, ty }
                    }
                    _ => return Err(unsupported()),
                },
                _ => return Err(unsupported()),
            },
        }
    } else {
        let quant_ref: &Option<&mut Quant<'_>> = quant;
        let (row, _, decl) = resolve(at, rows, bind, quant_ref).ok_or_else(unsupported)?;
        // A column the source state keeps null.
        if decl.always_null.contains(column) {
            return Ok(null());
        }
        let field = (decl.fields.iter().find(|f| f.wire == *column))
            .ok_or_else(unsupported)?
            .clone();
        if field.ty != FieldType::Scalar(clock) {
            return Err(unsupported());
        }
        TimeOperand::Field { row, field }
    };
    // `set_clock` points it at the input once the function has one.
    Ok(Expr::TimeCmp {
        left,
        op,
        now: usize::MAX,
    })
}

/// Points each comparison with the current time at the input `now`.
pub(super) fn set_clock(e: &mut Expr, to: usize) {
    match e {
        Expr::TimeCmp { now, .. } => *now = to,
        Expr::Not(x) => set_clock(x, to),
        Expr::And(xs) | Expr::Or(xs) => xs.iter_mut().for_each(|x| set_clock(x, to)),
        Expr::Exists { body, .. } | Expr::Forall { body, .. } | Expr::Count { body, .. } => {
            set_clock(body, to);
        }
        Expr::Total(t) => t.tallies_mut().for_each(|t| set_clock(&mut t.of, to)),
        _ => {}
    }
}

/// The operator that holds exactly when the operands are swapped.
fn flipped(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Eq,
        CmpOp::Ne => CmpOp::Ne,
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Ge => CmpOp::Le,
    }
}

/// `input op rhs` on an input the caller chooses a column's value into. A null input
/// satisfies no comparison with a value, and so every `!=` (#359).
fn input_atom(
    domain: &Domain,
    op: TsCmp,
    rhs: &Term,
    input: usize,
    decl: &FnInput,
) -> Result<Expr, String> {
    let unsupported = || "a condition on a chosen value the generator does not print".to_string();
    let e = match (domain, rhs) {
        (Domain::Enum(_) | Domain::NullableEnum(_), Term::Lit(v)) if domain.name(*v).is_some() => {
            let wire = domain.name(*v).ok_or_else(unsupported)?.to_string();
            let InputType::Value(FieldType::Enum(enum_ty)) = &decl.ty else {
                return Err(unsupported());
            };
            Expr::InputEnumEq {
                input,
                nullable: decl.nullable,
                enum_ty: enum_ty.clone(),
                value: EnumValue {
                    ident: type_ident(&wire),
                    wire,
                    label: None,
                },
            }
        }
        (Domain::Bool | Domain::NullableBool, Term::Lit(v)) if domain.truth(*v).is_some() => {
            Expr::InputBoolEq {
                input,
                nullable: decl.nullable,
                value: domain.truth(*v) == Some(true),
            }
        }
        (
            Domain::Nullable
            | Domain::NullableEnum(_)
            | Domain::NullableBool
            | Domain::NullableInt(_),
            Term::Lit(v),
        ) if matches!(domain, Domain::Nullable) || *v == Value::NULL => {
            let is_null = if decl.nullable {
                Expr::InputIsNull { input }
            } else {
                Expr::False
            };
            if *v == Value::NULL {
                is_null
            } else {
                Expr::Not(Box::new(is_null))
            }
        }
        _ => return Err(unsupported()),
    };
    match op {
        TsCmp::Eq => Ok(e),
        TsCmp::Ne => Ok(Expr::Not(Box::new(e))),
        _ => Err(unsupported()),
    }
}

/// Points each quantifier at the input its list became.
pub(super) fn remap_lists(e: &mut Expr, to: &[usize]) {
    match e {
        Expr::Not(x) => remap_lists(x, to),
        Expr::And(xs) | Expr::Or(xs) => xs.iter_mut().for_each(|x| remap_lists(x, to)),
        Expr::Exists { input, body, .. }
        | Expr::Forall { input, body, .. }
        | Expr::Count { input, body, .. } => {
            *input = to[*input];
            remap_lists(body, to);
        }
        Expr::Total(t) => {
            for tally in t.tallies_mut() {
                tally.input = to[tally.input];
                remap_lists(&mut tally.of, to);
            }
        }
        _ => {}
    }
}

/// A lifecycle comparison as the generated code's.
fn ir_op(op: TsCmp) -> CmpOp {
    match op {
        TsCmp::Eq => CmpOp::Eq,
        TsCmp::Ne => CmpOp::Ne,
        TsCmp::Lt => CmpOp::Lt,
        TsCmp::Le => CmpOp::Le,
        TsCmp::Gt => CmpOp::Gt,
        TsCmp::Ge => CmpOp::Ge,
    }
}
