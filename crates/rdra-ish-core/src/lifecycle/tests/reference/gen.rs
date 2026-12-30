//! Random models of the reference interpreter's subset, as source text, with the bounds to
//! compare them at. `scripts/reduction-diff.py` draws constructs the subset leaves out, such
//! as timers, so this generator is the subset's own. `model` draws no key;
//! `keyed_model` draws keys and quantifiers (its own doc says which shapes).
//!
//! Each `model` has one or two entities of up to three columns (Enum, Bool, Int, nullable
//! String; `@null`, `@default` and an Int `@check` at random), a creating use case or none
//! (pre-existing),
//! updating use cases that `sets` a literal, `null` or `present` (with `.when` guards, one
//! or two lines a column), move an Enum by `transitions` arms (with choices and `.when`), or
//! write nothing, a deleting use case, `applies_to` guards, and one to three rules of each
//! entity of the four written forms. Bounds: one to three instances, Int range 0..=1 to
//! 0..=3.
//!
//! `variant_model` draws as `model` does, with variation columns among the columns and
//! `chooses` lines among the writes.
//! `given_model` adds to it `chooses` lines on Bool, Int and nullable String columns;
//! `split_model` adds to it a use case that writes two unjoined entities, split into two
//! steps (D10); `keyed_split_model` does the same over a parent, its child and an entity
//! no key joins, `guarded_split_model` the same with guards that read other rows, and
//! `split3_model` over three unjoined entities, in three steps;
//! `copy_model` draws as `keyed_model` does, with variations, `chooses` and copies;
//! `after_model` draws a chain of keys, a guard along it and an `after(UC).assert` on the row
//! the guard's path joins (D17).

use std::fmt::Write as _;
use std::num::NonZeroU8;

use super::Bounds;
use crate::model::ColumnType;

/// A xorshift generator: the same seed gives the same model on every platform.
#[derive(Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// True with probability `p` percent.
    fn chance(&mut self, p: usize) -> bool {
        self.below(100) < p
    }

    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

#[derive(Clone)]
enum Ty {
    Enum(usize),
    /// A column typed by a variation of this many values, `x0`, `x1`, ..
    Var(usize),
    Bool,
    Int,
    Str,
}

#[derive(Clone)]
struct Col {
    name: String,
    ty: Ty,
    null: bool,
}

struct Gen {
    rng: Rng,
    int_max: usize,
    src: String,
    conds: usize,
    /// Draw variation columns and `chooses` (`variant_model`); off, the draws are `model`'s.
    variants: bool,
    /// Draw a `chooses` of columns of the other types too (`given_model`).
    given: bool,
    /// The `variation` declarations, written ahead of the entities.
    vars: String,
}

impl Gen {
    /// A comparison of a column of `cols`, its column named bare or as `E.col`.
    fn atom(&mut self, cols: &[Col], qual: &str) -> String {
        let c = self.rng.pick(cols).clone();
        let name = format!("{qual}{}", c.name);
        if c.null && self.rng.chance(20) {
            let v = if self.rng.chance(50) {
                "null"
            } else {
                "present"
            };
            let op = if self.rng.chance(70) { "==" } else { "!=" };
            return format!("{name} {op} {v}");
        }
        match c.ty {
            Ty::Enum(k) | Ty::Var(k) => {
                let p = if matches!(c.ty, Ty::Var(_)) { "x" } else { "v" };
                let v = self.rng.below(k);
                match self.rng.below(3) {
                    0 => format!("{name} == {p}{v}"),
                    1 => format!("{name} != {p}{v}"),
                    _ => {
                        let w = (v + 1) % k;
                        let op = if self.rng.chance(50) { "in" } else { "not in" };
                        format!("{name} {op} ({p}{v}, {p}{w})")
                    }
                }
            }
            Ty::Bool => {
                let op = if self.rng.chance(70) { "==" } else { "!=" };
                format!("{name} {op} {}", self.rng.chance(50))
            }
            Ty::Int => {
                let others: Vec<&Col> = cols
                    .iter()
                    .filter(|o| matches!(o.ty, Ty::Int) && o.name != c.name)
                    .collect();
                let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                if !others.is_empty() && self.rng.chance(25) {
                    let o = self.rng.pick(&others).name.clone();
                    return format!("{name} {op} {qual}{o}");
                }
                format!("{name} {op} {}", self.rng.below(self.int_max + 1))
            }
            Ty::Str => format!("{name} == present"),
        }
    }

    /// A new condition on `ent`, by name.
    fn condition(&mut self, ent: &str, cols: &[Col]) -> String {
        self.conds += 1;
        let name = format!("C{}", self.conds);
        let n = 1 + self.rng.below(2);
        let atoms: Vec<String> = (0..n)
            .map(|_| self.atom(cols, &format!("{ent}.")))
            .collect();
        let _ = writeln!(self.src, "condition {name} \"c\"");
        let _ = writeln!(self.src, "holds({name}, {})", atoms.join(", "));
        name
    }

    /// A value `sets` may write to `c`.
    fn value(&mut self, c: &Col) -> String {
        if c.null && self.rng.chance(25) {
            return "null".into();
        }
        match c.ty {
            Ty::Enum(k) => format!("v{}", self.rng.below(k)),
            Ty::Bool => self.rng.chance(50).to_string(),
            Ty::Int if c.null && self.rng.chance(30) => "present".into(),
            Ty::Int => self.rng.below(self.int_max + 1).to_string(),
            Ty::Str => "present".into(),
            Ty::Var(k) => format!("x{}", self.rng.below(k)),
        }
    }

    /// `chooses` lines for a variation column of `ent` by `uc` that `taken` (the column its
    /// `sets` write) is not: the value-less form, or one or two values, each with a `.when`
    /// at times.
    fn chooses(&mut self, uc: &str, ent: &str, cols: &[Col], taken: Option<&str>) {
        if self.given {
            for c in cols {
                if matches!(c.ty, Ty::Bool | Ty::Int | Ty::Str)
                    && Some(c.name.as_str()) != taken
                    && self.rng.chance(30)
                {
                    let _ = writeln!(self.src, "chooses({uc}, {ent}.{})", c.name);
                }
            }
        }
        let vars: Vec<Col> = (cols.iter())
            .filter(|c| matches!(c.ty, Ty::Var(_)) && Some(c.name.as_str()) != taken)
            .cloned()
            .collect();
        if vars.is_empty() || !self.rng.chance(50) {
            return;
        }
        let c = self.rng.pick(&vars).clone();
        let Ty::Var(k) = c.ty else { unreachable!() };
        if self.rng.chance(40) {
            let _ = writeln!(self.src, "chooses({uc}, {ent}.{})", c.name);
            return;
        }
        let first = self.rng.below(k);
        for v in [first, (first + 1) % k].iter().take(1 + self.rng.below(2)) {
            let when = if self.rng.chance(30) {
                format!(".when({})", self.condition(ent, cols))
            } else {
                String::new()
            };
            let _ = writeln!(self.src, "chooses({uc}, {ent}.{}, x{v}){when}", c.name);
        }
    }

