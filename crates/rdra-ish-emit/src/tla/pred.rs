//! `Pred` as TLA+ text, with the explorer's comparison rules (`lifecycle::expr::compare`):
//! numeric when either side is Int-typed, `null` equal only to `null` and never ordered, and
//! an owner compared with a bound entity's slot.

use rdra_ish_core::lifecycle::{
    ArithOp, At, CmpOp, Domain, Pred, Sum, Term, Total, TransitionSystem,
};

use super::{render_value, TlaNames, NULL_INT};

/// Where a predicate is read.
pub(super) struct Ctx<'a> {
    pub ts: &'a TransitionSystem,
    pub names: &'a TlaNames,
    /// Read the post-state (after-asserts).
    pub primed: bool,
    /// Binders already bound outside the predicate (`b0..`).
    pub depth: usize,
}

pub(super) fn at(a: At) -> String {
    match a {
        At::Param(p) | At::Next(p) => format!("p{p}"),
        At::Bound(b) => format!("b{b}"),
    }
}

impl Ctx<'_> {
    fn prime(&self) -> &'static str {
        if self.primed {
            "'"
        } else {
            ""
        }
    }

    /// `E_exists[x] = "present"` in the read state.
    pub fn present(&self, e: rdra_ish_core::lifecycle::EntId, x: &str) -> String {
        let exists = self.names.var(self.ts.entity(e).exists);
        format!("{exists}{}[{x}] = \"present\"", self.prime())
    }

    /// `after = before - amount`, the equation a sum's guard writes out in cases.
    pub fn sum(&self, sum: &Sum) -> String {
        let slot = |t| self.slot(t).map(|(s, _)| s).unwrap_or_default();
        let op = if sum.minus { '-' } else { '+' };
        let (before, amount, after) = (&sum.before, &sum.amount, &sum.after);
        format!("{} = {} {op} {}", slot(after), slot(before), slot(amount))
    }

    pub fn pred(&mut self, p: &Pred) -> String {
        match p {
            Pred::True => "TRUE".to_string(),
            Pred::False => "FALSE".to_string(),
            Pred::Cmp(a, op, b) => self.cmp(a, *op, b),
            Pred::In(a, values) => self.member(a, values, "\\in"),
            Pred::Not(x) => match &**x {
                Pred::In(a, values) => self.member(a, values, "\\notin"),
                x => format!("~({})", self.pred(x)),
            },
            Pred::And(xs) => self.join(xs, "/\\", "TRUE"),
            Pred::Or(xs) => self.join(xs, "\\/", "FALSE"),
            Pred::Forall { entity, body } => self.quantify(*entity, body, true),
            Pred::Exists { entity, body } => self.quantify(*entity, body, false),
            Pred::Count {
                entity,
                body,
                op,
                n,
            } => self.count(*entity, body, *op, *n),
            Pred::Total(total) => self.total(total),
        }
    }

    /// `Cardinality({b \in E_Ids : present /\ body}) <= n`; the module extends `FiniteSets`.
    fn count(
        &mut self,
        e: rdra_ish_core::lifecycle::EntId,
        body: &Pred,
        op: CmpOp,
        n: u8,
    ) -> String {
        let b = format!("b{}", self.depth);
        self.depth += 1;
        let inner = self.pred(body);
        self.depth -= 1;
        let ids = self.names.ids(e);
        let present = self.present(e, &b);
        let sym = symbol(op);
        format!("Cardinality({{{b} \\in {ids} : ({present}) /\\ ({inner})}}) {sym} {n}")
    }

    /// `LET worth(b) == IF present /\ of THEN amount ELSE 0 IN worth(1) + worth(2) <= than`: every
    /// slot written out, since TLA+ has no sum of its own.
    fn total(&mut self, t: &Total) -> String {
        let than = self.number(&t.than);
        let b = format!("b{}", self.depth);
        self.depth += 1;
        let present = self.present(t.entity, &b);
        let worth: Vec<String> = (t.addends.iter())
            .map(|a| {
                let amount = a
                    .amount
                    .as_ref()
                    .map_or("1".to_string(), |n| self.number(n));
                let minus = if a.minus { "-" } else { "" };
                let of = self.pred(&a.of);
                format!("(IF ({present}) /\\ ({of}) THEN {minus}({amount}) ELSE 0)")
            })
            .collect();
        self.depth -= 1;
        let rows: Vec<String> = (1..=self.ts.slots(t.entity))
            .map(|i| format!("worth({i})"))
            .collect();
        format!(
            "LET worth({b}) == {} IN {} {} {than}",
            worth.join(" + "),
            rows.join(" + "),
            symbol(t.op)
        )
    }

    fn join(&mut self, xs: &[Pred], op: &str, empty: &str) -> String {
        match xs {
            [] => empty.to_string(),
            [x] => self.pred(x),
            _ => xs
                .iter()
                .map(|x| format!("({})", self.pred(x)))
                .collect::<Vec<_>>()
                .join(&format!(" {op} ")),
        }
    }

    fn quantify(&mut self, e: rdra_ish_core::lifecycle::EntId, body: &Pred, all: bool) -> String {
        let b = format!("b{}", self.depth);
        self.depth += 1;
        let inner = self.pred(body);
        self.depth -= 1;
        let ids = self.names.ids(e);
        let present = self.present(e, &b);
        if all {
            format!("\\A {b} \\in {ids} : ({present}) => ({inner})")
        } else {
            format!("\\E {b} \\in {ids} : ({present}) /\\ ({inner})")
        }
    }

    pub fn slot(&self, t: &Term) -> Option<(String, &Domain)> {
        match t {
            Term::Slot { var, at: a } => {
                let prime = match a {
                    At::Next(_) => "'",
                    _ => self.prime(),
                };
                Some((
                    format!("{}{prime}[{}]", self.names.var(*var), at(*a)),
                    &self.ts.var(*var).domain,
                ))
            }
            _ => None,
        }
    }

    fn cmp(&self, a: &Term, op: CmpOp, b: &Term) -> String {
        // An owner against a bound entity's slot.
        for (x, y) in [(a, b), (b, a)] {
            if let (Some((owner, Domain::Instance { .. })), Term::Index(i)) = (self.slot(x), y) {
                return match op {
                    CmpOp::Eq => format!("{owner} = {}", at(*i)),
                    CmpOp::Ne => format!("{owner} # {}", at(*i)),
                    _ => "FALSE".to_string(),
                };
            }
        }
        if let (Term::Arith(_), _) | (_, Term::Arith(_)) = (a, b) {
            return self.calculated(a, op, b);
        }
        let numeric_slot = |t: &Term| self.slot(t).filter(|(_, d)| d.is_numeric());
        let domain = numeric_slot(a).or_else(|| numeric_slot(b)).map(|(_, d)| d);
        let is_number = |t: &Term| matches!(t, Term::Int(_) | Term::Now);
        if domain.is_some() || is_number(a) || is_number(b) {
            return self.numeric(a, op, b, domain);
        }
        // Same-domain values: TLA equality on the rendered values is index equality. The
        // build rejects ordered comparisons of non-numeric operands.
        let other = |t: &Term| self.slot(t).map(|(_, d)| d);
        let text = |t: &Term, peer: &Term| match t {
            Term::Lit(v) => match other(peer) {
                Some(d) => render_value(d, *v),
                None => v.0.to_string(),
            },
            Term::Index(i) => at(*i),
            _ => self.slot(t).map(|(s, _)| s).unwrap_or_default(),
        };
        let (l, r) = (text(a, b), text(b, a));
        match op {
            CmpOp::Eq => format!("{l} = {r}"),
            CmpOp::Ne => format!("{l} # {r}"),
            _ => "FALSE".to_string(),
        }
    }

    /// `slot \in {v, ..}` (or `\notin`), each value rendered as `cmp` renders it against the
    /// slot.
    fn member(&mut self, a: &Term, values: &[Term], op: &str) -> String {
        let Some((slot, domain)) = self.slot(a) else {
            let eqs = values
                .iter()
                .map(|v| Pred::Cmp(a.clone(), CmpOp::Eq, v.clone()))
                .collect();
            let any = self.pred(&Pred::Or(eqs));
            return if op == "\\in" {
                any
            } else {
                format!("~({any})")
            };
        };
        let value = |v: &Term| match v {
            Term::Int(n) => n.to_string(),
            Term::Lit(x) if domain.is_numeric() => domain
                .number(*x)
                .map_or_else(|| NULL_INT.to_string(), |n| n.to_string()),
            Term::Lit(x) => render_value(domain, *x),
            _ => self.slot(v).map(|(s, _)| s).unwrap_or_default(),
        };
        let values: Vec<String> = values.iter().map(value).collect();
        format!("{slot} {op} {{{}}}", values.join(", "))
    }

    /// A comparison of arithmetic with a number. Its value can be `NULL_INT` with no operand
    /// null, so null is asked of the columns it reads.
    fn calculated(&self, a: &Term, op: CmpOp, b: &Term) -> String {
        let present = |t: &Term| -> Vec<String> {
            t.leaves()
                .filter_map(|t| self.slot(t))
                .filter(|(_, d)| d.has_null())
                .map(|(s, _)| format!("{s} # {NULL_INT}"))
                .collect()
        };
        let (l, r) = (self.number(a), self.number(b));
        let (pl, pr) = (present(a), present(b));
        let given = |sym: &str| {
            let holds = format!("{l} {sym} {r}");
            (pl.iter().chain(&pr).cloned().chain([holds]))
                .collect::<Vec<_>>()
                .join(" /\\ ")
        };
        let equal = || match pl.is_empty() || pr.is_empty() {
            true => given("="),
            // Two nulls are equal.
            false => {
                let (pl, pr) = (pl.join(" /\\ "), pr.join(" /\\ "));
                format!("(({}) \\/ (~({pl}) /\\ ~({pr})))", given("="))
            }
        };
        match op {
            CmpOp::Eq => equal(),
            CmpOp::Ne => format!("~({})", equal()),
            CmpOp::Lt => given("<"),
            CmpOp::Le => given("<="),
            CmpOp::Gt => given(">"),
            CmpOp::Ge => given(">="),
        }
    }

    /// A side of a comparison of arithmetic, as a number.
    fn number(&self, t: &Term) -> String {
        match t {
            Term::Int(n) => n.to_string(),
            Term::Now => format!("now{}", self.prime()),
            Term::Slot { .. } => self.slot(t).map(|(s, _)| s).unwrap_or_default(),
            Term::Arith(a) => {
                let side = |t: &Term| match (t, self.number(t)) {
                    (Term::Arith(_), n) => format!("({n})"),
                    (_, n) => n,
                };
                let op = match a.op {
                    ArithOp::Add => "+",
                    ArithOp::Sub => "-",
                    ArithOp::Mul => "*",
                };
                format!("{} {op} {}", side(&a.lhs), side(&a.rhs))
            }
            Term::Lit(_) | Term::Index(_) => unreachable!("arithmetic is compared with numbers"),
        }
    }

    /// Numeric comparison; a nullable operand is guarded out of every ordered comparison.
    fn numeric(&self, a: &Term, op: CmpOp, b: &Term, domain: Option<&Domain>) -> String {
        let operand = |t: &Term| -> (String, bool) {
            match t {
                Term::Int(n) => (n.to_string(), false),
                Term::Now => (format!("now{}", self.prime()), false),
                Term::Index(i) => (format!("({} - 1)", at(*i)), false),
                Term::Lit(v) => match domain {
                    Some(d) => match d.number(*v) {
                        Some(n) => (n.to_string(), false),
                        None => (NULL_INT.to_string(), true),
                    },
                    None => (v.0.to_string(), false),
                },
                Term::Slot { .. } => {
                    let (s, d) = self.slot(t).expect("slot");
                    (s, matches!(d, Domain::NullableInt(_)))
                }
                Term::Arith(_) => unreachable!("`calculated` compares arithmetic"),
            }
        };
        let ((l, ln), (r, rn)) = (operand(a), operand(b));
        let sym = match op {
            CmpOp::Eq => return format!("{l} = {r}"),
            CmpOp::Ne => return format!("{l} # {r}"),
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        };
        let mut parts = Vec::new();
        if ln {
            parts.push(format!("{l} # {NULL_INT}"));
        }
        if rn {
            parts.push(format!("{r} # {NULL_INT}"));
        }
        parts.push(format!("{l} {sym} {r}"));
        parts.join(" /\\ ")
    }
}

fn symbol(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "=",
        CmpOp::Ne => "#",
        CmpOp::Lt => "<",
        CmpOp::Le => "<=",
        CmpOp::Gt => ">",
        CmpOp::Ge => ">=",
    }
}
