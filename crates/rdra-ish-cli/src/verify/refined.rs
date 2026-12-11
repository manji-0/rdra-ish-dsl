//! The checks `verify` leaves to the model's `refines(...)` block (#683,
//! docs/theory/refinement.md, "Checks verify leaves to the refinement"): a check of this model
//! that is, read through the mapping, a check of the refined model (`Pair::same_checks`) is
//! not explored here when the refinement holds at `verify`'s bounds and the refined model's
//! own search finds the check holding there (`refined::decided`). Such a check is printed
//! `transferred: <name>: ok (by refinement: ...)`, and neither engine runs it, so `--with-tlc`
//! has nothing of it to compare. `--no-refines-skip` checks every check here, as a model
//! without the block.

use std::path::{Path, PathBuf};

use rdra_ish_core::lifecycle::prove::{ProveOptions, Z3};
use rdra_ish_core::lifecycle::refined::{decided, NotCompared, Same};
use rdra_ish_core::lifecycle::refines::Pair;
use rdra_ish_core::lifecycle::{Bounds, Caps, Scope, Target, TransitionSystem};
use rdra_ish_core::{load_project, ResolvedProgram, SemanticModel};

use crate::refines_cmd::high_path;

/// The most states of this model the bounded check by the invariant reads, as `refines` does.
const BOUNDED_CAP: usize = 2_000_000;

/// What the block decided for this run.
pub(super) struct Refined {
    /// The refined model's path, as the block writes it.
    pub(super) high: String,
    /// The plan's line about it.
    line: String,
    /// The checks of this model it decides.
    pub(super) decided: Vec<Same>,
}

impl Refined {
    /// The plan's line: whether the refinement holds here, and what it decides.
    pub(super) fn print_plan(&self) {
        println!("{}", self.line);
    }

    /// One line per check it decides.
    pub(super) fn print_checks(&self) {
        for s in &self.decided {
            println!(
                "transferred: {}: ok (by refinement: {} on {}, {})",
                s.low,
                s.high,
                self.high,
                s.form.result()
            );
        }
    }

    /// It decides the state rule `name`.
    pub(super) fn decides_rule(&self, name: &str) -> bool {
        (self.decided.iter())
            .any(|s| s.low == name && s.form == rdra_ish_core::lifecycle::refined::Form::Rule)
    }

    /// It decides the property `name`.
    pub(super) fn decides_property(&self, name: &str) -> bool {
        (self.decided.iter())
            .any(|s| s.low == name && s.form != rdra_ish_core::lifecycle::refined::Form::Rule)
    }
}

/// The block of `model`, read at `bounds` under `caps`: `None` without one. `targets` are the
/// run's safety targets, of which only the state rules may be left to the block; `z3` the z3
/// the run's proof uses, which checks the block's `.invariant(...)` for any number of rows when
/// the search of this model does not finish.
#[allow(clippy::too_many_arguments)]
pub(super) fn decide(
    program: &ResolvedProgram,
    model: &SemanticModel,
    ts: &TransitionSystem,
    scope: &Scope,
    targets: &[Target],
    bounds: &Bounds,
    caps: Caps,
    z3: Option<PathBuf>,
) -> Option<Refined> {
    let decl = model.refines.as_ref()?;
    let none = |line: String| {
        Some(Refined {
            high: decl.path.clone(),
            line: format!(
                "refines: {}: {line}, so each check of this model is checked here",
                decl.path
            ),
            decided: Vec::new(),
        })
    };
    if !scope.is_whole() {
        return none("not read in a scoped run".into());
    }
    let path = high_path(program, decl.site.as_ref(), &decl.path);
    let high = match load_project(std::slice::from_ref(&path), None) {
        Ok(p) if p.diags.iter().all(|d| d.is_warning) => p,
        _ => return none("the refined model does not load (`rdra-ish refines` says why)".into()),
    };
    let pair = match Pair::build(model, decl, &high.model, bounds.clone()) {
        Ok(pair) => pair,
        Err(_) => return none("the mapping is refused (`rdra-ish refines` says why)".into()),
    };
    let rules = |i: usize| targets.contains(&Target::Invariant(i));
    let same = match pair.same_checks(ts, rules) {
        Ok(same) => same,
        Err(NotCompared::OtherSystem) => {
            return none("this model's system differs from the one the mapping reads".into())
        }
        Err(NotCompared::Slots) => {
            return none("an entity of the refined model is not read slot for slot".into())
        }
    };
    if same.is_empty() {
        return none(
            "no check of this model is one of the refined model's read through the mapping".into(),
        );
    }
    let out = pair.check(caps);
    let established = match out.refines() {
        true => Some("by the search (R6a) at these bounds".to_string()),
        false if out.failures.is_empty() && pair.has_invariant() => {
            by_invariant(&pair, z3.as_deref())
        }
        false => None,
    };
    let Some(how) = established else {
        return none(match out.complete {
            true => "the refinement does not hold at these bounds (`rdra-ish refines` says why)".into(),
            false => "the search of this model for the refinement stopped at a cap, and no invariant establishes it".into(),
        });
    };
    let t = pair.transfer(&out, true, caps);
    let decided: Vec<Same> = decided(&same, &t).into_iter().cloned().collect();
    let n = decided.len();
    let line = format!(
        "refines: {}: the refinement is established {how}; {n} of the {} check{} of this model that are its checks read through the mapping hold there, so {} decided there, not here (--no-refines-skip checks {} here)",
        decl.path,
        same.len(),
        if same.len() == 1 { "" } else { "s" },
        if n == 1 { "it is" } else { "they are" },
        if n == 1 { "it" } else { "them" },
    );
    Some(Refined {
        high: decl.path.clone(),
        line,
        decided,
    })
}

/// The refinement by the block's `.invariant(...)` (Theorem R6): with z3 for any number of
/// rows, else on its states at these bounds; how, when it holds.
fn by_invariant(pair: &Pair, z3: Option<&Path>) -> Option<String> {
    if let Some(binary) = z3 {
        let mut solvers = (0..rdra_ish_core::jobs())
            .map(|_| Z3::start(binary))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let r = pair
            .prove_local(&mut solvers, ProveOptions::default())
            .ok()?;
        return (r.refines(&pair.targets()) && r.faults.is_empty())
            .then(|| "by the invariant (R6), with z3, for any number of rows".to_string());
    }
    pair.check_bounded(BOUNDED_CAP)
        .refines()
        .then(|| "by the invariant (R6) on its states at these bounds".to_string())
}
