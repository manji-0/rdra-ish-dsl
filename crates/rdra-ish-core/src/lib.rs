//! rdra-core: RDRA semantic model and validation.

pub mod access;
pub mod analysis;
pub(crate) mod analysis_diag;
pub mod business_flow;
pub mod diagnostics;
pub mod entity_lifecycle;
pub mod event_flow;
mod fasthash;
pub mod fingerprint;
pub mod import_scope;
pub mod layer;
pub mod lifecycle;
pub mod lint;
pub mod location;
pub mod memory;
pub mod model;
mod parallel;
pub use parallel::{in_parallel, jobs, one_at_a_time};
pub mod perf;
pub mod predicate;
pub mod project;
pub mod publication;
pub mod rdra_rules;
pub mod refinement;
pub mod resolver;
pub mod rules;
pub mod screen_flow;
pub mod semref;
#[cfg(feature = "shadow")]
pub mod shadow;
pub mod stack;

/// Whether this build has the `shadow` feature (#275): every fast function with a reference
/// twin also runs the twin, and `shadow_assert!` checks as in a debug build.
pub const SHADOW: bool = cfg!(feature = "shadow");

/// `assert!` in a build with debug assertions or the `shadow` feature, and nothing in a
/// release build: a check that a fast path is used within what its argument covers.
#[macro_export]
macro_rules! shadow_assert {
    ($($arg:tt)*) => {
        if cfg!(debug_assertions) || $crate::SHADOW {
            assert!($($arg)*);
        }
    };
}
pub mod surface;
pub mod system;
pub mod tx;
pub mod workspace;

pub use access::{
    actors_for_usecase, derive_actor_input_inferences, derive_actor_permission_audit,
    derive_permission_callables, derive_screen_constraint_patterns, permission_diagnostics,
    triggered_use_cases, ActorInputInference, ActorInputOperation, ActorInputSource,
    ActorPermissionAudit, ActorPermissionAuditStatus, ActorPermissionRequirementSource,
    PermissionApiPath, PermissionCallable, ScreenConstraintPattern,
};
pub use analysis::{build_model, build_model_items, build_model_items_with_scopes};
pub use business_flow::{buc_handoffs, buc_members, buc_participants, Handoff, Involvement};
pub use diagnostics::{Diagnostic, RdraError};
pub use entity_lifecycle::{state_id, state_key, state_label, state_models, StateModel};
pub use event_flow::{
    api_diagnostics, api_route_diagnostics, collect_event_flows, collect_timer_flows,
    event_diagnostics, EventFlow, TimerFlow,
};
pub use import_scope::{build_import_scopes, FileScope, FlatBinding, ImportScopes};
pub use lint::{
    check_lint_diagnostics, lint_issues, lint_review_diagnostics, LintIssue, LintSeverity,
};
pub use location::{
    byte_offset_to_position, format_diagnostic_message, format_location, push_decl_diagnostic,
    push_model_decl_diagnostic, DeclIndex, DeclSite, DiagCtxt, LocatedSpan, Position, SourceId,
};
pub use model::{
    Adr, AdrKey, Api, ApiKey, ColumnEffect, CrossCmpRhs, CrossComparisonProp, CrossEntityCondition,
    CrossEntityInvariant, CrossForbiddenConstraint, EffectValue, EntityCondition, EntityKey,
    EntityRule, LookupResult, Medium, MediumKey, Permission, PermissionKey,
    QualifiedModelColumnRef, Raiser, SemanticModel, StateTransition, System, SystemKey,
    TemporalAtom, TemporalExpr, TemporalFormula, TemporalProperty, TemporalRhs, Timer, TimerKey,
};
pub use model::{CallerKind, Exposed, Exposure, Publication, PublishMode, Share};
pub use predicate::KNOWN_PREDICATES;
pub use project::{
    collect_rdra_files, discover, load_project, root_include_paths, Manifest, ModelSection,
    Project, ProjectError,
};
pub use publication::publication_diagnostics;
pub use resolver::{
    build_merged_model, event_chain_use_case_keys, event_chain_use_cases, reachable_from_bucs,
    reachable_from_event_keys, reachable_from_events, resolve, resolve_overlaid, ResolvedProgram,
};
pub use rules::{business_rules, BusinessRule};
pub use screen_flow::{business_order, screen_navigations, BusinessOrder, Navigation};
pub use surface::Surface;
pub use system::{
    derive_system_boundaries, entity_parties, is_party, system_diagnostics, usecase_parties,
    SystemBoundary,
};
pub use tx::{
    infer_usecase_transactions, tx_diagnostics, TxGroup, TxKind, UcWrite, UsecaseTx, WriteKind,
};
pub use workspace::{
    analyze_project, analyze_workspace, consistency_diagnostics, WorkspaceAnalysis,
};
