use super::*;
use rdra_ish_syntax::parse_with_deprecations;

fn q(name: &str) -> QRef {
    QRef {
        kind_qualifier: None,
        parts: vec![name.to_string()],
        span: 0..0,
    }
}

/// `in_run(usecase)` of `entity`, as the parser reads it only in a rule's argument.
fn in_run(entity: &str, usecase: &str) -> Expr {
    Expr::Mark(MarkCall {
        entity: q(entity),
        mark: MarkKind::InRun {
            usecase: q(usecase),
            step: None,
        },
        span: 0..0,
    })
}

/// The items of the app model (source 1) and of an overlay of it (source 0) that implements
/// `Open` by `Go`, each written as `source`, with `app_property` and `overlay_property` added
/// to them as properties whose formula says `always(<expr>)`.
fn elaborated(
    app_property: Option<Expr>,
    overlay_property: Option<Expr>,
) -> (Elaborated, Vec<Diagnostic>) {
    let app = "entity Door \"Door\" { st: Enum(a, b) @default(a) }\nusecase Open \"Open\"\n";
    let overlay = "usecase Go \"Go\"\noverlays(\"app.rdra\").implements(Open).by(Go).commit(Go)\n";
    let property = |id: &str, expr: Expr| {
        Item::Property(PropertyDecl {
            id: id.to_string(),
            label: None,
            formula: AstTemporalFormula::Always(expr),
            chain: Vec::new(),
            span: 0..0,
        })
    };
    let mut items: Vec<(SourceId, Item)> = Vec::new();
    for (source, text, extra) in [(1, app, app_property), (0, overlay, overlay_property)] {
        let ast = parse_with_deprecations(text).ast;
        items.extend(ast.items.into_iter().map(|item| (source, item)));
        if let Some(expr) = extra {
            items.push((source, property("P", expr)));
        }
    }
    let upper: BTreeSet<SourceId> = [1].into();
    let mut diags = Vec::new();
    let out = elaborate(items, &upper, &ImportScopes::default(), &mut diags);
    (out, diags)
}

fn has_property(out: &Elaborated) -> bool {
    out.items
        .iter()
        .any(|(_, item)| matches!(item, Item::Property(_)))
}

/// A mark of an implemented use case in a property of the app model is reported at the
/// overlay's `.implements(Open)`, as in a rule's argument, and the property goes with it: an
/// overlay does not implement a split use case, and `in_run(Open)` is not `in_run(Go)`.
#[test]
fn a_mark_in_an_app_property_is_unsupported() {
    let (out, diags) = elaborated(Some(in_run("Door", "Open")), None);
    let [d] = diags.as_slice() else {
        panic!("{diags:?}");
    };
    let RdraError::OverlayUnsupported { detail } = &d.error else {
        panic!("{d:?}");
    };
    assert!(
        detail.contains("`in_run(Open)` of the upper model"),
        "{detail}"
    );
    let at = d.location.as_ref().expect("located");
    assert_eq!(at.source_id, 0, "the overlay's block");
    assert!(!has_property(&out));
}

/// A mark of an implemented use case in the overlay's own property is `OverlayHidden`, as in
/// its other uses of the name.
#[test]
fn a_mark_in_an_overlay_property_is_hidden() {
    let (out, diags) = elaborated(None, Some(in_run("Door", "Open")));
    let [d] = diags.as_slice() else {
        panic!("{diags:?}");
    };
    assert!(
        matches!(&d.error, RdraError::OverlayHidden { name, commit } if name == "Open" && commit == "Go"),
        "{d:?}"
    );
    assert!(!has_property(&out));
}

/// A mark of a use case that is not implemented is left as it is.
#[test]
fn a_mark_of_another_use_case_is_kept() {
    let (out, diags) = elaborated(Some(in_run("Door", "Other")), Some(in_run("Door", "Go")));
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(
        out.items
            .iter()
            .filter(|(_, item)| matches!(item, Item::Property(_)))
            .count(),
        2
    );
}