    /// At times, a copy `sets(uc, ent.t == F.s)` into a column `t` of `cols` other than
    /// `taken`, from a column of the same type of a source in `from` (not `t` itself).
    fn copy(
        &mut self,
        uc: &str,
        ent: &str,
        cols: &[Col],
        taken: Option<&str>,
        from: &[(&str, &Vec<Col>)],
    ) {
        if !self.rng.chance(50) {
            return;
        }
        let same = |a: &Ty, b: &Ty| match (a, b) {
            (Ty::Enum(x), Ty::Enum(y)) => x == y,
            (Ty::Int, Ty::Int) | (Ty::Bool, Ty::Bool) | (Ty::Str, Ty::Str) => true,
            _ => false,
        };
        let mut pairs = Vec::new();
        for t in cols.iter().filter(|t| Some(t.name.as_str()) != taken) {
            for (f, fcols) in from {
                for sc in fcols.iter() {
                    // The analysis refuses a nullable source into a non-null target.
                    let fits = t.null || !sc.null;
                    if same(&t.ty, &sc.ty) && fits && !(*f == ent && sc.name == t.name) {
                        pairs.push((t.name.clone(), f.to_string(), sc.name.clone()));
                    }
                }
            }
        }
        if pairs.is_empty() {
            return;
        }
        let (t, f, sc) = self.rng.pick(&pairs).clone();
        let _ = writeln!(self.src, "sets({uc}, {ent}.{t} == {f}.{sc})");
    }

    /// `sets` lines for one column of `ent` by `uc`: one, or two guarded ones.
    fn sets(&mut self, uc: &str, ent: &str, cols: &[Col], writable: &[Col]) -> Option<String> {
        if writable.is_empty() {
            return None;
        }
        let c = self.rng.pick(writable).clone();
        let lines = if self.rng.chance(30) { 2 } else { 1 };
        for _ in 0..lines {
            let v = self.value(&c);
            let when = if lines == 2 || self.rng.chance(30) {
                format!(".when({})", self.condition(ent, cols))
            } else {
                String::new()
            };
            let _ = writeln!(self.src, "sets({uc}, {ent}.{} == {v}){when}", c.name);
        }
        Some(c.name)
    }

    /// Declares entity `name` with one to three columns.
    fn entity(&mut self, name: &str) -> Vec<Col> {
        let int_max = self.int_max;
        let g = self;
        let ncols = 1 + g.rng.below(3);
        let mut cols = Vec::new();
        let _ = writeln!(g.src, "entity {name} \"{name}\" {{\n  id: Int @pk");
        for i in 0..ncols {
            let ty = match g.rng.below(4) {
                _ if g.variants && g.rng.chance(45) => Ty::Var(2 + g.rng.below(2)),
                0 | 1 => Ty::Enum(2 + g.rng.below(2)),
                2 => Ty::Int,
                _ if g.rng.chance(50) => Ty::Bool,
                _ => Ty::Str,
            };
            let null = matches!(ty, Ty::Str) || g.rng.chance(30);
            let col = Col {
                name: format!("c{i}"),
                ty: ty.clone(),
                null,
            };
            let mut decl = match &ty {
                Ty::Enum(k) => {
                    let vs: Vec<String> = (0..*k).map(|v| format!("v{v}")).collect();
                    format!("Enum({})", vs.join(", "))
                }
                Ty::Var(k) => {
                    let v = format!("V{name}{i}");
                    let _ = writeln!(g.vars, "variation {v} \"{v}\" {{");
                    for x in 0..*k {
                        let _ = writeln!(g.vars, "  x{x} \"x{x}\"");
                    }
                    let _ = writeln!(g.vars, "}}");
                    v
                }
                Ty::Bool => "Bool".into(),
                Ty::Int => "Int".into(),
                Ty::Str => "String".into(),
            };
            if null {
                decl.push_str(" @null");
            }
            if matches!(ty, Ty::Int) && g.rng.chance(15) {
                let _ = write!(decl, " @check(c{i} <= {})", g.rng.below(int_max + 1));
            }
            if !matches!(ty, Ty::Str) && g.rng.chance(25) {
                let v = match &ty {
                    Ty::Enum(k) => format!("v{}", g.rng.below(*k)),
                    Ty::Var(k) => format!("x{}", g.rng.below(*k)),
                    Ty::Bool => "true".into(),
                    _ => g.rng.below(int_max + 1).to_string(),
                };
                let _ = write!(decl, " @default({v})");
            }
            let _ = writeln!(g.src, "  {}: {decl}", col.name);
            cols.push(col);
        }
        let _ = writeln!(g.src, "}}");
        cols
    }

    fn rule(&mut self, ent: &str, cols: &[Col]) {
        let atoms = |g: &mut Gen, n: usize| -> String {
            (0..n)
                .map(|_| g.atom(cols, ""))
                .collect::<Vec<_>>()
                .join(", ")
        };
        // `.when(Cond)` on a `forbidden` or an `invariant` adds the condition's body.
        let when = |g: &mut Gen| -> String {
            match g.rng.chance(20) {
                true => format!(".when({})", g.condition(ent, cols)),
                false => String::new(),
            }
        };
        let line = match self.rng.below(4) {
            0 => {
                let n = 1 + self.rng.below(2);
                let a = atoms(self, n);
                format!("forbidden({ent}, {a}){}", when(self))
            }
            1 => format!("required({ent}, {})", atoms(self, 1)),
            2 => format!("exclusive({ent}, {})", atoms(self, 2)),
            _ => {
                let guard = when(self);
                let (g, t) = (atoms(self, 1), atoms(self, 1));
                format!("invariant({ent}){guard}.when({g}).then({t})")
            }
        };
        let _ = writeln!(self.src, "{line}");
    }
}

/// The model of `seed`, and the bounds to compare it at.
pub(super) fn model(seed: u64) -> (String, Bounds) {
    model_with(Rng::new(seed), false, 0)
}

/// A random model as `model` draws it, with variation columns (some `@null`, some with a
/// `@default`) and `chooses` lines: the value-less form, or values with `.when` guards, on a
/// created or an updated row. A pre-existing entity's variation columns start at any value
/// (D4), and a created row's unwritten ones fork (D8).
pub(super) fn variant_model(seed: u64) -> (String, Bounds) {
    model_with(Rng::new(seed ^ 0x5641_5249), true, 0)
}

/// A random model as `variant_model` draws it, whose use cases `chooses` Bool, Int and nullable
/// String columns too: the caller gives any value of the column's domain.
pub(super) fn given_model(seed: u64) -> (String, Bounds) {
    drawn_model(Rng::new(seed ^ 0x4749_5645), true, true, 0)
}

/// A random model as `variant_model` draws it, with two entities and a use case `Both` that
/// writes both: no key joins them, so it is split into two transaction groups (D10), each a
/// step with its own `sets`, the second binding the row the first left by its run mark.
pub(super) fn split_model(seed: u64) -> (String, Bounds) {
    model_with(Rng::new(seed ^ 0x5350_4C54), true, 2)
}

/// A random model as `split_model` draws it, of three unjoined entities, whose use case `Both`
/// writes all three, split into three steps (D10).
pub(super) fn split3_model(seed: u64) -> (String, Bounds) {
    model_with(Rng::new(seed ^ 0x5350_4C33), true, 3)
}

