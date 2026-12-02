//! The havoc split of a safety cone (#682): its certificate, and its verdicts held to the
//! cone's (docs/theory/cones.md, Theorem A29).

use std::collections::{BTreeMap, BTreeSet};

use super::cone::{load, SAMPLES};
use super::{model_from, Bounds, Caps, Scope, StateDiag, TransitionSystem};
use crate::lifecycle::cone::Target;
use crate::lifecycle::explore::symmetry::witnesses::dropping;
use crate::lifecycle::explore::Checks;
use crate::lifecycle::HavocSplit;
use crate::model::SemanticModel;
use crate::system::entity_parties;

/// A client and a server that each wait on the other's status (`reduce.rs`'s
/// `CLIENT_SERVER`), with state of each side the other does not read: the client's `sent`,
/// and the server's `mode`, which `Serve` needs `on`. `ENABLE` names the use case that sets it;
/// without it the server never serves, so the client never gets a reply.
fn client_server(enable: bool) -> String {
    let mut src = r#"
entity Client "客" { id: Int @pk  status: Enum(idle, waiting, done) @default(idle)  sent: Bool @default(false) }
entity Server "主" { id: Int @pk  status: Enum(ready, busy) @default(ready)  mode: Enum(off, on) @default(off) }
usecase Send "送る"
usecase Serve "受ける"
usecase Reply "返す"
usecase Reset "戻す"
usecase Restart "やり直す"
transitions(Send, Client.status, idle -> waiting)
sets(Send, Client.sent == true)
transitions(Serve, Server.status, ready -> busy)
transitions(Reply, Client.status, waiting -> done)
transitions(Reset, Server.status, busy -> ready)
transitions(Restart, Client.status, done -> idle)
condition ServerReady "主が空いている"
holds(ServerReady, Server.status == ready)
applies_to(ServerReady, Send)
condition ClientWaiting "客が待っている"
holds(ClientWaiting, Client.status == waiting)
applies_to(ClientWaiting, Serve)
condition ServerOn "主が動く"
holds(ServerOn, Server.mode == on)
applies_to(ServerOn, Serve)
condition ServerBusy "主が受けた"
holds(ServerBusy, Server.status == busy)
applies_to(ServerBusy, Reply)
condition ClientDone "客が受け取った"
holds(ClientDone, Client.status == done)
applies_to(ClientDone, Reset)
forbidden(Client, status == waiting, sent == false)
forbidden(Client, status == done)
"#
    .to_string();
    if enable {
        src.push_str("usecase Enable \"起動\"\nsets(Enable, Server.mode == on)\n");
    }
    src
}

/// Per check a run of `sys` evaluates (`checks`), whether some state or step violates it.
fn verdicts(sys: &TransitionSystem, checks: Checks) -> BTreeMap<String, bool> {
    let run = sys.clone().run_checking(Caps::VERIFY, checks.clone());
    assert!(run.complete, "the run explores every state");
    let violated: BTreeSet<String> = (run.diags.iter())
        .filter(|d| {
            matches!(
                d.diag,
                StateDiag::ConstraintViolated { .. } | StateDiag::AfterAssertViolated { .. }
            )
        })
        .map(|d| d.diag.name(&[]))
        .collect();
    (sys.invariants().iter().map(|i| i.name.clone()))
        .chain(sys.after_asserts().iter().map(|a| a.name.clone()))
        .filter(|n| checks.reads(n))
        .map(|n| (n.clone(), violated.contains(&n)))
        .collect()
}

/// Per check of a split, whether its group's havoc system violates it.
fn on_split(split: &HavocSplit) -> BTreeMap<String, bool> {
    let mut out = BTreeMap::new();
    for g in &split.groups {
        out.extend(verdicts(&g.system, Checks::Named(g.checks.clone())));
    }
    out
}

/// What `verify --havoc-split` decides of each check of a cone, and what the cone decides:
/// a check the havoc system passes is `ok`, and one it violates is decided on the cone.
struct Compared {
    /// Per check: the cone's verdict, and the verdict with the havoc split.
    verdicts: BTreeMap<String, (bool, bool)>,
    /// Checks the havoc system decided alone.
    by_havoc: usize,
}

