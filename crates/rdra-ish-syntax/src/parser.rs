// chumsky の select! マクロが生成する SyntaxError クロージャは型サイズが大きく
// result_large_err が出るが、サードパーティ型のため制御不能。
#![allow(clippy::result_large_err)]

use chumsky::prelude::*;
use logos::Logos;

use crate::ast::*;
use crate::metadata::{metadata_clause, metadata_value, number, Metadata};
use crate::removed::{legacy_predicate, migration_hint, removed_when};
use crate::syntax_error::{parse_recovery, SyntaxError};
use crate::token::Token;

// ── Lexer bridge ─────────────────────────────────────────────────────────────

/// The output of [`lex`]: the tokens the grammar reads, the comments it skips, and the
/// source spans of any characters that did not match a token (fail-closed: callers must
/// treat these as errors).
pub struct Lexed {
    pub tokens: Vec<Spanned<Token>>,
    pub comments: Vec<Comment>,
    pub errors: Vec<Span>,
}

/// Run the logos lexer.
pub fn lex(src: &str) -> Lexed {
    let mut lexed = Lexed {
        tokens: Vec::new(),
        comments: Vec::new(),
        errors: Vec::new(),
    };
    for (tok, span) in Token::lexer(src).spanned() {
        match tok {
            Ok(Token::Comment) => {
                let trailing = lexed
                    .tokens
                    .last()
                    .is_some_and(|(_, code)| !src[code.end..span.start].contains('\n'));
                lexed.comments.push(Comment { span, trailing });
            }
            Ok(t) => lexed.tokens.push((t, span)),
            Err(()) => lexed.errors.push(span),
        }
    }
    lexed
}

// ── Parser helpers ────────────────────────────────────────────────────────────

/// Match a single `Token::Ident` and return the inner string.
fn ident() -> impl Parser<Token, String, Error = SyntaxError> + Clone {
    select! { Token::Ident(s) => s }
}

/// Match a single `Token::StringLit` and return the inner string (quotes stripped).
pub(crate) fn string_lit() -> impl Parser<Token, String, Error = SyntaxError> + Clone {
    select! { Token::StringLit(s) => s }
}

/// Match a token that can be used as a module/import path segment.
///
/// Path segments are namespace labels, so keyword-like names such as
/// `buc.purchase` must remain valid even though `buc` is a declaration keyword
/// elsewhere in the grammar.
pub(crate) fn path_ident() -> impl Parser<Token, String, Error = SyntaxError> + Clone {
    select! {
        Token::Ident(s) => s,
        Token::Actor => "actor".to_string(),
        Token::ExtSystem => "extsystem".to_string(),
        Token::System => "system".to_string(),
        Token::Requirement => "requirement".to_string(),
        Token::Adr => "adr".to_string(),
        Token::Goal => "goal".to_string(),
        Token::Nfr => "nfr".to_string(),
        Token::Quality => "quality".to_string(),
        Token::Constraint => "constraint".to_string(),
        Token::Business => "business".to_string(),
        Token::Buc => "buc".to_string(),
        Token::Flow => "flow".to_string(),
        Token::Step => "step".to_string(),
        Token::UseCase => "usecase".to_string(),
        Token::Screen => "screen".to_string(),
        Token::Field => "field".to_string(),
        Token::Event => "event".to_string(),
        Token::Entity => "entity".to_string(),
        Token::Api => "api".to_string(),
        Token::Dto => "dto".to_string(),
        Token::Timer => "timer".to_string(),
        Token::Medium => "medium".to_string(),
        Token::Permission => "permission".to_string(),
        Token::Variation => "variation".to_string(),
        Token::Condition => "condition".to_string(),
        Token::Property => "property".to_string(),
    }
}

// ── Dotted name ───────────────────────────────────────────────────────────────

/// `foo.bar.baz`
fn dotted_name() -> impl Parser<Token, DottedName, Error = SyntaxError> + Clone {
    path_ident()
        .then(just(Token::Dot).ignore_then(path_ident()).repeated())
        .map(|(head, tail)| {
            let mut parts = vec![head];
            parts.extend(tail);
            DottedName(parts)
        })
}

// ── Import ────────────────────────────────────────────────────────────────────

/// `Customer` or `Customer as C`
fn select_item() -> impl Parser<Token, SelectItem, Error = SyntaxError> + Clone {
    ident()
        .map_with_span(|name, span| (name, span))
        .then(just(Token::As).ignore_then(ident()).or_not())
        .map_with_span(|((name, _name_span), alias), span| SelectItem { name, alias, span })
}

/// Parse one `import` declaration.
/// Grammar:
///   import <dotted_name>
///   import <dotted_name> as <ident>
///   import <dotted_name>.{<select_item> (, <select_item>)*}
///
/// The path is always the ident-dot sequence *before* any `as` or `.{`.
/// Because dotted_name greedily consumes all ident.ident segments, a selective
/// import like `shared.actors.{Customer}` needs the path built without the final
/// dot, and the brace suffix is matched after. We handle this by matching the
/// path directly as ident segments and then dispatching on the suffix.
fn import_decl() -> impl Parser<Token, ImportDecl, Error = SyntaxError> + Clone {
    // One ident segment (not inside braces).
    let path_segment = path_ident();

    // dotted sequence: head (. segment)*
    let path = path_segment
        .clone()
        .then(
            just(Token::Dot)
                .ignore_then(path_segment.clone())
                .repeated(),
        )
        .map(|(head, tail): (String, Vec<String>)| {
            let mut parts = vec![head];
            parts.extend(tail);
            DottedName(parts)
        });

    // `.{item, ...}` suffix
    let select_suffix = just(Token::Dot)
        .ignore_then(just(Token::LBrace))
        .ignore_then(
            select_item()
                .separated_by(just(Token::Comma))
                .allow_trailing(),
        )
        .then_ignore(just(Token::RBrace));

    // `as <ident>` suffix
    let alias_suffix = just(Token::As).ignore_then(ident());

    // suffix: SelectItems | Alias | nothing
    let suffix = select_suffix
        .map(ImportKind::Select)
        .or(alias_suffix.map(ImportKind::Alias))
        .or_not()
        .map(|opt| opt.unwrap_or(ImportKind::All));

    just(Token::Import)
        .ignore_then(path.then(suffix))
        .map_with_span(|(path, kind), span| ImportDecl { path, kind, span })
}

// ── Column annotations ────────────────────────────────────────────────────────

/// An ident, string-lit, or int-lit used as an annotation argument value.
fn ann_value() -> impl Parser<Token, String, Error = SyntaxError> + Clone {
    let int_lit = select! { Token::IntLit(s) => s };
    column_name().or(string_lit()).or(int_lit)
}

