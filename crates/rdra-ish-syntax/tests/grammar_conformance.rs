//! Claim S5 of docs/theory/syntax.md: the grammar written there is the language the parser
//! accepts. The test reads the grammar block out of syntax.md itself and runs it as a PEG over
//! the tokens of `lex`, so the document is the oracle and any drift between it and `parser.rs`
//! fails here. Both directions are checked:
//!
//! - a parse with no error is accepted by the written grammar (the parser accepts nothing
//!   outside it), on every sample and corpus file and on generated and mutated inputs;
//! - an input the written grammar accepts parses with no error, or one of its errors is a
//!   side condition (`Simple::custom`, the table "Side conditions" of syntax.md).
//!
//! The inputs are generated from the written grammar, not from the parser, and each is also
//! mutated by one token, so that the inputs reach the edge of the language, where a
//! disagreement would show.

use std::collections::{BTreeSet, HashMap};

use chumsky::error::SimpleReason;
use rdra_ish_syntax::parse;
use rdra_ish_syntax::parser::lex;
use rdra_ish_syntax::token::Token;

#[macro_use]
mod shard;

// ── The grammar of syntax.md ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Expr {
    Seq(Vec<Expr>),
    Choice(Vec<Expr>),
    Star(Box<Expr>),
    Plus(Box<Expr>),
    Opt(Box<Expr>),
    /// `"x"`: a token whose text is `x`.
    Lit(String),
    /// `'x'`: an identifier token with the text `x`.
    Word(String),
    /// `IDENT`, `STRING`, `INT`, `KIND`, `PATHWORD`, `CLAUSEWORD`, `EOF`.
    Class(String),
    /// A production of the grammar.
    Rule(String),
    /// `sep(e, ",")`.
    Sep(Box<Expr>, String),
}

const CLASSES: &[&str] = &[
    "IDENT",
    "STRING",
    "INT",
    "KIND",
    "PATHWORD",
    "CLAUSEWORD",
    "EOF",
];

struct Grammar {
    rules: HashMap<String, Expr>,
    order: Vec<String>,
}

/// The fenced block after `## The grammar` in syntax.md.
fn grammar_block() -> String {
    let doc = include_str!("../../../docs/theory/syntax.md");
    let from = doc
        .find("## The grammar")
        .expect("syntax.md has `## The grammar`");
    let rest = &doc[from..];
    let open = rest.find("```\n").expect("a fenced block") + 4;
    let close = open + rest[open..].find("```").expect("the block closes");
    rest[open..close].to_string()
}

/// Reads the block: `name ← expr  code_ref`, continued on indented lines. The code reference
/// is the last word after a run of three or more spaces.
fn read_grammar() -> Grammar {
    let mut bodies: Vec<(String, String)> = Vec::new();
    for line in grammar_block().lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut text = line.trim().to_string();
        if let Some(at) = text.rfind("   ") {
            let tail = text[at..].trim();
            if !tail.is_empty()
                && tail
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':'))
            {
                text.truncate(at);
            }
        }
        if line.starts_with(' ') {
            let last = bodies.last_mut().expect("a continuation follows a rule");
            last.1.push(' ');
            last.1.push_str(&text);
        } else {
            let (name, body) = text.split_once('←').expect("a rule has `←`");
            bodies.push((name.trim().to_string(), body.trim().to_string()));
        }
    }
    let order: Vec<String> = bodies.iter().map(|(n, _)| n.clone()).collect();
    let rules = bodies
        .into_iter()
        .map(|(name, body)| {
            let toks = tokenize(&body);
            let mut at = 0;
            let expr = choice(&toks, &mut at);
            assert_eq!(at, toks.len(), "rule {name}: unread {:?}", &toks[at..]);
            (name, expr)
        })
        .collect::<HashMap<_, _>>();
    for name in &order {
        check_refs(&rules[name], &rules, name);
    }
    Grammar { rules, order }
}

