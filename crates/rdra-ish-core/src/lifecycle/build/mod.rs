//! `SemanticModel` -> `TransitionSystem`. The only reader of the model's lifecycle facts:
//! columns, `transitions`, `sets`, CRUD edges, relates, constraints, asserts, and properties.

use crate::lifecycle::narrow::id8;
mod actions;
pub(super) mod constants;
mod events;
mod links;
mod many;
mod naming;
mod preds;
pub(super) use preds::holds_formula;
mod sets;
pub(super) mod syntax;
#[cfg(test)]
mod syntax_dump;
mod transitions;
mod vars;

use std::collections::{BTreeSet, HashMap, HashSet};

use super::diag::{Diag, StateDiag};
use super::types::{
    Bounds, CmpOp, Domain, Effect, EntId, Guard, Param, ParamRole, Pred, Site, Start, Term, Value,
    VarDecl, VarId, VarKind,
};
use super::{Built, Scope, TransitionSystem};
use crate::model::{ConditionKey, EntityKey, FkId, SemanticModel, UseCaseKey};
use constants::Constants;
use naming::Named;

pub(super) fn build(
    model: &SemanticModel,
    bounds: Bounds,
    scope: &Scope,
    mark_calls: bool,
    given: Option<Constants>,
) -> Built {
    let named = Named::collect(model);
    let own = named.constants(model, bounds.int_max);
    let given = given.filter(|given| *given != own);
    // The reference reads the constants of the model alone.
    let refers = given.is_none();
    let mut b = Builder::new(model, bounds, named, given.unwrap_or(own));
    b.refers = refers;
    b.mark_calls = mark_calls;
    b.entities();
    b.clock();
    b.actions(scope);
    b.invariants();
    b.rows_of_a_call_differ();
    b.overflow_rules();
    b.after_asserts();
    b.properties();
    b.name_generated_checks_apart();
    b.unwritten_vars();
    b.finish(scope)
}

/// The integers `model` compares a number column with or writes to it.
pub(super) fn written_integers(model: &SemanticModel) -> std::collections::BTreeSet<i64> {
    Named::collect(model).written(model)
}

struct Builder<'m> {
    model: &'m SemanticModel,
    bounds: Bounds,
    named: Named,
    /// The numbers past `int_max` that a run explores in each number column.
    constants: HashMap<(EntityKey, String), BTreeSet<i64>>,
    /// Whether the semantic reference reads what the builder does.
    refers: bool,
    ts: TransitionSystem,
    ent_of: HashMap<EntityKey, EntId>,
    col_var: HashMap<(EntId, String), VarId>,
    /// The lowest and the highest integer of each number column with a `@range` the run
    /// explores (`ValueRange::explored`).
    ranges: HashMap<(EntId, String), (i64, Option<i64>)>,
    prop_var: HashMap<(EntId, String), VarId>,
    /// (owner var, child, parent)
    owners: Vec<(VarId, EntId, EntId)>,
    /// The run mark of each entity a step before the last of a split use case writes.
    run_marks: HashMap<(UseCaseKey, EntId), VarId>,
    /// Use cases whose actions exist, each with its actions in transaction order.
    uc_actions: HashMap<UseCaseKey, Vec<super::types::ActId>>,
    /// The steps that add a row to a call of a use case with a `.many()` line.
    more_actions: HashMap<UseCaseKey, Vec<super::types::ActId>>,
    /// Whether a call that may add a row marks its parent (`many.rs`).
    mark_calls: bool,
    /// Use cases with any write in the full model (before the scope filter).
    active_ucs: HashSet<UseCaseKey>,
    /// The params of the last step, in the whole model, of each raiser of an event that the
    /// scope leaves out (`actions.rs::left_out_raisers_last`).
    left_out_last: HashMap<UseCaseKey, Vec<Param>>,
    /// Each diagnostic, with the entities of the actions it altered.
    diags: Vec<(Diag, Vec<EntityKey>)>,
    /// The entities of the use case action being built, if any.
    acting: Vec<EntityKey>,
    /// The entity each `holds` body on a split use case reads before the later transaction
    /// group that writes it (`GuardReadsLaterStep`), for the guard's `Runs_` row.
    later_reads: HashMap<(UseCaseKey, ConditionKey), EntityKey>,
    /// The keys the step whose condition is being read links or moves (`Builder::body_pred`), each
    /// with the params of its child and of the parent the child gets.
    moved: Vec<(FkId, u8, u8)>,
    /// `EventOverflow_<E>_<Ev>_<UC>` of each counted mark, which follow the model's rules.
    overflows: Vec<super::types::Invariant>,
    /// Each `Entity.column` a predicate read through `read_slot` with no var for it (claim F4
    /// of docs/theory/claims.md): a fault of `naming.rs` unless the build has an error.
    unread: Vec<String>,
    /// The declared unique sets and primary keys that give no rule.
    unchecked: Vec<super::UncheckedSet>,
}

