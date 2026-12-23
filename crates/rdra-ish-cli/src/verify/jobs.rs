use crate::export::Modules;
use crate::property_cone::{inexact, ConeRun, PropertyCone, Why};
use rdra_ish_core::lifecycle::{
    ActId, Caps, Cone, Fairness, HavocSplit, LtlKind, QuotientCache, Target, TransitionSystem,
    VarSet,
};
use rdra_ish_core::model::{EntityKey, SystemKey};
use rdra_ish_core::{in_parallel, jobs};
use rdra_ish_emit::tla::{self, PrintMode, TlaBundle, TlaNames};
use std::collections::BTreeMap;
use std::collections::HashMap;

/// A printed module and its cfg.
pub(super) struct Spec {
    pub(super) module: String,
    pub(super) tla: String,
    pub(super) cfg: String,
    /// What the print-time checks found wrong with the module (`TlaBundle::faults`).
    pub(super) faults: Vec<String>,
}

/// One TLC run: a module, its cfg, and the checks it answers.
pub(super) struct Job {
    pub(super) module: String,
    pub(super) tla: String,
    pub(super) cfg: String,
    pub(super) checks: Vec<String>,
    pub(super) kind: JobKind,
    /// What the print-time checks found wrong with `module` (`TlaBundle::faults`): empty
    /// unless the printer has a bug.
    pub(super) faults: Vec<String>,
}

/// What a run's counterexamples replay on.
pub(super) enum JobKind {
    Cone(Box<ConeSystem>),
    /// `properties()[i]` on its cone.
    PropertyCone(Box<PropertyJob>),
    /// A `stable`, `unchanged`, or `precedes` on its cone, under `--with-tlc` only.
    Explored(Box<ExploredJob>),
    /// `properties()[i]` on the whole system, after its cone left it undecided.
    Whole(usize),
}

/// A form `LtlKind::is_explored` names, on its cone as the native checker decides it
/// (`TransitionSystem::decide_property`): the unreduced cone, then the whole model when a
/// counterexample there may create instances past the bound.
pub(super) struct ExploredJob {
    /// The property's index in the whole system.
    pub(super) index: usize,
    /// The cone as a system, and the property's index in it.
    pub(super) system: TransitionSystem,
    pub(super) cone_index: usize,
    pub(super) names: TlaNames,
    /// Why a counterexample of the cone may be no behavior of the whole model
    /// (`property_cone::inexact`).
    pub(super) inexact: Option<Why>,
}

/// A property on its cone; the `_Full` module beside it is the unreduced cone, run after a
/// counterexample on the reduced one, and the `_WF` module adds `WF_vars(Next)` for the
/// second run an `eventually` or `leads_to` may need. `names` are the unreduced cone's, which
/// both of those print.
pub(super) struct PropertyJob {
    pub(super) index: usize,
    pub(super) cone: PropertyCone,
    pub(super) names: TlaNames,
    pub(super) full: Option<Spec>,
    pub(super) wf: Option<Spec>,
}

/// The graph a run of a property's cone explores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Graph {
    /// `PropertyCone::reduced`: the cone reduced by its independent sub-lifecycle, or the
    /// cone itself when nothing reduces.
    Reduced,
    /// `PropertyCone::system`: the cone unreduced.
    Unreduced,
}

/// The system one run of a property's cone decides: the property, the graph, and the
/// fairness. `--with-tlc` pairs a native run with the TLC run of the same system, never by
/// the module a note names (claim T3 of docs/theory/claims.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RunOn {
    pub(super) property: usize,
    pub(super) graph: Graph,
    pub(super) fairness: Fairness,
}

impl PropertyJob {
    /// The system `run` decides: the one its module prints (`PropertyCone::bundle`).
    pub(super) fn run_on(&self, run: ConeRun) -> RunOn {
        let (graph, fairness) = match run {
            ConeRun::Plain => (Graph::Reduced, Fairness::Plain),
            ConeRun::Full => (Graph::Unreduced, Fairness::Plain),
            ConeRun::WfNext => (Graph::Unreduced, Fairness::WfNext),
        };
        RunOn {
            property: self.index,
            graph,
            fairness,
        }
    }

