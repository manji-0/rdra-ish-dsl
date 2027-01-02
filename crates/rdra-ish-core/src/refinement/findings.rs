//! Lifecycle findings, attributed to the BUCs and stages they block.

use std::collections::HashMap;

use super::facts::BucFacts;
use super::stages::Rule;
use super::{FindingRef, StageId};
use crate::lifecycle::{ActionOrigin, CheckRun, ModelRef, StateDiag};
use crate::model::{EntityKey, SemanticModel};

pub(super) fn owning_stage(model: &SemanticModel, diag: &StateDiag) -> StageId {
    match diag {
        StateDiag::ConstraintViolated { site, .. }
        | StateDiag::VacuousRule { site, .. }
        | StateDiag::HeldAtBound { site, .. }
        | StateDiag::LiftFault { site, .. } => {
            rule_stage(model, &site.fact).unwrap_or(StageId::Lifecycle)
        }
        StateDiag::UnbindableScope { site, .. }
        | StateDiag::UnsupportedComparison { site, .. }
        | StateDiag::NoSuchMark { site, .. }
        | StateDiag::UnwrittenConstrainedVar { site, .. } => {
            rule_stage(model, &site.fact).unwrap_or(StageId::AdvancedRules)
        }
        StateDiag::ContradictoryDrivenComparison { .. } => StageId::AdvancedRules,
        StateDiag::TraceFault { .. } => StageId::Lifecycle,
        StateDiag::UnreachableEnumVariant { .. }
        | StateDiag::ConflictingEffects { .. }
        | StateDiag::DoubleModeledEnum { .. }
        | StateDiag::NoCreationPath
        | StateDiag::PreExistingChildOfCreatedParent { .. }
        | StateDiag::IdentityStartSlots { .. }
        | StateDiag::DomainTooLarge { .. }
        | StateDiag::StateTooWide { .. }
        | StateDiag::CountAboveBound { .. }
        | StateDiag::MinCardOfPreExistingParent { .. }
        | StateDiag::MinCardNeedsCreate { .. }
        | StateDiag::RowsCut { .. }
        | StateDiag::PatternCapReached { .. }
        | StateDiag::StateCapReached { .. }
        | StateDiag::MemoryCapReached { .. }
        | StateDiag::TimeBudgetReached { .. }
        | StateDiag::AfterAssertViolated { .. }
        | StateDiag::PropertyViolated { .. }
        | StateDiag::GoalUnreachable { .. }
        | StateDiag::NoWitness { .. }
        | StateDiag::NeverRuns { .. }
        | StateDiag::ArmNeverTaken { .. }
        | StateDiag::ValueNeverChosen { .. }
        | StateDiag::Deadlock { .. }
        | StateDiag::AssertOnInertUseCase { .. }
        | StateDiag::FairOnInertUseCase { .. }
        | StateDiag::IntLiteralOutOfBounds { .. }
        | StateDiag::UnbindableCondition { .. }
        | StateDiag::UnboundCopySource { .. }
        | StateDiag::OffsetOnCreatedRow { .. }
        | StateDiag::StartOutsideRange { .. }
        | StateDiag::RangeNotExplored { .. }
        | StateDiag::ClockTooShort { .. }
        | StateDiag::MovedDateOrderOnly { .. }
        | StateDiag::AmbiguousOwnerLink { .. }
        | StateDiag::DerivedColumnRead { .. }
        | StateDiag::UnjoinedGuardRead { .. }
        | StateDiag::UnjoinedWrite { .. }
        | StateDiag::UnsupportedMany { .. }
        | StateDiag::UnsupportedEach { .. }
        | StateDiag::UnsupportedRole { .. }
        | StateDiag::UnboundAfterRead { .. }
        | StateDiag::AmbiguousAfterRead { .. }
        | StateDiag::UnanchoredTrigger { .. }
        | StateDiag::UnjoinedTrigger { .. }
        | StateDiag::TriggerNeverRuns { .. }
        | StateDiag::UncountedTrigger { .. }
        | StateDiag::DeleteLeavesChildren { .. }
        | StateDiag::DeleteLeavesChildKeys { .. }
        | StateDiag::GuardReadsLaterStep { .. }
        | StateDiag::DrivenComparisonColumnWritten { .. }
        | StateDiag::GoalMetByDelete { .. }
        | StateDiag::DefaultOnVariationIgnored { .. } => StageId::Lifecycle,
    }
}