fn annotation() -> impl Parser<Token, Annotation, Error = SyntaxError> + Clone {
    let annotation_args = || {
        just(Token::LParen)
            .ignore_then(
                column_name()
                    .separated_by(just(Token::Comma))
                    .allow_trailing(),
            )
            .then_ignore(just(Token::RParen))
            .or_not()
    };

    // @pk  or  @pk(a, b)
    let at_pk = just(Token::AtPk)
        .ignore_then(annotation_args())
        .map(|args| match args {
            None => Annotation::Pk,
            Some(v) if v.is_empty() => Annotation::Pk,
            Some(v) => Annotation::PkComposite(v),
        });

    // @unique  or  @unique(a, b)
    let at_unique = just(Token::AtUnique)
        .ignore_then(annotation_args())
        .map(|args| match args {
            None => Annotation::Unique,
            Some(v) if v.is_empty() => Annotation::Unique,
            Some(v) => Annotation::UniqueComposite(v),
        });

    // @index  or  @index(a, b)
    let at_index = just(Token::AtIndex)
        .ignore_then(annotation_args())
        .map(|args| match args {
            None => Annotation::Index,
            Some(v) if v.is_empty() => Annotation::Index,
            Some(v) => Annotation::IndexComposite(v),
        });

    let at_check = expr_annotation(Token::AtCheck, "@check", Annotation::Check);

    // @range(1..100), @range(0.01..*), @range(*..-1)
    let number = just(Token::Minus)
        .or_not()
        .then(number())
        .map(|(minus, digits)| match minus {
            Some(_) => format!("-{digits}"),
            None => digits,
        });
    let bound = number.map(Some).or(just(Token::Star).to(None));
    let at_range = just(Token::AtRange)
        .ignore_then(just(Token::LParen))
        .ignore_then(bound.clone())
        .then_ignore(just(Token::DotDot))
        .then(bound)
        .then_ignore(just(Token::RParen))
        .map(|(min, max)| Annotation::Range { min, max });

    // @format(email)
    let at_format = just(Token::AtFormat)
        .ignore_then(just(Token::LParen))
        .ignore_then(ident())
        .then_ignore(just(Token::RParen))
        .map(Annotation::Format);

    // @null
    let at_null = just(Token::AtNull).to(Annotation::Null);

    // `now()` / `uuid()`: a function the database calls.
    let call = || {
        ident()
            .or(just(Token::Now).to("now".to_string()))
            .then_ignore(just(Token::LParen))
            .then_ignore(just(Token::RParen))
    };

    // @default(value) or @default(now())
    let at_default = just(Token::AtDefault)
        .ignore_then(just(Token::LParen))
        .ignore_then(
            call()
                .map(Annotation::DefaultCall)
                .or(string_lit().map(|value| Annotation::Default {
                    value,
                    quoted: true,
                }))
                .or(ann_value().map(|value| Annotation::Default {
                    value,
                    quoted: false,
                })),
        )
        .then_ignore(just(Token::RParen));

    // @generated(identity)
    let at_generated = just(Token::AtGenerated)
        .ignore_then(just(Token::LParen))
        .ignore_then(ident())
        .then_ignore(just(Token::RParen))
        .map(Annotation::Generated);

    // @on_update(now())
    let at_on_update = just(Token::AtOnUpdate)
        .ignore_then(just(Token::LParen))
        .ignore_then(call())
        .then_ignore(just(Token::RParen))
        .map(Annotation::OnUpdate);

    // @label("...")
    let at_label = just(Token::AtLabel)
        .ignore_then(just(Token::LParen))
        .ignore_then(string_lit())
        .then_ignore(just(Token::RParen))
        .map(Annotation::Label);

    let at_soft_delete = just(Token::AtSoftDelete).to(Annotation::SoftDelete);
    let at_history = just(Token::AtHistory).to(Annotation::History);
    let at_tenant = just(Token::AtTenant).to(Annotation::Tenant);
    let at_personal = just(Token::AtPersonal).to(Annotation::Personal);
    let at_secret = just(Token::AtSecret).to(Annotation::Secret);
    let at_derived = expr_annotation(Token::AtDerived, "@derived", Annotation::Derived);
    let at_version = just(Token::AtVersion).to(Annotation::Version);

    // @end(a, b): at least one value
    let at_end = just(Token::AtEnd)
        .ignore_then(just(Token::LParen))
        .ignore_then(
            column_name()
                .separated_by(just(Token::Comma))
                .allow_trailing(),
        )
        .then_ignore(just(Token::RParen))
        // `validate`, not `try_map`: the annotation still parses, so the error names the rule
        // instead of the column backtracking and the next token being reported unexpected.
        .validate(|values: Vec<String>, span, emit| {
            if values.is_empty() {
                emit(SyntaxError::custom(
                    span,
                    "`@end` takes at least one value: `@end(value)`",
                ));
            }
            Annotation::End(values)
        });

    choice((
        at_pk,
        at_unique,
        at_index,
        at_check,
        at_range,
        at_format,
        at_null,
        at_default,
        at_label,
        at_soft_delete,
        at_history,
        at_tenant,
        at_personal,
        at_secret,
        at_derived,
        at_end,
        at_generated,
        at_on_update,
        at_version,
    ))
}

/// `@check(expr)` / `@derived(expr)`. The quoted form of earlier versions is an error whose
/// message is the unquoted rewrite.
fn expr_annotation(
    token: Token,
    name: &'static str,
    wrap: fn(ColumnExpr) -> Annotation,
) -> impl Parser<Token, Annotation, Error = SyntaxError> + Clone {
    just(token)
        .ignore_then(just(Token::LParen))
        .ignore_then(string_lit().map(Err).or(column_expr().map(Ok)))
        .then_ignore(just(Token::RParen))
        // `validate`, not `try_map`: the annotation still parses, so the error names the rule
        // instead of the column backtracking and the next token being reported unexpected.
        // The quoted text is kept as a column operand; it is read only with the error beside it.
        .validate(move |expr, span: Span, emit| match expr {
            Ok(expr) => wrap(expr),
            Err(quoted) => {
                emit(SyntaxError::custom(
                    span.clone(),
                    format!("`{name}` takes an unquoted expression; write `{name}({quoted})`"),
                ));
                wrap(ColumnExpr::Arith(Arith {
                    lhs: Operand::Column(quoted),
                    op: ArithOp::Add,
                    rhs: Operand::IntLit("0".to_string()),
                    span,
                }))
            }
        })
}

/// `operand (+|-|*) operand` over a column or an integer, a column with a length of time after it
/// (`delivered_at + days(30)`), or a logical expression.
fn column_expr() -> impl Parser<Token, ColumnExpr, Error = SyntaxError> + Clone {
    let arith_operand =
        select! { Token::IntLit(s) => Operand::IntLit(s) }.or(column_name().map(Operand::Column));
    let arith_op = select! {
        Token::Plus => ArithOp::Add,
        Token::Minus => ArithOp::Sub,
        Token::Star => ArithOp::Mul,
    };
    let arith = arith_operand
        .clone()
        .then(arith_op)
        .then(duration().or(arith_operand))
        .map_with_span(|((lhs, op), rhs), span| ColumnExpr::Arith(Arith { lhs, op, rhs, span }));
    arith.or(logical_expr().map(ColumnExpr::Logical))
}

// ── Column type ───────────────────────────────────────────────────────────────

fn col_type() -> impl Parser<Token, ColType, Error = SyntaxError> + Clone {
    let simple = select! {
        Token::TInt      => ColType::Int,
        Token::TString   => ColType::String,
        Token::TMoney    => ColType::Money,
        Token::TDateTime => ColType::DateTime,
        Token::TDate     => ColType::Date,
        Token::TBool     => ColType::Bool,
        Token::TDecimal  => ColType::Decimal,
    };

    // Enum(active "販売中", discontinued) — at least one variant required, labels optional
    let enum_value = path_ident()
        .then(string_lit().or_not())
        .map(|(value, label)| EnumValue { value, label });
    let enum_ty = just(Token::TEnum)
        .ignore_then(just(Token::LParen))
        .ignore_then(enum_value.separated_by(just(Token::Comma)).allow_trailing())
        .then_ignore(just(Token::RParen))
        .validate(|variants: Vec<EnumValue>, span, emit| {
            if variants.is_empty() {
                emit(SyntaxError::custom(
                    span,
                    "Enum() requires at least one variant",
                ));
            }
            ColType::Enum(variants)
        });

    let named = ident().map(ColType::Named);

    enum_ty.or(simple).or(named)
}

