//! A ground evaluator of `Expr` over a finite structure, for the translation validations of
//! the encoding: of comparisons (`encode/compare_tv.rs`, through `eval`) and of states and
//! steps (`encode/step_tv.rs`, through `eval_in`). It reads numerals, `true`/`false`, `and`,
//! `or`, `not`, `=>`, `=`, `distinct`, `ite`, the orders, `+`, `*`, binary and unary `-`, symbols
//! and functions the structure gives a value, `let`, and `forall`/`exists` over an entity's
//! sort, whose elements are the structure's slots of that entity and `nil`. Anything else
//! fails, so a term outside the fragment is a fault, never a value. This code is trusted: it
//! is the reading of SMT-LIB the checks compare the native semantics with.

use super::{Expr, Node, Sort};
use crate::lifecycle::types::EntId;

/// A ground value: a Boolean, an integer, or a row of an entity's sort (`NIL` for `nil<e>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::lifecycle::prove) enum Val {
    Bool(bool),
    Int(i64),
    Row(i64),
}

/// The row `nil<e>` names: no slot.
pub(in crate::lifecycle::prove) const NIL: i64 = -1;

/// What a term's free symbols mean: constants, functions, and each entity's sort.
pub(in crate::lifecycle::prove) trait Structure {
    /// A constant's value; `None` when the structure gives it none.
    fn constant(&self, name: &str) -> Option<Val>;
    /// A function's value at `args`; `None` when the structure gives it none.
    fn apply(&self, name: &str, args: &[Val]) -> Option<Val>;
    /// How many slots entity `e` has: its sort is the rows `0..n` and `NIL`. `None` when the
    /// structure has no sorts, and then a quantifier is outside the fragment.
    fn slots(&self, e: EntId) -> Option<usize>;
}

/// Symbols read through a function, with no functions and no sorts.
struct Symbols<'a>(&'a dyn Fn(&str) -> Option<Val>);

impl Structure for Symbols<'_> {
    fn constant(&self, name: &str) -> Option<Val> {
        (self.0)(name)
    }

    fn apply(&self, _: &str, _: &[Val]) -> Option<Val> {
        None
    }

    fn slots(&self, _: EntId) -> Option<usize> {
        None
    }
}

/// `e` with each symbol read through `sym`, with no functions and no quantifiers; `Err` names
/// what lies outside the fragment.
pub(in crate::lifecycle::prove) fn eval(
    e: &Expr,
    sym: &dyn Fn(&str) -> Option<Val>,
) -> Result<Val, String> {
    eval_in(e, &Symbols(sym), &mut Vec::new())
}

type Env<'e> = Vec<(&'e str, Val)>;

