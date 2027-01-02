//! Totals (`Pred::Total`) in the encoding. SMT-LIB has no sum over the rows of a sort, so each
//! addend of a total is a function `t<k>` from the rows it is about (an order) to a number, and
//! the encoding says what is true of the sum it stands for:
//!
//! - in every state: it is 0 where no present row is worth anything, and, where no amount is
//!   below 0, it is at least what each row is worth;
//! - over a step: it changes by what the step's own rows are worth after and before. A step writes
//!   the rows its params name and no others, so what every other row is worth is as it was,
//!   unless the addend reads a cell of another row (`Addend::far`), which the fact then asks of
//!   every row. A step on every matching row (`Effect::Each`) leaves the function open.
//!
//! Each is true of the sum in every state and step at any number of rows, so the encoding still
//! over-approximates. `step_tv` evaluates them with `t<k>` read as the sum the explorer adds up.

use super::*;
use crate::lifecycle::build::rebind;
use crate::lifecycle::cone::VarSet;
use crate::lifecycle::types::Total;

/// One addend of the system's totals, apart from the rows it is about: those are its binders
/// `0..args`, in the order it first reads them, and the row added up is the next one. Two totals
/// that read alike share one, whatever their own binders are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Addend {
    pub entity: EntId,
    pub args: Vec<EntId>,
    pub of: Pred,
    pub amount: Option<Term>,
}

/// The slot references of `of` and `amount` to rows around the total, which has `depth`
/// binders around it, in the order they first come; `None` with one at the successor or a
/// read of the clock.
fn around(of: &Pred, amount: Option<&Term>, depth: usize) -> Option<Vec<At>> {
    let mut out: Vec<At> = Vec::new();
    let mut whole = true;
    let mut see = |t: &Term| match t {
        Term::Slot { at, .. } | Term::Index(at) => match at {
            At::Next(_) => whole = false,
            At::Bound(b) if usize::from(*b) >= depth => {}
            at if out.contains(at) => {}
            at => out.push(*at),
        },
        Term::Now => whole = false,
        Term::Lit(_) | Term::Int(_) | Term::Arith(_) => {}
    };
    of.each_term(&mut see);
    amount.iter().for_each(|t| t.each_leaf(&mut see));
    whole.then_some(out)
}

/// `of` and `amount`, an addend over `entity`, as an `Addend`, with the rows it is about.
fn apart(
    entity: EntId,
    of: &Pred,
    amount: Option<&Term>,
    params: &[EntId],
    bound: &[EntId],
) -> Option<(Addend, Vec<At>)> {
    let depth = bound.len();
    let rows = around(of, amount, depth)?;
    let at = |at: At| match rows.iter().position(|r| *r == at) {
        Some(i) => At::Bound(u8::try_from(i).expect("few rows")),
        None => match at {
            At::Bound(b) => {
                let own = usize::from(b) - depth + rows.len();
                At::Bound(u8::try_from(own).expect("few binders"))
            }
            at => unreachable!("{at:?} is around the total"),
        },
    };
    let args = (rows.iter())
        .map(|at| match at {
            At::Param(p) | At::Next(p) => params[usize::from(*p)],
            At::Bound(b) => bound[usize::from(*b)],
        })
        .collect();
    let amount = amount.map(|t| {
        // `rebind` takes a predicate.
        match rebind(&Pred::Cmp(t.clone(), CmpOp::Eq, Term::Int(0)), &at) {
            Pred::Cmp(t, ..) => t,
            _ => unreachable!("a comparison stays one"),
        }
    });
    let addend = Addend {
        entity,
        args,
        of: rebind(of, &at),
        amount,
    };
    Some((addend, rows))
}

/// The addends of every total in the rules and guards of `ts`, each once.
pub(super) fn addends(ts: &TransitionSystem) -> Vec<Addend> {
    fn walk(p: &Pred, params: &[EntId], bound: &mut Vec<EntId>, out: &mut Vec<Addend>) {
        match p {
            Pred::Not(p) => walk(p, params, bound, out),
            Pred::And(ps) | Pred::Or(ps) => ps.iter().for_each(|p| walk(p, params, bound, out)),
            Pred::Forall { entity, body }
            | Pred::Exists { entity, body }
            | Pred::Count { entity, body, .. } => {
                bound.push(*entity);
                walk(body, params, bound, out);
                bound.pop();
            }
            Pred::Total(total) => {
                for a in &total.addends {
                    let of = apart(total.entity, &a.of, a.amount.as_ref(), params, bound);
                    out.extend(of.map(|(a, _)| a).filter(|a| !out.contains(a)));
                }
            }
            Pred::True | Pred::False | Pred::Cmp(..) | Pred::In(..) => {}
        }
    }
    let mut out = Vec::new();
    for a in ts.actions() {
        let params: Vec<EntId> = a.params.iter().map(|p| p.entity).collect();
        for g in &a.guards {
            walk(&g.pred, &params, &mut Vec::new(), &mut out);
        }
    }
    for inv in ts.invariants() {
        walk(&inv.body, &[], &mut inv.binders.clone(), &mut out);
    }
    out
}

