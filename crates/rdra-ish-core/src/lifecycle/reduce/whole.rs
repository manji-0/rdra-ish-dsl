//! A cone decided unreduced, where reducing it costs more than deciding it
//! (docs/design/symbolic-engine.md, "A cone decided unreduced").

use super::*;
use crate::lifecycle::cone::Target;
use crate::lifecycle::explore::Checks;
use crate::lifecycle::live::{LiveHolds, LiveOnSet};
use crate::lifecycle::symbolic;
use crate::lifecycle::targets::SafetyDecided;
use crate::lifecycle::work::WorkBudget;

/// What a cone's run answers (`TransitionSystem::cone_within`).
#[derive(Clone, Copy, Debug)]
enum Asks<'a> {
    /// These targets, which share the cone.
    Targets(&'a [Target]),
    /// `properties()[i]`.
    Property(usize),
}

/// What the engine found when it decided a cone unreduced (`decides_whole`).
enum Known {
    /// Of the cone's targets, under the caps and checks of its run.
    Targets(Box<symbolic::Decided>),
    /// The property holds.
    Holds(LiveHolds),
    /// It decides the cone, whose run decides it again.
    Decides,
}

/// The caps and checks a cone's run takes on the system chosen for it.
type RunsAs<'a> = &'a dyn Fn(&TransitionSystem) -> (Caps, Checks);

impl TransitionSystem {
    /// The system the safety cone `cone` of `targets` is decided on: `reduced_cone_in`, or the cone unreduced where
    /// reducing it costs more than `symbolic::COSTLY` and the symbolic engine decides all of
    /// `targets` on the unreduced one within `symbolic::WHOLE`. The reduction is there for
    /// explicit BFS, whose cost follows the states; the engine's follows the diagram, which
    /// can be small where S has too many states to partition (docs/design/symbolic-engine.md,
    /// "A cone decided unreduced"). Only for caps that write no module
    /// (`Caps::cell_budget` off): TLC checks the cone BFS explores.
    ///
    /// Both limits count work, so the choice does not depend on the machine.
    ///
    /// What the engine decided of the unreduced cone comes with it, for `decide_alone`.
    pub fn safety_cone_for(
        &self,
        cone: &Cone,
        targets: &[Target],
        caps: Caps,
        cache: &QuotientCache,
    ) -> (TransitionSystem, Option<SafetyDecided>) {
        let runs_as = |_: &TransitionSystem| (caps, Checks::All);
        let (sys, decided) = self.cone_decided(cone, targets, caps, cache, &runs_as);
        let kept = decided.map(|decided| SafetyDecided::new(decided, targets));
        (sys, kept)
    }

    /// `safety_cone_for` for any `targets`, whose run on the system it returns takes the caps and checks
    /// `runs_as` gives. When the engine decided the cone unreduced, what it decided comes
    /// with the system: it is that run's answer, so the run need not decide it again.
    pub(in crate::lifecycle) fn cone_decided(
        &self,
        cone: &Cone,
        targets: &[Target],
        caps: Caps,
        cache: &QuotientCache,
        runs_as: RunsAs,
    ) -> (TransitionSystem, Option<symbolic::Decided>) {
        let most = (symbolic::costly(caps), symbolic::whole(caps));
        let asks = Asks::Targets(targets);
        match self.cone_within(cone, asks, caps, most, cache, runs_as) {
            (sys, Some(Known::Targets(decided))) => (sys, Some(*decided)),
            (sys, _) => (sys, None),
        }
    }

    /// `safety_cone_for` for `properties()[i]`, and that it holds, when it is a liveness property and
    /// the engine showed so to choose the cone: its run need not decide it again.
    pub fn property_cone_for(
        &self,
        cone: &Cone,
        i: usize,
        caps: Caps,
        cache: &QuotientCache,
    ) -> (TransitionSystem, Option<LiveHolds>) {
        let most = (symbolic::costly(caps), symbolic::whole(caps));
        let same = |_: &TransitionSystem| (caps, Checks::All);
        match self.cone_within(cone, Asks::Property(i), caps, most, cache, &same) {
            (sys, Some(Known::Holds(holds))) => (sys, Some(holds)),
            (sys, _) => (sys, None),
        }
    }

