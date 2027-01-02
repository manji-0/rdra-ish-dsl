//! Reference lookup at a cursor position.

use rdra_ish_core::{DeclSite, LookupResult, SemanticModel, SourceId};

/// The symbol kind of a `relate` key's role: declared by `relate(..).role(x)`, referred to
/// by the `.role(x)` that picks the key of a join.
pub const ROLE_KIND: &str = "role";
use rdra_ish_syntax::ast::{
    Ast, AstTemporalFormula, ChainCall, Expr, InstanceDecl, Item, Kind, Operand, PredicateArg,
    QRef, Span,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolTarget {
    pub kind: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReferenceAt<'a> {
    /// A reference, and the kind its position alone fixes (the entity of `Entity.column`, the
    /// use case of `.in_run(..)`), if any.
    Symbol(&'a QRef, Option<&'static str>),
    Declaration {
        kind: &'static str,
        id: &'a str,
    },
}

pub fn reference_at_offset(ast: &Ast, offset: usize) -> Option<ReferenceAt<'_>> {
    let mut best: Option<(usize, ReferenceAt<'_>)> = None;

    for item in &ast.items {
        if let Item::Instance(inst) = item {
            consider(
                &mut best,
                offset,
                instance_id_span(inst, &ast.source),
                ReferenceAt::Declaration {
                    kind: inst.kind.name(),
                    id: &inst.id,
                },
            );
        }
    }
    for (qref, fixed) in typed_references(ast) {
        consider(
            &mut best,
            offset,
            qref.span.clone(),
            ReferenceAt::Symbol(qref, fixed),
        );
    }

    best.map(|(_, reference)| reference)
}

/// The kind of the declaration `qref`, written in file `source`, names, as the analysis read
/// it: the kind it is qualified with, the kind its position fixes (`fixed`), the kind the
/// analysis resolved it to there (a bare name that several kinds share resolves by the slot
/// it is written in, #689), or else the kind of the one declaration of that id.
pub fn reference_kind(
    model: &SemanticModel,
    source: SourceId,
    qref: &QRef,
    fixed: Option<&'static str>,
) -> Option<&'static str> {
    if let Some(kind) = qref.kind_qualifier {
        return Some(kind.name());
    }
    if fixed.is_some() {
        return fixed;
    }
    if let Some(kind) = model.resolved_refs.kind(source, &qref.span) {
        return Some(kind);
    }
    match model.symbols.lookup(qref.parts.last()?) {
        LookupResult::Found(node) => Some(node.kind_tag()),
        _ => None,
    }
}

pub fn resolve_decl_site(
    model: &SemanticModel,
    source: SourceId,
    reference: ReferenceAt<'_>,
) -> Option<DeclSite> {
    match reference {
        ReferenceAt::Declaration { kind, id } => {
            model.decl_sites.get(Kind::from_name(kind)?, id).cloned()
        }
        ReferenceAt::Symbol(qref, fixed) => {
            let id = qref.parts.last()?;
            let Some(kind) = reference_kind(model, source, qref, fixed) else {
                return role_site(model, qref);
            };
            // A state has no declaration of its own.
            model.decl_sites.get(Kind::from_name(kind)?, id).cloned()
        }
    }
}

/// The `relate` that declares the role `qref` names, when it names one and no symbol.
fn role_site(model: &SemanticModel, qref: &QRef) -> Option<DeclSite> {
    let id = role_name(model, qref)?;
    let (_, fk) = model
        .foreign_keys()
        .find(|(_, fk)| fk.role.as_deref() == Some(id))?;
    let site = fk.site.as_ref()?;
    Some(DeclSite {
        source_id: site.source_id,
        span: site.span.clone(),
    })
}

/// The role an unqualified one-part `qref` names: the `.role(x)` of some `relate`.
fn role_name<'a>(model: &SemanticModel, qref: &'a QRef) -> Option<&'a str> {
    let [id] = qref.parts.as_slice() else {
        return None;
    };
    (qref.kind_qualifier.is_none()
        && model
            .foreign_keys()
            .any(|(_, fk)| fk.role.as_deref() == Some(id.as_str())))
    .then_some(id.as_str())
}

pub fn symbol_target(
    model: &SemanticModel,
    source: SourceId,
    reference: ReferenceAt<'_>,
) -> Option<SymbolTarget> {
    match reference {
        ReferenceAt::Declaration { kind, id } => Some(SymbolTarget {
            kind: kind.to_string(),
            id: id.to_string(),
        }),
        ReferenceAt::Symbol(qref, fixed) => {
            let id = qref.parts.last()?.clone();
            let Some(kind) = reference_kind(model, source, qref, fixed) else {
                return role_name(model, qref).map(|id| SymbolTarget {
                    kind: ROLE_KIND.to_string(),
                    id: id.to_string(),
                });
            };
            Some(SymbolTarget {
                kind: kind.to_string(),
                id,
            })
        }
    }
}

