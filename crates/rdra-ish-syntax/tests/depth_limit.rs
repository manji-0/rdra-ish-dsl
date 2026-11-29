//! Claim S2 of docs/theory/syntax.md, the stack: a logical expression nests at most
//! `MAX_EXPR_DEPTH` levels, and one past it is a syntax error. A chain of `and` or `or` folds
//! into a tree as deep as the chain is long, and every later recursion over that tree (the
//! printer, `Drop`) would overflow the stack on a long enough chain. Each test runs on a thread
//! with an 8 MiB stack, the main thread's size on Linux and macOS.

use rdra_ish_syntax::parser::MAX_EXPR_DEPTH;
use rdra_ish_syntax::{format_parse_error, format_source, parse, AstTemporalFormula, Expr, Item};

const LEVEL_ERROR: &str = "levels deep";

/// Runs `f` on a thread with an 8 MiB stack.
fn on_8mib_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .expect("the parse returned");
}

/// The tree depth of `expr`: a comparison or a mark is 1.
fn depth(expr: &Expr) -> usize {
    match expr {
        Expr::Cmp(_) | Expr::Mark(_) => 1,
        Expr::Not(inner) => depth(inner) + 1,
        Expr::And(a, b) | Expr::Or(a, b) => depth(a).max(depth(b)) + 1,
    }
}

/// `property P always(<body>)` after an entity the body can name.
fn property(body: &str) -> String {
    format!("entity E \"E\" {{\n  id: Int @pk\n  x: Int\n}}\n\nproperty P\n  always({body})\n")
}

/// `n` comparisons joined by `op`: `n` levels.
fn chain(op: &str, n: usize) -> String {
    vec!["x == 1"; n].join(&format!(" {op} "))
}

/// `x == 1` inside `k` pairs of parentheses: `k + 1` levels.
fn parens(k: usize) -> String {
    format!("{}x == 1{}", "(".repeat(k), ")".repeat(k))
}

/// Parses `src`, which nests exactly `levels` deep and has no other fault, and checks the
/// outcome: within the limit it parses with no error, prints, and parses back; past it, the
/// one error is the one naming the limit, the property is kept (cut at the limit), and
/// nothing deeper than the limit is in the AST.
fn check(src: String, levels: usize) {
    on_8mib_stack(move || {
        let (ast, errors) = parse(&src);
        let messages: Vec<String> = errors.iter().map(format_parse_error).collect();
        let Some(Item::Property(prop)) = ast.items.last() else {
            panic!("{levels} levels: no property: {messages:?}");
        };
        let AstTemporalFormula::Always(expr) = &prop.formula else {
            panic!("{levels} levels: not `always`");
        };
        assert!(depth(expr) <= levels.min(MAX_EXPR_DEPTH), "{levels} levels");
        if levels <= MAX_EXPR_DEPTH {
            assert!(messages.is_empty(), "{levels} levels: {messages:?}");
            let printed = format_source(&src).expect("it parsed");
            assert!(
                parse(&printed).1.is_empty(),
                "{levels} levels: the print fails"
            );
        } else {
            assert!(
                messages.len() == 1 && messages[0].contains(LEVEL_ERROR),
                "{levels} levels: {messages:?}"
            );
            assert!(
                messages[0].contains(&MAX_EXPR_DEPTH.to_string()),
                "{messages:?}"
            );
            assert!(errors[0].span().start < errors[0].span().end);
            assert!(format_source(&src).is_err());
        }
        drop(ast);
    });
}

#[test]
fn an_and_chain_at_the_limit_parses_and_one_past_it_is_an_error() {
    check(property(&chain("and", MAX_EXPR_DEPTH)), MAX_EXPR_DEPTH);
    check(
        property(&chain("and", MAX_EXPR_DEPTH + 1)),
        MAX_EXPR_DEPTH + 1,
    );
    check(
        property(&chain("/\\", MAX_EXPR_DEPTH + 1)),
        MAX_EXPR_DEPTH + 1,
    );
}

#[test]
fn an_or_chain_at_the_limit_parses_and_one_past_it_is_an_error() {
    check(property(&chain("or", MAX_EXPR_DEPTH)), MAX_EXPR_DEPTH);
    check(
        property(&chain("or", MAX_EXPR_DEPTH + 1)),
        MAX_EXPR_DEPTH + 1,
    );
    check(
        property(&chain("\\/", MAX_EXPR_DEPTH + 1)),
        MAX_EXPR_DEPTH + 1,
    );
}