    /// The native run with `WF_vars(Next)` on the reduced graph, every class that can loop
    /// taken as a place to stop (`decide_liveness_reduced`). No module prints it, so TLC runs
    /// nothing to pair it with; its verdict meets TLC's only in the final one.
    pub(super) fn reduced_wf(&self) -> RunOn {
        RunOn {
            property: self.index,
            graph: Graph::Reduced,
            fairness: Fairness::WfNext,
        }
    }
}

impl Job {
    /// Each module of the job the print-time checks fault, the `_Full` and `_WF` ones of a
    /// property included, with its faults. TLC runs no job with one (`tlc::run_some`).
    pub(super) fn faulted(&self) -> Vec<(&str, &[String])> {
        let extra: &[&Option<Spec>] = match &self.kind {
            JobKind::PropertyCone(p) => &[&p.full, &p.wf],
            JobKind::Cone(_) | JobKind::Explored(_) | JobKind::Whole(_) => &[],
        };
        std::iter::once((self.module.as_str(), self.faults.as_slice()))
            .chain(
                (extra.iter().filter_map(|s| s.as_ref()))
                    .map(|s| (s.module.as_str(), s.faults.as_slice())),
            )
            .filter(|(_, f)| !f.is_empty())
            .collect()
    }

    /// A guess at how long the run takes, to start the long ones first: a temporal property
    /// before a safety cone, since TLC also searches its behavior graph, then the system with
    /// more variables.
    pub(super) fn weight(&self) -> (bool, usize) {
        match &self.kind {
            JobKind::Cone(cone) => (false, cone.system.var_ids().count()),
            JobKind::PropertyCone(p) => (true, p.cone.reduced.var_ids().count()),
            JobKind::Explored(e) => (true, e.system.var_ids().count()),
            JobKind::Whole(_) => (true, usize::MAX),
        }
    }

    /// The bytes of the largest printed module the job runs, the `_Full` and `_WF` ones of a
    /// property included: TLC's heap follows it (`TlcHeap::of`).
    pub(super) fn module_bytes(&self) -> u64 {
        let extra = match &self.kind {
            JobKind::PropertyCone(p) => p.full.iter().chain(&p.wf).map(|s| s.tla.len()).max(),
            JobKind::Cone(_) | JobKind::Explored(_) | JobKind::Whole(_) => None,
        };
        self.tla.len().max(extra.unwrap_or(0)) as u64
    }

    /// Whether the job may run up to instance symmetry (#212): a safety cone, whole (phase 1)
    /// or reduced, up to `G_T` (phase 3), or an `always` (`PropertyJob::symmetric`) on a cone
    /// the sub-lifecycle reduction leaves whole, when its group moves some rows. A cone whose
    /// group moves nothing runs plainly, so it costs and prints what it does without
    /// `--symmetry` (docs/design/instance-symmetry.md, "Always by default", 2(a)).
    pub(super) fn symmetric(&self) -> bool {
        match &self.kind {
            JobKind::Cone(cone) => cone.system.has_instance_symmetry(),
            JobKind::PropertyCone(p) => p.symmetric(),
            JobKind::Explored(_) | JobKind::Whole(_) => false,
        }
    }
}

impl PropertyJob {
    /// Whether the property may run up to instance symmetry: an `always`, whose verdict reads
    /// one state at a time, on a cone the sub-lifecycle reduction leaves whole (phase 1), or
    /// an `eventually` or `leads_to` on any cone, read per binding on the annotated quotient
    /// (phase 4), when the cone's group moves some rows.
    pub(super) fn symmetric(&self) -> bool {
        let form = match self.cone.kind {
            LtlKind::Always => self.cone.reduced.reduction().is_none(),
            kind => kind.is_liveness(),
        };
        form && self.cone.reduced.has_instance_symmetry()
    }
}