pub fn find_symbol_references(
    model: &SemanticModel,
    source: SourceId,
    ast: &Ast,
    target: &SymbolTarget,
) -> Vec<Span> {
    references_to(model, source, ast, target)
        .into_iter()
        .map(|qref| qref.span.clone())
        .collect()
}

/// The references in `ast`, file `source` of `model`, to `target`: those the analysis read as
/// it (`reference_kind`), and those of its id it resolved to nothing, as in a file being
/// typed. A role is referred to only where a role is written, in `relate(..).role(x)` and in
/// a `.role(x)` that picks a key, so a value or a medium spelled the same is not one of them.
pub fn references_to<'a>(
    model: &SemanticModel,
    source: SourceId,
    ast: &'a Ast,
    target: &SymbolTarget,
) -> Vec<&'a QRef> {
    if target.kind != ROLE_KIND {
        return typed_references(ast)
            .into_iter()
            .filter(|(qref, fixed)| {
                qref_matches_target(qref, target)
                    && reference_kind(model, source, qref, *fixed)
                        .is_none_or(|kind| kind == target.kind)
            })
            .map(|(qref, _)| qref)
            .collect();
    }
    let mut refs = Vec::new();
    for item in &ast.items {
        let Item::Predicate(pred) = item else {
            continue;
        };
        if pred.name == "belongs" {
            continue;
        }
        for call in pred.chain.iter().filter(|call| call.name == "role") {
            for arg in &call.args {
                if let PredicateArg::Ref(qref) = arg {
                    if qref.kind_qualifier.is_none() && qref.parts == [target.id.as_str()] {
                        refs.push(qref);
                    }
                }
            }
        }
    }
    refs
}

/// Every symbol reference written in `ast`: the arguments of each predicate and of each
/// of its chain methods, a property's formula and the arguments of its chain methods,
/// and the entity part of each `Entity.column` among them. Every LSP feature that looks
/// up, lists or renames a reference reads this one list, so a chain method added later
/// is covered without touching the features.
pub fn ast_references(ast: &Ast) -> Vec<&QRef> {
    typed_references(ast)
        .into_iter()
        .map(|(qref, _)| qref)
        .collect()
}

/// `ast_references`, each with the kind its position alone fixes: an entity for the entity
/// of `Entity.column` and of a mark, a use case for `.in_run(..)`'s, an event for
/// `.raised(..)`'s; `None` for an argument, whose kind the analysis resolves by its slot.
pub fn typed_references(ast: &Ast) -> Vec<(&QRef, Option<&'static str>)> {
    let mut refs = Vec::new();
    for item in &ast.items {
        match item {
            // The second name of `refines(..).maps(low, high)` is one of the refined model,
            // which this workspace does not declare.
            Item::Predicate(pred) if pred.name == "refines" => {
                for call in &pred.chain {
                    let names = if call.name == "maps" {
                        1
                    } else {
                        call.args.len()
                    };
                    for arg in call.args.iter().take(names) {
                        collect_arg_references(arg, &mut refs);
                    }
                }
            }
            Item::Predicate(pred) => {
                for arg in &pred.args {
                    collect_arg_references(arg, &mut refs);
                }
                collect_chain_references(&pred.chain, &mut refs);
            }
            Item::Property(prop) => {
                for expr in prop.formula.exprs() {
                    collect_expr_references(expr, &mut refs);
                }
                if let AstTemporalFormula::Unchanged { columns, .. } = &prop.formula {
                    for operand in columns {
                        if let Operand::QualifiedColumn(col) = operand {
                            refs.push((&col.entity, Some(ENTITY)));
                        }
                    }
                }
                collect_chain_references(&prop.chain, &mut refs);
            }
            // `@per(Parent)` names the parent entity.
            Item::Instance(inst) => refs.extend(inst.per.iter().map(|q| (q, Some(ENTITY)))),
            Item::Import(_) | Item::Module(_, _) => {}
        }
    }
    refs
}

/// The kind name of an entity, which the entity part of `Entity.column` always names.
const ENTITY: &str = "entity";

type Typed<'a> = Vec<(&'a QRef, Option<&'static str>)>;

fn collect_chain_references<'a>(chain: &'a [ChainCall], refs: &mut Typed<'a>) {
    for call in chain {
        for arg in &call.args {
            collect_arg_references(arg, refs);
        }
    }
}