// ── Column definition ─────────────────────────────────────────────────────────

/// A column name or value: an identifier, or any kind keyword.
///
/// Columns and values never share a position with a declaration, so a word such as
/// `goal` or `field` is unambiguous where a column or a value is expected.
fn column_name() -> impl Parser<Token, String, Error = SyntaxError> + Clone {
    path_ident()
}

/// `cash "Cash"` or `adjustment` (label optional)
fn variation_value() -> impl Parser<Token, VariationValue, Error = SyntaxError> + Clone {
    path_ident()
        .then(string_lit().or_not())
        .map_with_span(|(value, label), span| VariationValue { value, label, span })
}

/// `name: Type @ann1 @ann2 ...`
fn column() -> impl Parser<Token, Column, Error = SyntaxError> + Clone {
    let int = select! { Token::IntLit(s) => s };
    let max = just(Token::DotDot).ignore_then(int.map(Some).or(just(Token::Star).to(None)));
    let type_arg = int
        .then(max.or_not())
        .map(|(n, max)| match max {
            Some(max) => TypeArg::Range(n, max),
            None => TypeArg::Int(n),
        })
        .or(ident().map(TypeArg::Ident));
    let type_args = just(Token::LParen)
        .ignore_then(type_arg.separated_by(just(Token::Comma)))
        .then_ignore(just(Token::RParen))
        .or_not()
        .map(Option::unwrap_or_default);
    column_name()
        .then_ignore(just(Token::Colon))
        .then(col_type())
        .then(type_args)
        .then(annotation().repeated())
        .map_with_span(
            |(((name, col_type), type_args), annotations), span| Column {
                name,
                col_type,
                type_args,
                annotations,
                span,
            },
        )
}

// ── Instance declaration ──────────────────────────────────────────────────────

fn kind_token() -> impl Parser<Token, Kind, Error = SyntaxError> + Clone {
    select! {
        Token::Actor       => Kind::Actor,
        Token::ExtSystem   => Kind::ExtSystem,
        Token::System      => Kind::System,
        Token::Requirement => Kind::Requirement,
        Token::Adr         => Kind::Adr,
        Token::Goal        => Kind::Goal,
        Token::Nfr         => Kind::Nfr,
        Token::Quality     => Kind::Quality,
        Token::Constraint  => Kind::Constraint,
        Token::Business    => Kind::Business,
        Token::Buc         => Kind::Buc,
        Token::Flow        => Kind::Flow,
        Token::Step        => Kind::Step,
        Token::UseCase     => Kind::UseCase,
        Token::Screen      => Kind::Screen,
        Token::Field       => Kind::Field,
        Token::Event       => Kind::Event,
        Token::Entity      => Kind::Entity,
        Token::Api         => Kind::Api,
        Token::Dto         => Kind::Dto,
        Token::Timer      => Kind::Timer,
        Token::Medium      => Kind::Medium,
        Token::Permission  => Kind::Permission,
        Token::Variation   => Kind::Variation,
        Token::Condition   => Kind::Condition,
    }
}

fn instance_decl() -> impl Parser<Token, InstanceDecl, Error = SyntaxError> + Clone {
    let body = just(Token::LBrace).ignore_then(
        column()
            .repeated()
            .map(DeclBody::Columns)
            .then_ignore(just(Token::RBrace))
            .or(variation_value()
                .repeated()
                .at_least(1)
                .map(DeclBody::Values)
                .then_ignore(just(Token::RBrace))),
    );

    let description = just(Token::Ident("description".to_string()))
        .ignore_then(metadata_value())
        .or_not();

    let per = just(Token::AtPer)
        .ignore_then(qref().delimited_by(just(Token::LParen), just(Token::RParen)))
        .or_not();

    kind_token()
        .then(ident())
        .then(string_lit())
        .then(description)
        .then(metadata_clause().repeated())
        .then(per)
        .then(body.or_not())
        .try_map(
            |((((((kind, id), label), description), clauses), per), body), span| {
                if per.is_some() && kind != Kind::Entity {
                    return Err(SyntaxError::custom(
                        span,
                        format!(
                            "only an `entity` takes `@per(Parent)`; `{}` does not",
                            kind.name()
                        ),
                    ));
                }
                let (columns, variation_values) = match body {
                    None => (Vec::new(), Vec::new()),
                    Some(DeclBody::Columns(columns)) => (columns, Vec::new()),
                    Some(DeclBody::Values(values)) => (Vec::new(), values),
                };
                if kind == Kind::Variation {
                    check_variation_values(&variation_values, &span)?;
                } else if !variation_values.is_empty() {
                    return Err(SyntaxError::custom(
                        span,
                        format!(
                            "only `variation` declarations list values; `{}` takes columns",
                            kind.name()
                        ),
                    ));
                }
                if kind == Kind::Variation && !columns.is_empty() {
                    return Err(SyntaxError::custom(
                        span,
                        "a `variation` lists values (`cash \"Cash\"`), not columns",
                    ));
                }
                let mut metadata = Metadata::collect(&kind, clauses);
                check_goal_metadata(&kind, &metadata.nfr, &span)?;
                if let Some(description) = &description {
                    if description.bare {
                        metadata
                            .bare_values
                            .push(("description".to_string(), description.text.clone()));
                    }
                }
                Ok(InstanceDecl {
                    kind,
                    id,
                    label,
                    description: description.map(|d| d.text),
                    requirement: metadata.requirement,
                    adr: metadata.adr,
                    api: metadata.api,
                    nfr: metadata.nfr,
                    field: metadata.field,
                    usecase: metadata.usecase,
                    table: metadata.table,
                    rows: metadata.rows,
                    bare_values: metadata.bare_values,
                    columns,
                    variation_values,
                    per,
                    span,
                })
            },
        )
}

fn check_goal_metadata(kind: &Kind, meta: &NfrMetadata, span: &Span) -> Result<(), SyntaxError> {
    if *kind == Kind::Goal {
        let extra = meta.slo.is_some()
            || meta.availability.is_some()
            || meta.resilience.is_some()
            || meta.audit.is_some()
            || meta.logging.is_some()
            || meta.retention.is_some()
            || meta.privacy.is_some();
        if extra {
            return Err(SyntaxError::custom(
                span.clone(),
                "a `goal` takes only `metric`, `baseline`, `target` and `window`",
            ));
        }
    } else if meta.baseline.is_some() {
        return Err(SyntaxError::custom(
            span.clone(),
            format!("`baseline` is only for `goal`, not `{}`", kind.name()),
        ));
    }
    Ok(())
}