/// `e` in the structure `m`, with the symbols `env` binds (the innermost last) read first.
/// `and`, `or`, `=>` and `ite` read their arguments left to right and stop once the value is
/// known.
pub(in crate::lifecycle::prove) fn eval_in<'e>(
    e: &'e Expr,
    m: &dyn Structure,
    env: &mut Env<'e>,
) -> Result<Val, String> {
    let bool_of = |x: &'e Expr, env: &mut Env<'e>| match eval_in(x, m, env)? {
        Val::Bool(b) => Ok(b),
        v => Err(format!("{x} is {v:?}, not a Boolean")),
    };
    let int_of = |x: &'e Expr, env: &mut Env<'e>| match eval_in(x, m, env)? {
        Val::Int(n) => Ok(n),
        v => Err(format!("{x} is {v:?}, not an integer")),
    };
    let (head, args) = match &*e.node {
        Node::Num(n) => {
            return i64::try_from(*n)
                .map(Val::Int)
                .map_err(|_| format!("the numeral {n} is past i64"))
        }
        Node::App(head, args) => (head.as_ref(), &args[..]),
        Node::Quant(q, vars, body) => {
            let mut carriers = Vec::with_capacity(vars.len());
            for v in vars {
                let (Node::App(name, _), Sort::Ent(ent)) = (&*v.node, v.sort) else {
                    return Err(format!("{e} binds a symbol of no entity's sort"));
                };
                let n = m
                    .slots(ent)
                    .ok_or_else(|| format!("{e} is outside the fragment"))?;
                carriers.push((name.as_ref(), n));
            }
            let every = *q == "forall";
            let at = env.len();
            let found = quantify(body, m, env, &carriers, every);
            env.truncate(at);
            return Ok(Val::Bool(found? != every));
        }
        Node::Let(binds, body) => {
            let mut vals = Vec::with_capacity(binds.len());
            for (v, t) in binds {
                let Node::App(name, _) = &*v.node else {
                    return Err(format!("{e} binds a non-symbol"));
                };
                vals.push((name.as_ref(), eval_in(t, m, env)?));
            }
            let at = env.len();
            env.extend(vals);
            let out = eval_in(body, m, env);
            env.truncate(at);
            return out;
        }
    };
    Ok(match (head, args) {
        ("true", []) => Val::Bool(true),
        ("false", []) => Val::Bool(false),
        (name, []) => match env.iter().rev().find(|(n, _)| *n == name) {
            Some((_, v)) => *v,
            None => m
                .constant(name)
                .ok_or_else(|| format!("the symbol {name} has no value"))?,
        },
        ("and", xs) => {
            for x in xs {
                if !bool_of(x, env)? {
                    return Ok(Val::Bool(false));
                }
            }
            Val::Bool(true)
        }
        ("or", xs) => {
            for x in xs {
                if bool_of(x, env)? {
                    return Ok(Val::Bool(true));
                }
            }
            Val::Bool(false)
        }
        ("not", [x]) => Val::Bool(!bool_of(x, env)?),
        ("=>", [p, q]) => Val::Bool(!bool_of(p, env)? || bool_of(q, env)?),
        ("=", [a, b]) => Val::Bool(eval_in(a, m, env)? == eval_in(b, m, env)?),
        ("distinct", xs) if xs.len() > 1 => {
            let vs = xs
                .iter()
                .map(|x| eval_in(x, m, env))
                .collect::<Result<Vec<_>, _>>()?;
            Val::Bool((0..vs.len()).all(|i| vs[i + 1..].iter().all(|w| *w != vs[i])))
        }
        ("ite", [c, t, f]) => match bool_of(c, env)? {
            true => eval_in(t, m, env)?,
            false => eval_in(f, m, env)?,
        },
        ("<", [a, b]) => Val::Bool(int_of(a, env)? < int_of(b, env)?),
        ("<=", [a, b]) => Val::Bool(int_of(a, env)? <= int_of(b, env)?),
        (">", [a, b]) => Val::Bool(int_of(a, env)? > int_of(b, env)?),
        (">=", [a, b]) => Val::Bool(int_of(a, env)? >= int_of(b, env)?),
        ("+", [a, b]) => Val::Int(checked(int_of(a, env)?.checked_add(int_of(b, env)?))?),
        ("-", [a, b]) => Val::Int(checked(int_of(a, env)?.checked_sub(int_of(b, env)?))?),
        ("*", [a, b]) => Val::Int(checked(int_of(a, env)?.checked_mul(int_of(b, env)?))?),
        ("-", [a]) => Val::Int(checked(int_of(a, env)?.checked_neg())?),
        (name, xs) => {
            let vs = xs
                .iter()
                .map(|x| eval_in(x, m, env))
                .collect::<Result<Vec<_>, _>>()?;
            m.apply(name, &vs)
                .ok_or_else(|| format!("{e} is outside the fragment"))?
        }
    })
}