#[test]
fn parentheses_at_the_limit_parse_and_one_pair_past_it_is_an_error() {
    check(property(&parens(MAX_EXPR_DEPTH)), MAX_EXPR_DEPTH);
    check(property(&parens(MAX_EXPR_DEPTH + 1)), MAX_EXPR_DEPTH + 1);
    // `not (` is one level of each count: the tree depth reaches the limit first.
    let nots = |k: usize| format!("{}x == 1{}", "not (".repeat(k), ")".repeat(k));
    check(property(&nots(MAX_EXPR_DEPTH - 1)), MAX_EXPR_DEPTH);
    check(property(&nots(MAX_EXPR_DEPTH)), MAX_EXPR_DEPTH + 1);
}

/// An `and` chain inside parentheses inside an `or` chain: the depths add up.
#[test]
fn depth_adds_up_across_parentheses_and_both_operators() {
    let inner = chain("and", MAX_EXPR_DEPTH / 2);
    // `(<inner>)` is `MAX/2` deep, and each further operand of the `or` adds one.
    let body = |extra: usize| {
        let mut parts = vec![format!("({inner})")];
        parts.extend(std::iter::repeat_n("x == 1".to_string(), extra));
        parts.join(" or ")
    };
    check(property(&body(MAX_EXPR_DEPTH / 2)), MAX_EXPR_DEPTH);
    check(property(&body(MAX_EXPR_DEPTH / 2 + 1)), MAX_EXPR_DEPTH + 1);
}

/// The parser reads parentheses by recursion, and the expression's limit is checked on the way
/// out. Parentheses nested past twice the limit are cut off before parsing, so that recursion,
/// and the stack and memory it takes, stays bounded however deep the input nests; the
/// declaration after the cut is lost, and the error names the nesting.
#[test]
fn a_million_parentheses_are_an_error_not_a_stack_overflow() {
    on_8mib_stack(|| {
        let src = format!("{}usecase U \"U\"\n", property(&parens(1_000_000)));
        let (ast, errors) = parse(&src);
        // The cut is at the `(` nested `2 * MAX_EXPR_DEPTH + 1` deep, counting the one of
        // `always(`: the error names the nesting there.
        let cut = src.find("always(").unwrap() + "always(".len() + 2 * MAX_EXPR_DEPTH - 1;
        assert!(
            errors
                .iter()
                .any(|e| e.span() == (cut..cut + 1) && format_parse_error(e).contains(LEVEL_ERROR)),
            "{:?}",
            errors.iter().map(|e| e.span()).collect::<Vec<_>>()
        );
        assert!(format_source(&src).is_err());
        drop(ast);
    });
}

/// A chain past the 2,500 operands at which a debug build of `check` overflowed its 8 MiB
/// stack, in a property and in a column's `@check`, is an error like any other past the limit.
#[test]
fn a_chain_of_four_thousand_is_an_error_not_a_stack_overflow() {
    const LONG: usize = 4_000;
    for op in ["and", "or"] {
        check(property(&chain(op, LONG)), LONG);
    }
    on_8mib_stack(|| {
        let src = format!(
            "entity E \"E\" {{\n  id: Int @pk\n  x: Int @check({})\n}}\nusecase U \"U\"\n",
            chain("and", LONG)
        );
        let (ast, errors) = parse(&src);
        let messages: Vec<String> = errors.iter().map(format_parse_error).collect();
        assert!(
            messages.len() == 1 && messages[0].contains(LEVEL_ERROR),
            "{messages:?}"
        );
        // The parse goes on past the error: the declaration after it is read.
        assert_eq!(ast.items.len(), 2);
        assert!(format_source(&src).is_err());
        drop(ast);
    });
}