/// A random model as `split_model` draws it, of one or two unjoined entities, whose use case
/// `Both` writes them through two or three APIs, so that steps of one run write one entity (D10).
pub(super) fn same_row_model(seed: u64) -> (String, Bounds) {
    let mut rng = Rng::new(seed ^ 0x5341_4D45);
    let ents = 1 + rng.below(2);
    let apis = 2 + rng.below(2);
    let (drawn, b) = drawn_model(rng.clone(), false, false, ents);
    // `Both` keeps its lines and writes through the APIs below instead.
    let own = |l: &&str| {
        ["creates(Both", "updates(Both", "deletes(Both"]
            .iter()
            .any(|w| l.starts_with(w))
    };
    let mut src: String = drawn
        .lines()
        .filter(|l| !own(l))
        .flat_map(|l| [l, "\n"])
        .collect();
    for api in 0..apis {
        let kind = *rng.pick(&["creates", "updates", "updates", "updates", "deletes"]);
        let e = ["A", "B"][rng.below(ents)];
        let _ = writeln!(
            src,
            "api P{api} \"p\"\ninvokes(Both, P{api})\n{kind}(P{api}, {e})"
        );
    }
    // At most two slots each, so that three rows of a run stay small.
    let slots = NonZeroU8::new(1 + rng.below(2) as u8).expect("n > 0");
    (src, Bounds::uniform(slots, b.int_max))
}

/// `split` is the number of entities a split use case writes, or 0 for none.
fn model_with(rng: Rng, variants: bool, split: usize) -> (String, Bounds) {
    drawn_model(rng, variants, false, split)
}

fn drawn_model(mut rng: Rng, variants: bool, given: bool, split: usize) -> (String, Bounds) {
    let int_max = 1 + rng.below(3);
    let ents = if split > 0 { split } else { 1 + rng.below(2) };
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants,
        given,
        vars: String::new(),
    };
    let mut per_entity = Vec::new();
    for e in 0..ents {
        let name = ["A", "B", "C"][e].to_string();
        let cols = g.entity(&name);
        per_entity.push((name, cols));
    }
    for (name, cols) in &per_entity {
        // An Enum column `transitions` moves is a state model, which no `sets` writes.
        let lifecycle = (cols.iter())
            .find(|c| matches!(c.ty, Ty::Enum(_)) && !c.null)
            .filter(|_| g.rng.chance(60))
            .map(|c| match c.ty {
                Ty::Enum(k) => (c.name.clone(), k),
                _ => unreachable!(),
            });
        let writable: Vec<Col> = (cols.iter())
            .filter(|c| lifecycle.as_ref().is_none_or(|(l, _)| *l != c.name))
            .cloned()
            .collect();
        if g.rng.chance(65) {
            let uc = format!("Make{name}");
            let _ = writeln!(g.src, "usecase {uc} \"make\"\ncreates({uc}, {name})");
            let taken = match g.rng.chance(40) {
                true => g.sets(&uc, name, cols, &writable),
                false => None,
            };
            if g.variants {
                g.chooses(&uc, name, cols, taken.as_deref());
            }
            if g.rng.chance(20) {
                let c = g.condition(name, cols);
                let _ = writeln!(g.src, "applies_to({c}, {uc})");
            }
        }
        for u in 0..1 + g.rng.below(3) {
            let uc = format!("Up{name}{u}");
            let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {name})");
            let mut taken = None;
            match (g.rng.below(5), &lifecycle) {
                (0 | 1, _) => taken = g.sets(&uc, name, cols, &writable),
                (2 | 3, Some((col, k))) => {
                    let (col, k) = (col.clone(), *k);
                    for _ in 0..1 + g.rng.below(2) {
                        let (a, b) = (g.rng.below(k), g.rng.below(k));
                        let when = if g.rng.chance(30) {
                            format!(".when({})", g.condition(name, cols))
                        } else {
                            String::new()
                        };
                        let _ =
                            writeln!(g.src, "transitions({uc}, {name}.{col}, v{a} -> v{b}){when}");
                    }
                }
                _ => {}
            }
            if g.variants {
                g.chooses(&uc, name, cols, taken.as_deref());
            }
            if g.rng.chance(25) {
                let c = g.condition(name, cols);
                let _ = writeln!(g.src, "applies_to({c}, {uc})");
            }
        }
        if g.rng.chance(30) {
            let uc = format!("Del{name}");
            let _ = writeln!(g.src, "usecase {uc} \"del\"\ndeletes({uc}, {name})");
        }
        for _ in 0..1 + g.rng.below(3) {
            g.rule(name, cols);
        }
    }
    if split > 0 {
        let _ = writeln!(g.src, "usecase Both \"both\"");
        for (name, cols) in &per_entity {
            let kind = *g.rng.pick(&["creates", "updates", "updates", "deletes"]);
            let _ = writeln!(g.src, "{kind}(Both, {name})");
            if kind != "deletes" && g.rng.chance(60) {
                g.sets("Both", name, cols, cols);
            }
        }
    }
    let n = |g: &mut Gen| {
        let most = if ents == 1 {
            3
        } else if ents == 2 {
            2
        } else {
            1
        };
        NonZeroU8::new(1 + g.rng.below(most) as u8).expect("n > 0")
    };
    let mut bounds = Bounds::uniform(n(&mut g), int_max as u8);
    if ents == 2 && g.rng.chance(30) {
        bounds.per_entity.insert("B".into(), n(&mut g));
    }
    (g.vars + &g.src, bounds)
}

/// A random model with keys and quantifiers: a parent `A`, a child `B` of it by one `relate`
/// of a random shape (N:1, 1:N, 1:1, `1..*:1`, `0..2:1`, with `.optional()` and `.on_delete`
/// at random), and at times a third entity `C`, the child of `A` or `B` or joined to neither.
/// Use cases write one entity, or a child and its parent in one step; guards read the written
/// row, its parent, a child of it or an unjoined entity, and quantify over the children of a
/// row they compare; rules include quantifier rules. Bounds: one to three instances, Int range
/// 0..=1 or 0..=2.
pub(super) fn keyed_model(seed: u64) -> (String, Bounds) {
    keyed_with(Rng::new(seed ^ 0x4B45_5953), false)
}

/// A random model as `keyed_model` draws it, with variation columns, `chooses`, and copies
/// `sets(UC, E.c == F.d)` from the row itself, from the parent its key names, or from the
/// other row a two-entity step writes.
pub(super) fn copy_model(seed: u64) -> (String, Bounds) {
    keyed_with(Rng::new(seed ^ 0x434F_5059), true)
}