impl Addend {
    /// The vars it reads, and those it reads of a row other than the one added up.
    fn reads(&self, ts: &TransitionSystem) -> (VarSet, VarSet) {
        let own = At::Bound(u8::try_from(self.args.len()).expect("few rows"));
        let mut all = VarSet::from([ts.entity(self.entity).exists]);
        ts.pred_reads(&self.of, &mut all);
        let mut far: VarSet = (self.of.nodes())
            .filter_map(|p| match p {
                Pred::Forall { entity, .. }
                | Pred::Exists { entity, .. }
                | Pred::Count { entity, .. } => Some(ts.entity(*entity).exists),
                _ => None,
            })
            .collect();
        let mut see = |t: &Term| {
            if let Term::Slot { var, at } = t {
                all.insert(*var);
                if *at != own {
                    far.insert(*var);
                }
            }
        };
        self.of.each_term(&mut see);
        (self.amount.iter()).for_each(|t| t.each_leaf(&mut see));
        (all, far)
    }

    /// The sum the explorer adds up in `state`, for the rows `args`.
    pub(super) fn sum(
        &self,
        ts: &TransitionSystem,
        state: &crate::lifecycle::expr::StateSlice,
        args: Vec<u8>,
    ) -> i64 {
        ts.added(self.entity, &self.of, self.amount.as_ref(), state, args)
    }
}

