//! The class tables of a reduced cone's module, read back from the text the printer wrote and
//! compared with the `Reduction` they print (C36 of docs/design/certificate-plan.md): the
//! class count, the initial classes, each `Rep_` table, each `Succ_` table and `Rise`. A
//! table is one line, `<name> == <<cell, ..>>`, so it is read by a small parser of TLA+
//! tuples, sets and `:>`/`@@` functions, and each cell's text by the values of its var's
//! domain.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rdra_ish_core::lifecycle::{Domain, Reduction, TransitionSystem, Value, VarKind};

use super::{render_value, TlaNames};

/// What the module text `tla` prints of the class tables that differs from `ts`'s
/// `Reduction`, one line per fault, each starting with its clause: `Classes`, `Init`, `Rep`,
/// `Succ` or `Rise`. Empty on an unreduced cone and when every table reads back as the
/// reduction's.
pub fn faults(ts: &TransitionSystem, names: &TlaNames, tla: &str) -> Vec<String> {
    let (Some(r), Some(class)) = (ts.reduction(), names.class()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let classes = r.classes();
    let lines: Vec<&str> = tla.lines().collect();
    let find = |prefix: &str| -> Option<&str> {
        lines
            .iter()
            .find_map(|l| l.strip_prefix(prefix))
            .map(str::trim)
    };
    // `TypeOK`, then `Init`, each name the class var's range.
    let range = format!("  /\\ {class} \\in ");
    let mut ranges = lines.iter().filter_map(|l| l.strip_prefix(range.as_str()));
    match ranges.next() {
        Some(n) if n.trim() == format!("1..{classes}") => {}
        other => out.push(format!(
            "Classes: TypeOK gives {class} {:?}, not 1..{classes}",
            other.unwrap_or("no range")
        )),
    }
    let want: BTreeSet<u32> = r.initial_classes().into_iter().collect();
    match ranges.next().map(parse).and_then(|t| t.ok()?.ints()) {
        Some(got) if classes_of(&got) == Some(want.clone()) => {}
        _ => out.push(format!(
            "Init: {class} does not start in the classes {want:?}"
        )),
    }
    for &v in r.obs() {
        let name = names.rep_table(v);
        let d = ts.var(v);
        let texts = texts_of(ts, &d.domain);
        let slots = ts.slots_of(&d.kind);
        let Some(table) = find(&format!("{name} == ")).map(parse).and_then(Result::ok) else {
            out.push(format!("Rep: {name} is not printed as a tuple"));
            continue;
        };
        let rows = table.items().unwrap_or_default();
        if rows.len() != classes {
            out.push(format!(
                "Rep: {name} has {} cells for {classes} classes",
                rows.len()
            ));
            continue;
        }
        for (c, cell) in rows.iter().enumerate() {
            let atoms: Option<Vec<&str>> = match d.kind {
                VarKind::Now => cell.atom().map(|a| vec![a]),
                _ => cell
                    .items()
                    .and_then(|xs| xs.iter().map(Term::atom).collect()),
            };
            let got: Option<Vec<Value>> =
                atoms.and_then(|xs| xs.iter().map(|a| texts.get(*a).copied()).collect());
            let c = u32::try_from(c).expect("a class is a `u32`");
            let want: Option<Vec<Value>> = (0..slots).map(|k| r.rep_value(c, v, k)).collect();
            if got.is_none() || got != want {
                out.push(format!(
                    "Rep: cell {} of {name} is not class {c}'s value",
                    c + 1
                ));
            }
        }
    }
    for &a in r.s_actions() {
        let name = names.succ_table(a);
        let Some(table) = find(&format!("{name} == ")).map(parse).and_then(Result::ok) else {
            out.push(format!("Succ: {name} is not printed as a tuple"));
            continue;
        };
        let rows = table.items().unwrap_or_default();
        if rows.len() != classes {
            out.push(format!(
                "Succ: {name} has {} cells for {classes} classes",
                rows.len()
            ));
            continue;
        }
        for (c, (cell, moves)) in rows.iter().zip(r.class_moves()).enumerate() {
            let want: BTreeSet<u32> = (moves.iter())
                .filter(|(act, _, _)| *act == a)
                .map(|(_, _, to)| *to)
                .collect();
            let got = match cell {
                Term::Set(_) => cell.ints().and_then(|xs| classes_of(&xs)),
                _ => None,
            };
            if got.as_ref() != Some(&want) {
                out.push(format!(
                    "Succ: cell {} of {name} is not class {c}'s moves",
                    c + 1
                ));
            }
        }
    }
    if let Some(name) = names.rise_table() {
        match find(&format!("{name} == ")).map(parse).and_then(Result::ok) {
            Some(table) => {
                let rows = table.items().unwrap_or_default();
                if rows.len() != classes {
                    out.push(format!(
                        "Rise: {name} has {} cells for {classes} classes",
                        rows.len()
                    ));
                }
                let layout = key_layout(ts, r);
                for (c, cell) in rows.iter().enumerate() {
                    let c = u32::try_from(c).expect("a class is a `u32`");
                    let entries: &[(Term, Term)] = match cell {
                        Term::Fun(entries) => entries,
                        Term::Tuple(items) if items.is_empty() => &[],
                        _ => {
                            out.push(format!("Rise: cell {} of {name} is no function", c + 1));
                            continue;
                        }
                    };
                    let got: Option<BTreeMap<Vec<u8>, u32>> = (entries.iter())
                        .map(|(key, to)| {
                            let to = to.atom()?.parse::<u32>().ok()?.checked_sub(1)?;
                            Some((layout.read(key)?, to))
                        })
                        .collect();
                    let want: BTreeMap<Vec<u8>, u32> = (r.rises_from(c).into_iter())
                        .map(|(k, to)| (k.to_vec(), to))
                        .collect();
                    if got.as_ref() != Some(&want) {
                        out.push(format!(
                            "Rise: cell {} of {name} is not class {c}'s rises",
                            c + 1
                        ));
                    }
                }
            }
            None => out.push(format!("Rise: {name} is not printed as a tuple")),
        }
    }
    out
}

/// Each printed class number less one, when each is a class number.
fn classes_of(printed: &[u32]) -> Option<BTreeSet<u32>> {
    printed.iter().map(|n| n.checked_sub(1)).collect()
}

/// Each value of `domain` by the text it prints as.
fn texts_of(ts: &TransitionSystem, domain: &Domain) -> HashMap<String, Value> {
    (0..domain.size(ts))
        .map(Value::at)
        .map(|v| (render_value(domain, v), v))
        .collect()
}

/// The shape of a key of `Rise`, as `module.rs::input_tuple` prints the bytes of
/// `Reduction::rises_from`: one item per raw input, a value for `now` and a tuple of slots for
/// any other var, then one tuple of `TRUE`/`FALSE` per bit group.
struct KeyLayout {
    inputs: Vec<(bool, usize, HashMap<String, Value>)>,
    bits: Vec<usize>,
}

fn key_layout(ts: &TransitionSystem, r: &Reduction) -> KeyLayout {
    KeyLayout {
        inputs: (r.inputs().iter())
            .map(|v| {
                let d = ts.var(*v);
                let now = matches!(d.kind, VarKind::Now);
                (now, ts.slots_of(&d.kind), texts_of(ts, &d.domain))
            })
            .collect(),
        bits: r.bit_slots(ts),
    }
}

impl KeyLayout {
    fn read(&self, key: &Term) -> Option<Vec<u8>> {
        let items = key.items()?;
        if items.len() != self.inputs.len() + self.bits.len() {
            return None;
        }
        let mut out = Vec::new();
        let (raw, bits) = items.split_at(self.inputs.len());
        for ((now, slots, texts), item) in self.inputs.iter().zip(raw) {
            let atoms: Vec<&str> = match now {
                true => vec![item.atom()?],
                false => item
                    .items()?
                    .iter()
                    .map(Term::atom)
                    .collect::<Option<_>>()?,
            };
            if atoms.len() != *slots {
                return None;
            }
            for a in atoms {
                out.push(texts.get(a)?.0);
            }
        }
        for (&slots, item) in self.bits.iter().zip(bits) {
            let cells = item.items()?;
            if cells.len() != slots {
                return None;
            }
            for cell in cells {
                out.push(match cell.atom()? {
                    "TRUE" => 1,
                    "FALSE" => 0,
                    _ => return None,
                });
            }
        }
        Some(out)
    }
}

/// A TLA+ value as the tables print it.
#[derive(Debug, PartialEq, Eq)]
enum Term {
    Atom(String),
    Tuple(Vec<Term>),
    Set(Vec<Term>),
    /// `(k :> v) @@ (k :> v) ..`
    Fun(Vec<(Term, Term)>),
}

impl Term {
    fn atom(&self) -> Option<&str> {
        match self {
            Term::Atom(a) => Some(a),
            _ => None,
        }
    }

    fn items(&self) -> Option<&[Term]> {
        match self {
            Term::Tuple(xs) | Term::Set(xs) => Some(xs),
            _ => None,
        }
    }

    fn ints(&self) -> Option<Vec<u32>> {
        (self.items()?.iter())
            .map(|x| x.atom()?.parse().ok())
            .collect()
    }
}

/// The whole of `text` as one term.
fn parse(text: &str) -> Result<Term, String> {
    let mut p = Parser { text, at: 0 };
    let t = p.term()?;
    p.skip_space();
    match p.at == text.len() {
        true => Ok(t),
        false => Err(format!("text after the term at {}", p.at)),
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.len() - rest.trim_start().len();
    }

    fn eat(&mut self, token: &str) -> bool {
        self.skip_space();
        let found = self.text[self.at..].starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    fn term(&mut self) -> Result<Term, String> {
        if self.eat("<<") {
            return Ok(Term::Tuple(self.items(">>")?));
        }
        if self.eat("{") {
            return Ok(Term::Set(self.items("}")?));
        }
        if self.text[self.at..].starts_with('(') {
            let mut entries = Vec::new();
            loop {
                if !self.eat("(") {
                    return Err(format!("no `(` at {}", self.at));
                }
                let k = self.term()?;
                if !self.eat(":>") {
                    return Err(format!("no `:>` at {}", self.at));
                }
                let v = self.term()?;
                if !self.eat(")") {
                    return Err(format!("no `)` at {}", self.at));
                }
                entries.push((k, v));
                if !self.eat("@@") {
                    return Ok(Term::Fun(entries));
                }
            }
        }
        self.atom().map(Term::Atom)
    }

    /// The items of a tuple or a set up to `close`, separated by commas.
    fn items(&mut self, close: &str) -> Result<Vec<Term>, String> {
        let mut out = Vec::new();
        if self.eat(close) {
            return Ok(out);
        }
        loop {
            out.push(self.term()?);
            if self.eat(close) {
                return Ok(out);
            }
            if !self.eat(",") {
                return Err(format!("no `,` or `{close}` at {}", self.at));
            }
        }
    }

    /// A string literal, quotes and escapes kept as printed, or a bare word: a number,
    /// `TRUE`, `FALSE`.
    fn atom(&mut self) -> Result<String, String> {
        self.skip_space();
        let rest = &self.text[self.at..];
        let len = match rest.strip_prefix('"') {
            Some(body) => {
                let mut escaped = false;
                let end = body
                    .char_indices()
                    .find(|&(_, c)| {
                        let close = c == '"' && !escaped;
                        escaped = c == '\\' && !escaped;
                        close
                    })
                    .map(|(i, _)| i)
                    .ok_or_else(|| format!("an unclosed string at {}", self.at))?;
                end + 2
            }
            None => rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .unwrap_or(rest.len()),
        };
        if len == 0 {
            return Err(format!("no value at {}", self.at));
        }
        self.at += len;
        Ok(rest[..len].to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tla::tests::{reduced_job_cone, system, GATE};
    use crate::tla::{print, print_bound, PrintMode};
    use rdra_ish_core::lifecycle::{Caps, Target};

    /// `tla` with the first `from` on the line that starts with `line` replaced by `to`.
    fn tampered(tla: &str, line: &str, from: &str, to: &str) -> String {
        let at = tla.find(&format!("\n{line}")).expect("the line") + 1;
        let end = at + tla[at..].find('\n').expect("a line end");
        let fixed = tla[at..end].replacen(from, to, 1);
        assert_ne!(fixed, tla[at..end], "{from} is on the line");
        format!("{}{fixed}{}", &tla[..at], &tla[end..])
    }

    /// The clauses of the faults `tables::faults` finds in `tla`.
    fn clauses(ts: &TransitionSystem, names: &TlaNames, tla: &str) -> BTreeSet<String> {
        (faults(ts, names, tla).iter())
            .map(|f| f.split_once(':').map_or(f.as_str(), |(c, _)| c).to_string())
            .collect()
    }

    /// Order's cone in `cone_fold_key_dropped`, reduced, whose S side reads raw inputs.
    fn rising_cone() -> TransitionSystem {
        let src = std::fs::read_to_string(
            "../rdra-ish-cli/tests/engine_corpus/cone_fold_key_dropped.rdra",
        )
        .expect("the corpus case");
        let ts = system(&src);
        let order = (ts.targets().into_iter())
            .find(|t| matches!(t, Target::Entity(e) if ts.entity(*e).id == "Order"))
            .expect("Order's view");
        ts.reduced_cone(
            &ts.target_cone(order),
            [ts.target_seed(order)],
            Caps::VERIFY,
        )
    }

    /// A fault planted in each table of a printed module fails the clause it breaks (C36);
    /// the module as printed has none.
    #[test]
    fn a_planted_table_fault_fails_the_clause_it_breaks() {
        let gate = reduced_job_cone(GATE);
        let b = print(&gate, PrintMode::Safety, "Cone");
        assert!(b.faults.is_empty(), "{:?}", b.faults);
        let bound = print_bound(&gate, PrintMode::Explore, "Cone");
        assert!(bound.faults.is_empty(), "{:?}", bound.faults);
        let (ts, n, tla) = (&gate, &b.names, b.tla.as_str());
        let one = |c: &str| BTreeSet::from([c.to_string()]);
        let range = "  /\\ S_class \\in ";
        let classes = tampered(tla, range, "1..9", "1..8");
        assert_eq!(clauses(ts, n, &classes), one("Classes"));
        let init = tla.replacen(&format!("{range}{{1}}"), &format!("{range}{{2}}"), 1);
        assert_ne!(init, tla);
        assert_eq!(clauses(ts, n, &init), one("Init"));
        let rep = tampered(
            tla,
            "Rep_Gate_status ==",
            "<<\"half\", \"shut\">>",
            "<<\"shut\", \"half\">>",
        );
        assert_eq!(clauses(ts, n, &rep), one("Rep"));
        let succ = tampered(tla, "Succ_Crack ==", "{2, 3}", "{2}");
        assert_eq!(clauses(ts, n, &succ), one("Succ"));
        let short = tampered(tla, "Succ_Swing ==", "{}, {5}", "{5}");
        assert_eq!(clauses(ts, n, &short), one("Succ"));

        let rising = rising_cone();
        assert!(!rising.reduction().expect("reduced").inputs().is_empty());
        let b = print(&rising, PrintMode::Safety, "Cone");
        assert!(b.faults.is_empty(), "{:?}", b.faults);
        let bound = print_bound(&rising, PrintMode::Explore, "Cone");
        assert!(bound.faults.is_empty(), "{:?}", bound.faults);
        let rise = tampered(&b.tla, "Rise ==", ":> 2)", ":> 3)");
        assert_eq!(clauses(&rising, &b.names, &rise), one("Rise"));
        let key = tampered(&b.tla, "Rise ==", "\"present\"", "\"absent\"");
        assert_eq!(clauses(&rising, &b.names, &key), one("Rise"));
    }

    #[test]
    fn the_parser_reads_the_tables_shapes() {
        let t =
            parse(r#"<<{1, 2}, {}, <<"a\"b", -1>>, (<<TRUE>> :> 3) @@ (<<FALSE>> :> 1), <<>>>>"#)
                .expect("a table");
        let items = t.items().expect("a tuple");
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].ints(), Some(vec![1, 2]));
        assert_eq!(items[1], Term::Set(vec![]));
        assert_eq!(
            items[2],
            Term::Tuple(vec![
                Term::Atom(r#""a\"b""#.into()),
                Term::Atom("-1".into())
            ])
        );
        assert!(matches!(&items[3], Term::Fun(e) if e.len() == 2));
        assert_eq!(items[4], Term::Tuple(vec![]));
        assert!(parse("<<1, 2").is_err());
        assert!(parse("<<1>> 2").is_err());
    }
}