fn check_variation_values(values: &[VariationValue], decl_span: &Span) -> Result<(), SyntaxError> {
    if values.is_empty() {
        return Err(SyntaxError::custom(
            decl_span.clone(),
            "a `variation` needs a body listing at least one value",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for value in values {
        if !seen.insert(value.value.as_str()) {
            return Err(SyntaxError::custom(
                value.span.clone(),
                format!("duplicate variation value `{}`", value.value),
            ));
        }
    }
    Ok(())
}

enum DeclBody {
    Columns(Vec<Column>),
    Values(Vec<VariationValue>),
}

// ── Qualified reference ───────────────────────────────────────────────────────

/// Parse a reference to a declared element.
///
/// Two forms are accepted:
///   `usecase::Browse`       — kind-qualified (resolves unambiguously when
///                             the same identifier is used for multiple kinds)
///   `Foo` or `a.Foo`        — plain or namespace-qualified (existing syntax)
fn qref() -> impl Parser<Token, QRef, Error = SyntaxError> + Clone {
    // Typed form: `<kind_keyword> :: <ident>`
    let typed = kind_token()
        .then_ignore(just(Token::ColonColon))
        .then(ident())
        .map_with_span(|(kind, name), span| QRef {
            kind_qualifier: Some(kind),
            parts: vec![name],
            span,
        });

    // Plain form: `ident ("." name)*`, whose last name may be a column (`Campaign.goal`).
    let plain = ident()
        .then(just(Token::Dot).ignore_then(path_ident()).repeated())
        .map_with_span(|(head, tail), span| {
            let mut parts = vec![head];
            parts.extend(tail);
            QRef {
                kind_qualifier: None,
                parts,
                span,
            }
        });

    typed.or(plain)
}

// ── Predicate call ────────────────────────────────────────────────────────────

/// リテラルまたは修飾参照。
fn predicate_atom() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    let lit = string_lit().map(PredicateArg::Lit);
    let r = qref().map(PredicateArg::Ref);
    lit.or(r)
}

/// `N:1` / `1:N` / `1:1` / `N:M` カーディナリティ（非クォート）。A side may be a range
/// `lo..hi` (`1..*:1`); the analysis checks its bounds and which side carries it.
fn card_arg() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    let int = select! { Token::IntLit(s) => s };
    let range = int
        .then_ignore(just(Token::DotDot))
        .then(int.or(just(Token::Star).to("*".to_string())))
        .map(|(lo, hi)| format!("{lo}..{hi}"));
    let simple = select! {
        Token::Ident(s) if s == "N" || s == "M" => s,
        Token::IntLit(s) if s == "1" => s,
    };
    let side = range.or(simple);
    side.clone()
        .then_ignore(just(Token::Colon))
        .then(side)
        .map(|(left, right)| PredicateArg::Card(format!("{left}:{right}")))
}

/// `pending -> paid` 遷移端点, or `(pending, held) -> paid`: one arm per listed source.
fn transition_arg() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    let one = column_name().map(|from| vec![from]);
    let many = column_name()
        .separated_by(just(Token::Comma))
        .at_least(1)
        .delimited_by(just(Token::LParen), just(Token::RParen));
    one.or(many)
        .then_ignore(just(Token::Arrow))
        .then(column_name())
        .map(|(from, to)| PredicateArg::Transition { from, to })
}

/// 比較式の被演算子（Operand）:
/// 裸ident（カラム参照）、`Entity.column`、整数リテラル、または `now`。
fn operand() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    let now = just(Token::Now).map(|_| Operand::Now);
    let col = column_name().map(Operand::Column);
    // `now` must come before generic ident because logos lexes it as Token::Now
    now.or(int_lit()).or(given()).or(qualified_column()).or(col)
}

/// `given(Entity.column)`. `given` is no keyword: the `(` after it tells it from a column or an
/// entity named so.
fn given() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    let word = select! { Token::Ident(s) if s == "given" => () };
    word.ignore_then(just(Token::LParen))
        .ignore_then(qualified_column())
        .then_ignore(just(Token::RParen))
        .map(|column| match column {
            Operand::QualifiedColumn(column) => Operand::Given(column),
            other => other,
        })
}

/// `days(14)`, `hours(4)`, `minutes(10)`, after a `+` or `-` alone. The names are no keywords:
/// a column or an entity may be named so.
fn duration() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    let count = select! { Token::IntLit(s) => s };
    ident()
        .then(count.delimited_by(just(Token::LParen), just(Token::RParen)))
        .map(|(name, count)| Operand::Duration(DurationLit { count, name }))
}

/// The span and the text of each duration in a unit that is none, `months(1)`.
fn unknown_units(items: &[Item]) -> Vec<(Span, DurationLit)> {
    let mut out = Vec::new();
    for ann in items.iter().flat_map(|item| match item {
        Item::Instance(inst) => Vec::from_iter(inst.columns.iter().flat_map(|c| &c.annotations)),
        _ => Vec::new(),
    }) {
        if let Annotation::Check(ColumnExpr::Arith(a)) | Annotation::Derived(ColumnExpr::Arith(a)) =
            ann
        {
            match &a.rhs {
                Operand::Duration(d) if d.unit().is_none() => out.push((a.span.clone(), d.clone())),
                _ => {}
            }
        }
    }
    each_comparison(items, &mut |cmp, _| {
        if let Some(Offset {
            amount: Operand::Duration(d),
            span,
            ..
        }) = cmp.offset.as_deref()
        {
            if d.unit().is_none() {
                out.push((span.clone(), d.clone()));
            }
        }
    });
    out
}

fn int_lit() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    select! { Token::IntLit(s) => Operand::IntLit(s) }
}

/// `Entity.column`.
fn qualified_column() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    ident()
        .map_with_span(|entity, span| {
            (
                entity.clone(),
                QRef {
                    kind_qualifier: None,
                    parts: vec![entity],
                    span,
                },
            )
        })
        .then_ignore(just(Token::Dot))
        .then(column_name())
        .map_with_span(|((_entity_name, entity), column), span| {
            Operand::QualifiedColumn(QualifiedColumnRef {
                entity,
                column,
                span,
            })
        })
}

/// 比較演算子トークン → `CmpOp`
fn cmp_op() -> impl Parser<Token, CmpOp, Error = SyntaxError> + Clone {
    select! {
        Token::Le  => CmpOp::Le,
        Token::Ge  => CmpOp::Ge,
        Token::EqEq => CmpOp::Eq,
        Token::Ne  => CmpOp::Ne,
        Token::Lt  => CmpOp::Lt,
        Token::Gt  => CmpOp::Gt,
    }
}

/// The predicate a comparison is itself an argument of, with its place among the arguments.
type Place<'a> = Option<(&'a str, usize)>;