impl Enc<'_> {
    fn sum(&self, k: usize, frame: Frame) -> Fun {
        let name = match frame {
            Frame::Pre => format!("t{k}"),
            Frame::Post => format!("t{k}_n"),
        };
        Fun {
            name,
            args: (self.addends()[k].args.iter())
                .map(|e| Sort::Ent(*e))
                .collect(),
            ret: Sort::Int,
        }
    }

    /// The addends whose vars and rows are all in the part it declares.
    fn own_addends(&self) -> impl Iterator<Item = (usize, &Addend)> + '_ {
        self.addends().iter().enumerate().filter(|(_, a)| {
            self.part.is_none_or(|part| {
                let (reads, _) = a.reads(self.ts);
                (reads.iter().map(|v| self.owner(*v)))
                    .chain(a.args.iter().map(|e| Some(*e)))
                    .all(|node| part.contains(&node))
            })
        })
    }

    /// What the row `b<args>` is worth in `frame`, for the rows `b0`, ..: 0 for an absent one
    /// and one the condition does not hold of.
    fn worth(&self, a: &Addend, frame: Frame) -> R<Expr> {
        let mut bound_to = a.args.clone();
        bound_to.push(a.entity);
        let scope = Scope {
            frame,
            params: &[],
            bound: bound_to,
            at_x: false,
        };
        let of = self.pred(&a.of, &scope)?;
        let amount = match &a.amount {
            None => Expr::int(1),
            Some(t) => match self.term(t, &scope)? {
                Op::Num(n) | Op::Var(n, Domain::Int(_)) => n,
                _ => return Err(Unsupported("a total of no number".to_string())),
            },
        };
        let row = bound(a.args.len(), a.entity);
        let counted = and(vec![self.present(a.entity, frame, &row), of]);
        Ok(smt::ite(counted, amount, Expr::int(0)))
    }

    /// The rows `b0`, .. an addend is about, and that none is `nil`.
    fn about(a: &Addend) -> (Vec<Expr>, Vec<Expr>) {
        let rows: Vec<Expr> = (a.args.iter().enumerate())
            .map(|(i, e)| bound(i, *e))
            .collect();
        let there = (rows.iter().zip(&a.args))
            .map(|(b, e)| not(eq(b.clone(), nil(*e))))
            .collect();
        (rows, there)
    }

    /// `fact` for every row `rows` and `more`, when there is any.
    fn every(rows: Vec<Expr>, there: Vec<Expr>, fact: Expr) -> Expr {
        let fact = match there.is_empty() {
            true => fact,
            false => smt::implies(all(there), fact),
        };
        match rows.is_empty() {
            true => fact,
            false => smt::forall(rows, fact),
        }
    }

    /// What is true of addend `k` in every state of `frame`.
    fn sum_facts(&self, k: usize, a: &Addend, frame: Frame) -> R<Vec<Command>> {
        let worth = self.worth(a, frame)?;
        let (rows, there) = Self::about(a);
        let sum = self.sum(k, frame).apply(rows.clone());
        let row = bound(rows.len(), a.entity);
        let zero = || Expr::int(0);
        let some = smt::exists(vec![row.clone()], not(eq(worth.clone(), zero())));
        let empty = or(vec![some, eq(sum.clone(), zero())]);
        let mut out = vec![Self::every(rows.clone(), there.clone(), empty)];
        // A number column is never below 0; arithmetic can be.
        if !matches!(a.amount, Some(Term::Arith(_))) {
            let at_least = |n: Expr| smt::rel(Rel::Le, n, sum.clone());
            out.push(Self::every(rows.clone(), there.clone(), at_least(zero())));
            let mut both = rows;
            both.push(row);
            out.push(Self::every(both, there, at_least(worth)));
        }
        Ok(out.into_iter().map(Command::Assert).collect())
    }

    /// The functions of the pre-state and what is true of them.
    pub(super) fn sum_declarations(&self) -> Vec<Command> {
        let mut out = Vec::new();
        for (k, a) in self.own_addends() {
            out.push(Command::DeclareFun(self.sum(k, Frame::Pre)));
            // A function without facts is any number: `sum_step` leaves it open too.
            out.extend(self.sum_facts(k, a, Frame::Pre).unwrap_or_default());
        }
        out
    }

    /// The functions of the successor of `action`, after those of its vars.
    pub(super) fn sum_step(&self, action: &Action) -> Vec<Command> {
        let writes = self.ts.action_writes(action);
        let mut out = Vec::new();
        for (k, a) in self.own_addends() {
            let (rows, there) = Self::about(a);
            let (pre, post) = (self.sum(k, Frame::Pre), self.sum(k, Frame::Post));
            let was = pre.apply(rows.clone());
            let (reads, far) = a.reads(self.ts);
            if reads.is_disjoint(&writes) {
                out.push(Command::DefineFun(post, rows, was));
                continue;
            }
            let worths =
                (self.worth(a, Frame::Pre)).and_then(|w| Ok((w, self.worth(a, Frame::Post)?)));
            let (Ok((before, after)), None) = (worths, action.each()) else {
                out.push(Command::DeclareFun(post));
                out.extend(self.sum_facts(k, a, Frame::Post).unwrap_or_default());
                continue;
            };
            let row = bound(rows.len(), a.entity);
            let own: Vec<Expr> = (action.params.iter().enumerate())
                .filter(|(_, p)| p.entity == a.entity)
                .map(|(i, p)| param(i, p.entity))
                .collect();
            // Two params can name one row, which changes once.
            let mut now = was;
            for (i, p) in own.iter().enumerate() {
                let at = |worth: &Expr| smt::let_in(vec![(row.clone(), p.clone())], worth.clone());
                let change = smt::sub(at(&after), at(&before));
                let seen: Vec<Expr> = (own[..i].iter())
                    .map(|q| eq(q.clone(), p.clone()))
                    .collect();
                let change = match seen.is_empty() || planted("prove_sum_twice") {
                    true => change,
                    false => smt::ite(any(seen), Expr::int(0), change),
                };
                now = smt::add(now, change);
            }
            if far.is_disjoint(&writes) || planted("prove_sum_far") {
                out.push(Command::DefineFun(post, rows, now));
                continue;
            }
            let mut other: Vec<Expr> = (own.iter())
                .map(|p| not(eq(row.clone(), p.clone())))
                .collect();
            other.push(not(eq(before, after)));
            let changed = smt::exists(vec![row], all(other));
            let same = eq(post.apply(rows.clone()), now);
            out.push(Command::DeclareFun(post));
            out.push(Command::Assert(Self::every(
                rows,
                there,
                or(vec![changed, same]),
            )));
            out.extend(self.sum_facts(k, a, Frame::Post).unwrap_or_default());
        }
        out
    }

    /// A total as the functions of its addends compared with its other side.
    pub(super) fn total(&self, total: &Total, scope: &Scope) -> R<Expr> {
        let open = || Unsupported("a total that reads the successor or the clock".to_string());
        let mut sum = Expr::int(0);
        for (i, a) in total.addends.iter().enumerate() {
            let (addend, rows) = apart(
                total.entity,
                &a.of,
                a.amount.as_ref(),
                scope.params,
                &scope.bound,
            )
            .ok_or_else(open)?;
            let k = (self.addends().iter())
                .position(|b| *b == addend)
                .ok_or_else(|| Unsupported("a sum or a count".to_string()))?;
            self.worth(&addend, scope.frame)?;
            let rows = rows.iter().map(|at| self.row(*at, scope).0).collect();
            let one = self.sum(k, scope.frame).apply(rows);
            sum = match (i, a.minus) {
                (0, false) => one,
                (_, true) => smt::sub(sum, one),
                (_, false) => smt::add(sum, one),
            };
        }
        self.compare(&Op::Num(sum), total.op, &self.term(&total.than, scope)?)
    }
}