fn collect_arg_references<'a>(arg: &'a PredicateArg, refs: &mut Typed<'a>) {
    match arg {
        PredicateArg::Ref(qref) => refs.push((qref, None)),
        PredicateArg::Branches(qrefs) => refs.extend(qrefs.iter().map(|q| (q, None))),
        PredicateArg::Expr(expr) => collect_expr_references(expr, refs),
        PredicateArg::Transition { .. }
        | PredicateArg::Card(_)
        | PredicateArg::Lit(_)
        | PredicateArg::Int(_) => {}
    }
}

fn collect_operand_references<'a>(operand: &'a Operand, refs: &mut Typed<'a>) {
    match operand {
        Operand::QualifiedColumn(col) | Operand::Given(col) => {
            refs.push((&col.entity, Some(ENTITY)));
        }
        Operand::Tally(call) => {
            refs.push((&call.entity, Some(ENTITY)));
            for operand in call.conditions.iter().flat_map(|c| [&c.lhs, &c.rhs]) {
                collect_operand_references(operand, refs);
            }
        }
        _ => {}
    }
}

fn collect_expr_references<'a>(expr: &'a Expr, refs: &mut Typed<'a>) {
    match expr {
        Expr::Cmp(cmp) => {
            let amount = cmp.offset.as_ref().map(|o| &o.amount);
            for operand in [&cmp.lhs, &cmp.rhs].into_iter().chain(amount) {
                collect_operand_references(operand, refs);
            }
        }
        Expr::Mark(mark) => {
            refs.push((&mark.entity, Some(ENTITY)));
            refs.push(match &mark.mark {
                rdra_ish_syntax::ast::MarkKind::InRun { usecase, .. } => (usecase, Some("usecase")),
                rdra_ish_syntax::ast::MarkKind::Raised { event } => (event, Some("event")),
            });
        }
        Expr::Not(inner) => collect_expr_references(inner, refs),
        Expr::And(a, b) | Expr::Or(a, b) => {
            collect_expr_references(a, refs);
            collect_expr_references(b, refs);
        }
    }
}

pub fn qref_matches_target(qref: &QRef, target: &SymbolTarget) -> bool {
    let Some(id) = qref.parts.last() else {
        return false;
    };
    if id != &target.id {
        return false;
    }
    match &qref.kind_qualifier {
        Some(kind) => kind.name() == target.kind,
        None => true,
    }
}

pub fn instance_id_span(inst: &InstanceDecl, source: &str) -> Span {
    let slice = source.get(inst.span.clone()).unwrap_or_default();
    if let Some(rel) = slice.find(&inst.id) {
        let start = inst.span.start + rel;
        start..start + inst.id.len()
    } else {
        inst.span.clone()
    }
}

pub fn id_span_in_qref(qref: &QRef, source: &str, target: &SymbolTarget) -> Option<Span> {
    if !qref_matches_target(qref, target) {
        return None;
    }
    let id = qref.parts.last()?;
    let slice = source.get(qref.span.clone())?;
    let rel = slice.rfind(id)?;
    let start = qref.span.start + rel;
    Some(start..start + id.len())
}