/// Runs `visit` on every comparison of the parsed items: those of predicates, properties and
/// column expressions, and of their chain calls. A comparison that is itself an argument of a
/// predicate comes with its place.
fn each_comparison(items: &[Item], visit: &mut dyn FnMut(&Comparison, Place)) {
    /// `cmp`, then the conditions of each `sum` and `count` in it, which are no arguments.
    fn compared(cmp: &Comparison, place: Place, visit: &mut dyn FnMut(&Comparison, Place)) {
        visit(cmp, place);
        for call in tallies(cmp) {
            call.conditions.iter().for_each(|c| visit(c, None));
        }
    }
    fn expr(e: &Expr, visit: &mut dyn FnMut(&Comparison, Place)) {
        match e {
            Expr::Cmp(cmp) => compared(cmp, None, visit),
            Expr::Not(inner) => expr(inner, visit),
            Expr::And(a, b) | Expr::Or(a, b) => {
                expr(a, visit);
                expr(b, visit);
            }
            Expr::Mark(_) => {}
        }
    }
    for item in items {
        match item {
            Item::Predicate(call) => {
                for (i, arg) in call.args.iter().enumerate() {
                    match arg {
                        PredicateArg::Expr(Expr::Cmp(cmp)) => {
                            compared(cmp, Some((&call.name, i)), visit)
                        }
                        PredicateArg::Expr(e) => expr(e, visit),
                        _ => {}
                    }
                }
                for arg in call.chain.iter().flat_map(|c| c.args.iter()) {
                    if let PredicateArg::Expr(e) = arg {
                        expr(e, visit);
                    }
                }
            }
            Item::Property(prop) => {
                for e in prop.formula.exprs().into_iter().chain(chained_exprs(prop)) {
                    expr(e, visit);
                }
            }
            Item::Instance(inst) => {
                for ann in inst.columns.iter().flat_map(|c| c.annotations.iter()) {
                    if let Annotation::Check(ColumnExpr::Logical(e))
                    | Annotation::Derived(ColumnExpr::Logical(e)) = ann
                    {
                        expr(e, visit);
                    }
                }
            }
            Item::Module(..) | Item::Import(_) => {}
        }
    }
}

/// The `sum(..)` and `count(..)` a comparison has for operands.
fn tallies(cmp: &Comparison) -> impl Iterator<Item = &TallyCall> {
    [&cmp.lhs, &cmp.rhs].into_iter().filter_map(|o| match o {
        Operand::Tally(call) => Some(&**call),
        _ => None,
    })
}

/// The span of each `sum(..)` and `count(..)` outside the three places that read one: an
/// argument of `required`, one of `holds`, and the `.then(..)` of an `invariant`.
fn misplaced_tallies(items: &[Item]) -> Vec<Span> {
    let read: Vec<Span> = items
        .iter()
        .filter_map(|item| match item {
            Item::Predicate(call) => Some(call),
            _ => None,
        })
        .flat_map(|call| {
            let own = matches!(call.name.as_str(), "required" | "holds")
                .then_some(call.args.as_slice())
                .unwrap_or_default();
            let then = (call.chain.iter())
                .filter(|cc| call.name == "invariant" && cc.name == "then")
                .flat_map(|cc| &cc.args);
            own.iter().chain(then)
        })
        .filter_map(|arg| match arg {
            PredicateArg::Expr(Expr::Cmp(cmp)) => Some(cmp),
            _ => None,
        })
        .flat_map(tallies)
        .map(|call| call.span.clone())
        .collect();
    let mut out = Vec::new();
    each_comparison(items, &mut |cmp, _| {
        out.extend(tallies(cmp).map(|call| call.span.clone()));
    });
    out.retain(|span| !read.contains(span));
    out
}

/// The span of each `in ()` / `not in ()`, which names no value.
fn empty_sets(items: &[Item]) -> Vec<Span> {
    let mut out = Vec::new();
    each_comparison(items, &mut |cmp, _| {
        if matches!(&cmp.rhs, Operand::Values(values) if values.is_empty()) {
            out.push(cmp.span.clone());
        }
    });
    out
}

/// The span of each comparison that reads `given(...)` anywhere but directly in a `holds(...)`:
/// only a condition is read in a call, where the caller gives a value.
fn misplaced_givens(items: &[Item]) -> Vec<Span> {
    let mut out = Vec::new();
    each_comparison(items, &mut |cmp, place| {
        let given = |o: &Operand| matches!(o, Operand::Given(_));
        let held = matches!(place, Some(("holds", _)));
        if !held && (given(&cmp.lhs) || given(&cmp.rhs)) {
            out.push(cmp.span.clone());
        }
    });
    for item in items {
        if let Item::Property(PropertyDecl {
            formula: AstTemporalFormula::Unchanged { columns, .. },
            ..
        }) = item
        {
            out.extend(columns.iter().filter_map(|o| match o {
                Operand::Given(column) => Some(column.span.clone()),
                _ => None,
            }));
        }
    }
    out
}

/// The expressions among the arguments of a property's chain calls (`.global(...)`,
/// `.fair(...)`, ...), which the side conditions read as they read the formula's.
fn chained_exprs(prop: &PropertyDecl) -> impl Iterator<Item = &Expr> {
    prop.chain
        .iter()
        .flat_map(|c| c.args.iter())
        .filter_map(|arg| match arg {
            PredicateArg::Expr(e) => Some(e),
            _ => None,
        })
}

/// `in (a, b)` / `not in (a, b)` after a comparison's left operand. `in` is no keyword: it is
/// read as one only here, so a column may still be named `in`.
fn membership() -> impl Parser<Token, (CmpOp, Operand), Error = SyntaxError> + Clone {
    let in_word = select! { Token::Ident(s) if s == "in" => () };
    let int = select! { Token::IntLit(s) => s };
    let value = column_name().or(int);
    just(Token::Not)
        .or_not()
        .then_ignore(in_word)
        .then(
            // `in ()` parses, so that `parse` reports it by name (`empty_sets`).
            value
                .separated_by(just(Token::Comma))
                .delimited_by(just(Token::LParen), just(Token::RParen)),
        )
        .map(|(not, values)| {
            let op = if not.is_some() {
                CmpOp::NotIn
            } else {
                CmpOp::In
            };
            (op, Operand::Values(values))
        })
}

/// 比較式: `operand cmp_op operand`（例: `stock < selling`, `expired_at < now`）, or
/// `operand in (v, ...)` / `operand not in (v, ...)`.
fn comparison() -> impl Parser<Token, Expr, Error = SyntaxError> + Clone {
    // Boxed: the parser is built for each text and copied for each place a comparison can be.
    compares(tally().or(operand()).boxed())
        .map(Expr::Cmp)
        .boxed()
}

/// `sum(Entity.column, comparison, ..)` or `count(Entity, comparison, ..)`. Neither word is a
/// keyword: the `(` after it tells it from a column or an entity named so.
fn tally() -> impl Parser<Token, Operand, Error = SyntaxError> + Clone {
    let word = |w: &'static str| select! { Token::Ident(s) if s == w => () };
    let conditions = just(Token::Comma)
        .ignore_then(compares(operand().boxed()))
        .repeated()
        .then_ignore(just(Token::Comma).or_not())
        .then_ignore(just(Token::RParen))
        .boxed();
    let entity = ident().map_with_span(|name, span| QRef {
        kind_qualifier: None,
        parts: vec![name],
        span,
    });
    let sum = word("sum")
        .ignore_then(just(Token::LParen))
        .ignore_then(entity.clone())
        .then(just(Token::Dot).ignore_then(column_name()).map(Some))
        .then(conditions.clone());
    let count = word("count")
        .ignore_then(just(Token::LParen))
        .ignore_then(entity)
        .map(|entity| (entity, None))
        .then(conditions);
    sum.or(count)
        .map_with_span(|((entity, column), conditions), span| {
            Operand::Tally(Box::new(TallyCall {
                entity,
                column,
                conditions,
                span,
            }))
        })
}

/// A comparison of two of `side`.
fn compares(
    side: impl Parser<Token, Operand, Error = SyntaxError> + Clone,
) -> impl Parser<Token, Comparison, Error = SyntaxError> + Clone {
    let offset_op = select! {
        Token::Plus => ArithOp::Add,
        Token::Minus => ArithOp::Sub,
    };
    let offset = offset_op
        .then(int_lit().or(duration()).or(qualified_column()))
        .map_with_span(|(op, amount), span| Box::new(Offset { op, amount, span }));
    let compared = cmp_op().then(side.clone()).then(offset.or_not());
    let listed = membership().map(|pair| (pair, None));
    side.then(compared.or(listed))
        .map_with_span(|(lhs, ((op, rhs), offset)), span| Comparison {
            lhs,
            op,
            rhs,
            offset,
            span,
        })
}