fn check_refs(e: &Expr, rules: &HashMap<String, Expr>, inside: &str) {
    match e {
        Expr::Rule(r) => assert!(
            rules.contains_key(r) || r == "removed",
            "rule {inside} names {r}, which no rule defines"
        ),
        Expr::Seq(v) | Expr::Choice(v) => v.iter().for_each(|x| check_refs(x, rules, inside)),
        Expr::Star(x) | Expr::Plus(x) | Expr::Opt(x) | Expr::Sep(x, _) => {
            check_refs(x, rules, inside)
        }
        _ => {}
    }
}

#[derive(Debug, Clone, PartialEq)]
enum GTok {
    Lit(String),
    Word(String),
    Name(String),
    Sym(char),
}

fn tokenize(s: &str) -> Vec<GTok> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '"' || c == '\'' {
            let end = i
                + 1
                + cs[i + 1..]
                    .iter()
                    .position(|&d| d == c)
                    .expect("closed quote");
            let text: String = cs[i + 1..end].iter().collect();
            out.push(if c == '"' {
                GTok::Lit(text)
            } else {
                GTok::Word(text)
            });
            i = end + 1;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(GTok::Name(cs[start..i].iter().collect()));
        } else {
            assert!("()/*+?,".contains(c), "unexpected {c:?} in the grammar");
            out.push(GTok::Sym(c));
            i += 1;
        }
    }
    out
}

fn choice(t: &[GTok], at: &mut usize) -> Expr {
    let mut alts = vec![seq(t, at)];
    while t.get(*at) == Some(&GTok::Sym('/')) {
        *at += 1;
        alts.push(seq(t, at));
    }
    if alts.len() == 1 {
        alts.pop().unwrap()
    } else {
        Expr::Choice(alts)
    }
}

fn seq(t: &[GTok], at: &mut usize) -> Expr {
    let mut items = Vec::new();
    while let Some(tok) = t.get(*at) {
        let prim = match tok {
            GTok::Sym('(') => {
                *at += 1;
                let e = choice(t, at);
                assert_eq!(t.get(*at), Some(&GTok::Sym(')')));
                *at += 1;
                e
            }
            GTok::Lit(s) => {
                *at += 1;
                Expr::Lit(s.clone())
            }
            GTok::Word(s) => {
                *at += 1;
                Expr::Word(s.clone())
            }
            GTok::Name(n) if n == "sep" && t.get(*at + 1) == Some(&GTok::Sym('(')) => {
                *at += 2;
                let e = choice(t, at);
                assert_eq!(t.get(*at), Some(&GTok::Sym(',')));
                let GTok::Lit(sep) = t[*at + 1].clone() else {
                    panic!("sep takes a lexeme")
                };
                assert_eq!(t.get(*at + 2), Some(&GTok::Sym(')')));
                *at += 3;
                Expr::Sep(Box::new(e), sep)
            }
            GTok::Name(n) => {
                *at += 1;
                if CLASSES.contains(&n.as_str()) {
                    Expr::Class(n.clone())
                } else {
                    Expr::Rule(n.clone())
                }
            }
            GTok::Sym(_) => break,
        };
        let prim = match t.get(*at) {
            Some(GTok::Sym('*')) => {
                *at += 1;
                Expr::Star(Box::new(prim))
            }
            Some(GTok::Sym('+')) => {
                *at += 1;
                Expr::Plus(Box::new(prim))
            }
            Some(GTok::Sym('?')) => {
                *at += 1;
                Expr::Opt(Box::new(prim))
            }
            _ => prim,
        };
        items.push(prim);
    }
    assert!(!items.is_empty(), "an empty sequence at {:?}", t.get(*at));
    if items.len() == 1 {
        items.pop().unwrap()
    } else {
        Expr::Seq(items)
    }
}

// ── The terminal classes, as syntax.md defines them ─────────────────────────────────────────

/// "the 25 kind words (`actor` … `condition`)": the keywords of `token.rs` from `actor` to
/// `condition`.
const KIND_WORDS: &[&str] = &[
    "actor",
    "extsystem",
    "system",
    "requirement",
    "adr",
    "goal",
    "nfr",
    "quality",
    "constraint",
    "business",
    "buc",
    "flow",
    "step",
    "usecase",
    "screen",
    "field",
    "event",
    "entity",
    "api",
    "dto",
    "timer",
    "medium",
    "permission",
    "variation",
    "condition",
];