fn keyed_with(mut rng: Rng, copies: bool) -> (String, Bounds) {
    let int_max = 1 + rng.below(2);
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants: copies,
        given: false,
        vars: String::new(),
    };
    let three = g.rng.chance(40);
    let names: &[&str] = if three { &["A", "B", "C"] } else { &["A", "B"] };
    let cols: Vec<Vec<Col>> = names.iter().map(|n| g.entity(n)).collect();
    // (child, parent) per key.
    let mut keys = vec![(1, 0)];
    if three {
        match g.rng.below(3) {
            0 => keys.push((2, 0)),
            1 => keys.push((2, 1)),
            _ => {}
        }
    }
    for &(c, p) in &keys {
        let (child, parent) = (names[c], names[p]);
        let mut line = match g.rng.below(5) {
            0 => format!("relate({child}, {parent}, N:1)"),
            1 => format!("relate({parent}, {child}, 1:N)"),
            2 => format!("relate({child}, {parent}, 1:1)"),
            3 => format!("relate({child}, {parent}, 1..*:1)"),
            _ => format!("relate({child}, {parent}, 0..2:1)"),
        };
        if g.rng.chance(30) {
            line.push_str(".optional()");
        }
        if g.rng.chance(30) {
            let action = *g
                .rng
                .pick(&["cascade", "restrict", "set_null", "no_action"]);
            let _ = write!(line, ".on_delete({action})");
        }
        let _ = writeln!(g.src, "{line}");
    }
    let parent_of = |e: usize| keys.iter().find(|(c, _)| *c == e).map(|(_, p)| *p);
    let children_of = |e: usize| -> Vec<usize> {
        (keys.iter())
            .filter(|(_, p)| *p == e)
            .map(|(c, _)| *c)
            .collect()
    };
    // A guard of a use case that writes `e`: on `e`, its parent, a child, an unjoined
    // entity, or a quantifier over children of a compared row.
    let guard = |g: &mut Gen, uc: &str, e: usize| {
        let mut on = vec![e];
        on.extend(parent_of(e));
        on.extend(children_of(e));
        if three && g.rng.chance(20) {
            on.extend(
                (0..names.len())
                    .filter(|x| parent_of(*x).is_none() && children_of(*x).is_empty() && *x != e),
            );
        }
        let x = *g.rng.pick(&on);
        let name = g.condition(names[x], &cols[x]);
        let kids = children_of(x);
        if !kids.is_empty() && g.rng.chance(40) {
            let k = *g.rng.pick(&kids);
            g.quantify(names[k], &cols[k]);
        }
        let _ = writeln!(g.src, "applies_to({name}, {uc})");
    };
    for (e, name) in names.iter().enumerate() {
        let col = &cols[e];
        if g.rng.chance(60) {
            let uc = format!("Make{name}");
            let _ = writeln!(g.src, "usecase {uc} \"make\"\ncreates({uc}, {name})");
            let taken = match g.rng.chance(30) {
                true => g.sets(&uc, name, col, col),
                false => None,
            };
            if copies {
                let mut from = vec![(names[e], &cols[e])];
                from.extend(parent_of(e).map(|p| (names[p], &cols[p])));
                g.copy(&uc, name, col, taken.as_deref(), &from);
                g.chooses(&uc, name, col, taken.as_deref());
            }
            if g.rng.chance(30) {
                guard(&mut g, &uc, e);
            }
        }
        for u in 0..1 + g.rng.below(2) {
            let uc = format!("Up{name}{u}");
            let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {name})");
            let taken = g.sets(&uc, name, col, col);
            if copies {
                let mut from = vec![(names[e], &cols[e])];
                from.extend(parent_of(e).map(|p| (names[p], &cols[p])));
                g.copy(&uc, name, col, taken.as_deref(), &from);
                g.chooses(&uc, name, col, taken.as_deref());
            }
            if g.rng.chance(40) {
                guard(&mut g, &uc, e);
            }
        }
        if g.rng.chance(25) {
            let uc = format!("Del{name}");
            let _ = writeln!(g.src, "usecase {uc} \"del\"\ndeletes({uc}, {name})");
            if g.rng.chance(30) {
                guard(&mut g, &uc, e);
            }
        }
    }
    // A child and its parent in one step.
    if g.rng.chance(60) {
        let (c, p) = *g.rng.pick(&keys);
        let (child, parent) = (names[c], names[p]);
        let uc = "Pair";
        let _ = writeln!(g.src, "usecase {uc} \"pair\"");
        match g.rng.below(5) {
            0 => {
                let _ = writeln!(g.src, "creates({uc}, {child})\nupdates({uc}, {parent})");
                g.sets(uc, parent, &cols[p], &cols[p]);
            }
            1 => {
                let _ = writeln!(g.src, "creates({uc}, {child})\ncreates({uc}, {parent})");
            }
            2 => {
                let _ = writeln!(g.src, "updates({uc}, {child})\nupdates({uc}, {parent})");
                g.sets(uc, child, &cols[c], &cols[c]);
                g.sets(uc, parent, &cols[p], &cols[p]);
            }
            3 => {
                let _ = writeln!(g.src, "updates({uc}, {child})\ncreates({uc}, {parent})");
                g.sets(uc, child, &cols[c], &cols[c]);
            }
            _ => {
                let _ = writeln!(g.src, "updates({uc}, {child})\ndeletes({uc}, {parent})");
                g.sets(uc, child, &cols[c], &cols[c]);
            }
        }
        // A copy into the child, from its own row or the parent the step writes, when the
        // step writes the child and leaves the column to the copy.
        let pair = g
            .src
            .rsplit("usecase Pair")
            .next()
            .unwrap_or("")
            .to_string();
        let written = |e: &str, c: &str| pair.contains(&format!("{e}.{c} =="));
        if copies && !pair.contains(&format!("deletes({uc}, {child})")) {
            let free: Vec<Col> = (cols[c].iter())
                .filter(|x| !written(child, &x.name))
                .cloned()
                .collect();
            let from = [(parent, &cols[p]), (child, &cols[c])];
            g.copy(uc, child, &free, None, &from);
        }
        if g.rng.chance(30) {
            guard(&mut g, uc, c);
        }
    }
    for (e, name) in names.iter().enumerate() {
        for _ in 0..1 + g.rng.below(2) {
            g.rule(name, &cols[e]);
        }
        let kids = children_of(e);
        let related: Vec<usize> = kids.iter().copied().chain(parent_of(e)).collect();
        if !related.is_empty() && g.rng.chance(40) {
            let r = *g.rng.pick(&related);
            let when = match g.rng.chance(50) {
                true => format!(".when({})", g.atom(&cols[e], "")),
                false => String::new(),
            };
            let q = g.quantifier(names[r], &cols[r]);
            let _ = writeln!(g.src, "invariant({name}){when}{q}");
        }
    }
    let n = |g: &mut Gen| NonZeroU8::new(1 + g.rng.below(2) as u8).expect("n > 0");
    let mut bounds = Bounds::uniform(n(&mut g), int_max as u8);
    if g.rng.chance(30) {
        let e = names[g.rng.below(names.len())];
        bounds.per_entity.insert(
            e.into(),
            NonZeroU8::new(1 + g.rng.below(3) as u8).expect("n > 0"),
        );
    }
    (g.vars + &g.src, bounds)
}

/// A random model of three entities: a parent `A`, a child `B` of it by one `relate` of a
/// random shape (`.optional()` and `.on_delete` at random), and `C`, which no key joins. Use
/// cases write one entity, with guards on the row they write, and a use case `Both` writes `A`
/// or `B` and `C`, split into two steps (D10). Bounds: one or two instances, Int range 0..=1 or
/// 0..=2.
pub(super) fn keyed_split_model(seed: u64) -> (String, Bounds) {
    keyed_split_with(Rng::new(seed ^ 0x4B53_504C), false)
}

/// A random model as `keyed_split_model` draws it, whose guards may read the parent of the row
/// they write, a child of it, the entity no key joins, or count children of a row they compare;
/// `Both`'s guard, which applies to its first step, reads the parent or a child of `A` or `B`.
pub(super) fn guarded_split_model(seed: u64) -> (String, Bounds) {
    keyed_split_with(Rng::new(seed ^ 0x4753_504C), true)
}