impl<'m> Builder<'m> {
    fn new(model: &'m SemanticModel, bounds: Bounds, named: Named, constants: Constants) -> Self {
        let mut ts = TransitionSystem::empty(bounds.clone());
        ts.ints = constants.ints;
        ts.crowded = constants.crowded;
        ts.clock = named.clock(model);
        Builder {
            model,
            bounds,
            named,
            constants: constants.columns,
            refers: true,
            ts,
            ent_of: HashMap::new(),
            col_var: HashMap::new(),
            ranges: HashMap::new(),
            prop_var: HashMap::new(),
            owners: Vec::new(),
            run_marks: HashMap::new(),
            uc_actions: HashMap::new(),
            more_actions: HashMap::new(),
            mark_calls: true,
            active_ucs: HashSet::new(),
            left_out_last: HashMap::new(),
            diags: Vec::new(),
            acting: Vec::new(),
            later_reads: HashMap::new(),
            moved: Vec::new(),
            overflows: Vec::new(),
            unread: Vec::new(),
            unchecked: Vec::new(),
        }
    }

    fn finish(mut self, scope: &Scope) -> Built {
        self.ts.layout();
        self.ts.short = self.ts.gap();
        #[cfg(test)]
        self.plant_syntax_fault();
        #[cfg(any(test, feature = "shadow"))]
        self.plant_reference_fault();
        self.one_write_per_slot();
        self.in_slot_syntax();
        self.goals_met_by_delete();
        let bits = super::explore::packed_bits(&self.ts);
        if let Some(d) = too_wide(bits, super::explore::MOST_PACKED_BITS) {
            self.diag(Vec::new(), d);
        }
        let (model, refers) = (self.model, self.refers);
        let mut inactive: Vec<UseCaseKey> = self
            .active_ucs
            .iter()
            .copied()
            .filter(|uc| !self.uc_actions.contains_key(uc) && !scope.without.contains(uc))
            .collect();
        inactive.sort_by(|a, b| model.use_cases[*a].id.cmp(&model.use_cases[*b].id));
        let diags: Vec<(Diag, Vec<EntityKey>)> = self
            .diags
            .into_iter()
            .map(|(d, mut involves)| {
                for k in &d.entities {
                    if !involves.contains(k) {
                        involves.push(*k);
                    }
                }
                (d, involves)
            })
            .collect();
        let unread = std::mem::take(&mut self.unread);
        // Before `select`: an error it defers under `--entity` is still the build's.
        let erred = diags
            .iter()
            .any(|(d, _)| d.diag.severity() == super::diag::Severity::Error);
        let (diags, selection) = self.ts.select(scope, diags, inactive);
        let mut ts = self.ts;
        unread_columns(erred, &unread);
        let mut unchecked = self.unchecked;
        unchecked.sort();
        unchecked.dedup();
        if refers {
            probe_reference(model, scope, &diags, &mut ts);
        }
        Built {
            ts,
            diags,
            selection,
            unchecked,
        }
    }
}

