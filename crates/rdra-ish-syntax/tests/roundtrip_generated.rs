//! Claim S4 of docs/theory/syntax.md: the printer is a right inverse of the parser on the
//! parser's image. For every AST `a` the parser can produce without an error, `parse(format_ast(a))`
//! has no error and gives `a` back, spans aside.
//!
//! The test generates ASTs from a seeded generator that covers every production of the grammar
//! (every item, declaration body, column type, annotation, operand, comparison, membership, mark,
//! predicate argument form, chain call and temporal formula), prints each with `format_ast`, and
//! parses the text. A generated AST that parses back as another one would be a production that an
//! earlier alternative of an ordered choice shadows, or a printer that writes something the
//! parser reads differently. Identifiers come from pools that avoid the words with a role of
//! their own in some position (keywords, `in`, `when`, the metadata clause words, the removed and
//! legacy-rewritten predicate names), which the parser does not admit as plain names there.

use std::collections::BTreeMap;

use rdra_ish_syntax::ast::*;
use rdra_ish_syntax::{format_ast, parse};

#[macro_use]
mod shard;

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
    fn coin(&mut self) -> bool {
        self.below(2) == 0
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

const IDENTS: &[&str] = &[
    "Order", "Payment", "Shop", "total", "paid", "open", "Clerk", "x1", "a_b", "Zed",
];
const KIND_WORDS: &[&str] = &[
    "goal", "field", "entity", "usecase", "event", "buc", "screen",
];
const PREDICATES: &[&str] = &[
    "performs",
    "reads",
    "updates",
    "creates",
    "deletes",
    "relate",
    "contains",
    "triggers",
    "raises",
    "applies_to",
    "invokes",
    "links",
];
const CHAINS: &[&str] = &[
    "fair", "along", "role", "global", "then", "has", "none", "by", "lemma", "label",
];
const COUNTED: &[&str] = &["counted", "at_most", "at_least", "exactly"];
const STRINGS: &[&str] = &[
    "",
    "x",
    "a label",
    "注文確定",
    "with // slashes",
    "multi\nline",
    "{ } ( ) , .",
    "high",
    "v2",
    "3",
    "1.5",
];
const KINDS: &[Kind] = &[
    Kind::Actor,
    Kind::ExtSystem,
    Kind::System,
    Kind::Requirement,
    Kind::Adr,
    Kind::Goal,
    Kind::Nfr,
    Kind::Quality,
    Kind::Constraint,
    Kind::Business,
    Kind::Buc,
    Kind::Flow,
    Kind::Step,
    Kind::UseCase,
    Kind::Screen,
    Kind::Field,
    Kind::Event,
    Kind::Entity,
    Kind::Api,
    Kind::Dto,
    Kind::Timer,
    Kind::Medium,
    Kind::Permission,
    Kind::Variation,
    Kind::Condition,
];

/// Which productions the generator reached, so the test can assert that it reached all of them.
#[derive(Default)]
struct Cover(BTreeMap<&'static str, usize>);

impl Cover {
    fn hit(&mut self, what: &'static str) {
        *self.0.entry(what).or_default() += 1;
    }
}

struct Gen {
    rng: Rng,
    cover: Cover,
}

/// A span inside the placeholder source below. `format_ast` reads spans against `ast.source`
/// (where a comment goes, whether a blank line follows an item), so its domain is an AST whose
/// spans lie in its source, as every parsed AST's do; the content it prints does not depend on them.
fn sp() -> Span {
    0..1
}

impl Gen {
    /// An identifier from the pool, or one drawn at random (`[A-Za-z_][A-Za-z0-9_]{0,7}`) that
    /// is none of the words with a role of their own.
    fn ident(&mut self) -> String {
        if self.rng.below(3) != 0 {
            return self.rng.pick(IDENTS).to_string();
        }
        const FIRST: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_";
        const REST: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_0123456789";
        loop {
            let mut word = String::new();
            word.push(char::from(FIRST[self.rng.below(FIRST.len())]));
            for _ in 0..self.rng.below(8) {
                word.push(char::from(REST[self.rng.below(REST.len())]));
            }
            if is_plain_name(&word) {
                self.cover.hit("ident:generated");
                return word;
            }
        }
    }
    /// A `path_ident`: an identifier or a kind keyword used as a word.
    fn path_ident(&mut self) -> String {
        if self.rng.below(4) == 0 {
            self.cover.hit("path_ident:keyword");
            self.rng.pick(KIND_WORDS).to_string()
        } else {
            self.ident()
        }
    }
    fn string(&mut self) -> String {
        self.rng.pick(STRINGS).to_string()
    }
    fn int(&mut self) -> String {
        self.rng.pick(&["0", "1", "7", "42", "007"]).to_string()
    }
    fn kind(&mut self) -> Kind {
        KINDS[self.rng.below(KINDS.len())]
    }
    fn qref(&mut self) -> QRef {
        if self.rng.below(4) == 0 {
            self.cover.hit("qref:typed");
            QRef {
                kind_qualifier: Some(self.kind()),
                parts: vec![self.ident()],
                span: sp(),
            }
        } else {
            let n = 1 + self.rng.below(3);
            self.cover
                .hit(if n > 1 { "qref:dotted" } else { "qref:plain" });
            QRef {
                kind_qualifier: None,
                parts: (0..n).map(|_| self.ident()).collect(),
                span: sp(),
            }
        }
    }

    // ── expressions ──
    fn operand(&mut self) -> Operand {
        match self.rng.below(4) {
            0 => {
                self.cover.hit("operand:column");
                Operand::Column(self.path_ident())
            }
            1 => {
                self.cover.hit("operand:qualified");
                Operand::QualifiedColumn(QualifiedColumnRef {
                    entity: QRef {
                        kind_qualifier: None,
                        parts: vec![self.ident()],
                        span: sp(),
                    },
                    column: self.path_ident(),
                    span: sp(),
                })
            }
            2 => {
                self.cover.hit("operand:int");
                Operand::IntLit(self.int())
            }
            _ => {
                self.cover.hit("operand:now");
                Operand::Now
            }
        }
    }
    fn comparison(&mut self) -> Expr {
        let lhs = self.operand();
        if self.rng.below(4) == 0 {
            let op = if self.rng.coin() {
                CmpOp::In
            } else {
                CmpOp::NotIn
            };
            self.cover.hit(if op == CmpOp::In {
                "cmp:in"
            } else {
                "cmp:not_in"
            });
            let n = 1 + self.rng.below(3);
            let values = (0..n)
                .map(|_| {
                    if self.rng.coin() {
                        self.ident()
                    } else {
                        self.int()
                    }
                })
                .collect();
            return Expr::Cmp(Comparison {
                lhs,
                op,
                rhs: Operand::Values(values),
                offset: None,
                span: sp(),
            });
        }
        let ops = [
            CmpOp::Lt,
            CmpOp::Gt,
            CmpOp::Le,
            CmpOp::Ge,
            CmpOp::Eq,
            CmpOp::Ne,
        ];
        let op = ops[self.rng.below(ops.len())].clone();
        self.cover.hit(match op {
            CmpOp::Lt => "cmp:<",
            CmpOp::Gt => "cmp:>",
            CmpOp::Le => "cmp:<=",
            CmpOp::Ge => "cmp:>=",
            CmpOp::Eq => "cmp:==",
            _ => "cmp:!=",
        });
        Expr::Cmp(Comparison {
            lhs,
            op,
            rhs: self.operand(),
            offset: None,
            span: sp(),
        })
    }
    /// A logical expression of depth at most `depth`.
    fn expr(&mut self, depth: usize) -> Expr {
        if depth == 0 {
            return self.comparison();
        }
        match self.rng.below(5) {
            0 => {
                self.cover.hit("expr:not");
                Expr::Not(Box::new(self.expr(depth - 1)))
            }
            1 => {
                self.cover.hit("expr:and");
                Expr::And(
                    Box::new(self.expr(depth - 1)),
                    Box::new(self.expr(depth - 1)),
                )
            }
            2 => {
                self.cover.hit("expr:or");
                Expr::Or(
                    Box::new(self.expr(depth - 1)),
                    Box::new(self.expr(depth - 1)),
                )
            }
            _ => self.comparison(),
        }
    }
    fn mark(&mut self) -> Expr {
        let entity = QRef {
            kind_qualifier: None,
            parts: vec![self.ident()],
            span: sp(),
        };
        let name = QRef {
            kind_qualifier: None,
            parts: vec![self.ident()],
            span: sp(),
        };
        let mark = if self.rng.coin() {
            self.cover.hit("mark:in_run");
            MarkKind::InRun {
                usecase: name,
                step: self.rng.coin().then(|| self.int()),
            }
        } else {
            self.cover.hit("mark:raised");
            MarkKind::Raised { event: name }
        };
        Expr::Mark(MarkCall {
            entity,
            mark,
            span: sp(),
        })
    }

    // ── predicate arguments ──
    fn card_side(&mut self) -> &'static str {
        self.rng.pick(&["N", "M", "1", "0..1", "1..*", "2..5"])
    }
    fn arg(&mut self, ints: bool) -> PredicateArg {
        match self.rng.below(if ints { 8 } else { 7 }) {
            0 => {
                self.cover.hit("arg:cmp");
                PredicateArg::Expr(self.comparison())
            }
            1 => {
                self.cover.hit("arg:mark");
                PredicateArg::Expr(self.mark())
            }
            2 => {
                let n = 1 + self.rng.below(3);
                self.cover.hit(if n > 1 {
                    "arg:transition_many"
                } else {
                    "arg:transition"
                });
                PredicateArg::Transition {
                    from: (0..n).map(|_| self.ident()).collect(),
                    to: self.ident(),
                }
            }
            3 => {
                self.cover.hit("arg:card");
                PredicateArg::Card(format!("{}:{}", self.card_side(), self.card_side()))
            }
            4 => {
                self.cover.hit("arg:lit");
                PredicateArg::Lit(self.string())
            }
            7 => {
                self.cover.hit("arg:int");
                PredicateArg::Int(self.int())
            }
            _ => {
                self.cover.hit("arg:ref");
                PredicateArg::Ref(self.qref())
            }
        }
    }
    fn chain(&mut self, after_unchanged: bool) -> ChainCall {
        let pick = self.rng.below(10);
        let name = if pick == 0 {
            "caller".to_string()
        } else if pick == 1 {
            self.rng.pick(COUNTED).to_string()
        } else {
            let mut name = self.rng.pick(CHAINS).to_string();
            if after_unchanged && name == "when" {
                name = "fair".into();
            }
            name
        };
        let ints = COUNTED.contains(&name.as_str());
        let n = self.rng.below(3);
        let mut args: Vec<PredicateArg> = (0..n).map(|_| self.arg(ints)).collect();
        if name == "caller" && self.rng.coin() {
            self.cover.hit("chain:caller_bare_word");
            let word = if self.rng.coin() { "actor" } else { "system" };
            args.push(PredicateArg::Ref(QRef {
                kind_qualifier: None,
                parts: vec![word.into()],
                span: sp(),
            }));
        }
        if name == "along" && self.rng.coin() {
            let n = 1 + self.rng.below(3);
            self.cover.hit(if n > 1 {
                "chain:along_branches"
            } else {
                "chain:along_branch"
            });
            args.push(PredicateArg::Branches(
                (0..n).map(|_| self.qref()).collect(),
            ));
        }
        self.cover.hit("chain");
        ChainCall {
            name,
            args,
            span: sp(),
        }
    }
    fn predicate(&mut self) -> PredicateCall {
        let n = self.rng.below(4);
        let args = (0..n).map(|_| self.arg(true)).collect();
        let c = self.rng.below(3);
        let chain = (0..c).map(|_| self.chain(false)).collect();
        PredicateCall {
            name: self.rng.pick(PREDICATES).to_string(),
            args,
            chain,
            span: sp(),
        }
    }

    // ── declarations ──
    fn column_expr(&mut self) -> ColumnExpr {
        if self.rng.coin() {
            self.cover.hit("column_expr:arith");
            let operand = |g: &mut Gen| {
                if g.rng.coin() {
                    Operand::Column(g.path_ident())
                } else {
                    Operand::IntLit(g.int())
                }
            };
            let op = [ArithOp::Add, ArithOp::Sub, ArithOp::Mul][self.rng.below(3)];
            ColumnExpr::Arith(Arith {
                lhs: operand(self),
                op,
                rhs: operand(self),
                span: sp(),
            })
        } else {
            self.cover.hit("column_expr:logical");
            ColumnExpr::Logical(self.expr(2))
        }
    }
    fn names(&mut self) -> Vec<String> {
        (0..1 + self.rng.below(3)).map(|_| self.ident()).collect()
    }
    fn annotation(&mut self) -> Annotation {
        let a = match self.rng.below(19) {
            0 => Annotation::Pk,
            1 => Annotation::PkComposite(self.names()),
            2 => Annotation::Unique,
            3 => Annotation::UniqueComposite(self.names()),
            4 => Annotation::Index,
            5 => Annotation::IndexComposite(self.names()),
            6 if self.rng.coin() => Annotation::Range {
                min: self.bound(),
                max: self.bound(),
            },
            6 => Annotation::Check(self.column_expr()),
            7 => Annotation::Null,
            8 => Annotation::Default {
                value: self.string(),
                quoted: true,
            },
            9 => Annotation::Default {
                value: if self.rng.coin() {
                    self.ident()
                } else {
                    self.int()
                },
                quoted: false,
            },
            10 => Annotation::Label(self.string()),
            11 => Annotation::SoftDelete,
            12 => Annotation::History,
            13 => Annotation::Tenant,
            14 => Annotation::Derived(self.column_expr()),
            15 => Annotation::End(self.names()),
            16 => Annotation::DefaultCall(self.rng.pick(&["now", "uuid"]).to_string()),
            17 => Annotation::Generated(self.rng.pick(&["identity", "uuid", "ulid"]).to_string()),
            _ => match self.rng.below(5) {
                0 => Annotation::Personal,
                1 => Annotation::Secret,
                2 => Annotation::OnUpdate("now".into()),
                3 => Annotation::Format("email".into()),
                _ => Annotation::Version,
            },
        };
        self.cover.hit(match &a {
            Annotation::Pk | Annotation::PkComposite(_) => "ann:pk",
            Annotation::Unique | Annotation::UniqueComposite(_) => "ann:unique",
            Annotation::Index | Annotation::IndexComposite(_) => "ann:index",
            Annotation::Check(_) => "ann:check",
            Annotation::Range { .. } => "ann:range",
            Annotation::Format(_) => "ann:format",
            Annotation::Null => "ann:null",
            Annotation::Default { .. } => "ann:default",
            Annotation::Label(_) => "ann:label",
            Annotation::Derived(_) => "ann:derived",
            Annotation::End(_) => "ann:end",
            Annotation::DefaultCall(_) => "ann:default_call",
            Annotation::Generated(_) => "ann:generated",
            Annotation::OnUpdate(_) => "ann:on_update",
            _ => "ann:flag",
        });
        a
    }
    /// `-1.50`, or `None` for `*`.
    fn bound(&mut self) -> Option<String> {
        let minus = if self.rng.coin() { "-" } else { "" };
        let whole = self.int();
        match self.rng.below(3) {
            0 => None,
            1 => Some(format!("{minus}{whole}")),
            _ => Some(format!("{minus}{whole}.{}", self.int())),
        }
    }
    fn col_type(&mut self) -> ColType {
        match self.rng.below(9) {
            0 => ColType::Int,
            1 => ColType::String,
            2 => ColType::Money,
            3 => ColType::DateTime,
            4 => ColType::Date,
            5 => ColType::Bool,
            6 => ColType::Decimal,
            7 => {
                self.cover.hit("type:enum");
                let n = 1 + self.rng.below(3);
                ColType::Enum(
                    (0..n)
                        .map(|_| EnumValue {
                            value: self.path_ident(),
                            label: self.rng.coin().then(|| self.string()),
                        })
                        .collect(),
                )
            }
            _ => {
                self.cover.hit("type:named");
                ColType::Named(self.ident())
            }
        }
    }
    fn column(&mut self) -> Column {
        let type_args = (0..self.rng.below(3))
            .map(|_| match self.rng.below(3) {
                0 => TypeArg::Int(self.int()),
                1 => {
                    self.cover.hit("typearg:range");
                    let max = self.rng.coin().then(|| self.int());
                    TypeArg::Range(self.int(), max)
                }
                _ => TypeArg::Ident(self.ident()),
            })
            .collect();
        self.cover.hit("column");
        Column {
            name: self.path_ident(),
            col_type: self.col_type(),
            type_args,
            annotations: (0..self.rng.below(4)).map(|_| self.annotation()).collect(),
            span: sp(),
        }
    }
    fn instance(&mut self) -> InstanceDecl {
        let kind = self.kind();
        let mut decl = InstanceDecl {
            kind,
            id: self.ident(),
            label: self.string(),
            description: self.rng.coin().then(|| self.string()),
            requirement: RequirementMetadata::default(),
            adr: AdrMetadata::default(),
            api: ApiMetadata::default(),
            nfr: NfrMetadata::default(),
            field: FieldMetadata::default(),
            usecase: UseCaseMetadata::default(),
            table: None,
            rows: None,
            bare_values: Vec::new(),
            columns: Vec::new(),
            variation_values: Vec::new(),
            per: None,
            span: sp(),
        };
        // A few metadata clauses, quoted, in the slots `Metadata::collect` puts them in.
        if self.rng.below(3) == 0 {
            self.cover.hit("metadata");
            decl.requirement.priority = Some(self.string());
            decl.usecase.preconditions = (0..self.rng.below(3)).map(|_| self.string()).collect();
            decl.api.method = self.rng.coin().then(|| self.string());
            decl.table = self.rng.coin().then(|| self.string());
            if kind != Kind::Goal {
                decl.nfr.slo = self.rng.coin().then(|| self.string());
            }
        }
        if kind == Kind::Variation {
            self.cover.hit("body:values");
            let mut seen = std::collections::HashSet::new();
            for _ in 0..1 + self.rng.below(4) {
                let value = self.path_ident();
                if seen.insert(value.clone()) {
                    decl.variation_values.push(VariationValue {
                        value,
                        label: self.rng.coin().then(|| self.string()),
                        span: sp(),
                    });
                }
            }
        } else if self.rng.coin() {
            self.cover.hit("body:columns");
            decl.columns = (0..self.rng.below(4)).map(|_| self.column()).collect();
        }
        if kind == Kind::Entity && self.rng.below(3) == 0 {
            self.cover.hit("entity:per");
            decl.per = Some(self.qref());
        }
        decl
    }
    fn property(&mut self) -> PropertyDecl {
        let (formula, unchanged) = match self.rng.below(7) {
            0 => (AstTemporalFormula::Always(self.expr(3)), false),
            1 => (AstTemporalFormula::Eventually(self.expr(3)), false),
            2 => (
                AstTemporalFormula::LeadsTo {
                    antecedent: self.expr(2),
                    consequent: self.expr(2),
                },
                false,
            ),
            3 => (AstTemporalFormula::CanReach(self.expr(3)), false),
            4 => (AstTemporalFormula::Stable(self.expr(3)), false),
            5 => {
                let columns = (0..1 + self.rng.below(3)).map(|_| self.operand()).collect();
                (
                    AstTemporalFormula::Unchanged {
                        columns,
                        when: self.rng.coin().then(|| self.expr(2)),
                    },
                    true,
                )
            }
            _ => (
                AstTemporalFormula::Precedes {
                    first: self.expr(2),
                    then: self.expr(2),
                },
                false,
            ),
        };
        self.cover.hit(match &formula {
            AstTemporalFormula::Always(_) => "formula:always",
            AstTemporalFormula::Eventually(_) => "formula:eventually",
            AstTemporalFormula::LeadsTo { .. } => "formula:leads_to",
            AstTemporalFormula::CanReach(_) => "formula:can_reach",
            AstTemporalFormula::Stable(_) => "formula:stable",
            AstTemporalFormula::Unchanged { .. } => "formula:unchanged",
            AstTemporalFormula::Precedes { .. } => "formula:precedes",
        });
        let c = self.rng.below(3);
        PropertyDecl {
            id: self.ident(),
            label: self.rng.coin().then(|| self.string()),
            formula,
            chain: (0..c).map(|_| self.chain(unchanged)).collect(),
            span: sp(),
        }
    }
    fn item(&mut self) -> Item {
        match self.rng.below(8) {
            0 => {
                self.cover.hit("item:module");
                Item::Module(DottedName(self.names_path()), sp())
            }
            1 => {
                self.cover.hit("item:import");
                let kind = match self.rng.below(3) {
                    0 => ImportKind::All,
                    1 => ImportKind::Alias(self.ident()),
                    _ => ImportKind::Select(
                        (0..1 + self.rng.below(3))
                            .map(|_| SelectItem {
                                name: self.ident(),
                                alias: self.rng.coin().then(|| self.ident()),
                                span: sp(),
                            })
                            .collect(),
                    ),
                };
                Item::Import(ImportDecl {
                    path: DottedName(self.names_path()),
                    kind,
                    span: sp(),
                })
            }
            2 | 3 => {
                self.cover.hit("item:instance");
                Item::Instance(self.instance())
            }
            4 | 5 => {
                self.cover.hit("item:property");
                Item::Property(self.property())
            }
            _ => {
                self.cover.hit("item:predicate");
                Item::Predicate(self.predicate())
            }
        }
    }
    fn names_path(&mut self) -> Vec<String> {
        (0..1 + self.rng.below(3))
            .map(|_| self.path_ident())
            .collect()
    }
}

/// Whether `word` lexes as one identifier with no role of its own in any position: not a
/// keyword, not a removed word, not a word some production reads (`in`, `N`, a clause word,
/// a formula word, ...).
fn is_plain_name(word: &str) -> bool {
    use rdra_ish_syntax::token::Token;
    let lexed = rdra_ish_syntax::parser::lex(word);
    let one_ident =
        matches!(lexed.tokens.as_slice(), [(Token::Ident(_), span)] if *span == (0..word.len()));
    let special = [
        "in",
        "when",
        "N",
        "M",
        "true",
        "false",
        "in_run",
        "raised",
        "required",
        "description",
        "acceptance",
        "criteria",
        "always",
        "eventually",
        "leads_to",
        "can_reach",
        "stable",
        "unchanged",
        "precedes",
        "caller",
    ];
    one_ident
        && !special.contains(&word)
        && !clause_words().iter().any(|c| c == word)
        && rdra_ish_syntax::removed::migration_hint(word).is_none()
        && !rdra_ish_syntax::removed::LEGACY_FORMS
            .iter()
            .any(|form| form.id == word)
}

/// The clause words of `metadata.rs::CLAUSES`, read from that table.
fn clause_words() -> Vec<String> {
    let src = include_str!("../src/metadata.rs");
    let from = src.find("const CLAUSES").expect("metadata.rs has CLAUSES");
    let body = &src[from..from + src[from..].find("];").expect("CLAUSES ends")];
    body.split('(')
        .filter_map(|entry| {
            let rest = entry.trim_start().strip_prefix('"')?;
            Some(rest[..rest.find('"')?].to_string())
        })
        .collect()
}

/// The items with every span removed, as in `tests/fmt_samples.rs`.
fn declarations(items: &[Item]) -> String {
    let debug: Vec<char> = format!("{items:?}").chars().collect();
    let digits = |from: usize| {
        debug[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let mut out = String::with_capacity(debug.len());
    let mut at = 0;
    while at < debug.len() {
        let start = digits(at);
        if start > 0 && debug[at + start..].starts_with(&['.', '.']) {
            let end = digits(at + start + 2);
            if end > 0 {
                out.push_str("..");
                at += start + 2 + end;
                continue;
            }
        }
        out.push(debug[at]);
        at += 1;
    }
    out
}

#[test]
fn every_generated_ast_prints_to_text_that_parses_back_to_it() {
    let mut gen = Gen {
        rng: Rng(0x5851_F42D_4C95_7F2D),
        cover: Cover::default(),
    };
    for case in 0..3_000 {
        let items: Vec<Item> = (0..1 + gen.rng.below(4)).map(|_| gen.item()).collect();
        let ast = Ast {
            items: items.clone(),
            comments: Vec::new(),
            source: "    ".to_string(),
        };
        let text = format_ast(&ast);
        let (back, errors) = parse(&text);
        assert!(
            errors.is_empty(),
            "case {case}: the printed text has errors {errors:?}\n{text}"
        );
        assert_eq!(
            declarations(&back.items),
            declarations(&items),
            "case {case}: the printed text parses to another AST\n{text}"
        );
    }
    let expected = [
        "item:module",
        "item:import",
        "item:instance",
        "item:property",
        "item:predicate",
        "body:columns",
        "body:values",
        "entity:per",
        "metadata",
        "column",
        "type:enum",
        "type:named",
        "ann:pk",
        "ann:unique",
        "ann:index",
        "ann:check",
        "ann:null",
        "ann:range",
        "ann:format",
        "typearg:range",
        "ann:default",
        "ann:label",
        "ann:derived",
        "ann:end",
        "ann:default_call",
        "ann:generated",
        "ann:on_update",
        "ann:flag",
        "column_expr:arith",
        "column_expr:logical",
        "operand:column",
        "operand:qualified",
        "operand:int",
        "operand:now",
        "cmp:<",
        "cmp:>",
        "cmp:<=",
        "cmp:>=",
        "cmp:==",
        "cmp:!=",
        "cmp:in",
        "cmp:not_in",
        "expr:not",
        "expr:and",
        "expr:or",
        "mark:in_run",
        "mark:raised",
        "arg:cmp",
        "arg:mark",
        "arg:transition",
        "arg:transition_many",
        "arg:card",
        "arg:lit",
        "arg:int",
        "arg:ref",
        "qref:typed",
        "qref:dotted",
        "qref:plain",
        "chain",
        "chain:caller_bare_word",
        "chain:along_branch",
        "chain:along_branches",
        "path_ident:keyword",
        "formula:always",
        "formula:eventually",
        "formula:leads_to",
        "formula:can_reach",
        "formula:stable",
        "formula:unchanged",
        "formula:precedes",
        "ident:generated",
    ];
    for what in expected {
        assert!(
            gen.cover.0.get(what).copied().unwrap_or(0) > 0,
            "the generator never reached {what}"
        );
    }
}

// The cases in shards, so that each test stays in a pull request's 10 s a test. Every shard
// draws every case, which is cheap, and formats its own.
shards!(format_source_keeps, of 6:
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_0 = 0,
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_1 = 1,
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_2 = 2,
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_3 = 3,
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_4 = 4,
    format_source_keeps_bare_values_and_comments_and_is_idempotent_shard_5 = 5,
);

/// The shard count of the test above, for `every_format_case_is_in_one_shard`.
const FORMAT_SHARDS: usize = 6;

/// The cases the test above draws.
const FORMAT_CASES: usize = 1_500;

/// The shards above take each of the `FORMAT_CASES` cases once.
#[test]
fn every_format_case_is_in_one_shard() {
    let mut seen: Vec<usize> = (0..FORMAT_SHARDS)
        .flat_map(|s| shard::shard(0..FORMAT_CASES, s, FORMAT_SHARDS).map(|(i, _)| i))
        .collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..FORMAT_CASES).collect::<Vec<_>>());
}

/// Claim S4, second half: `format_source` keeps the model and its comments and is idempotent,
/// on generated text with the two things `format_ast` never writes from a generated AST: bare
/// metadata values (`priority high`, `priority 1.5`) and comments. Each generated AST is
/// printed, then some of its quoted metadata values are unquoted where the value is a word or
/// a number, and block and line comments are put in the whitespace between tokens. The floors
/// count what every case drew; the cases of shard `shard` of `of` are formatted.
fn format_source_keeps(shard: usize, of: usize) {
    assert_eq!(of, FORMAT_SHARDS);
    use rdra_ish_syntax::format_source;
    use rdra_ish_syntax::parser::lex;
    use rdra_ish_syntax::token::Token;

    let clause_words = clause_words();
    let bare_able = |v: &str| {
        let mut parts = v.splitn(2, '.');
        let head = parts.next().unwrap_or("");
        let number = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        match parts.next() {
            Some(tail) => number(head) && number(tail),
            None => number(head) || is_plain_name(head),
        }
    };
    // As a multiset: a comment inside an item that prints on several lines goes above the
    // item, ahead of one that trails its first line (`format.rs::place_comment`), so the order
    // of the two can change. `tests/fmt_samples.rs` compares the sample files' comments sorted too,
    // so no test here or there checks their order.
    let comments_of = |ast: &Ast| -> Vec<String> {
        let mut texts: Vec<String> = ast
            .comments
            .iter()
            .map(|c| ast.source[c.span.clone()].trim_end().to_string())
            .collect();
        texts.sort();
        texts
    };
    let mut gen = Gen {
        rng: Rng(0x1405_7B7E_F767_814F),
        cover: Cover::default(),
    };
    let (mut bare, mut block, mut line) = (0, 0, 0);
    let mut texts = Vec::new();
    for case in 0..FORMAT_CASES {
        let items: Vec<Item> = (0..1 + gen.rng.below(4)).map(|_| gen.item()).collect();
        let printed = format_ast(&Ast {
            items,
            comments: Vec::new(),
            source: "    ".to_string(),
        });
        let tokens = lex(&printed).tokens;
        let mut text = String::new();
        let mut at = 0;
        for (i, (token, span)) in tokens.iter().enumerate() {
            let gap = &printed[at..span.start];
            if let Some(nl) = gap.find('\n').filter(|_| gen.rng.below(6) == 0) {
                line += 1;
                text.push_str(&gap[..nl]);
                text.push_str(&format!(" // line {case}.{i}"));
                text.push_str(&gap[nl..]);
            } else {
                text.push_str(gap);
            }
            if gen.rng.below(12) == 0 {
                block += 1;
                text.push_str(&format!("/* block {case}.{i} */ "));
            }
            let after_clause = i > 0
                && matches!(&tokens[i - 1].0, Token::Ident(w)
                    if w == "description" || clause_words.iter().any(|c| c == w));
            match token {
                Token::StringLit(v) if after_clause && bare_able(v) && gen.rng.coin() => {
                    bare += 1;
                    text.push_str(v);
                }
                _ => text.push_str(&printed[span.clone()]),
            }
            at = span.end;
        }
        text.push_str(&printed[at..]);
        if gen.rng.below(4) == 0 {
            text.push_str(&format!("// end {case}\n"));
        }
        texts.push(text);
    }
    assert!(
        bare > 300 && block > 1_000 && line > 500,
        "bare {bare}, block {block}, line {line}"
    );
    let mine: Vec<_> = shard::shard(texts, shard, of).collect();
    assert!(!mine.is_empty(), "shard {shard} of {of} holds no case");
    for (case, text) in mine {
        let (before, errors) = parse(&text);
        assert!(errors.is_empty(), "case {case}: {errors:?}\n{text}");
        let formatted = format_source(&text).unwrap();
        let (after, errors) = parse(&formatted);
        assert!(
            errors.is_empty(),
            "case {case}: the formatted text has errors {errors:?}\n{text}\n---\n{formatted}"
        );
        assert_eq!(
            declarations(&after.items),
            declarations(&before.items),
            "case {case}: formatting changed the model\n{text}\n---\n{formatted}"
        );
        assert_eq!(
            comments_of(&after),
            comments_of(&before),
            "case {case}: formatting changed the comments\n{text}\n---\n{formatted}"
        );
        assert_eq!(
            format_source(&formatted).unwrap(),
            formatted,
            "case {case}: formatting is not idempotent\n{text}"
        );
    }
}