fn keyed_split_with(mut rng: Rng, guarded: bool) -> (String, Bounds) {
    let int_max = 1 + rng.below(2);
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants: false,
        given: false,
        vars: String::new(),
    };
    let names = ["A", "B", "C"];
    let cols: Vec<Vec<Col>> = names.iter().map(|n| g.entity(n)).collect();
    let mut line = match g.rng.below(5) {
        0 => "relate(B, A, N:1)".to_string(),
        1 => "relate(A, B, 1:N)".to_string(),
        2 => "relate(B, A, 1:1)".to_string(),
        3 => "relate(B, A, 1..*:1)".to_string(),
        _ => "relate(B, A, 0..2:1)".to_string(),
    };
    if g.rng.chance(30) {
        line.push_str(".optional()");
    }
    if g.rng.chance(30) {
        let action = *g
            .rng
            .pick(&["cascade", "restrict", "set_null", "no_action"]);
        let _ = write!(line, ".on_delete({action})");
    }
    let _ = writeln!(g.src, "{line}");
    // A guard of a use case that writes `e`: on `e` alone, or, when `guarded`, on its parent, a
    // child of it, `C`, or a count of `B` rows under an `A` row it compares.
    let guard = |g: &mut Gen, uc: &str, e: usize| {
        let x = if guarded {
            *g.rng.pick(&match e {
                0 => vec![0, 1, 2],
                1 => vec![1, 0, 2],
                _ => vec![2, 0, 1],
            })
        } else {
            e
        };
        let c = g.condition(names[x], &cols[x]);
        if guarded && x == 0 && g.rng.chance(40) {
            g.quantify(names[1], &cols[1]);
        }
        let _ = writeln!(g.src, "applies_to({c}, {uc})");
    };
    for (e, name) in names.iter().enumerate() {
        let col = &cols[e];
        if g.rng.chance(60) {
            let uc = format!("Make{name}");
            let _ = writeln!(g.src, "usecase {uc} \"make\"\ncreates({uc}, {name})");
            if g.rng.chance(30) {
                g.sets(&uc, name, col, col);
            }
            if g.rng.chance(25) {
                guard(&mut g, &uc, e);
            }
        }
        for u in 0..1 + g.rng.below(2) {
            let uc = format!("Up{name}{u}");
            let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {name})");
            g.sets(&uc, name, col, col);
            if g.rng.chance(30) {
                guard(&mut g, &uc, e);
            }
        }
        if g.rng.chance(25) {
            let uc = format!("Del{name}");
            let _ = writeln!(g.src, "usecase {uc} \"del\"\ndeletes({uc}, {name})");
        }
    }
    let _ = writeln!(g.src, "usecase Both \"both\"");
    let first = *g.rng.pick(&[0usize, 1]);
    let mut written = [first, 2];
    if g.rng.chance(50) {
        written.swap(0, 1);
    }
    for e in written {
        let kind = *g.rng.pick(&["creates", "updates", "updates", "deletes"]);
        let _ = writeln!(g.src, "{kind}(Both, {})", names[e]);
        if kind != "deletes" && g.rng.chance(60) {
            g.sets("Both", names[e], &cols[e], &cols[e]);
        }
    }
    if guarded && g.rng.chance(60) {
        // The parent of `B`, or a child of `A`: rows the split's other step does not write.
        let x = 1 - first;
        let c = g.condition(names[x], &cols[x]);
        if x == 1 && g.rng.chance(40) {
            g.quantify(names[1], &cols[1]);
        }
        let _ = writeln!(g.src, "applies_to({c}, Both)");
    }
    for (e, name) in names.iter().enumerate() {
        for _ in 0..1 + g.rng.below(2) {
            g.rule(name, &cols[e]);
        }
    }
    let n = |g: &mut Gen| NonZeroU8::new(1 + g.rng.below(2) as u8).expect("n > 0");
    let bounds = Bounds::uniform(n(&mut g), int_max as u8);
    (g.vars + &g.src, bounds)
}

impl Gen {
    /// `.has/.none/.at_most/.at_least/.exactly` over rows of `ent`.
    fn quantifier(&mut self, ent: &str, cols: &[Col]) -> String {
        let what = match self.rng.chance(30) {
            true => ent.to_string(),
            false => self.atom(cols, &format!("{ent}.")),
        };
        match self.rng.below(5) {
            0 => format!(".has({what})"),
            1 => format!(".none({what})"),
            2 => format!(".at_most({}, {what})", 1 + self.rng.below(2)),
            3 => format!(".at_least(2, {what})"),
            _ => format!(".exactly({}, {what})", 1 + self.rng.below(2)),
        }
    }

    /// Appends a quantifier over rows of `ent` to the `holds` line just written.
    fn quantify(&mut self, ent: &str, cols: &[Col]) {
        let q = self.quantifier(ent, cols);
        if self.src.ends_with('\n') {
            self.src.pop();
        }
        self.src.push_str(&q);
        self.src.push('\n');
    }
}

/// A random model over a chain of keys `B -> A` and `C -> B`, whose use case `Go` writes one
/// of the three under a guard `holds(G, ..).along(..)` from that entity up or down the chain,
/// one hop or two, comparing the far end and at times the written row; and an
/// `after(Go).assert(..)` on the far end, at times on the written row too, whose atom is the
/// guard's own or another. The far end is a row `Go` does not bind, unless it is the parent a
/// created row binds, so the assert reads the row the guard's path joins (D17); other use
/// cases create, update and delete each entity.
pub(super) fn after_model(seed: u64) -> (String, Bounds) {
    let mut rng = Rng::new(seed ^ 0x4146_5452);
    let int_max = 1 + rng.below(2);
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants: false,
        given: false,
        vars: String::new(),
    };
    let names = ["A", "B", "C"];
    let cols: Vec<Vec<Col>> = names.iter().map(|n| g.entity(n)).collect();
    for (child, parent) in [("B", "A"), ("C", "B")] {
        let shape = *g.rng.pick(&["N:1", "N:1", "1:1", "0..2:1"]);
        let _ = writeln!(g.src, "relate({child}, {parent}, {shape})");
    }
    for (e, name) in names.iter().enumerate() {
        if g.rng.chance(40) {
            let uc = format!("Make{name}");
            let _ = writeln!(g.src, "usecase {uc} \"make\"\ncreates({uc}, {name})");
        }
        let uc = format!("Up{name}");
        let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {name})");
        g.sets(&uc, name, &cols[e], &cols[e]);
        if g.rng.chance(20) {
            let uc = format!("Del{name}");
            let _ = writeln!(g.src, "usecase {uc} \"del\"\ndeletes({uc}, {name})");
        }
    }
    // The written entity, and the path from it along the chain.
    let w = g.rng.below(3);
    let paths: Vec<Vec<usize>> = match w {
        0 => vec![vec![0, 1], vec![0, 1, 2]],
        1 => vec![vec![1, 0], vec![1, 2]],
        _ => vec![vec![2, 1], vec![2, 1, 0]],
    };
    let mut path = g.rng.pick(&paths).clone();
    if g.rng.chance(20) {
        path.reverse();
    }
    let far = match path[0] == w {
        true => path[path.len() - 1],
        false => path[0],
    };
    let kind = *g.rng.pick(&["creates", "updates", "updates", "deletes"]);
    let _ = writeln!(g.src, "usecase Go \"go\"\n{kind}(Go, {})", names[w]);
    if kind != "deletes" && g.rng.chance(70) {
        g.sets("Go", names[w], &cols[w], &cols[w]);
    }
    let guard_atom = g.atom(&cols[far], &format!("{}.", names[far]));
    if g.rng.chance(85) {
        let mut atoms = vec![guard_atom.clone()];
        if g.rng.chance(30) {
            atoms.push(g.atom(&cols[w], &format!("{}.", names[w])));
        }
        let along: Vec<&str> = path.iter().map(|&e| names[e]).collect();
        let _ = writeln!(g.src, "condition G \"g\"");
        let _ = writeln!(
            g.src,
            "holds(G, {}).along({})",
            atoms.join(", "),
            along.join(", ")
        );
        let _ = writeln!(g.src, "applies_to(G, Go)");
    }
    let mut asserted = match g.rng.chance(60) {
        true => vec![guard_atom],
        false => vec![g.atom(&cols[far], &format!("{}.", names[far]))],
    };
    if g.rng.chance(30) {
        asserted.push(g.atom(&cols[w], &format!("{}.", names[w])));
    }
    let _ = writeln!(g.src, "after(Go).assert({})", asserted.join(", "));
    if g.rng.chance(30) {
        let e = g.rng.below(3);
        g.rule(names[e], &cols[e]);
    }
    let n = |g: &mut Gen| NonZeroU8::new(1 + g.rng.below(2) as u8).expect("n > 0");
    let bounds = Bounds::uniform(n(&mut g), int_max as u8);
    (g.vars + &g.src, bounds)
}