#[cfg(any(test, feature = "shadow"))]
impl Builder<'_> {
    /// A builder fault the semantic reference catches (`refcheck.rs`), planted by a test or by
    /// `RDRA_ISH_DROP_RULE` in a `shadow` build (`refcheck::PLANTS`): `semref_initial` gives
    /// the first column of two values or more of a pre-existing entity another base value,
    /// `semref_guard` drops each guard of the actions named `Close` that reads a column `flag`,
    /// and `semref_rule`, `semref_rule_true` and `semref_rule_name` negate the body of every
    /// invariant, make it `true`, and rename it. On keys: `semref_owner_start` starts every
    /// owner that starts at any parent slot at its own index instead, `semref_owner_assign`
    /// gives every child an action links parent slot 0 in place of the bound parent,
    /// `semref_owner_guard` drops every guard that a child belongs to the parent the step
    /// writes, and `semref_restrict` every delete guard of a restricting key. On quantifiers
    /// (`plant_quantifier`): `semref_count` counts one more, and `semref_quant_link` drops the
    /// key a quantifier's rows are linked by.
    fn plant_reference_fault(&mut self) {
        use super::types::{GuardWhy, Rhs};
        use crate::lifecycle::planted::dropped;
        if dropped("semref_owner_start") {
            for decl in &mut self.ts.vars {
                if matches!(decl.kind, VarKind::Owner { .. }) && decl.start == Start::Any {
                    decl.start = Start::Identity;
                }
            }
        }
        if dropped("semref_owner_assign") {
            let owners: HashSet<VarId> = (self.ts.var_ids())
                .filter(|v| matches!(self.ts.var(*v).kind, VarKind::Owner { .. }))
                .collect();
            for a in &mut self.ts.actions {
                for e in &mut a.effects {
                    if let Effect::Assign { var, rhs, .. } = e {
                        if owners.contains(var) && matches!(rhs, Rhs::Param(_)) {
                            let optional = matches!(
                                self.ts.vars[var.index()].domain,
                                Domain::Instance { optional: true, .. }
                            );
                            *rhs = Rhs::Lit(Value(u8::from(optional)));
                        }
                    }
                }
            }
        }
        for a in &mut self.ts.actions {
            a.guards.retain(|g| match g.why {
                GuardWhy::Owner => !dropped("semref_owner_guard"),
                GuardWhy::Restrict { .. } => !dropped("semref_restrict"),
                _ => true,
            });
        }
        if dropped("semref_count") || dropped("semref_quant_link") {
            let owners: HashSet<VarId> = (self.ts.var_ids())
                .filter(|v| matches!(self.ts.var(*v).kind, VarKind::Owner { .. }))
                .collect();
            let unlink = dropped("semref_quant_link");
            let mut preds: Vec<&mut Pred> = (self.ts.actions.iter_mut())
                .flat_map(|a| a.guards.iter_mut().map(|g| &mut g.pred))
                .chain(self.ts.invariants.iter_mut().map(|i| &mut i.body))
                .collect();
            for p in &mut preds {
                plant_quantifier(p, &owners, unlink, false);
            }
        }
        if dropped("semref_initial") {
            let ts = &self.ts;
            let var = (ts.entities.iter())
                .filter(|e| e.birth == super::types::Birth::PreExisting)
                .flat_map(|e| e.columns.iter().copied())
                .find(|v| ts.var(*v).domain.size(ts) > 1);
            if let Some(v) = var {
                let decl = &mut self.ts.vars[v.index()];
                decl.base = Value(u8::from(decl.base.0 == 0));
            }
        }
        if dropped("semref_guard") {
            let ts = &self.ts;
            let reads_flag = |g: &Guard| {
                let mut reads = Vec::new();
                ts.pred_reads(&g.pred, &mut reads);
                (reads.iter()).any(|v| matches!(&ts.var(*v).kind, VarKind::Column { column, .. } if column == "flag"))
            };
            let kept: Vec<Vec<Guard>> = (ts.actions.iter())
                .map(|a| {
                    (a.guards.iter())
                        .filter(|g| a.name != "Close" || !reads_flag(g))
                        .cloned()
                        .collect()
                })
                .collect();
            for (a, guards) in self.ts.actions.iter_mut().zip(kept) {
                a.guards = guards;
            }
        }
        for inv in &mut self.ts.invariants {
            if dropped("semref_rule") {
                inv.body = Pred::Not(Box::new(inv.body.clone()));
            }
            if dropped("semref_rule_true") {
                inv.body = Pred::True;
            }
            if dropped("semref_rule_name") {
                inv.name.push_str("_planted");
            }
        }
    }
}

/// The quantifier plants of `Builder::plant_reference_fault`: `semref_count` counts one more
/// in every `Count` (`unlink` false), and `semref_quant_link` makes every comparison of an
/// owner inside a quantifier's body `true`, so it counts rows of every parent.
#[cfg(any(test, feature = "shadow"))]
fn plant_quantifier(p: &mut Pred, owners: &HashSet<VarId>, unlink: bool, inside: bool) {
    let owner = |t: &Term| matches!(t, Term::Slot { var, .. } if owners.contains(var));
    match p {
        Pred::Cmp(a, _, b) if unlink && inside && (owner(a) || owner(b)) => *p = Pred::True,
        Pred::Not(x) => plant_quantifier(x, owners, unlink, inside),
        Pred::And(xs) | Pred::Or(xs) => {
            for x in xs {
                plant_quantifier(x, owners, unlink, inside);
            }
        }
        Pred::Forall { body, .. } | Pred::Exists { body, .. } => {
            plant_quantifier(body, owners, unlink, true)
        }
        Pred::Count { body, n, .. } => {
            if !unlink {
                *n = n.saturating_add(1);
            }
            plant_quantifier(body, owners, unlink, true)
        }
        _ => {}
    }
}