/// No model the repository ships comes near the limit: the deepest expression of every sample,
/// skill and engine-corpus file is far below it, in tree depth and in parentheses (counted over
/// the whole file, an upper bound for each expression in it).
#[test]
fn every_shipped_model_is_far_below_the_limit() {
    use rdra_ish_syntax::{parser::lex, token::Token};
    use rdra_ish_syntax::{Annotation, ColumnExpr, PredicateArg};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stack = vec![
        root.join("samples"),
        root.join("skills"),
        root.join("crates/rdra-ish-cli/tests/engine_corpus"),
    ];
    let (mut files, mut deepest, mut parens) = (0, (0, String::new()), (0, String::new()));
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rdra") {
                continue;
            }
            files += 1;
            let src = std::fs::read_to_string(&path).unwrap();
            let name = path.strip_prefix(&root).unwrap().display().to_string();
            let mut open: usize = 0;
            for (token, _) in lex(&src).tokens {
                match token {
                    Token::LParen => open += 1,
                    Token::RParen => open = open.saturating_sub(1),
                    _ => {}
                }
                if open > parens.0 {
                    parens = (open, name.clone());
                }
            }
            let (ast, _) = parse(&src);
            let mut exprs: Vec<&Expr> = Vec::new();
            for item in &ast.items {
                match item {
                    Item::Property(prop) => exprs.extend(prop.formula.exprs()),
                    Item::Predicate(call) => {
                        let chained = call.chain.iter().flat_map(|c| c.args.iter());
                        for arg in call.args.iter().chain(chained) {
                            if let PredicateArg::Expr(e) = arg {
                                exprs.push(e);
                            }
                        }
                    }
                    Item::Instance(inst) => {
                        for ann in inst.columns.iter().flat_map(|c| c.annotations.iter()) {
                            if let Annotation::Check(ColumnExpr::Logical(e))
                            | Annotation::Derived(ColumnExpr::Logical(e)) = ann
                            {
                                exprs.push(e);
                            }
                        }
                    }
                    _ => {}
                }
            }
            for e in exprs {
                if depth(e) > deepest.0 {
                    deepest = (depth(e), name.clone());
                }
            }
        }
    }
    assert!(files > 100, "found only {files} files");
    eprintln!(
        "deepest expression: {} levels in {}; most parentheses: {} in {}",
        deepest.0, deepest.1, parens.0, parens.1
    );
    assert!(deepest.0 <= MAX_EXPR_DEPTH / 8, "{deepest:?}");
    assert!(parens.0 <= MAX_EXPR_DEPTH / 8, "{parens:?}");
}

/// Every production that holds a logical expression reports a chain past the limit, reads on
/// past it, and keeps nothing deeper than the limit: each side of `leads_to` and `precedes`,
/// the other formulas, the `.when` of `unchanged`, `@check` and `@derived`. A `not` past the
/// limit is reported too.
#[test]
fn every_production_with_an_expression_reports_one_past_the_limit() {
    use rdra_ish_syntax::{Annotation, ColumnExpr};
    let deep = chain("and", MAX_EXPR_DEPTH + 1);
    let not_deep = format!(
        "{}x == 1{}",
        "not (".repeat(MAX_EXPR_DEPTH),
        ")".repeat(MAX_EXPR_DEPTH)
    );
    let entity = "entity E \"E\" {\n  id: Int @pk\n  x: Int\n}\n";
    let mut cases: Vec<(String, String)> = [
        ("leads_to, first", format!("leads_to({deep}, x == 1)")),
        ("leads_to, second", format!("leads_to(x == 1, {deep})")),
        ("precedes, first", format!("precedes({deep}, x == 1)")),
        ("precedes, second", format!("precedes(x == 1, {deep})")),
        ("eventually", format!("eventually({deep})")),
        ("can_reach", format!("can_reach({deep})")),
        ("stable", format!("stable({deep})")),
        ("unchanged.when", format!("unchanged(x).when({deep})")),
        ("always not", format!("always({not_deep})")),
    ]
    .into_iter()
    .map(|(name, formula)| {
        let src = format!("{entity}property P\n  {formula}\nusecase U \"U\"\n");
        (name.to_string(), src)
    })
    .collect();
    for ann in ["@check", "@derived"] {
        for (kind, body) in [("chain", &deep), ("not", &not_deep)] {
            let src = format!(
                "entity E \"E\" {{\n  id: Int @pk\n  x: Int\n  y: Bool {ann}({body})\n}}\n\
                 usecase U \"U\"\nusecase V \"V\"\n"
            );
            cases.push((format!("{ann} {kind}"), src));
        }
    }
    for (name, src) in cases {
        on_8mib_stack(move || {
            let (ast, errors) = parse(&src);
            let messages: Vec<String> = errors.iter().map(format_parse_error).collect();
            assert!(
                messages.iter().any(|m| m.contains(LEVEL_ERROR)),
                "{name}: {messages:?}"
            );
            assert_eq!(
                ast.items.len(),
                3,
                "{name}: the parse stopped: {messages:?}"
            );
            for item in &ast.items {
                let exprs: Vec<&Expr> = match item {
                    Item::Property(prop) => prop.formula.exprs(),
                    Item::Instance(inst) => inst
                        .columns
                        .iter()
                        .flat_map(|c| c.annotations.iter())
                        .filter_map(|a| match a {
                            Annotation::Check(ColumnExpr::Logical(e))
                            | Annotation::Derived(ColumnExpr::Logical(e)) => Some(e),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                for e in exprs {
                    assert!(depth(e) <= MAX_EXPR_DEPTH, "{name}");
                }
            }
        });
    }
}
