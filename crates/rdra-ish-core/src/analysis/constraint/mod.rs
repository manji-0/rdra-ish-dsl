//! Entity and cross-entity constraint predicate helpers.

mod cross;
mod entity_conditions;
mod entity_scope;
mod guards;
mod quantifier;
mod rules;
mod tally;
mod temporal;

use crate::analysis_diag::*;
use crate::diagnostics::*;
use crate::location::DiagCtxt;
use crate::model::{PeerCmp, PeerColumn};
use rdra_ish_syntax::ast::*;

pub(crate) use self::cross::{
    add_condition_entities_to_scope, along_scope, cross_scope_semantics_from_chain,
    resolve_cross_condition,
};
#[cfg(test)]
pub(crate) use self::entity_conditions::push_unique_entity;
pub(crate) use self::entity_conditions::{
    collect_entity_conditions, context_value_from_arg, resolve_entity_equals_from_comparison,
};
pub(crate) use self::entity_scope::{find_entity_column, resolve_entity_qref};
pub(crate) use self::guards::{
    forbidden_when_conditions, mark_lemma, push_rule_guards, resolve_rule_guards, rule_label,
    when_condition_ref,
};
pub(crate) use self::quantifier::{check_quantifier_rules, resolve_related_quantifier};
pub(crate) use self::rules::{
    global_arguments, global_chain, process_forbidden, process_invariant,
};
pub(crate) use self::tally::{check_tallies, resolve_tally, split_tallies, tally_comparison};
pub(crate) use self::temporal::process_after_predicate;

/// `Lit(s)` または kind修飾なし1セグメントの `Ref` から文字列を取り出す。
/// `whenstatus == delivered` の裸ident引数と `sets(...)` の引用符付きリテラル
/// 引数の両方を許容するための統一抽出。
pub(crate) fn arg_as_str(arg: &PredicateArg) -> Option<String> {
    match arg {
        PredicateArg::Lit(s) => Some(s.clone()),
        PredicateArg::Ref(qref) if qref.kind_qualifier.is_none() && qref.parts.len() == 1 => {
            Some(qref.parts[0].clone())
        }
        _ => None,
    }
}

/// The chain call a `.role(role)` at `at` selects the key of: the nearest `.along`, `.has` or
/// `.none` before it, or `None` when it follows none, where it selects the key of the
/// statement itself (a `holds` body, a copy).
fn by_owner(chain: &[ChainCall], at: usize) -> Option<usize> {
    chain[..at].iter().rposition(|cc| {
        cc.name == "along" || crate::model::QuantifierKind::METHODS.contains(&cc.name.as_str())
    })
}

/// The roles the `.role(..)` calls that select the key of `owner` name (see [`by_owner`]).
pub(crate) fn selectors(chain: &[ChainCall], owner: Option<usize>) -> Vec<String> {
    chain
        .iter()
        .enumerate()
        .filter(|(at, cc)| cc.name == "role" && by_owner(chain, *at) == owner)
        .flat_map(|(_, cc)| cc.args.iter().filter_map(arg_as_str))
        .collect()
}

/// The columns the `.same(col, ..)`, `.below(col)` and `.above(col)` calls directly after the
/// `.has`/`.none`/counting call at `at` of a `holds` body name (`.role(..)` may stand between).
/// One after nothing that counts, with no column, or with an argument that is not a plain name
/// is `SameColumns`, and so is a `.below` or `.above` with several.
pub(crate) fn peer_columns(
    chain: &[ChainCall],
    at: usize,
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) -> Vec<PeerColumn> {
    let mut columns = Vec::new();
    for (i, cc) in chain.iter().enumerate() {
        let Some(cmp) = PeerCmp::of(&cc.name).filter(|_| by_owner(chain, i) == Some(at)) else {
            continue;
        };
        let names: Vec<String> = cc.args.iter().filter_map(arg_as_str).collect();
        let plain = !names.is_empty() && names.len() == cc.args.len();
        let reason = match cmp {
            PeerCmp::Same if !plain => "it takes the names of columns",
            PeerCmp::Below | PeerCmp::Above if !plain || names.len() > 1 => {
                "it takes the name of one column"
            }
            _ => {
                columns.extend(names.into_iter().map(|column| PeerColumn { cmp, column }));
                continue;
            }
        };
        push_peer_error(ctx, diags, cc, reason.to_string());
    }
    columns
}

/// `SameColumns` for each `.same(..)`, `.below(..)` and `.above(..)` that follows no `.has`,
/// `.none` or counting call.
pub(crate) fn report_leading_peers(
    chain: &[ChainCall],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    let peers = |cc: &ChainCall| PeerCmp::of(&cc.name).is_some();
    for (at, cc) in chain.iter().enumerate().filter(|(_, cc)| peers(cc)) {
        let counts = by_owner(chain, at).is_some_and(|i| chain[i].name != "along");
        if !counts {
            let reason = "it follows no `.none(...)`, `.has(...)` or count".to_string();
            push_peer_error(ctx, diags, cc, reason);
        }
    }
}

fn push_peer_error(ctx: DiagCtxt, diags: &mut Vec<Diagnostic>, cc: &ChainCall, reason: String) {
    let method = cc.name.clone();
    let err = RdraError::SameColumns { method, reason };
    push_error(ctx, diags, cc.span.clone(), err);
}

/// `RoleArguments` for each `.role(..)` of `chain` that picks a key (on any statement but a
/// `relate`) with no argument or one that is not a name: [`selectors`] reads names alone, so
/// a name inside an expression would otherwise go unresolved.
pub(crate) fn role_arguments(
    pred: &str,
    chain: &[ChainCall],
    ctx: DiagCtxt,
    diags: &mut Vec<Diagnostic>,
) {
    for cc in chain.iter().filter(|cc| cc.name == "role") {
        if cc.args.is_empty() || !cc.args.iter().all(|a| arg_as_str(a).is_some()) {
            let err = RdraError::RoleArguments {
                pred: pred.to_string(),
            };
            push_error(ctx, diags, cc.span.clone(), err);
        }
    }
}

/// The `.role(..)` calls that follow no `.along`, `.has` or `.none`, on a statement that has
/// no key of its own to select.
pub(crate) fn report_leading_by(chain: &[ChainCall], ctx: DiagCtxt, diags: &mut Vec<Diagnostic>) {
    for (at, cc) in chain.iter().enumerate() {
        if cc.name == "role" && by_owner(chain, at).is_none() {
            push_error(ctx, diags, cc.span.clone(), RdraError::RoleWithoutJoin);
        }
    }
}