/// Reads the model into the semantic reference (`refcheck.rs`) when it is in the subset, the
/// scope is whole, the build found no error and the system has no clock, attaches it to `ts`
/// for the checks of its traces, and probes `ts` against it (C28 (c)). A difference is a
/// fault of the builder, not of the model: the build stops as a tool error, and a debug or
/// `shadow` build panics with `shadow:`.
fn probe_reference(
    model: &SemanticModel,
    scope: &Scope,
    diags: &[Diag],
    ts: &mut TransitionSystem,
) {
    use super::diag::Severity;
    let erred = diags.iter().any(|d| d.diag.severity() == Severity::Error);
    if !scope.is_whole() || erred || ts.now().is_some() {
        return;
    }
    let Ok(r) = super::refcheck::Reference::read(model, &ts.bounds) else {
        return;
    };
    ts.set_reference(Some(r));
    let faults = ts.probe_faults();
    if let Some(first) = faults.first() {
        let more = match faults.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        let what = format!(
            "the built system differs from the semantic reference within two steps of an initial state: {first}{more}"
        );
        if cfg!(any(debug_assertions, feature = "shadow")) {
            panic!("shadow: refcheck::probe_faults: {what}");
        }
        panic!("tool error: {what} (a tool bug, not a finding about the model)");
    }
}

/// A column a predicate reads has a var (claim F4): a read with none read `False` before, which
/// every engine and the semantic reference then agreed on. A column of `unchanged(..)` is the
/// one read that may have none: no effect writes such a column, so the property drops it
/// (`build/preds/temporal.rs`) and takes the read back. Unless the build has an error,
/// `erred`, kept or deferred by `--entity` (a `DomainTooLarge` column has no var on purpose), it
/// is a fault of the builder: the build stops as a tool error, and a debug or `shadow` build
/// panics with `shadow:`.
fn unread_columns(erred: bool, unread: &[String]) {
    let Some(first) = unread.first().filter(|_| !erred) else {
        return;
    };
    let what = format!(
        "a predicate reads {first}, which has no var (`build/naming.rs` did not count the read)"
    );
    if cfg!(any(debug_assertions, feature = "shadow")) {
        panic!("shadow: build::unread_columns: {what}");
    }
    panic!("tool error: {what} (a tool bug, not a finding about the model)");
}

/// `StateTooWide` when a packed state of `bits` bits passes `most`, the bits a packed state
/// addresses: the build stops there, as `DomainTooLarge` stops a column past a byte, rather
/// than any engine packing two cells into one place (claim N2 of docs/theory/claims.md).
fn too_wide(bits: u64, most: u64) -> Option<StateDiag> {
    (bits > most).then_some(StateDiag::StateTooWide { bits, most })
}

impl<'m> Builder<'m> {
    /// An action that writes one slot twice fails the build with `ConflictingEffects`
    /// (`Action::slots_written_twice`): the engines would not agree on its step. So does one
    /// whose two params can bind one slot and write one var there
    /// (`TransitionSystem::shared_slot_writes`, Proposition T1's aliasing assumption). A
    /// model can reach the first: the corpus case `safety_created_set_beside_transitions`
    /// writes one created slot by a guarded `sets` and by `transitions`. This check turns
    /// either into an error before an engine runs.
    fn one_write_per_slot(&mut self) {
        let ts = &self.ts;
        let found: Vec<(String, VarId, Site, Vec<EntityKey>)> = (ts.actions.iter())
            .flat_map(|a| {
                let entities: Vec<EntityKey> =
                    (a.params.iter()).map(|p| ts.entity(p.entity).key).collect();
                let twice = a.slots_written_twice().into_iter().map(|(var, _)| var);
                let shared = ts.shared_slot_writes(a).into_iter().map(|(var, ..)| var);
                twice
                    .chain(shared)
                    .map(move |var| (a.name.clone(), var, a.site.clone(), entities.clone()))
            })
            .collect();
        for (usecase, var, site, entities) in found {
            let column = self.ts.var_name(var);
            self.diag(
                entities,
                StateDiag::ConflictingEffects {
                    usecase,
                    column,
                    sites: vec![site],
                },
            );
        }
    }