/// "`CLAUSEWORD` is one of the clause words of `metadata.rs::CLAUSES`": read from that table.
fn clause_words() -> Vec<String> {
    let src = include_str!("../src/metadata.rs");
    let from = src.find("const CLAUSES").expect("metadata.rs has CLAUSES");
    let body = &src[from..from + src[from..].find("];").expect("CLAUSES ends")];
    body.split("(\n")
        .flat_map(|chunk| chunk.split('('))
        .filter_map(|entry| {
            let entry = entry.trim_start();
            let rest = entry.strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .collect()
}

/// One token of the input, as the grammar sees it.
#[derive(Debug, Clone)]
struct In {
    text: String,
    ident: bool,
    string: bool,
    int: bool,
}

fn tokens_of(src: &str) -> Vec<In> {
    lex(src)
        .tokens
        .into_iter()
        .map(|(t, span)| In {
            text: src[span].to_string(),
            ident: matches!(t, Token::Ident(_)),
            string: matches!(t, Token::StringLit(_)),
            int: matches!(t, Token::IntLit(_)),
        })
        .collect()
}

// ── Running the grammar as a PEG ────────────────────────────────────────────────────────────

struct Peg<'g> {
    g: &'g Grammar,
    clauses: BTreeSet<String>,
    input: Vec<In>,
    memo: HashMap<(String, usize), Option<usize>>,
    used: BTreeSet<String>,
    /// The furthest token any terminal was tried at, for the failure message.
    furthest: usize,
}

impl<'g> Peg<'g> {
    fn new(g: &'g Grammar, clauses: &BTreeSet<String>, input: Vec<In>) -> Self {
        Peg {
            g,
            clauses: clauses.clone(),
            input,
            memo: HashMap::new(),
            used: BTreeSet::new(),
            furthest: 0,
        }
    }

    fn accepts(&mut self) -> bool {
        self.rule("file", 0).is_some()
    }

    fn rule(&mut self, name: &str, at: usize) -> Option<usize> {
        if name == "removed" {
            // "`removed` ... always fails, with the migration hint as the error."
            return None;
        }
        let key = (name.to_string(), at);
        if let Some(r) = self.memo.get(&key) {
            return *r;
        }
        let g: &'g Grammar = self.g;
        let r = self.expr(&g.rules[name], at);
        if r.is_some() {
            self.used.insert(name.to_string());
        }
        self.memo.insert(key, r);
        r
    }

    fn class(&mut self, class: &str, at: usize) -> Option<usize> {
        self.furthest = self.furthest.max(at);
        if class == "EOF" {
            return (at == self.input.len()).then_some(at);
        }
        let t = self.input.get(at)?;
        let kind = KIND_WORDS.contains(&t.text.as_str());
        let ok = match class {
            "IDENT" => t.ident,
            "STRING" => t.string,
            "INT" => t.int,
            "KIND" => kind,
            "PATHWORD" => t.ident || kind || t.text == "property",
            "CLAUSEWORD" => t.ident && self.clauses.contains(&t.text),
            _ => unreachable!("{class}"),
        };
        ok.then_some(at + 1)
    }

    fn expr(&mut self, e: &Expr, at: usize) -> Option<usize> {
        match e {
            Expr::Lit(s) => {
                self.furthest = self.furthest.max(at);
                let t = self.input.get(at)?;
                (!t.string && t.text == *s).then_some(at + 1)
            }
            Expr::Word(s) => {
                self.furthest = self.furthest.max(at);
                let t = self.input.get(at)?;
                (t.ident && t.text == *s).then_some(at + 1)
            }
            Expr::Class(c) => self.class(c, at),
            Expr::Rule(r) => self.rule(r, at),
            Expr::Seq(items) => items.iter().try_fold(at, |pos, x| self.expr(x, pos)),
            Expr::Choice(alts) => alts.iter().find_map(|x| self.expr(x, at)),
            Expr::Opt(x) => Some(self.expr(x, at).unwrap_or(at)),
            Expr::Star(x) => {
                let mut pos = at;
                while let Some(next) = self.expr(x, pos) {
                    if next == pos {
                        break;
                    }
                    pos = next;
                }
                Some(pos)
            }
            Expr::Plus(x) => {
                let first = self.expr(x, at)?;
                self.expr(&Expr::Star(x.clone()), first)
            }
            Expr::Sep(x, sep) => {
                // (e ("," e)* ","?)?
                let Some(mut pos) = self.expr(x, at) else {
                    return Some(at);
                };
                loop {
                    let Some(after_sep) = self.expr(&Expr::Lit(sep.clone()), pos) else {
                        return Some(pos);
                    };
                    match self.expr(x, after_sep) {
                        Some(next) => pos = next,
                        None => return Some(after_sep),
                    }
                }
            }
        }
    }
}

// ── Inputs generated from the written grammar ───────────────────────────────────────────────

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

/// Identifiers for `IDENT`, among them words the grammar reads in some positions only, so the
/// inputs probe the places where a word is and is not special.
const IDENTS: &[&str] = &[
    "Order",
    "status",
    "paid",
    "x",
    "a_b",
    "N",
    "M",
    "in",
    "when",
    "true",
    "false",
    "in_run",
    "raised",
    "always",
    "caller",
    "counted",
    "description",
    "priority",
    "required",
    "criteria",
    "sum",
    "count",
];

struct Generator<'g> {
    g: &'g Grammar,
    clauses: Vec<String>,
    rng: Rng,
    out: Vec<String>,
}