#[cfg(test)]
mod tests {
    use crate::lifecycle::planted::dropping;
    use crate::lifecycle::prove::encode::{step_faults, MOVE_CAP};
    use crate::lifecycle::tests::system_from;
    use crate::lifecycle::Bounds;
    use std::num::NonZeroU8;

    /// The first fault of the encoding of `src` against its native steps at `rows` rows, every
    /// action having made a move.
    fn fault(src: &str, rows: u8, plant: Option<&str>) -> Option<String> {
        let bounds = Bounds::uniform(NonZeroU8::new(rows).unwrap(), 3);
        let ts = system_from(src, bounds);
        let check = || step_faults(&ts, &ts, MOVE_CAP, &[]);
        let check = match plant {
            Some(plant) => dropping(plant, check),
            None => check(),
        };
        if check.faults.is_empty() {
            assert!(check.moves.iter().all(|n| *n > 0), "{:?}", check.moves);
        }
        check.faults.into_iter().next()
    }

    const ORDER: &str = r#"
entity Order "O" { id: Int @pk  total: Int @default(0) }
entity Line "L" { id: Int @pk  amount: Int @range(0..2)  kept: Bool @default(false) }
relate(Line, Order, N:1)
usecase Start "start"
usecase Add "add"
usecase Keep "keep"
usecase Remove "remove"
creates(Start, Order)
creates(Add, Line)
chooses(Add, Line.amount)
sets(Keep, Line.kept == true)
deletes(Remove, Line)
condition Room "room"
holds(Room, sum(Line.amount) <= 2)
applies_to(Room, Add)
required(Order, sum(Line.amount, kept == true) <= 9)
required(Order, count(Line) <= total)
"#;

    /// Two accounts a transfer names by their roles, which may be one account.
    const BANK: &str = r#"
entity Bank "B" { id: Int @pk  cap: Int @default(3) }
entity Account "A" { id: Int @pk  bal: Int @default(0) }
entity Transfer "T" { id: Int @pk }
relate(Account, Bank, N:1)
relate(Transfer, Account, N:1).role(debit)
relate(Transfer, Account, N:1).role(credit)
usecase Found "found"
usecase Open "open"
usecase Move "move"
creates(Found, Bank)
creates(Open, Account)
creates(Move, Transfer)
updates(Move, Account).role(credit)
sets(Move, Account.bal == Account.bal + 1).role(credit)
required(Bank, sum(Account.bal) <= cap)
"#;

    /// An addend that asks a column of the order, which `Close` writes and names no line.
    const FAR: &str = r#"
entity Order "O" { id: Int @pk  status: Enum(open, closed) @default(open) }
entity Line "L" { id: Int @pk  amount: Int @range(1..2) }
relate(Line, Order, N:1)
usecase Start "start"
usecase Add "add"
usecase Close "close"
creates(Start, Order)
creates(Add, Line)
chooses(Add, Line.amount)
transitions(Close, Order.status, open -> closed)
required(Order, sum(Line.amount, Order.status == closed) <= 3)
"#;

    #[test]
    fn every_native_step_is_one_of_the_encoding_at_one_and_two_rows() {
        for src in [ORDER, BANK, FAR] {
            for rows in [1, 2] {
                assert_eq!(fault(src, rows, None), None, "{rows} rows of {src}");
            }
        }
    }

    #[test]
    fn a_planted_wrong_sum_fails_the_step() {
        let says = |f: Option<String>, step: &str| {
            let f = f.expect("a fault");
            assert!(f.contains(&format!("the step {step}")), "{f}");
        };
        says(fault(BANK, 1, Some("prove_sum_twice")), "Move");
        says(fault(FAR, 1, Some("prove_sum_far")), "Close");
    }
}