    /// An action outside the slot syntax the Lean proofs take (`build/syntax.rs`) stops the
    /// build as a tool error: the builder is at fault, not the model, and no engine runs on
    /// a system the proofs do not cover.
    fn in_slot_syntax(&self) {
        if let Some(fault) = self.ts.slot_syntax_faults().first() {
            panic!(
                "tool error: the built step of {fault}, outside the slot syntax the proofs take (a tool bug, not a finding about the model)"
            );
        }
    }

    /// Records a diagnostic once. One raised while a use case action is built may have
    /// dropped or changed a guard or an effect of it, so it also involves every entity that
    /// action binds: a selection that reads the action does not defer it.
    fn diag(&mut self, entities: Vec<EntityKey>, diag: StateDiag) {
        let d = Diag { entities, diag };
        let at = match self.diags.iter().position(|(x, _)| *x == d) {
            Some(at) => at,
            None => {
                self.diags.push((d, Vec::new()));
                self.diags.len() - 1
            }
        };
        let altered = &mut self.diags[at].1;
        for k in &self.acting {
            if !altered.contains(k) {
                altered.push(*k);
            }
        }
    }

    fn push_var(&mut self, kind: VarKind, domain: Domain, base: Value, site: Site) -> VarId {
        let id = VarId::at(self.ts.vars.len());
        let range = (0..=i64::from(self.bounds.int_max)).filter_map(|n| domain.of_number(n));
        let numbers = range.collect();
        self.ts.vars.push(VarDecl {
            kind,
            domain,
            base,
            start: Start::Base,
            site,
            ends: Vec::new(),
            numbers,
        });
        id
    }
}

/// Why a copy has no source row: the reason for `UnboundCopySource`, or the keys that could
/// lead to it.
enum CopyMiss {
    Unbound(String),
    Ambiguous(Vec<FkId>),
}

enum EffectRhs {
    Value(Value),
    /// `sets(.., col == present)` on a nullable Int, Enum, or Bool column: any non-null value.
    AnyNonNull,
    None,
}

#[derive(Default)]
struct ActionDraft {
    params: Vec<Param>,
    guards: Vec<Guard>,
    effects: Vec<Effect>,
    /// The `Existing` params on a row an earlier step of the run wrote: that step applied the
    /// use case's lines to the row, so none applies here ([`Self::param_of`]).
    continued: Vec<u8>,
}

impl ActionDraft {
    fn param(&mut self, entity: EntId, role: ParamRole) -> u8 {
        self.params.push(Param {
            entity,
            role,
            via_api: None,
        });
        id8(self.params.len() - 1)
    }

    /// The param of the row of `entity` the use case's effect lines write in this action: a row
    /// the action writes, but not one its run already wrote, which took the lines then.
    fn param_of(&self, entity: EntId) -> Option<u8> {
        (0..self.params.len()).map(id8).find(|&i| {
            let p = &self.params[usize::from(i)];
            p.entity == entity && p.role.is_written() && !self.continued.contains(&i)
        })
    }

    /// The param of the action's row of `entity`: one it writes, or one an earlier step of
    /// its run wrote.
    fn row_of(&self, entity: EntId) -> Option<u8> {
        self.params
            .iter()
            .position(|p| p.entity == entity && p.role.is_row())
            .map(|i| id8(i))
    }

    /// [`Self::row_of`], but another row than the one at param `not`: the parent of a child on
    /// a key from an entity to itself.
    fn row_but(&self, entity: EntId, not: u8) -> Option<u8> {
        self.params
            .iter()
            .enumerate()
            .position(|(i, p)| p.entity == entity && p.role.is_row() && id8(i) != not)
            .map(|i| id8(i))
    }

    fn writes(&self, var: VarId, param: u8) -> bool {
        self.effects.iter().any(|eff| match eff {
            Effect::Assign {
                var: v, param: p, ..
            }
            | Effect::Transition {
                var: v, param: p, ..
            }
            | Effect::Choose {
                var: v, param: p, ..
            } => *v == var && *p == param,
            _ => false,
        })
    }
}