impl Generator<'_> {
    fn emit(&mut self, e: &Expr, depth: usize) {
        if self.out.len() > 200 {
            return;
        }
        let deep = depth > 7;
        match e {
            Expr::Lit(s) | Expr::Word(s) => self.out.push(s.clone()),
            Expr::Class(c) => {
                let word = match c.as_str() {
                    "IDENT" => self.rng.pick(IDENTS).to_string(),
                    "STRING" => "\"s\"".to_string(),
                    "INT" => self.rng.pick(&["1", "2", "007"]).to_string(),
                    "KIND" => self.rng.pick(KIND_WORDS).to_string(),
                    "PATHWORD" => {
                        if self.rng.below(8) == 0 {
                            "property".to_string()
                        } else if self.rng.below(3) == 0 {
                            self.rng.pick(KIND_WORDS).to_string()
                        } else {
                            self.rng.pick(IDENTS).to_string()
                        }
                    }
                    "CLAUSEWORD" => {
                        let i = self.rng.below(self.clauses.len());
                        self.clauses[i].clone()
                    }
                    "EOF" => return,
                    _ => unreachable!(),
                };
                self.out.push(word);
            }
            Expr::Rule(r) if r == "removed" => self.out.push("usagescene".to_string()),
            Expr::Rule(r) => {
                let body = self.g.rules[r].clone();
                self.emit(&body, depth + 1);
            }
            Expr::Seq(items) => items.iter().for_each(|x| self.emit(x, depth)),
            Expr::Choice(alts) => {
                // Most places take no total, so an even draw would leave few inputs to accept.
                let total = |x: &Expr| matches!(x, Expr::Rule(r) if r == "tally");
                let rest = match alts.iter().any(total) && self.rng.below(8) != 0 {
                    true => alts.iter().filter(|x| !total(x)).collect(),
                    false => alts.iter().collect::<Vec<_>>(),
                };
                let x = if deep { rest[0] } else { *self.rng.pick(&rest) };
                self.emit(x, depth)
            }
            Expr::Opt(x) => {
                if !deep && self.rng.below(2) == 0 {
                    self.emit(x, depth)
                }
            }
            Expr::Star(x) | Expr::Plus(x) | Expr::Sep(x, _) => {
                let min = usize::from(matches!(e, Expr::Plus(_)));
                let n = if deep { min } else { min + self.rng.below(3) };
                for i in 0..n {
                    if i > 0 {
                        if let Expr::Sep(_, sep) = e {
                            self.out.push(sep.clone());
                        }
                    }
                    self.emit(x, depth + 1);
                }
                if let Expr::Sep(_, sep) = e {
                    if n > 0 && self.rng.below(4) == 0 {
                        self.out.push(sep.clone());
                    }
                }
            }
        }
    }
}