fn compare(cone: &TransitionSystem, model: &SemanticModel) -> Option<Compared> {
    let parties = entity_parties(model);
    let split = cone.havoc_split(|k| parties.get(&k).copied())?;
    for g in &split.groups {
        assert!(g.system.vars.len() < cone.vars.len());
    }
    let on_cone = verdicts(cone, Checks::All);
    let on_havoc = on_split(&split);
    assert_eq!(
        on_cone.keys().collect::<Vec<_>>(),
        on_havoc.keys().collect::<Vec<_>>(),
        "the havoc systems hold every check of the cone"
    );
    let verdicts: BTreeMap<String, (bool, bool)> = (on_cone.iter())
        .map(|(name, &c)| (name.clone(), (c, on_havoc[name] && c)))
        .collect();
    // Theorem A29: a violation on the cone is one on the havoc system, so the flag's verdict
    // is the cone's.
    for (name, &c) in &on_cone {
        assert!(
            !c || on_havoc[name],
            "{name}: violated on the cone, passed on the havoc system"
        );
    }
    let by_havoc = on_havoc.values().filter(|v| !**v).count();
    Some(Compared { verdicts, by_havoc })
}

/// Each distinct safety cone of `ts`, as a system.
fn safety_cones(ts: &TransitionSystem) -> Vec<TransitionSystem> {
    let mut seen = BTreeSet::new();
    (0..ts.invariants().len())
        .map(Target::Invariant)
        .chain((0..ts.after_asserts().len()).map(Target::AfterAssert))
        .map(|t| ts.target_cone(t))
        .filter(|c| seen.insert(c.vars.clone()))
        .map(|c| ts.restrict_to(&c.vars, &c.keep))
        .collect()
}

/// The client's rules, each on its cone, split from the server: `sent` holds on the havoc
/// system, which decides it; `done` is reached on both when the server can be enabled, and
/// only on the havoc system when it cannot, where the cone decides it `ok`.
#[test]
fn the_havoc_split_decides_the_clients_rules_as_the_cone_does() {
    for enable in [true, false] {
        let model = model_from(&client_server(enable));
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        let mut verdicts = BTreeMap::new();
        let mut by_havoc = 0;
        for cone in safety_cones(&ts) {
            let split = cone
                .havoc_split(|_| None::<u8>)
                .expect("the server's mode is left out");
            for g in &split.groups {
                let names: Vec<String> = (g.system.var_ids())
                    .map(|v| g.system.qualified_name(v))
                    .collect();
                assert!(
                    !names.iter().any(|n| n == "Server.mode"),
                    "{names:?}: the client reads the server's status, not its mode"
                );
            }
            let c = compare(&cone, &model).expect("a split");
            verdicts.extend(c.verdicts);
            by_havoc += c.by_havoc;
        }
        let violated: Vec<&String> = (verdicts.iter())
            .filter(|(_, (_, with))| *with)
            .map(|(n, _)| n)
            .collect();
        assert_eq!(violated.len(), usize::from(enable), "{verdicts:?}");
        assert_eq!(by_havoc, 1, "the havoc system decides `sent`: {verdicts:?}");
    }
}

/// The planted fault: the havoc system drops the first dropped-side writer of the interface,
/// so the client never gets a reply. The certificate names it; past the certificate, the havoc
/// system passes the `done` rule the cone violates, which `compare` would catch.
#[test]
fn a_havoc_without_the_dropped_sides_writes_fails_its_certificate_and_its_verdict() {
    let model = model_from(&client_server(true));
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let cone = ts.restrict_to(
        &ts.target_cone(Target::Invariant(1)).vars,
        &Default::default(),
    );
    let honest = cone.havoc_parts(|_| None::<u8>).expect("a split");
    assert!(honest.iter().all(|p| cone.havoc_faults(p).is_empty()));
    let planted = dropping("havoc_writers", || cone.havoc_parts(|_| None::<u8>)).expect("a split");
    let faults: Vec<String> = (planted.iter())
        .flat_map(|p| cone.havoc_faults(p))
        .map(|f| f.to_string())
        .collect();
    assert!(
        faults.iter().any(|f| f.starts_with("interface: ")),
        "{faults:?}"
    );
    assert!(
        dropping("havoc_writers", || cone.havoc_split(|_| None::<u8>)).is_none(),
        "a faulted split is not used"
    );
    let on_cone = verdicts(&cone, Checks::All);
    let mut on_planted = BTreeMap::new();
    for p in &planted {
        on_planted.extend(verdicts(&p.system, Checks::Named(p.names.clone())));
    }
    let differ: Vec<&String> = (on_cone.keys())
        .filter(|n| on_cone[*n] && !on_planted[*n])
        .collect();
    assert_eq!(differ.len(), 1, "{on_cone:?} {on_planted:?}");
}