fn consider<'a>(
    best: &mut Option<(usize, ReferenceAt<'a>)>,
    offset: usize,
    span: Span,
    reference: ReferenceAt<'a>,
) {
    if !span.contains(&offset) {
        return;
    }
    let size = span.end.saturating_sub(span.start);
    match best {
        Some((best_size, _)) if *best_size <= size => {}
        _ => *best = Some((size, reference)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rdra_ish_syntax::parse;

    /// The references to `target` in `ast`, read against the model `ast` builds.
    fn refs_of(ast: &Ast, target: &SymbolTarget) -> Vec<Span> {
        let (model, _) = rdra_ish_core::build_model(ast);
        find_symbol_references(&model, 0, ast, target)
    }

    #[test]
    fn the_entity_of_a_given_value_is_a_reference() {
        let src = r#"entity Lot "l" { id: Int @pk  price: Int }
usecase Raise "r"
chooses(Raise, Lot.price)
condition Up "u"
holds(Up, given(Lot.price) > Lot.price)
applies_to(Up, Raise)
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:?}");
        let target = SymbolTarget {
            kind: "entity".to_string(),
            id: "Lot".to_string(),
        };
        let refs = refs_of(&ast, &target);
        assert!(refs.iter().all(|r| &src[r.clone()] == "Lot"), "{refs:?}");
        assert_eq!(refs.len(), 2, "{refs:?}");
    }

    /// An actor and an entity of one name (#689): each reference is the one the analysis
    /// resolved it to, by the slot it is written in.
    #[test]
    fn an_actor_and_an_entity_of_one_name_are_told_apart() {
        let src = r#"actor Member "m"
entity Member "m" {
  id: Int @pk
  status: Enum(a, b)
}
usecase Go "go"
performs(Member, Go)
updates(Go, Member)
forbidden(Member, Member.status == b)
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty());
        let (model, diags) = rdra_ish_core::build_model(&ast);
        assert!(diags.iter().all(|d| d.is_warning), "{diags:?}");
        let target = |kind: &str| SymbolTarget {
            kind: kind.to_string(),
            id: "Member".to_string(),
        };
        let performs = src.find("performs(Member").unwrap() + "performs(".len();
        let updates = src.find("Go, Member)").unwrap() + "Go, ".len();
        let rule = src.find("forbidden(Member").unwrap() + "forbidden(".len();
        let column = src.find("Member.status").unwrap();
        assert_eq!(
            refs_of(&ast, &target("actor")),
            vec![performs..performs + 6]
        );
        assert_eq!(
            refs_of(&ast, &target("entity")),
            vec![updates..updates + 6, rule..rule + 6, column..column + 6]
        );
        let at = [
            (performs, "actor"),
            (updates, "entity"),
            (rule, "entity"),
            (column, "entity"),
        ];
        for (at, kind) in at {
            let reference = reference_at_offset(&ast, at + 1).expect("a reference");
            assert_eq!(symbol_target(&model, 0, reference), Some(target(kind)));
        }
    }

    #[test]
    fn finds_qref_in_predicate() {
        let src = r#"usecase Book "Book"
actor Staff "Staff"
performs(Staff, Book)
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty());
        let offset = src.find(", Book)").unwrap() + 2;
        let reference = reference_at_offset(&ast, offset).expect("reference");
        assert!(matches!(reference, ReferenceAt::Symbol(q, _) if q.parts == ["Book"]));
    }

    #[test]
    fn finds_declaration_id() {
        let src = r#"usecase BookAppointment "Book"
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty());
        let offset = src.find("BookAppointment").unwrap();
        let reference = reference_at_offset(&ast, offset).expect("reference");
        assert!(matches!(
            reference,
            ReferenceAt::Declaration {
                kind: "usecase",
                id: "BookAppointment"
            }
        ));
    }

    #[test]
    fn finds_all_symbol_references() {
        let src = r#"usecase Book "Book"
actor Staff "Staff"
usecase Cancel "Cancel"
performs(Staff, Book)
invokes(Cancel, BookingApi)
api BookingApi "API"
invokes(Book, BookingApi)
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty());
        let target = SymbolTarget {
            kind: "usecase".to_string(),
            id: "Book".to_string(),
        };
        let spans = refs_of(&ast, &target);
        assert_eq!(spans.len(), 2);
    }

    /// A lemma's marks name an entity and a use case or event, which go to definition and
    /// rename with the rest.
    #[test]
    fn finds_references_in_a_lemma_mark() {
        let src = r#"usecase Open "Open"
event EvShut "Shut"
forbidden(Light, Door, Light.state == off, Door.in_run(Open, 1)).global().lemma()
invariant(Sign).when(Sign.raised(EvShut)).then(Sign.state == dark).lemma()
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:?}");
        let at = src.find("in_run(Open").unwrap() + "in_run(".len();
        let reference = reference_at_offset(&ast, at).expect("reference in in_run");
        assert!(matches!(reference, ReferenceAt::Symbol(q, _) if q.parts == ["Open"]));
        let uc = SymbolTarget {
            kind: "usecase".to_string(),
            id: "Open".to_string(),
        };
        assert_eq!(refs_of(&ast, &uc), vec![at..at + 4]);
        let event = SymbolTarget {
            kind: "event".to_string(),
            id: "EvShut".to_string(),
        };
        assert_eq!(refs_of(&ast, &event).len(), 1);
        let door = SymbolTarget {
            kind: "entity".to_string(),
            id: "Door".to_string(),
        };
        assert_eq!(refs_of(&ast, &door).len(), 2);
    }

    #[test]
    fn finds_references_in_property_formula_and_fair_chain() {
        let src = r#"usecase Pay "Pay"
entity Order "o" {
  id: Int @pk
  status: String
}
property P leads_to(Order.status == open, Order.status == paid).fair(Pay)
"#;
        let (ast, errs) = parse(src);
        assert!(errs.is_empty(), "{errs:?}");

        let fair_at = src.find("fair(Pay)").unwrap() + "fair(".len();
        let reference = reference_at_offset(&ast, fair_at).expect("reference in .fair");
        assert!(matches!(reference, ReferenceAt::Symbol(q, _) if q.parts == ["Pay"]));

        let uc = SymbolTarget {
            kind: "usecase".to_string(),
            id: "Pay".to_string(),
        };
        assert_eq!(refs_of(&ast, &uc), vec![fair_at..fair_at + 3]);
        let entity = SymbolTarget {
            kind: "entity".to_string(),
            id: "Order".to_string(),
        };
        assert_eq!(refs_of(&ast, &entity).len(), 2);
    }
}