/// Every lexeme and word the grammar names, and the identifiers: what a mutation inserts.
fn vocabulary(g: &Grammar, out: &mut BTreeSet<String>) {
    fn walk(e: &Expr, out: &mut BTreeSet<String>) {
        match e {
            Expr::Lit(s) | Expr::Word(s) => {
                out.insert(s.clone());
            }
            Expr::Seq(v) | Expr::Choice(v) => v.iter().for_each(|x| walk(x, out)),
            Expr::Star(x) | Expr::Plus(x) | Expr::Opt(x) => walk(x, out),
            Expr::Sep(x, s) => {
                out.insert(s.clone());
                walk(x, out)
            }
            _ => {}
        }
    }
    for e in g.rules.values() {
        walk(e, out);
    }
    out.extend(IDENTS.iter().map(|s| s.to_string()));
    out.extend(KIND_WORDS.iter().map(|s| s.to_string()));
    out.extend(
        [
            "property", "\"t\"", "3", "Money", "String", "@unique", "@version",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
}

// ── The checks ──────────────────────────────────────────────────────────────────────────────

/// What the two sides said about one input.
struct Verdict {
    peg: bool,
    /// Where the grammar stopped: the tokens around the furthest one it tried.
    stopped: String,
    parser_ok: bool,
    side_condition: bool,
}

fn judge(
    g: &Grammar,
    clauses: &BTreeSet<String>,
    src: &str,
    used: &mut BTreeSet<String>,
) -> Verdict {
    let mut peg = Peg::new(g, clauses, tokens_of(src));
    let accepted = peg.accepts();
    let at = peg.furthest;
    let lo = at.saturating_sub(4);
    let hi = (at + 4).min(peg.input.len());
    let stopped = peg.input[lo..hi]
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if lo + i == at {
                format!("[{}]", t.text)
            } else {
                t.text.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let (_, errors) = parse(src);
    if accepted && errors.is_empty() {
        used.extend(peg.used);
    }
    Verdict {
        peg: accepted,
        stopped,
        parser_ok: errors.is_empty(),
        side_condition: errors
            .iter()
            .any(|e| matches!(e.reason(), SimpleReason::Custom(_))),
    }
}

fn sample_files() -> Vec<(std::path::PathBuf, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![
        root.join("samples"),
        root.join("crates/rdra-ish-cli/tests/engine_corpus"),
    ];
    let mut files = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                let src = std::fs::read_to_string(&path).unwrap();
                files.push((path, src));
            }
        }
    }
    files
}

#[test]
fn the_grammar_block_reads_as_a_peg_with_every_rule_reachable() {
    let g = read_grammar();
    assert_eq!(g.order.first().map(String::as_str), Some("file"));
    let mut seen = BTreeSet::new();
    let mut stack = vec!["file".to_string()];
    while let Some(r) = stack.pop() {
        if !seen.insert(r.clone()) || r == "removed" {
            continue;
        }
        fn refs(e: &Expr, out: &mut Vec<String>) {
            match e {
                Expr::Rule(r) => out.push(r.clone()),
                Expr::Seq(v) | Expr::Choice(v) => v.iter().for_each(|x| refs(x, out)),
                Expr::Star(x) | Expr::Plus(x) | Expr::Opt(x) | Expr::Sep(x, _) => refs(x, out),
                _ => {}
            }
        }
        refs(&g.rules[&r], &mut stack);
    }
    for r in &g.order {
        assert!(seen.contains(r), "rule {r} is not reachable from `file`");
    }
    assert!(clause_words().len() > 40, "read only {:?}", clause_words());
}

#[test]
fn every_error_free_sample_is_in_the_written_grammar() {
    let g = read_grammar();
    let clauses: BTreeSet<String> = clause_words().into_iter().collect();
    let mut used = BTreeSet::new();
    let mut checked = 0;
    for (path, src) in sample_files() {
        let v = judge(&g, &clauses, &src, &mut used);
        if !v.parser_ok {
            continue;
        }
        checked += 1;
        assert!(
            v.peg,
            "{}: the parser accepts it, the grammar of syntax.md stops at {}",
            path.display(),
            v.stopped
        );
    }
    assert!(checked > 100, "only {checked} error-free files");
}