/// A cone as TLC checks it: the whole system's cone, its restricted system, and the names
/// its module prints.
pub(super) struct ConeSystem {
    pub(super) cone: Cone,
    /// The invariants and after-asserts whose cone this is.
    pub(super) targets: Vec<Target>,
    pub(super) system: TransitionSystem,
    /// The choices of `system` were cut to value classes (`Caps::class_cut`), so its states
    /// are fewer than the cone's own.
    pub(super) lumped: bool,
    pub(super) names: TlaNames,
    /// Per action of the cone before any reduction, by its id in the whole system: how many
    /// guards and params the cone leaves it. A cone drops a guard that reads outside it and
    /// a param whose entity it leaves out, so a larger cone may hold an action back where a
    /// smaller one lets it run (`covering`).
    pub(super) steps: BTreeMap<ActId, (usize, usize)>,
    /// Under `--havoc-split`, the cone's havoc split, when one keeps fewer vars than the cone
    /// and passes its certificate: BFS decides the cone on it first (`bfs_cones`).
    pub(super) havoc: Option<HavocSplit>,
}

/// Each distinct cone of a selected invariant or after-assert, in target order, named after
/// the first check that reads it. Cones over the same vars share one run: an action kept for
/// an after-assert writes nothing in the cone, so it adds edges but no states. With
/// `parties` (`--havoc-split`), each cone also gets its havoc split.
pub(super) fn cone_jobs(
    ts: &TransitionSystem,
    names: &TlaNames,
    targets: &[Target],
    modules: &mut Modules,
    caps: Caps,
    quotients: &QuotientCache,
    parties: Option<&HashMap<EntityKey, SystemKey>>,
) -> Vec<Job> {
    let mut at: BTreeMap<VarSet, usize> = BTreeMap::new();
    let mut order: Vec<(Cone, String, Vec<Target>)> = Vec::new();
    for &target in targets {
        let first = match target {
            // BFS decides a `can_reach`, which TLC cannot check.
            Target::Entity(_) | Target::Reach(_) => continue,
            Target::Invariant(i) => names.invariant(i).to_string(),
            Target::AfterAssert(i) => names.after(i).to_string(),
        };
        let cone = ts.target_cone(target);
        match at.get(&cone.vars) {
            Some(&k) => {
                order[k].0.keep.extend(cone.keep);
                order[k].2.push(target);
            }
            None => {
                at.insert(cone.vars.clone(), order.len());
                order.push((cone, first, vec![target]));
            }
        }
    }
    // The names are claimed in target order. The cones are reduced one at a time in that
    // order, so the quotients `quotients` holds, and what it is charged, are the same on any
    // number of threads, and each quotient run has the room it has alone; printing a cone
    // reads nothing of another, so the cones are printed side by side.
    let named: Vec<(Cone, String, Vec<Target>, TransitionSystem)> = order
        .into_iter()
        .map(|(cone, first, shared)| {
            let module = modules.claim(&format!("Cone_{first}"));
            let seeds = shared.iter().map(|t| ts.target_seed(*t));
            let sub = ts.reduced_cone_in(&cone, seeds, caps, quotients);
            (cone, module, shared, sub)
        })
        .collect();
    let modules = &*modules;
    in_parallel(named, jobs(), |(cone, module, shared, sub)| {
        let bundle = modules.print(&sub, PrintMode::Safety, &module);
        let n = &bundle.names;
        let checks = (0..sub.invariants().len())
            .map(|i| n.invariant(i).to_string())
            .chain((0..sub.after_asserts().len()).map(|i| n.after(i).to_string()))
            .collect();
        let havoc = parties.and_then(|p| ts.havoc_cone(&cone, |k| p.get(&k).copied()));
        Job {
            module: bundle.module_name,
            tla: bundle.tla,
            cfg: bundle.cfg,
            faults: bundle.faults,
            checks,
            kind: JobKind::Cone(Box::new(ConeSystem {
                havoc,
                steps: ts
                    .restrict_to(&cone.vars, &cone.keep)
                    .actions()
                    .iter()
                    .map(|a| (a.source, (a.guards.len(), a.params.len())))
                    .collect(),
                targets: shared,
                lumped: ts.cone_on_classes(&cone, caps.class_cut).1,
                cone,
                system: sub,
                names: bundle.names,
            })),
        }
    })
}