fn rule_stage(model: &SemanticModel, fact: &ModelRef) -> Option<StageId> {
    let rule = match *fact {
        ModelRef::Forbidden(i) => Rule::Forbidden(model.forbidden_constraints.get(i)?),
        ModelRef::Exclusive(i) => Rule::Exclusive(model.exclusive_constraints.get(i)?),
        ModelRef::EntityInvariant(i) => Rule::Invariant(model.entity_invariants.get(i)?),
        ModelRef::Required(i) => Rule::Required(model.required_constraints.get(i)?),
        ModelRef::CrossForbidden(_) | ModelRef::CrossInvariant(_) | ModelRef::Quantifier(_) => {
            return Some(StageId::AdvancedRules)
        }
        ModelRef::Transition(_)
        | ModelRef::DeclaredIndex(_)
        | ModelRef::ColumnEffect(_)
        | ModelRef::Link(_)
        | ModelRef::ColumnChoice(_)
        | ModelRef::PropositionEffect(_)
        | ModelRef::TemporalAssertion(_)
        | ModelRef::TemporalProperty(_)
        | ModelRef::Relation(_)
        | ModelRef::Column { .. }
        | ModelRef::Entity(_)
        | ModelRef::UseCase(_)
        | ModelRef::Condition(_)
        | ModelRef::Synthesized => return None,
    };
    Some(rule.tier().stage())
}

pub(super) struct Attributed {
    pub owned: HashMap<(usize, StageId), Vec<FindingRef>>,
    pub unowned: Vec<FindingRef>,
}

pub(super) fn attribute(model: &SemanticModel, facts: &[BucFacts], run: &CheckRun) -> Attributed {
    let report = run.derive(model);
    let entity_key = |id: &str| {
        model
            .entities
            .iter()
            .find(|(_, e)| e.id == id)
            .map(|(k, _)| k)
    };
    let on_views = report.views.iter().flat_map(|view| {
        let owners: Vec<EntityKey> = entity_key(&view.entity_id).into_iter().collect();
        view.diagnostics
            .iter()
            .map(move |diag| (owners.clone(), diag))
    });
    let on_system = report.diags.iter().map(|d| (d.entities.clone(), &d.diag));

    let mut attributed = Attributed {
        owned: HashMap::new(),
        unowned: Vec::new(),
    };
    let mut seen = Vec::new();
    for (owners, diag) in on_views.chain(on_system) {
        let ids: Vec<&str> = owners
            .iter()
            .map(|&key| model.entities[key].id.as_str())
            .collect();
        let finding = FindingRef {
            name: diag.name(&ids),
            severity: diag.severity(),
        };
        if seen.contains(&finding.name) {
            continue;
        }
        seen.push(finding.name.clone());
        let stage = owning_stage(model, diag);
        let bucs = owning_bucs(&owners, diag, facts);
        if bucs.is_empty() {
            attributed.unowned.push(finding);
            continue;
        }
        for buc in bucs {
            attributed
                .owned
                .entry((buc, stage))
                .or_default()
                .push(finding.clone());
        }
    }
    attributed
}

fn owning_bucs(entities: &[EntityKey], diag: &StateDiag, facts: &[BucFacts]) -> Vec<usize> {
    facts
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            entities.iter().any(|entity| f.entities.contains(entity))
                || matches!(
                    diag,
                    StateDiag::NeverRuns {
                        origin: ActionOrigin::UseCase { uc, .. },
                        ..
                    } if f.use_cases.contains(uc)
                )
        })
        .map(|(i, _)| i)
        .collect()
}