// The cases in shards, so that each test stays in a pull request's 10 s a test. Every shard
// draws every case, which is cheap, and judges its own.
shards!(parser_and_grammar_agree, of 3:
    the_parser_and_the_written_grammar_agree_on_generated_and_mutated_inputs_shard_0 = 0,
    the_parser_and_the_written_grammar_agree_on_generated_and_mutated_inputs_shard_1 = 1,
    the_parser_and_the_written_grammar_agree_on_generated_and_mutated_inputs_shard_2 = 2,
);

/// Per shard, at least how many inputs both sides accept and how many neither does: more than
/// 400 and 1,000 over the shards.
const AGREE_AT_LEAST: [(usize, usize); 3] = [(134, 334), (134, 334), (133, 333)];
const _: () = {
    let (mut both, mut neither, mut i) = (0, 0, 0);
    while i < AGREE_AT_LEAST.len() {
        both += AGREE_AT_LEAST[i].0;
        neither += AGREE_AT_LEAST[i].1;
        i += 1;
    }
    assert!(both > 400 && neither > 1_000);
};

fn parser_and_grammar_agree(shard: usize, of: usize) {
    let g = read_grammar();
    let clause_list = clause_words();
    let clauses: BTreeSet<String> = clause_list.iter().cloned().collect();
    let mut vocab = BTreeSet::new();
    vocabulary(&g, &mut vocab);
    let vocab: Vec<String> = vocab.into_iter().collect();
    let mut gen = Generator {
        g: &g,
        clauses: clause_list,
        rng: Rng(0x2F69_3C1B_A5E7_D480),
        out: Vec::new(),
    };
    let mut cases = Vec::new();
    for case in 0..1_200 {
        gen.out.clear();
        // One to three items, each from a random alternative of `item`.
        if case % 4 == 0 {
            // An entity of columns, whose annotations a random item rarely reaches without an
            // error elsewhere.
            // `@per(..)`, which only an entity takes, half the time.
            gen.out.extend(["entity", "E", "\"e\""].map(String::from));
            if gen.rng.below(2) == 0 {
                let per = g.rules["per"].clone();
                gen.emit(&per, 1);
            }
            gen.out.push("{".to_string());
            for _ in 0..1 + gen.rng.below(3) {
                let column = g.rules["column"].clone();
                gen.emit(&column, 1);
            }
            gen.out.push("}".to_string());
        } else if case % 4 == 1 {
            // A variation, the one kind whose body lists values.
            gen.out
                .extend(["variation", "V", "\"v\"", "{"].map(String::from));
            let values = Expr::Plus(Box::new(Expr::Rule("varvalue".to_string())));
            gen.emit(&values, 1);
            gen.out.push("}".to_string());
        } else {
            for _ in 0..1 + gen.rng.below(3) {
                let item = g.rules["item"].clone();
                gen.emit(&item, 1);
            }
        }
        let words = gen.out.clone();
        let mut inputs = vec![words.join(" ")];
        // Delete, duplicate, or insert one token; half the insertions are punctuation, where
        // a list's separators and the ends of its brackets are decided.
        for _ in 0..3 {
            let mut m = words.clone();
            let at = gen.rng.below(m.len() + 1);
            match gen.rng.below(4) {
                2 => {
                    let w = gen.rng.pick(&[",", ")", "(", ".", ":", "->"]).to_string();
                    m.insert(at, w);
                }
                0 if at < m.len() => {
                    m.remove(at);
                }
                1 if at < m.len() => {
                    let w = m[at].clone();
                    m.insert(at, w);
                }
                _ => {
                    let w = gen.rng.pick(&vocab).clone();
                    m.insert(at, w);
                }
            }
            inputs.push(m.join(" "));
        }
        // A brace is an argument only of a chain call named `along`, which no generated name
        // is, and a generated membership seldom parses: one written input per shard has both.
        // An offset parses only as the second argument of `sets`, which no generated predicate
        // name is, and `given(..)` only in `holds`, a total in three places. A keyword is a name only in calls no generated name is. A mark needs its two
        // words in order, and `@derived` its arithmetic, which one shard's cases can miss.
        if case < 3 {
            inputs.push("holds(C, A.x in (1, 2)).along(S, G, {A, B}).role(r)".to_string());
            inputs.push("sets(U, A.x == A.x - 1)".to_string());
            inputs.push("sets(U, A.x == now + days(2))".to_string());
            inputs.push("holds(C, given(A.x) > A.x, A.y <= given(A.x))".to_string());
            inputs.push("required(A, x == sum(B.y, B.z == q), count(B,) < 3)".to_string());
            inputs.push("holds(C, A.in_run(U, 1))".to_string());
            inputs.push("relate(A, B, 1..*:N)".to_string());
            inputs.push("reads(U, A).by(goal).order(step.desc)".to_string());
            inputs.push("entity E \"e\" { a: Int @derived(b + 1) }".to_string());
            inputs.push("entity E \"e\" { a: Date @derived(b + days(1)) }".to_string());
        }
        cases.push(inputs);
    }
    let mut used = BTreeSet::new();
    let (mut both, mut neither, mut side) = (0, 0, 0);
    for (case, inputs) in shard::shard(cases, shard, of) {
        for src in inputs {
            let v = judge(&g, &clauses, &src, &mut used);
            assert!(
                !v.parser_ok || v.peg,
                "case {case}: the parser accepts {src:?}, the grammar of syntax.md stops at {}",
                v.stopped
            );
            assert!(
                !v.peg || v.parser_ok || v.side_condition,
                "case {case}: the grammar of syntax.md accepts {src:?}, the parser rejects it \
                 with no side-condition error: {:?}",
                parse(&src).1
            );
            match (v.peg, v.parser_ok) {
                (true, true) => both += 1,
                (false, false) => neither += 1,
                (true, false) => side += 1,
                (false, true) => unreachable!(),
            }
        }
    }
    // The inputs are worth something only if both outcomes are common.
    let (both_floor, neither_floor) = AGREE_AT_LEAST[shard];
    assert!(
        both >= both_floor && neither >= neither_floor,
        "both {both}, neither {neither}, side {side}"
    );
    let missing: Vec<&String> = (g.order.iter()).filter(|r| !used.contains(*r)).collect();
    assert!(
        missing.is_empty(),
        "no input both sides accept uses the rules {missing:?}"
    );
}