    /// `safety_cone_for`, where the reduction may cost the first of `most` before the engine tries
    /// the cone unreduced, and that attempt the second.
    fn cone_within(
        &self,
        cone: &Cone,
        asks: Asks,
        caps: Caps,
        (costly, whole): (WorkBudget, WorkBudget),
        cache: &QuotientCache,
        runs_as: RunsAs,
    ) -> (TransitionSystem, Option<Known>) {
        let seeds: Vec<Seed> = match asks {
            Asks::Targets(ts) => ts.iter().map(|t| self.target_seed(*t)).collect(),
            Asks::Property(i) => vec![self.property_seed(i)],
        };
        let (sys, local) = self.cone_system(cone, seeds);
        let sys = sys.cut_to_classes(caps.class_cut).0;
        if no_reduce() {
            return (sys, None);
        }
        // The engine takes no run with a deadline or with entity views.
        let engine = symbolic::enabled() && caps.deadline.is_none() && !caps.views;
        if engine && !caps.cell_budget {
            let held = Caps {
                s_costly: Some(costly),
                ..caps
            };
            match sys.reduced_noting(&local, held, cache, &mut false) {
                Ok((out, _)) => return (out, None),
                Err(_) => {
                    if let Some(known) = self.decides_whole(&sys, asks, whole, runs_as(&sys)) {
                        return (sys, Some(known));
                    }
                }
            }
        }
        (sys.reduced_in(&local, caps, cache).0, None)
    }