/// A random model over a tree of keys, `S`, `A` and `R` children of `G` and `D` a child of
/// `A` (left out at two instances), whose use case `Go` writes one entity under a guard `holds(P, ..).along(..)` along a
/// walk of two to four entities of the tree, at times ending in a brace of two or three
/// siblings of its last entity (`.along(S, G, {A, R})`), comparing one or two path entities
/// and at times one off the path; and at times an `after(Go).assert(..)` on a path entity
/// `Go` does not write. Other use cases create, update and delete each entity.
///
/// At times `Go` creates `D` and, beside it, creates or updates its parent `A` (one
/// transaction group, D6), and its path runs through `G`, the parent of that other row; and
/// at times a write of `Go` has a `.when` guard along a walk from the row it writes (D8), one
/// line or two, and then at times `Go` has no guard of its own.
pub(super) fn path_model(seed: u64) -> (String, Bounds) {
    let mut rng = Rng::new(seed ^ 0x5041_5448);
    let int_max = 1 + rng.below(2);
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants: false,
        given: false,
        vars: String::new(),
    };
    // Two instances at times, then without `D`, to keep the state graph small.
    let two = g.rng.chance(20);
    let names = &["G", "S", "A", "R", "D"][..if two { 4 } else { 5 }];
    // `D` and its parent `A` in one step, on a path through `G`, `A`'s parent. A step's rows
    // are in the order their entities are declared, so `D` is declared before `A`, to make
    // `A` the other row.
    let pair = !two && g.rng.chance(45);
    let order: &[usize] = match pair {
        true => &[0, 1, 4, 2, 3],
        false => &[0, 1, 2, 3, 4][..names.len()],
    };
    let mut cols: Vec<Vec<Col>> = vec![Vec::new(); names.len()];
    for &e in order {
        cols[e] = g.entity(names[e]);
    }
    let edges = &[(1, 0), (2, 0), (3, 0), (4, 2)][..names.len() - 1];
    for &(c, p) in edges {
        let (child, parent) = (names[c], names[p]);
        let mut line = match g.rng.below(4) {
            0 => format!("relate({child}, {parent}, N:1)"),
            1 => format!("relate({parent}, {child}, 1:N)"),
            2 => format!("relate({child}, {parent}, 1:1)"),
            _ => format!("relate({child}, {parent}, 0..2:1)"),
        };
        // `A`'s key to `G` optional more often beside `D`: a created `A` then binds `G` only
        // for the path that reads it (D7).
        if g.rng.chance(if pair && c == 2 { 60 } else { 20 }) {
            line.push_str(".optional()");
        }
        let _ = writeln!(g.src, "{line}");
    }
    for (e, name) in names.iter().enumerate() {
        // Beside `D` and `A` in one step, every entity is made, so that `Go` has rows to bind.
        if pair || g.rng.chance(50) {
            let uc = format!("Make{name}");
            let _ = writeln!(g.src, "usecase {uc} \"make\"\ncreates({uc}, {name})");
        }
        let uc = format!("Up{name}");
        let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {name})");
        g.sets(&uc, name, &cols[e], &cols[e]);
        if g.rng.chance(15) {
            let uc = format!("Del{name}");
            let _ = writeln!(g.src, "usecase {uc} \"del\"\ndeletes({uc}, {name})");
        }
    }
    let near = |x: usize| -> Vec<usize> {
        (edges.iter())
            .filter_map(|&(c, p)| match (c == x, p == x) {
                (true, _) => Some(p),
                (_, true) => Some(c),
                _ => None,
            })
            .collect()
    };
    // A walk of the tree from `start`, of `len` entities or fewer.
    let walk = |g: &mut Gen, start: usize, len: usize| {
        let mut stem = vec![start];
        while stem.len() < len {
            let last = *stem.last().expect("a start");
            let next: Vec<usize> = (near(last).into_iter())
                .filter(|x| !stem.contains(x))
                .collect();
            if next.is_empty() {
                break;
            }
            stem.push(*g.rng.pick(&next));
        }
        stem
    };
    // The written entity, and a walk of the tree, from it more often than not.
    let w = if pair { 4 } else { g.rng.below(names.len()) };
    let start = match g.rng.chance(60) {
        true => w,
        false => g.rng.below(names.len()),
    };
    let len = 2 + g.rng.below(3);
    let mut stem = walk(&mut g, start, len);
    if pair {
        stem = g
            .rng
            .pick(&[
                &[4, 2, 0][..],
                &[2, 0],
                &[0, 2],
                &[4, 2, 0, 1],
                &[0, 2, 4],
                &[3, 0, 2],
            ])
            .to_vec();
    }
    // A brace of the last entity's other neighbours, or of the neighbours of the one before.
    let mut braced = Vec::new();
    if g.rng.chance(60) {
        let last = *stem.last().expect("a start");
        let mut free: Vec<usize> = (near(last).into_iter())
            .filter(|x| !stem.contains(x))
            .collect();
        if free.len() < 2 && stem.len() >= 2 {
            let before = stem[stem.len() - 2];
            let other: Vec<usize> = (near(before).into_iter())
                .filter(|y| !stem[..stem.len() - 1].contains(y))
                .collect();
            if other.len() >= 2 {
                stem.pop();
                free = other;
            }
        }
        if free.len() >= 2 {
            let k = if free.len() > 2 && g.rng.chance(30) {
                3
            } else {
                2
            };
            while braced.len() < k {
                let x = *g.rng.pick(&free);
                if !braced.contains(&x) {
                    braced.push(x);
                }
            }
        }
    }
    let path: Vec<usize> = stem.iter().chain(&braced).copied().collect();
    let kind = match pair {
        // At one instance `D` names its only `A`, so a step that also creates `A` creates `D`.
        true => "creates",
        false => *g.rng.pick(&["creates", "updates", "updates", "deletes"]),
    };
    let _ = writeln!(g.src, "usecase Go \"go\"\n{kind}(Go, {})", names[w]);
    // The rows `Go` writes, and the column each `sets` took.
    let mut written = vec![(w, None)];
    if pair {
        let other = *g.rng.pick(&["creates", "creates", "creates", "updates"]);
        let _ = writeln!(g.src, "{other}(Go, A)");
        written.push((2, None));
    }
    if kind != "deletes" {
        for (x, taken) in &mut written {
            if g.rng.chance(60) {
                *taken = g.sets("Go", names[*x], &cols[*x], &cols[*x]);
            }
        }
    }
    // A write whose `.when` reads along a walk from its row: one line, or two, the other's
    // guard plain or along a walk too.
    let mut write_path = false;
    if kind != "deletes" && g.rng.chance(65) {
        let (x, taken) = g.rng.pick(&written).clone();
        let free: Vec<Col> = (cols[x].iter())
            .filter(|c| Some(c.name.as_str()) != taken.as_deref())
            .cloned()
            .collect();
        if !free.is_empty() {
            write_path = true;
            let c = g.rng.pick(&free).clone();
            for line in 0..1 + usize::from(g.rng.chance(25)) {
                let v = g.value(&c);
                let when = match line == 0 || g.rng.chance(50) {
                    true => {
                        let from = match pair && g.rng.chance(50) {
                            true => *g.rng.pick(&[4, 2]),
                            false => x,
                        };
                        let len = 2 + g.rng.below(2);
                        let route = walk(&mut g, from, len);
                        let e = *g.rng.pick(&route);
                        let atom = g.atom(&cols[e], &format!("{}.", names[e]));
                        g.conds += 1;
                        let q = format!("Q{}", g.conds);
                        let along: Vec<&str> = route.iter().map(|&r| names[r]).collect();
                        let _ = writeln!(g.src, "condition {q} \"q\"");
                        let _ = writeln!(g.src, "holds({q}, {atom}).along({})", along.join(", "));
                        q
                    }
                    false => g.condition(names[x], &cols[x]),
                };
                let _ = writeln!(
                    g.src,
                    "sets(Go, {}.{} == {v}).when({when})",
                    names[x], c.name
                );
            }
        }
    }
    let mut compared: Vec<usize> = vec![*g.rng.pick(&path)];
    if g.rng.chance(40) {
        compared.push(*g.rng.pick(&path));
    }
    if g.rng.chance(15) {
        compared.push(g.rng.below(names.len()));
    }
    compared.dedup();
    let atoms: Vec<String> = (compared.iter())
        .map(|&e| g.atom(&cols[e], &format!("{}.", names[e])))
        .collect();
    let mut along: Vec<String> = stem.iter().map(|&e| names[e].to_string()).collect();
    if !braced.is_empty() {
        let b: Vec<&str> = braced.iter().map(|&e| names[e]).collect();
        along.push(format!("{{{}}}", b.join(", ")));
    }
    let _ = writeln!(g.src, "condition P \"p\"");
    let _ = writeln!(
        g.src,
        "holds(P, {}).along({})",
        atoms.join(", "),
        along.join(", ")
    );
    // Beside a write's path, at times no guard of the use case, so that it steps more often.
    if !write_path || g.rng.chance(50) {
        let _ = writeln!(g.src, "applies_to(P, Go)");
    }
    let unwritten: Vec<usize> = (path.iter().copied())
        .filter(|&e| written.iter().all(|&(x, _)| x != e))
        .collect();
    if kind != "deletes" && !unwritten.is_empty() && g.rng.chance(40) {
        let e = *g.rng.pick(&unwritten);
        let atom = g.atom(&cols[e], &format!("{}.", names[e]));
        let _ = writeln!(g.src, "after(Go).assert({atom})");
    }
    if g.rng.chance(30) {
        let e = g.rng.below(names.len());
        g.rule(names[e], &cols[e]);
    }
    let n = NonZeroU8::new(1 + u8::from(two)).expect("n > 0");
    (g.vars + &g.src, Bounds::uniform(n, int_max as u8))
}