/// Whether some binding of the `carriers`' symbols (each to `NIL` or a slot) gives `body` the
/// value `!every`: a witness of an `exists`, a counterexample to a `forall`.
fn quantify<'e>(
    body: &'e Expr,
    m: &dyn Structure,
    env: &mut Env<'e>,
    carriers: &[(&'e str, usize)],
    every: bool,
) -> Result<bool, String> {
    let Some(((name, n), rest)) = carriers.split_first() else {
        return match eval_in(body, m, env)? {
            Val::Bool(b) => Ok(b != every),
            v => Err(format!("{body} is {v:?}, not a Boolean")),
        };
    };
    let n = i64::try_from(*n).map_err(|_| "a sort past i64".to_string())?;
    for row in std::iter::once(NIL).chain(0..n) {
        env.push((name, Val::Row(row)));
        let found = quantify(body, m, env, rest, every);
        env.pop();
        if found? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the symbol `name` occurs in `e`, free or bound.
pub(in crate::lifecycle::prove) fn mentions(e: &Expr, name: &str) -> bool {
    match &*e.node {
        Node::Num(_) => false,
        Node::App(head, args) => {
            (args.is_empty() && head.as_ref() == name) || args.iter().any(|a| mentions(a, name))
        }
        Node::Quant(_, vars, body) => {
            vars.iter().any(|v| mentions(v, name)) || mentions(body, name)
        }
        Node::Let(binds, body) => {
            binds
                .iter()
                .any(|(v, t)| mentions(v, name) || mentions(t, name))
                || mentions(body, name)
        }
    }
}

fn checked(n: Option<i64>) -> Result<i64, String> {
    n.ok_or_else(|| "an integer past i64".to_string())
}

#[cfg(test)]
mod tests {
    use super::super::{and, distinct, eq, ite, not, or, rel, sub, Fun, Rel, Sort};
    use super::*;

    fn at(x: i64) -> impl Fn(&str) -> Option<Val> {
        move |s| (s == "x").then_some(Val::Int(x))
    }

    #[test]
    fn evaluates_the_fragment_and_refuses_the_rest() {
        let x = Expr::sym("x", Sort::Int);
        let t = and(vec![
            rel(Rel::Le, Expr::int(-2), x.clone()),
            or(vec![
                eq(sub(x.clone(), Expr::int(1)), Expr::int(2)),
                not(distinct(vec![x.clone(), Expr::int(0)])),
            ]),
        ]);
        let holds = |v| eval(&t, &at(v)).unwrap();
        assert_eq!(holds(3), Val::Bool(true));
        assert_eq!(holds(0), Val::Bool(true));
        assert_eq!(holds(1), Val::Bool(false));
        assert_eq!(holds(-3), Val::Bool(false));
        let pick = ite(eq(x.clone(), Expr::int(0)), Expr::int(7), x.clone());
        assert_eq!(eval(&pick, &at(0)).unwrap(), Val::Int(7));
        assert!(eval(&Expr::sym("y", Sort::Int), &at(0)).is_err());
        let q = super::super::forall(vec![x.clone()], Expr::bool(true));
        assert!(eval(&q, &at(0)).is_err());
    }

    /// One entity of two slots, whose function `f` is 5 on slot 1 and 0 elsewhere.
    struct Two;

    impl Structure for Two {
        fn constant(&self, _: &str) -> Option<Val> {
            None
        }

        fn apply(&self, name: &str, args: &[Val]) -> Option<Val> {
            match (name, args) {
                ("f", [Val::Row(1)]) => Some(Val::Int(5)),
                ("f", [Val::Row(_)]) => Some(Val::Int(0)),
                _ => None,
            }
        }

        fn slots(&self, _: EntId) -> Option<usize> {
            Some(2)
        }
    }

    #[test]
    fn quantifiers_range_over_the_slots_and_nil() {
        use super::super::{exists, forall, let_in};
        let e = Sort::Ent(EntId::at(0));
        let f = Fun {
            name: "f".to_string(),
            args: vec![e],
            ret: Sort::Int,
        };
        let (b, w) = (Expr::sym("b", e), Expr::sym("w", e));
        let fb = f.apply(vec![b.clone()]);
        let run = |t: &Expr| eval_in(t, &Two, &mut Vec::new()).unwrap();
        // Three rows: nil and two slots; one has f = 5.
        assert_eq!(
            run(&exists(vec![b.clone()], eq(fb.clone(), Expr::int(5)))),
            Val::Bool(true)
        );
        assert_eq!(
            run(&forall(vec![b.clone()], eq(fb.clone(), Expr::int(5)))),
            Val::Bool(false)
        );
        assert_eq!(
            run(&forall(
                vec![b.clone()],
                rel(Rel::Le, Expr::int(0), fb.clone())
            )),
            Val::Bool(true)
        );
        let pairs = exists(
            vec![b.clone(), w.clone()],
            and(vec![
                distinct(vec![b.clone(), w.clone()]),
                eq(fb.clone(), f.apply(vec![w.clone()])),
            ]),
        );
        assert_eq!(run(&pairs), Val::Bool(true), "nil and slot 0 both give 0");
        let bound = exists(
            vec![w.clone()],
            let_in(vec![(b.clone(), w.clone())], eq(fb, Expr::int(5))),
        );
        assert_eq!(run(&bound), Val::Bool(true));
        assert!(eval(&bound, &at(0)).is_err(), "`eval` has no sorts");
        assert!(mentions(&bound, "w") && !mentions(&bound, "c0"));
    }
}