    /// What the engine decides of `asks`, of this system, on `sys`, their cone unreduced,
    /// within `most`. The cone's own run decides them again: a run that stops where
    /// this one did not would leave a cone explicit BFS cannot finish, so the answer is asked
    /// for whole, not only the set. `None` when it does not.
    fn decides_whole(
        &self,
        sys: &TransitionSystem,
        asks: Asks,
        most: WorkBudget,
        (caps, checks): (Caps, Checks),
    ) -> Option<Known> {
        let caps = Caps {
            work: Some(most),
            ..caps
        };
        match asks {
            Asks::Targets(targets) => {
                let decided = symbolic::decide(self, sys, caps, &checks, targets, true).ok()?;
                Some(Known::Targets(Box::new(decided)))
            }
            Asks::Property(i) => {
                let name = &self.properties()[i].name;
                let at = sys.properties().iter().position(|p| p.name == *name)?;
                if !self.properties()[i].formula.kind().is_liveness() {
                    symbolic::decide_property(sys, at, caps, symbolic::How::Guarded).ok()?;
                    return Some(Known::Decides);
                }
                Some(match sys.live_on_set(at, caps)? {
                    LiveOnSet::Holds(holds) => Known::Holds(holds),
                    LiveOnSet::Fails => Known::Decides,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::tests::model_from;
    use crate::lifecycle::{Bounds, Fairness, PropertyVerdict, Scope};

    /// Three entities in a chain, whose cones of the last fold the first two into an S of more
    /// states than explicit BFS runs before the engine is asked.
    const CHAIN: &str = r#"
entity Key "Key" { id: Int @pk  status: Enum(k0, k1, k2, k3) @default(k0) }
entity Gate "Gate" { id: Int @pk  status: Enum(g0, g1, g2, g3) @default(g0) }
entity Job "Job" { id: Int @pk  status: Enum(j0, j1, j2) @default(j0) }
relate(Gate, Key, N:1)
relate(Job, Gate, N:1)
usecase NewKey "NewKey"
creates(NewKey, Key)
usecase Turn "Turn"
transitions(Turn, Key.status, k0 -> k1)
usecase Snap "Snap"
transitions(Snap, Key.status, k1 -> k2)
usecase NewGate "NewGate"
creates(NewGate, Gate)
usecase Unbolt "Unbolt"
transitions(Unbolt, Gate.status, g0 -> g1)
usecase Swing "Swing"
transitions(Swing, Gate.status, g1 -> g2)
usecase Shut "Shut"
transitions(Shut, Gate.status, g2 -> g3)
usecase Submit "Submit"
creates(Submit, Job)
usecase Start "Start"
transitions(Start, Job.status, j0 -> j1)
usecase End "End"
transitions(End, Job.status, j1 -> j2)
usecase Lose "Lose"
transitions(Lose, Key.status, k2 -> k3)
condition Turned "Turned"
holds(Turned, Key.status == k1)
applies_to(Turned, Swing)
condition Open "Open"
holds(Open, Gate.status == g1)
applies_to(Open, Submit)
forbidden(Job, Job.status == j2, Job.status == j0)
property Ends leads_to(Job.status == j1, Job.status == j2).fair(End)
property Never always(Job.status != j2)
"#;

    fn units(n: &str) -> WorkBudget {
        n.parse().expect("a budget")
    }

    fn system() -> TransitionSystem {
        let bounds = Bounds::uniform(std::num::NonZeroU8::new(3).unwrap(), 5);
        TransitionSystem::build(&model_from(CHAIN), bounds, &Scope::ALL).ts
    }

    const RULE: [Target; 1] = [Target::Invariant(0)];

    /// The systems the rule and each property of `CHAIN` are decided on, within `most`.
    fn cones(
        ts: &TransitionSystem,
        caps: Caps,
        most: (&str, &str),
        cache: &QuotientCache,
    ) -> Vec<TransitionSystem> {
        let most = (units(most.0), units(most.1));
        let rule = (ts.target_cone(RULE[0]), Asks::Targets(&RULE));
        let properties =
            (0..ts.properties().len()).map(|i| (ts.property_cone(i), Asks::Property(i)));
        std::iter::once(rule)
            .chain(properties)
            .map(|(cone, asks)| {
                ts.cone_within(&cone, asks, caps, most, cache, &|_| (caps, Checks::All))
                    .0
            })
            .collect()
    }

    /// Whether the rule, `Ends` and `Never` hold on `cones`, each read off its own run.
    fn hold(ts: &TransitionSystem, cones: Vec<TransitionSystem>) -> [bool; 3] {
        let caps = Caps::VERIFY.without_views().with_cell_budget(false);
        let Ok([rule, ends, never]) = <[TransitionSystem; 3]>::try_from(cones) else {
            panic!("three checks");
        };
        let rule = match rule.decide_alone(ts, caps, &RULE, None) {
            crate::lifecycle::Alone::Decided(run) => run.diags.is_empty(),
            _ => panic!("the engine decides the rule's cone"),
        };
        let at = |sys: &TransitionSystem, name: &str| {
            (sys.properties().iter().position(|p| p.name == name)).expect("its property")
        };
        let i = at(&ends, "Ends");
        let ends = ends.run_live(caps).decide_liveness(i, Fairness::Plain);
        let i = at(&never, "Never");
        let never = never.run_property(i, caps).decide_property(i);
        let holds = |v: PropertyVerdict| match v {
            PropertyVerdict::Holds => true,
            PropertyVerdict::Violated(_) => false,
            v => panic!("not decided: {v:?}"),
        };
        [
            rule,
            holds(ends.1.expect("a certified verdict")),
            holds(never.expect("an always")),
        ]
    }

    /// Past the first limit every kind of check gets its cone unreduced, and the same verdict;
    /// a run that writes modules, a limit S stays within, and an attempt that does not end
    /// keep the reduced cone of `reduced_cone_in`.
    #[test]
    fn a_cone_is_decided_unreduced_only_where_reducing_it_costs_too_much() {
        let ts = system();
        let cache = QuotientCache::new();
        let reduced = |c: &TransitionSystem| c.reduction().is_some();
        let native = Caps::VERIFY.without_views().with_cell_budget(false);
        let within = |costly, whole| cones(&ts, native, (costly, whole), &cache);
        let small = within("1000000", "1000000");
        assert!(small.iter().all(reduced));
        assert_eq!(within("1", "1"), small);
        let whole = within("1", "1000000");
        assert!(!whole.iter().any(reduced));
        let modules = cones(&ts, native.with_cell_budget(true), ("1", "1000000"), &cache);
        assert!(modules.iter().all(reduced), "TLC checks the reduced cone");
        assert_eq!(hold(&ts, whole), [true, true, false]);
        assert_eq!(hold(&ts, small), [true, true, false]);
    }

    /// The engine spends 150,000 units on the S of `CHAIN` without its partition, and S has
    /// fewer states than that: BFS partitions it, and every cone keeps its reduction.
    #[test]
    fn an_s_the_engine_gave_up_on_is_partitioned_by_bfs_where_its_states_fit() {
        let ts = system();
        let cache = QuotientCache::new();
        let native = Caps::VERIFY.without_views().with_cell_budget(false);
        let kept = cones(&ts, native, ("150000", "1000000"), &cache);
        assert!(kept.iter().all(|c| c.reduction().is_some()));
        assert_eq!(hold(&ts, kept), [true, true, false]);
        let past = cones(&ts, native, ("60000", "1000000"), &cache);
        assert!(!past.iter().any(|c| c.reduction().is_some()));
    }
}