/// One `@per` entity of `per_pair`: its name, its parent, the values its `status` declares
/// (`None`: no `status`, so `@per` adds `none` and `issued`), and whether it has a Bool `f`.
struct PerEnt {
    name: &'static str,
    parent: &'static str,
    declared: Option<Vec<String>>,
    flag: bool,
}

impl PerEnt {
    /// Every value of its `status` after the expansion, `none` first.
    fn values(&self) -> Vec<String> {
        let mut out = vec!["none".to_string()];
        match &self.declared {
            Some(vs) => out.extend(vs.iter().cloned()),
            None => out.push("issued".to_string()),
        }
        out
    }

    /// The declaration as written with `@per`.
    fn sugar(&self) -> String {
        let mut s = format!(
            "entity {0} \"{0}\" @per({1}) {{\n  id: Int @pk\n",
            self.name, self.parent
        );
        if let Some(vs) = &self.declared {
            let _ = writeln!(s, "  status: Enum({})", vs.join(", "));
        }
        if self.flag {
            s.push_str("  f: Bool\n");
        }
        s.push_str("}\n");
        s
    }

    /// The declaration as the explicit encoding, written by hand: `none "Not issued"` first
    /// and `@default(none)` on the status (added after the other columns when none is
    /// declared), and the 1:1 key right after the declaration.
    fn explicit(&self) -> String {
        let status = match &self.declared {
            Some(vs) => format!("Enum(none \"Not issued\", {})", vs.join(", ")),
            None => "Enum(none \"Not issued\", issued \"Issued\")".to_string(),
        };
        let mut s = format!("entity {0} \"{0}\" {{\n  id: Int @pk\n", self.name);
        if self.declared.is_some() {
            let _ = writeln!(s, "  status: {status} @default(none)");
        }
        if self.flag {
            s.push_str("  f: Bool\n");
        }
        if self.declared.is_none() {
            let _ = writeln!(s, "  status: {status} @default(none)");
        }
        let _ = writeln!(s, "}}\nrelate({}, {}, 1:1)", self.name, self.parent);
        s
    }
}

