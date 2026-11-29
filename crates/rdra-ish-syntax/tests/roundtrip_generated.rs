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
    fn ident(&mut self) -> String {
        self.rng.pick(IDENTS).to_string()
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
            _ => {
                if self.rng.coin() {
                    Annotation::OnUpdate("now".into())
                } else {
                    Annotation::Version
                }
            }
        };
        self.cover.hit(match &a {
            Annotation::Pk | Annotation::PkComposite(_) => "ann:pk",
            Annotation::Unique | Annotation::UniqueComposite(_) => "ann:unique",
            Annotation::Index | Annotation::IndexComposite(_) => "ann:index",
            Annotation::Check(_) => "ann:check",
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
            .map(|_| {
                if self.rng.coin() {
                    TypeArg::Int(self.int())
                } else {
                    TypeArg::Ident(self.ident())
                }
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
        "metadata",
        "column",
        "type:enum",
        "type:named",
        "ann:pk",
        "ann:unique",
        "ann:index",
        "ann:check",
        "ann:null",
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
        "path_ident:keyword",
        "formula:always",
        "formula:eventually",
        "formula:leads_to",
        "formula:can_reach",
        "formula:stable",
        "formula:unchanged",
        "formula:precedes",
    ];
    for what in expected {
        assert!(
            gen.cover.0.get(what).copied().unwrap_or(0) > 0,
            "the generator never reached {what}"
        );
    }
}