/// The span of each `+ k` / `- k` after a comparison outside the second argument of `sets`,
/// the one place a step leaves a column at its own value plus or minus an amount.
fn misplaced_offsets(items: &[Item]) -> Vec<Span> {
    let mut out = Vec::new();
    each_comparison(items, &mut |cmp, place| {
        if place != Some(("sets", 1)) {
            out.extend(cmp.offset.iter().map(|o| o.span.clone()));
        }
    });
    out
}

/// A row's mark: `Entity.in_run(UseCase)`, `Entity.in_run(UseCase, k)`, or
/// `Entity.raised(Event)`. The `(` after the method tells it from a column named so.
fn mark_call() -> impl Parser<Token, MarkCall, Error = SyntaxError> + Clone {
    let entity = ident().map_with_span(|name, span| QRef {
        kind_qualifier: None,
        parts: vec![name],
        span,
    });
    let name = ident().map_with_span(|name, span| QRef {
        kind_qualifier: None,
        parts: vec![name],
        span,
    });
    let step = select! { Token::IntLit(s) => s };
    let in_run = just(Token::Ident("in_run".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(name.clone())
        .then(just(Token::Comma).ignore_then(step).or_not())
        .then_ignore(just(Token::RParen))
        .map(|(usecase, step)| MarkKind::InRun { usecase, step });
    let raised = just(Token::Ident("raised".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(name)
        .then_ignore(just(Token::RParen))
        .map(|event| MarkKind::Raised { event });
    entity
        .then_ignore(just(Token::Dot))
        .then(in_run.or(raised))
        .map_with_span(|(entity, mark), span| MarkCall { entity, mark, span })
}

/// The deepest a logical expression may nest, counted two ways: its tree depth (a comparison
/// or a mark is 1, and each `not`, `and` and `or` above a part adds one, so a chain of `n`
/// comparisons joined by `and` is `n` deep), and its parentheses inside parentheses. Every
/// recursion over an [`Expr`] in this crate (the printer, the rewrites of `removed.rs`, the
/// derived `Drop`, `Clone`, `Debug` and `PartialEq`) goes at most the tree depth. An expression
/// past either count is a syntax error, not a stack overflow. The printer writes an expression of depth `d` inside `d - 1`
/// parentheses at most, so what it prints is within the limit whenever what it read was.
pub const MAX_EXPR_DEPTH: usize = 256;

/// How deep a part of a logical expression nests: its tree depth and its parentheses, and
/// whether the error for nesting past [`MAX_EXPR_DEPTH`] was already reported in it.
#[derive(Clone, Copy)]
struct Nesting {
    depth: usize,
    parens: usize,
    refused: bool,
}

impl Nesting {
    /// A comparison or a mark.
    const LEAF: Nesting = Nesting {
        depth: 1,
        parens: 0,
        refused: false,
    };

    /// Reports the error for `span` once, the first time `depth` or `parens` would pass the
    /// limit; an enclosing part does not report it again.
    fn refuse(mut self, span: &Span, emit: &mut dyn FnMut(SyntaxError)) -> Nesting {
        if !self.refused {
            emit(too_deep(span.clone()));
            self.refused = true;
        }
        self
    }
}

/// The error for an expression nested past [`MAX_EXPR_DEPTH`].
fn too_deep(span: Span) -> SyntaxError {
    SyntaxError::custom(
        span,
        format!(
            "this expression nests more than {MAX_EXPR_DEPTH} levels deep (an `and`, `or` or \
             `not` inside another, or parentheses inside parentheses); split it, or use \
             `in (...)` for a list of values"
        ),
    )
}

/// Parentheses nested deeper than this are cut off before parsing. Outside an expression's
/// own parentheses the grammar nests at most two pairs (a call around the expression, and an
/// `in (...)` list in it; or `@default(now())`), so a file that nests past
/// `MAX_EXPR_DEPTH + 2` already has an error. The cut, at twice the limit, leaves those to the
/// expression's own error, and bounds the parser's recursion, and the stack and memory it
/// takes, on any input.
const MAX_PAREN_NESTING: usize = 2 * MAX_EXPR_DEPTH;

/// Drops every token from the first `(` nested past [`MAX_PAREN_NESTING`] on, and returns
/// that `(`'s span.
fn cut_deep_parens(tokens: &mut Vec<Spanned<Token>>) -> Option<Span> {
    let mut open = 0usize;
    for (at, (token, span)) in tokens.iter().enumerate() {
        match token {
            Token::LParen if open == MAX_PAREN_NESTING => {
                let span = span.clone();
                tokens.truncate(at);
                return Some(span);
            }
            Token::LParen => open += 1,
            Token::RParen => open = open.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// `first` joined to each of `rest` by `node`, left to right, with its nesting. A node past
/// [`MAX_EXPR_DEPTH`] is never built: the chain is reported there and its rest dropped, so the
/// parse goes on with the error beside it and no value deeper than the limit exists.
fn fold_chain(
    (first, rest): ((Expr, Nesting), Vec<(Expr, Nesting)>),
    node: fn(Box<Expr>, Box<Expr>) -> Expr,
    span: Span,
    emit: &mut dyn FnMut(SyntaxError),
) -> (Expr, Nesting) {
    let (mut acc, mut nesting) = first;
    for (next, next_nesting) in rest {
        nesting.parens = nesting.parens.max(next_nesting.parens);
        nesting.refused |= next_nesting.refused;
        let depth = nesting.depth.max(next_nesting.depth) + 1;
        if depth > MAX_EXPR_DEPTH {
            return (acc, nesting.refuse(&span, emit));
        }
        nesting.depth = depth;
        acc = node(Box::new(acc), Box::new(next));
    }
    (acc, nesting)
}

/// Logical expression for temporal properties: `and`/`or`/`not` (TLA `/\` `\/` `~` are aliases).
fn logical_expr() -> impl Parser<Token, Expr, Error = SyntaxError> + Clone {
    nested_expr().map(|(expr, _)| expr)
}

/// [`logical_expr`] with the nesting of what it read. Every value it builds is checked
/// against [`MAX_EXPR_DEPTH`] as it is built. The checks are `validate`, not `try_map`: the
/// expression still parses, so the error is the one reported, not a later token's.
fn nested_expr() -> impl Parser<Token, (Expr, Nesting), Error = SyntaxError> + Clone {
    recursive(|expr| {
        let parens = just(Token::LParen)
            .ignore_then(expr.clone())
            .then_ignore(just(Token::RParen))
            .validate(|(inner, nesting): (Expr, Nesting), span: Span, emit| {
                let nesting = Nesting {
                    parens: nesting.parens + 1,
                    ..nesting
                };
                if nesting.parens > MAX_EXPR_DEPTH {
                    (inner, nesting.refuse(&span, emit))
                } else {
                    (inner, nesting)
                }
            });
        let atom = comparison().map(|cmp| (cmp, Nesting::LEAF)).or(parens);

        let not_op = just(Token::Not).or(just(Token::TlaNot));
        let not_expr = not_op
            .ignore_then(atom.clone())
            .validate(|(inner, nesting): (Expr, Nesting), span: Span, emit| {
                if nesting.depth + 1 > MAX_EXPR_DEPTH {
                    // The `not` is dropped with the error beside it.
                    (inner, nesting.refuse(&span, emit))
                } else {
                    let nesting = Nesting {
                        depth: nesting.depth + 1,
                        ..nesting
                    };
                    (Expr::Not(Box::new(inner)), nesting)
                }
            })
            .or(atom);

        let and_op = just(Token::And).or(just(Token::TlaAnd));
        let and_expr = not_expr
            .clone()
            .then(and_op.ignore_then(not_expr.clone()).repeated())
            .validate(|chain, span, emit| fold_chain(chain, Expr::And, span, emit));

        let or_op = just(Token::Or).or(just(Token::TlaOr));
        and_expr
            .clone()
            .then(or_op.ignore_then(and_expr.clone()).repeated())
            .validate(|chain, span, emit| fold_chain(chain, Expr::Or, span, emit))
    })
}

fn property_decl() -> impl Parser<Token, PropertyDecl, Error = SyntaxError> + Clone {
    let always = just(Token::Ident("always".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(AstTemporalFormula::Always);

    let eventually = just(Token::Ident("eventually".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(AstTemporalFormula::Eventually);

    let leads_to = just(Token::Ident("leads_to".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::Comma))
        .then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(|(antecedent, consequent)| AstTemporalFormula::LeadsTo {
            antecedent,
            consequent,
        });

    let can_reach = just(Token::Ident("can_reach".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(AstTemporalFormula::CanReach);

    let stable = just(Token::Ident("stable".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(AstTemporalFormula::Stable);

    // `.when(p)` belongs to the form: its argument is a logical expression, which no chain
    // method takes. A trailing comma, which every chain call's argument list allows, keeps it
    // the form's: else the printer, which drops the comma, would turn a chain call into it.
    let when = just(Token::Dot)
        .ignore_then(just(Token::Ident("when".to_string())))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::Comma).or_not())
        .then_ignore(just(Token::RParen));
    let unchanged = just(Token::Ident("unchanged".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(operand().separated_by(just(Token::Comma)).at_least(1))
        .then_ignore(just(Token::RParen))
        .then(when.or_not())
        .map(|(columns, when)| AstTemporalFormula::Unchanged { columns, when });

    let precedes = just(Token::Ident("precedes".to_string()))
        .ignore_then(just(Token::LParen))
        .ignore_then(logical_expr())
        .then_ignore(just(Token::Comma))
        .then(logical_expr())
        .then_ignore(just(Token::RParen))
        .map(|(first, then)| AstTemporalFormula::Precedes { first, then });

    let formula = choice((
        leads_to, always, eventually, can_reach, stable, unchanged, precedes,
    ));

    just(Token::Property)
        .ignore_then(ident())
        .then(string_lit().or_not())
        .then(formula)
        .then(chain_call().repeated())
        .map_with_span(|(((id, label), formula), chain), span| PropertyDecl {
            id,
            label,
            formula,
            chain,
            span,
        })
}

/// 引数: 比較式、遷移端点、カーディナリティ、文字列リテラル、または修飾参照。
///
/// 比較式を **最優先** でパースし、続けて遷移 / カード / atom にフォールバックする。
/// - `forbidden(E, status == cancelled)` → `PredicateArg::Expr`
/// - `transitions(UseCase, E.col, a -> b)` の第3引数 → `PredicateArg::Transition`
/// - `relate(A, B, N:1)` の第3引数 → `PredicateArg::Card`
/// - `performs(A, B)` → `PredicateArg::Ref`
fn predicate_arg() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    let expr = mark_call()
        .map(Expr::Mark)
        .or(comparison())
        .map(PredicateArg::Expr);
    let int = select! { Token::IntLit(s) => PredicateArg::Int(s) };
    expr.or(transition_arg())
        .or(card_arg())
        .or(predicate_atom())
        .or(int)
}

/// A name that starts with a keyword, read after `predicate_arg` failed on it: a column or a
/// value (`.by(goal)`, `.order(goal.desc)`), or the `actor` of `.caller(actor)`. A declaration
/// has no such name, so the callers refuse it where they take none of these.
fn keyword_name_arg() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    path_ident()
        .then(just(Token::Dot).ignore_then(path_ident()).repeated())
        .map_with_span(|(head, tail), span| {
            let mut parts = vec![head];
            parts.extend(tail);
            PredicateArg::Ref(QRef {
                kind_qualifier: None,
                parts,
                span,
            })
        })
}

/// An error at each of `args` that `keyword_name_arg` read, unless the call takes columns or
/// values (`takes_columns`).
fn refuse_keyword_names(
    takes_columns: bool,
    args: &[(PredicateArg, bool)],
    emit: &mut dyn FnMut(SyntaxError),
) {
    for (arg, keyword) in args {
        if let (PredicateArg::Ref(name), true, false) = (arg, keyword, takes_columns) {
            emit(SyntaxError::custom(
                name.span.clone(),
                format!(
                    "`{}` is a keyword: it names a column or a value, never a declaration",
                    name.parts[0]
                ),
            ));
        }
    }
}

/// `{A, B}`: the sibling entities that end an `.along(..)` path.
fn branch_arg() -> impl Parser<Token, PredicateArg, Error = SyntaxError> + Clone {
    qref()
        .separated_by(just(Token::Comma))
        .at_least(1)
        .delimited_by(just(Token::LBrace), just(Token::RBrace))
        .map(PredicateArg::Branches)
}

/// `.method(args...)` のチェーン呼び出し1件。`.along(...)` alone takes a brace, as its last
/// argument.
fn chain_call() -> impl Parser<Token, ChainCall, Error = SyntaxError> + Clone {
    just(Token::Dot)
        .ignore_then(ident())
        .then_ignore(just(Token::LParen))
        .then(
            predicate_arg()
                .map(|arg| (arg, false))
                .or(keyword_name_arg().map(|arg| (arg, true)))
                .or(branch_arg().map(|arg| (arg, false)))
                .separated_by(just(Token::Comma))
                .allow_trailing(),
        )
        .then_ignore(just(Token::RParen))
        // `validate`, not `try_map`: the call still parses, so the error names the rule instead
        // of the chain backtracking and its `.` being reported unexpected.
        .validate(|(name, args): (String, Vec<(PredicateArg, bool)>), span, emit| {
            let takes_columns = matches!(
                name.as_str(),
                "caller" | "by" | "order" | "range" | "sum" | "same" | "below" | "above" | "key" | "references"
            );
            refuse_keyword_names(takes_columns, &args, emit);
            let int = |(arg, _): &(PredicateArg, bool)| matches!(arg, PredicateArg::Int(_));
            // A bare integer is the `k` of `.counted(k)`, the `n` of `.retries(n)`, or the count of a counted quantifier.
            let takes_int = matches!(name.as_str(), "counted" | "retries" | "at_most" | "at_least" | "exactly");
            if !takes_int && args.iter().any(int) {
                emit(SyntaxError::custom(
                    span.clone(),
                    "a bare number is an argument only of `.counted(k)`, `.retries(n)`, `.at_most(n, ..)`, `.at_least(n, ..)`, and `.exactly(n, ..)`",
                ));
            }
            let branch = |(arg, _): &(PredicateArg, bool)| matches!(arg, PredicateArg::Branches(_));
            match args.iter().position(branch) {
                Some(_) if name != "along" => emit(SyntaxError::custom(
                    span.clone(),
                    "a brace `{A, B}` is an argument only of `.along(...)`",
                )),
                Some(at) if at + 1 != args.len() => emit(SyntaxError::custom(
                    span.clone(),
                    "a brace `{A, B}` ends an `.along(...)` path; put it last",
                )),
                _ => {}
            }
            let args = args.into_iter().map(|(arg, _)| arg).collect();
            ChainCall { name, args, span }
        })
}

fn predicate_call() -> impl Parser<Token, PredicateCall, Error = SyntaxError> + Clone {
    select! { Token::Ident(s) if migration_hint(&s).is_none() => s }
        .then_ignore(just(Token::LParen))
        .then(
            predicate_arg()
                .map(|arg| (arg, false))
                .or(keyword_name_arg().map(|arg| (arg, true)))
                .separated_by(just(Token::Comma))
                .allow_trailing(),
        )
        .then_ignore(just(Token::RParen))
        .validate(
            |(name, args): (String, Vec<(PredicateArg, bool)>), _, emit| {
                let takes_columns =
                    matches!(name.as_str(), "index" | "unique" | "no_overlap" | "chooses");
                refuse_keyword_names(takes_columns, &args, emit);
                (
                    name,
                    args.into_iter().map(|(arg, _)| arg).collect::<Vec<_>>(),
                )
            },
        )
        .then(chain_call().repeated())
        .map_with_span(|((name, args), chain), span| PredicateCall {
            name,
            args,
            chain,
            span,
        })
}

// ── Module declaration ────────────────────────────────────────────────────────

fn module_decl() -> impl Parser<Token, Item, Error = SyntaxError> + Clone {
    just(Token::Module)
        .ignore_then(dotted_name())
        .map_with_span(Item::Module)
}

// ── Top-level item ────────────────────────────────────────────────────────────

fn item() -> impl Parser<Token, Item, Error = SyntaxError> + Clone {
    let import = import_decl().map(Item::Import);
    let instance = instance_decl().map(Item::Instance);
    let property = property_decl().map(Item::Property);
    let predicate = predicate_call().map(Item::Predicate);
    let removed =
        select! { Token::Ident(s) if migration_hint(&s).is_some() => s }.try_map(|word, span| {
            Err::<Item, _>(SyntaxError::custom(
                span,
                migration_hint(&word).unwrap_or_default(),
            ))
        });

    // property before instance so `property` keyword is not consumed as Ident.
    choice((
        module_decl(),
        import,
        property,
        instance,
        removed,
        predicate,
    ))
}

// ── Root parser ───────────────────────────────────────────────────────────────

fn root_parser() -> impl Parser<Token, Vec<Item>, Error = SyntaxError> {
    item()
        .recover_with(skip_then_retry_until([]))
        .repeated()
        .then_ignore(end())
}

/// The items of an input whose last item is unfinished, which `root_parser` does not get past:
/// its recovery retries an item a token later, and at the end of the input no item follows.
/// Here that last item is dropped and the items before it are kept.
fn salvage_parser() -> impl Parser<Token, Vec<Item>, Error = SyntaxError> {
    item()
        .map(Some)
        .recover_with(skip_then_retry_until([]))
        .recover_with(skip_until([], |_| None))
        .repeated()
        .then_ignore(end())
        .map(|items| items.into_iter().flatten().collect())
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Lex and parse `src`. Returns the best-effort AST and any lex/parse errors. A deprecated
/// form is rewritten in the AST without an error; [`parse_with_deprecations`] also returns
/// its warning.
pub fn parse(src: &str) -> (Ast, Vec<Simple<Token>>) {
    let parsed = parse_with_deprecations(src);
    (parsed.ast, parsed.errors)
}

/// The result of [`parse_with_deprecations`].
#[derive(Debug)]
pub struct Parsed {
    pub ast: Ast,
    pub errors: Vec<Simple<Token>>,
    /// One warning per deprecated form, already rewritten to its current form in `ast`.
    pub deprecations: Vec<Deprecation>,
}

/// A deprecated form the parser rewrote: where it was written and the warning naming the
/// rewrite and the version it is removed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Deprecation {
    pub span: Span,
    pub message: String,
}

/// Lex and parse `src`, returning the warnings for deprecated forms beside the errors.
pub fn parse_with_deprecations(src: &str) -> Parsed {
    let Lexed {
        mut tokens,
        comments,
        errors: lex_errors,
    } = lex(src);
    let len = src.len();
    let cut = cut_deep_parens(&mut tokens);

    let (items, mut errors) = parse_recovery(root_parser(), len, &tokens);
    errors.extend(cut.map(too_deep).map(Simple::from));
    // An unfinished last item, as while it is typed, leaves no AST: keep the items before
    // it, with the errors above, so the file's other declarations stay visible.
    let mut items = items.unwrap_or_else(|| {
        parse_recovery(salvage_parser(), len, &tokens)
            .0
            .unwrap_or_default()
    });
    items.retain(|item| match item {
        Item::Predicate(call) => match removed_when(call, src) {
            Some(msg) => {
                errors.push(Simple::custom(call.span.clone(), msg));
                false
            }
            None => true,
        },
        _ => true,
    });

    let mut deprecations = Vec::new();
    for item in &mut items {
        let Item::Predicate(call) = item else {
            continue;
        };
        let Some(legacy) = legacy_predicate(call) else {
            continue;
        };
        let span = call.span.clone();
        *call = legacy.rewritten;
        if legacy.deprecated {
            deprecations.push(Deprecation {
                span,
                message: legacy.message,
            });
        } else {
            errors.push(Simple::custom(span, legacy.message));
        }
    }

    for span in empty_sets(&items) {
        errors.push(Simple::custom(
            span,
            "`in` / `not in` takes at least one value: write `col in (a, b)`",
        ));
    }

    for span in misplaced_offsets(&items) {
        errors.push(Simple::custom(
            span,
            "`+ k` / `- k` after a comparison is only `sets(UC, E.col == E.col + k)`: a step that leaves a column at a value plus or minus a constant, an `Int` column or a length of time. To compare with one, compare a `@derived` column",
        ));
    }

    for (span, DurationLit { count, name }) in unknown_units(&items) {
        errors.push(Simple::custom(
            span,
            format!("`{name}` is no unit of time: write `days({count})`, `hours({count})` or `minutes({count})`. A month has no fixed length, so the caller gives such a date: `chooses(UC, E.col)`"),
        ));
    }

    for span in misplaced_givens(&items) {
        errors.push(Simple::custom(
            span,
            "`given(E.col)` is only read in a comparison of `holds(Cond, ...)`, the condition of a use case that takes the value; a rule reads the column itself",
        ));
    }

    for span in misplaced_tallies(&items) {
        errors.push(Simple::custom(
            span,
            "`sum(..)` and `count(..)` are read only in a comparison of `required(..)`, of `holds(..)`, and of the `.then(..)` of an `invariant(..)`",
        ));
    }

    for span in lex_errors {
        let snippet = src.get(span.clone()).unwrap_or("");
        errors.push(Simple::custom(
            span,
            format!("unexpected character(s) `{snippet}`"),
        ));
    }

    let ast = Ast {
        items,
        comments,
        source: src.to_string(),
    };
    Parsed {
        ast,
        errors,
        deprecations,
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