/// A random model with `@per` (#689), in two spellings: with the sugar, and as the explicit
/// encoding docs/theory/semantics.md ("Entities per parent") expands it to, written out here
/// by hand rather than by `analysis::per`. `A` is an entity of `model`'s columns, created,
/// updated and deleted at random; `B @per(A)`, and at times `C @per(B)` (nested) or
/// `C @per(A)` (a sibling of `B`). Use cases move a `@per` entity's status by `transitions`
/// arms (with `.when` on the row, and guards on the parent), set its flag, and at times write
/// `B` and `A` in one step; rules compare the status and the flag. Bounds: one or two
/// instances, Int range 0..=1 or 0..=2.
pub(super) fn per_pair(seed: u64) -> (String, String, Bounds) {
    let mut rng = Rng::new(seed ^ 0x5045_5221);
    let int_max = 1 + rng.below(2);
    let mut g = Gen {
        rng,
        int_max,
        src: String::new(),
        conds: 0,
        variants: false,
        given: false,
        vars: String::new(),
    };
    let a_cols = g.entity("A");
    let a_decl = std::mem::take(&mut g.src);
    let mut pers = vec![("B", "A")];
    match g.rng.below(3) {
        0 => pers.push(("C", "B")),
        1 => pers.push(("C", "A")),
        _ => {}
    }
    let pers: Vec<PerEnt> = (pers.into_iter())
        .map(|(name, parent)| PerEnt {
            name,
            parent,
            declared: g.rng.chance(75).then(|| {
                let k = 1 + g.rng.below(2);
                (1..=k).map(|i| format!("v{i}")).collect()
            }),
            flag: g.rng.chance(30),
        })
        .collect();

    if g.rng.chance(40) {
        let _ = writeln!(g.src, "usecase MakeA \"make\"\ncreates(MakeA, A)");
    }
    let _ = writeln!(g.src, "usecase UpA \"up\"\nupdates(UpA, A)");
    g.sets("UpA", "A", &a_cols, &a_cols);
    if g.rng.chance(20) {
        let _ = writeln!(g.src, "usecase DelA \"del\"\ndeletes(DelA, A)");
    }
    let status_cond = |g: &mut Gen, e: &PerEnt| -> String {
        g.conds += 1;
        let name = format!("C{}", g.conds);
        let v = g.rng.pick(&e.values()).clone();
        let _ = writeln!(g.src, "condition {name} \"c\"");
        let _ = writeln!(g.src, "holds({name}, {}.status == {v})", e.name);
        name
    };
    let arms = |g: &mut Gen, uc: &str, e: &PerEnt| {
        let values = e.values();
        for _ in 0..1 + g.rng.below(2) {
            let (a, b) = (g.rng.pick(&values).clone(), g.rng.pick(&values).clone());
            let when = match g.rng.chance(30) {
                true => format!(".when({})", status_cond(g, e)),
                false => String::new(),
            };
            let _ = writeln!(
                g.src,
                "transitions({uc}, {}.status, {a} -> {b}){when}",
                e.name
            );
        }
    };
    for e in &pers {
        for u in 0..1 + g.rng.below(2) {
            let uc = format!("Up{}{u}", e.name);
            let _ = writeln!(g.src, "usecase {uc} \"up\"\nupdates({uc}, {})", e.name);
            if !e.flag || g.rng.chance(70) {
                arms(&mut g, &uc, e);
            } else {
                let v = g.rng.chance(50);
                let _ = writeln!(g.src, "sets({uc}, {}.f == {v})", e.name);
            }
            if g.rng.chance(40) {
                // A guard on the parent row, through the key.
                let c = match pers.iter().find(|p| p.name == e.parent) {
                    Some(parent) => status_cond(&mut g, parent),
                    None => g.condition("A", &a_cols),
                };
                let _ = writeln!(g.src, "applies_to({c}, {uc})");
            }
        }
        let values = e.values();
        for _ in 0..1 + g.rng.below(2) {
            let i = g.rng.below(values.len());
            let (v, w) = (&values[i], &values[(i + 1) % values.len()]);
            let line = match g.rng.below(3) {
                0 => format!("forbidden({}, status == {v})", e.name),
                1 if e.flag => format!("invariant({}).when(status == {v}).then(f == true)", e.name),
                _ => format!("required({}, status in ({v}, {w}))", e.name),
            };
            let _ = writeln!(g.src, "{line}");
        }
    }
    if g.rng.chance(30) {
        let _ = writeln!(
            g.src,
            "usecase Pair \"pair\"\nupdates(Pair, B)\nupdates(Pair, A)"
        );
        arms(&mut g, "Pair", &pers[0]);
        g.sets("Pair", "A", &a_cols, &a_cols);
    }
    g.rule("A", &a_cols);
    let n = NonZeroU8::new(1 + g.rng.below(2) as u8).expect("n > 0");
    let bounds = Bounds::uniform(n, int_max as u8);
    let sugar: String = pers.iter().map(PerEnt::sugar).collect();
    let explicit: String = pers.iter().map(PerEnt::explicit).collect();
    (
        format!("{a_decl}{sugar}{}", g.src),
        format!("{a_decl}{explicit}{}", g.src),
        bounds,
    )
}

/// `per_pair`'s model with `@per`.
pub(super) fn per_model(seed: u64) -> (String, Bounds) {
    let (sugar, _, bounds) = per_pair(seed);
    (sugar, bounds)
}

/// A random model as `keyed_model` draws it, with one to four temporal properties of random
/// forms appended: `always`, `eventually` and `leads_to` (with `.present()` at times),
/// `stable`, `unchanged(..).when(..)`, `precedes` and `can_reach`, each over the Enum and Bool
/// columns of one entity, or of the parent `A` and the child `B`, joined by `.along(B, A)` or
/// over every pair of rows. `deep-check` holds the engine's verdicts on them to Lean's
/// (`Deep/Temporal.lean`).
pub(super) fn prop_model(seed: u64) -> (String, Bounds) {
    let (mut src, b) = keyed_model(seed);
    let mut rng = Rng::new(seed ^ 0x5052_4F50);
    let Some(model) = super::try_model(&src) else {
        return (src, b);
    };
    // Per entity: its name, its atoms `E.c == v` over Enum and Bool columns, and those columns.
    let mut atoms: Vec<(String, Vec<String>, Vec<String>)> = Vec::new();
    for (_, e) in model.entities.iter() {
        let mut xs = Vec::new();
        let mut cols = Vec::new();
        for c in (e.columns.iter()).filter(|c| !c.is_pk) {
            match &c.col_type {
                ColumnType::Enum(vs) => {
                    cols.push(c.name.clone());
                    xs.extend(vs.iter().map(|v| format!("{}.{} == {v}", e.id, c.name)));
                }
                ColumnType::Bool => {
                    cols.push(c.name.clone());
                    xs.push(format!("{}.{} == true", e.id, c.name));
                    xs.push(format!("{}.{} == false", e.id, c.name));
                }
                _ => {}
            }
        }
        if !xs.is_empty() {
            atoms.push((e.id.clone(), xs, cols));
        }
    }
    if atoms.is_empty() {
        return (src, b);
    }
    let pair: Option<Vec<usize>> = ["A", "B"]
        .iter()
        .map(|n| atoms.iter().position(|a| a.0 == *n))
        .collect();
    for i in 0..1 + rng.below(4) {
        let ents = match &pair {
            Some(p) if rng.chance(35) => p.clone(),
            _ => vec![rng.below(atoms.len())],
        };
        let op = |rng: &mut Rng| -> String {
            let atom = |rng: &mut Rng| {
                let e = ents[rng.below(ents.len())];
                rng.pick(&atoms[e].1).clone()
            };
            let x = atom(rng);
            match rng.below(5) {
                0 => format!("{x} and {}", atom(rng)),
                1 => format!("{x} or {}", atom(rng)),
                _ => x,
            }
        };
        let present = if rng.chance(30) { ".present()" } else { "" };
        let form = match rng.below(7) {
            0 => format!("always({})", op(&mut rng)),
            1 => format!("eventually({}){present}", op(&mut rng)),
            2 => format!("leads_to({}, {}){present}", op(&mut rng), op(&mut rng)),
            3 => format!("stable({})", op(&mut rng)),
            4 => {
                let e = &atoms[ents[rng.below(ents.len())]];
                let c = rng.pick(&e.2).clone();
                format!("unchanged({}.{c}).when({})", e.0, op(&mut rng))
            }
            5 => format!("precedes({}, {})", op(&mut rng), op(&mut rng)),
            _ => format!("can_reach({})", op(&mut rng)),
        };
        let along = if ents.len() == 2 && rng.chance(70) {
            ".along(B, A)"
        } else {
            ""
        };
        let _ = writeln!(src, "property GenP{i} {form}{along}");
    }
    (src, b)
}