/// A side condition is reported by its own message even when more of the file follows it. Each
/// of these was reported as an unexpected token after it while its check failed the parse
/// (`try_map`) rather than reporting beside a kept parse (`validate`).
#[test]
fn a_side_condition_names_its_rule_when_more_input_follows() {
    let cases = [
        (
            "forbidden(Order).counted(actor).lemma()",
            "`actor` is a keyword: it names a column or a value, never a declaration",
        ),
        (
            "performs(actor, Buy).label(\"x\")",
            "`actor` is a keyword: it names a column or a value, never a declaration",
        ),
        (
            "forbidden(Order).lemma(1).counted(2)",
            "a bare number is an argument only of",
        ),
        (
            "forbidden(Order).lemma({A, B}).label(\"x\")",
            "a brace `{A, B}` is an argument only of `.along(...)`",
        ),
        (
            "holds(C, A.x == 1).along(A, {B, C}, D).label(\"x\")",
            "a brace `{A, B}` ends an `.along(...)` path; put it last",
        ),
        (
            "entity E \"e\" { a: Int @end() b: Int }",
            "`@end` takes at least one value",
        ),
        (
            "entity E \"e\" { a: Enum() b: Int }",
            "Enum() requires at least one variant",
        ),
        (
            "entity E \"e\" { a: Int @check(\"a > 0\") b: Int }",
            "`@check` takes an unquoted expression",
        ),
    ];
    for (src, message) in cases {
        let (_, errors) = parse(src);
        assert!(
            errors.iter().any(|e| matches!(
                e.reason(),
                SimpleReason::Custom(m) if m.contains(message)
            )),
            "{src:?}: no error says {message:?}: {errors:?}"
        );
    }
}