/// Before a copy into `var` of param `p`: drops a creation's free choice of the column, which
/// the copy pins, and returns the site of any other write of it in the step, which conflicts
/// with the copy.
fn prior_write(a: &mut ActionDraft, var: VarId, p: u8) -> Option<Site> {
    let at = a.effects.iter().position(|eff| match eff {
        Effect::Assign {
            var: v, param: q, ..
        }
        | Effect::Transition {
            var: v, param: q, ..
        }
        | Effect::Choose {
            var: v, param: q, ..
        } => *v == var && *q == p,
        _ => false,
    })?;
    match &a.effects[at] {
        Effect::Choose { values, .. } if values.iter().all(|c| c.site.is_none()) => {
            a.effects.remove(at);
            None
        }
        Effect::Assign { site, .. } => Some(site.clone()),
        Effect::Choose { values, .. } => values.first().and_then(|c| c.site.clone()),
        Effect::Transition { arms, .. } => arms.first().map(|arm| arm.site.clone()),
        _ => None,
    }
}

/// The BUC a use case's actions name in `states` provenance: of the BUCs that hold it,
/// directly or through a step of one of their flows, the first by id.
fn first_buc(model: &SemanticModel, uc: UseCaseKey) -> Option<crate::model::BucKey> {
    crate::business_flow::bucs_of_use_case(model, uc)
        .into_iter()
        .next()
}

/// An arm or chosen value under `.when`: its comparisons on the column, its site, and its
/// conditions.
type GuardedArm<'a> = (Vec<Pred>, &'a Site, &'a Vec<(ConditionKey, String)>);

/// Term equality of two slots whose domains `compares_with` each other, under which null
/// equals null. Every engine reads a `Pred::Cmp` of two non-numeric slots as equality of their
/// values, which numbers an Enum or Bool column with null one past the same column without
/// it, so such a pair compares value by value instead: `l = v /\ r = v` for some declared
/// `v`, which a null on either side never meets.
fn slots_eq((lt, ld): (Term, &Domain), (rt, rd): (Term, &Domain)) -> Pred {
    if ld == rd || ld.is_numeric() || ld.without_null() != rd.without_null() {
        return Pred::Cmp(lt, CmpOp::Eq, rt);
    }
    let declared = ld.names().map_or(2, <[String]>::len);
    Pred::Or(
        (0..declared)
            .map(|i| {
                Pred::And(vec![
                    Pred::Cmp(lt.clone(), CmpOp::Eq, Term::Lit(ld.of_variant(i))),
                    Pred::Cmp(rt.clone(), CmpOp::Eq, Term::Lit(rd.of_variant(i))),
                ])
            })
            .collect(),
    )
}

#[cfg(test)]
mod width_tests {
    use super::too_wide;
    use crate::lifecycle::explore::{packed_bits, MOST_PACKED_BITS};
    use crate::lifecycle::{Bounds, Scope, Severity, StateDiag, TransitionSystem};
    use std::num::NonZeroU8;

    /// The build counts a state's packed bits and stops a system one bit past the bits a
    /// packed state addresses with `StateTooWide`, an error (claim N2). The
    /// `tests/fixtures/wide_state` state, 255 rows of 34 Int columns at Int 0..255, passes bit
    /// 65,535 and stays far inside.
    #[test]
    fn a_state_past_the_packed_width_is_a_build_error() {
        let cols: String = (0..34)
            .map(|i| format!("  c{i}: Int @default(0)\n"))
            .collect();
        let sets: String = (0..34)
            .map(|i| format!("sets(Create, Row.c{i} == 1)\n"))
            .collect();
        let src = format!(
            "entity Row \"行\" {{\n  id: Int @pk\n{cols}}}\nusecase Create \"作成\"\ncreates(Create, Row)\n{sets}"
        );
        let bounds = Bounds::uniform(NonZeroU8::MAX, 255);
        let model = crate::lifecycle::tests::model_from(&src);
        let built = TransitionSystem::build(&model, bounds, &Scope::ALL);
        let bits = packed_bits(&built.ts);
        assert!(bits > u64::from(u16::MAX), "{bits}");
        assert!(
            !(built.diags.iter()).any(|d| matches!(d.diag, StateDiag::StateTooWide { .. })),
            "{:?}",
            built.diags
        );
        assert_eq!(too_wide(bits, bits), None);
        let past = too_wide(bits, bits - 1).expect("one bit past is too wide");
        assert_eq!(past.severity(), Severity::Error);
        assert_eq!(past.name(&[]), "StateTooWide");
        assert!(past.to_string().contains(&format!("{bits} bits")), "{past}");
        assert_eq!(too_wide(MOST_PACKED_BITS, MOST_PACKED_BITS), None);
        assert!(too_wide(MOST_PACKED_BITS + 1, MOST_PACKED_BITS).is_some());
    }
}