/// On every safety cone of `samples` of at most 30,000 states, at the verify bounds: the
/// verdict with the havoc split is the cone's (`compare`). Returns the cones split and the
/// checks their havoc systems decide.
fn keeps_every_verdict(samples: &[&str]) -> (usize, usize) {
    let mut split = 0;
    let mut decided = 0;
    for sample in samples {
        let model = load(sample);
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        for cone in safety_cones(&ts) {
            let run = (cone.clone()).run_checking(Caps::new(256, 30_000), Checks::All);
            if !run.complete {
                continue;
            }
            if let Some(c) = compare(&cone, &model) {
                split += 1;
                decided += c.by_havoc;
            }
        }
    }
    (split, decided)
}

/// The cone test's samples: some cones are split, and their havoc systems decide checks.
#[test]
fn the_havoc_split_keeps_every_verdict_of_the_samples() {
    let (split, decided) = keeps_every_verdict(SAMPLES);
    assert!(
        split >= 3 && decided >= 3,
        "{split} split, {decided} decided"
    );
}

/// microblog-oidc, whose protocol cones the reduction leaves whole (#682). Its app-layer cones
/// pass 30,000 states unreduced, so one cone is compared here; `verify_havoc.rs` runs them all.
#[test]
fn the_havoc_split_keeps_every_verdict_of_microblog_oidc() {
    let (split, decided) = keeps_every_verdict(&["samples/microblog-oidc"]);
    assert!(
        split >= 1 && decided >= 3,
        "{split} split, {decided} decided"
    );
}

/// A debug or `shadow` build stops at a havoc system that fails its certificate when no test
/// planted the fault: the planted parts are certified outside `dropping`.
#[test]
#[should_panic(expected = "shadow: havoc_split: interface: ")]
fn a_faulted_havoc_system_stops_a_debug_build() {
    let model = model_from(&client_server(true));
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let cone = ts.restrict_to(
        &ts.target_cone(Target::Invariant(1)).vars,
        &Default::default(),
    );
    let planted = dropping("havoc_writers", || cone.havoc_parts(|_| None::<u8>)).expect("a split");
    for part in planted {
        cone.certified_group(part);
    }
}

/// Two generated models whose cones `verify --havoc-split` decides only after refining
/// (`crates/rdra-ish-cli/tests/fixtures/havoc/`): each candidate trace grows its group's `W`,
/// the refined group keeps its checks and passes its certificate, and once every group passes
/// the cone passes too.
#[test]
fn a_refined_havoc_system_keeps_its_checks_and_decides_what_the_cone_decides() {
    let mut refined = 0;
    for fixture in ["gen_seed5.rdra", "gen_seed27.rdra"] {
        let model = load(&format!(
            "crates/rdra-ish-cli/tests/fixtures/havoc/{fixture}"
        ));
        let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
        for cone in safety_cones(&ts) {
            let Some(split) = cone.havoc_split(|_| None::<u8>) else {
                continue;
            };
            let mut passed = true;
            for first in &split.groups {
                let mut group = None;
                loop {
                    let g = group.as_ref().unwrap_or(first);
                    let run = g.system.clone().run_checking(Caps::VERIFY, Checks::All);
                    let found = run.diags.iter().find(|d| {
                        matches!(&d.diag, StateDiag::ConstraintViolated { name, .. }
                            | StateDiag::AfterAssertViolated { name, .. } if g.checks.contains(name))
                    });
                    let Some(found) = found else { break };
                    let trace = found.diag.trace().expect("a violation has a trace");
                    match split.refine(g, trace) {
                        Some(next) => {
                            assert_eq!(next.checks, first.checks, "{fixture}");
                            assert!(next.system.vars.len() > g.system.vars.len());
                            refined += 1;
                            group = Some(next);
                        }
                        None => {
                            passed = false;
                            break;
                        }
                    }
                }
            }
            if passed {
                let on_cone = verdicts(&cone, Checks::All);
                assert!(on_cone.values().all(|v| !v), "{fixture}: {on_cone:?}");
            }
        }
    }
    assert!(refined >= 2, "{refined} refinements");
}