/// One run per `always`, `eventually`, and `leads_to` on its cone, module `Cone_<property>`, with the `_WF`
/// module (the same cone with `WF_vars(Next)`) printed beside it for the second run. Every
/// `Cone_<property>` is claimed before any `_Full` or `_WF`, so each property's own module
/// keeps its name.
pub(super) fn property_jobs(
    ts: &TransitionSystem,
    names: &TlaNames,
    modules: &mut Modules,
    caps: Caps,
    quotients: &QuotientCache,
) -> Vec<Job> {
    // The forms `LtlKind::is_explored` names are decided on their cones by
    // `explored_properties`, with no run of their own.
    let tlc: Vec<usize> = (0..ts.properties().len())
        .filter(|&i| !ts.properties()[i].formula.kind().is_explored())
        .collect();
    let plain: Vec<String> = tlc
        .iter()
        .map(|&i| modules.claim(&format!("Cone_{}", names.property(i))))
        .collect();
    // The cones are reduced one at a time in property order, as `cone_jobs` reduces its own;
    // the `_Full` and `_WF` names are claimed afterwards, in property order.
    let cones: Vec<PropertyCone> = tlc
        .iter()
        .map(|&i| PropertyCone::under(ts, i, caps, quotients))
        .collect();
    tlc.into_iter()
        .zip(plain.into_iter().zip(cones))
        .map(|(i, (module, cone))| {
            let name = names.property(i);
            let plain = cone.bundle_in(ConeRun::Plain, modules, &module);
            let spec = |b: TlaBundle| Spec {
                module: b.module_name,
                tla: b.tla,
                cfg: b.cfg,
                faults: b.faults,
            };
            let mut names = plain.names;
            let full = cone.is_reduced().then(|| {
                let module = modules.claim(&format!("{module}_Full"));
                let b = cone.bundle_in(ConeRun::Full, modules, &module);
                names = b.names.clone();
                spec(b)
            });
            let wf = cone.kind.is_liveness().then(|| {
                let module = modules.claim(&format!("{module}_WF"));
                spec(cone.bundle_in(ConeRun::WfNext, modules, &module))
            });
            Job {
                module: plain.module_name,
                tla: plain.tla,
                cfg: plain.cfg,
                faults: plain.faults,
                checks: vec![name.to_string()],
                kind: JobKind::PropertyCone(Box::new(PropertyJob {
                    index: i,
                    cone,
                    names,
                    full,
                    wf,
                })),
            }
        })
        .collect()
}

/// Under `--with-tlc`, one run per `stable`, `unchanged`, and `precedes` on its cone, module
/// `Cone_<property>`. The native checker decides these on its own explored graph
/// (`explored_properties`), so the default run builds none of them. Their names are claimed
/// after every other cone's, so the other modules keep the names a run without TLC gives them.
pub(super) fn explored_jobs(
    ts: &TransitionSystem,
    names: &TlaNames,
    modules: &mut Modules,
) -> Vec<Job> {
    (0..ts.properties().len())
        .filter(|&i| ts.properties()[i].formula.kind().is_explored())
        .map(|i| {
            let name = names.property(i);
            let module = modules.claim(&format!("Cone_{name}"));
            let cone = ts.property_cone(i);
            let system = ts.restrict_to(&cone.vars, &cone.keep);
            let property = &ts.properties()[i].name;
            let cone_index = system
                .properties()
                .iter()
                .position(|p| p.name == *property)
                .expect("the cone holds what the property reads");
            let bundle = tla::print(&system, PrintMode::ConeProperty(cone_index), &module);
            Job {
                module: bundle.module_name,
                tla: bundle.tla,
                cfg: bundle.cfg,
                faults: bundle.faults,
                checks: vec![name.to_string()],
                kind: JobKind::Explored(Box::new(ExploredJob {
                    index: i,
                    inexact: inexact(ts, &cone),
                    system,
                    cone_index,
                    names: bundle.names,
                })),
            }
        })
        .collect()
}

/// `properties()[i]` on the whole system, module `module` (`<whole>_<property>`): the same
/// module text as the whole-model module, fairness included, and a cfg that names the one
/// property.
pub(super) fn whole_job(ts: &TransitionSystem, names: &TlaNames, module: &str, i: usize) -> Job {
    let name = names.property(i);
    let bundle = tla::print(ts, PrintMode::Property(i), module);
    Job {
        module: bundle.module_name,
        tla: bundle.tla,
        cfg: bundle.cfg,
        faults: bundle.faults,
        checks: vec![name.to_string()],
        kind: JobKind::Whole(i),
    }
}
