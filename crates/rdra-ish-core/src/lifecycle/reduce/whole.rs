//! A cone decided unreduced, where reducing it costs more than deciding it
//! (docs/design/symbolic-engine.md, "A cone decided unreduced").

use super::*;
use crate::lifecycle::cone::Target;
use crate::lifecycle::explore::Checks;
use crate::lifecycle::symbolic;
use crate::lifecycle::work::WorkBudget;

/// What a cone's run answers (`TransitionSystem::cone_for`).
#[derive(Clone, Copy, Debug)]
pub enum Asks<'a> {
    /// These targets, which share the cone.
    Targets(&'a [Target]),
    /// `properties()[i]`.
    Property(usize),
}

impl TransitionSystem {
    /// The system `asks` are decided on: `reduced_cone_in`, or the cone unreduced where
    /// reducing it costs more than `symbolic::COSTLY` and the symbolic engine decides all of
    /// `asks` on the unreduced one within `symbolic::WHOLE`. The reduction is there for
    /// explicit BFS, whose cost follows the states; the engine's follows the diagram, which
    /// can be small where S has too many states to partition (docs/design/symbolic-engine.md,
    /// "A cone decided unreduced"). Only for caps that write no module
    /// (`Caps::cell_budget` off): TLC checks the cone BFS explores.
    ///
    /// Both limits count work, so the choice does not depend on the machine.
    pub fn cone_for(
        &self,
        cone: &Cone,
        asks: Asks,
        caps: Caps,
        cache: &QuotientCache,
    ) -> TransitionSystem {
        self.cone_within(
            cone,
            asks,
            caps,
            (symbolic::costly(caps), symbolic::whole(caps)),
            cache,
        )
    }

    /// `cone_for`, where the reduction may cost the first of `most` before the engine tries
    /// the cone unreduced, and that attempt the second.
    fn cone_within(
        &self,
        cone: &Cone,
        asks: Asks,
        caps: Caps,
        (costly, whole): (WorkBudget, WorkBudget),
        cache: &QuotientCache,
    ) -> TransitionSystem {
        let seeds: Vec<Seed> = match asks {
            Asks::Targets(ts) => ts.iter().map(|t| self.target_seed(*t)).collect(),
            Asks::Property(i) => vec![self.property_seed(i)],
        };
        let (sys, local) = self.cone_system(cone, seeds);
        let sys = sys.cut_to_classes(caps.class_cut).0;
        if no_reduce() {
            return sys;
        }
        // The engine takes no run with a deadline or with entity views.
        let engine = symbolic::enabled() && caps.deadline.is_none() && !caps.views;
        if engine && !caps.cell_budget {
            let held = Caps {
                s_costly: Some(costly),
                ..caps
            };
            match sys.reduced_noting(&local, held, cache, &mut false) {
                Ok((out, _)) => return out,
                Err(_) if self.decides_whole(&sys, asks, caps, whole) => return sys,
                Err(_) => {}
            }
        }
        sys.reduced_in(&local, caps, cache).0
    }

    /// Whether the engine decides `asks`, of this system, on `sys`, their cone unreduced,
    /// within `most`. The cone's own run decides them again: a run that stops where
    /// this one did not would leave a cone explicit BFS cannot finish, so the answer is asked
    /// for whole, not only the set.
    fn decides_whole(
        &self,
        sys: &TransitionSystem,
        asks: Asks,
        caps: Caps,
        most: WorkBudget,
    ) -> bool {
        let caps = Caps {
            work: Some(most),
            ..caps
        };
        match asks {
            Asks::Targets(targets) => {
                symbolic::decide(self, sys, caps, &Checks::All, targets, true).is_ok()
            }
            Asks::Property(i) => {
                let name = &self.properties()[i].name;
                let at = sys.properties().iter().position(|p| p.name == *name);
                at.is_some_and(
                    |at| match self.properties()[i].formula.kind().is_liveness() {
                        true => sys.live_on_set(at, caps),
                        false => {
                            symbolic::decide_property(sys, at, caps, symbolic::How::Guarded).is_ok()
                        }
                    },
                )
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
            .map(|(cone, asks)| ts.cone_within(&cone, asks, caps, most, cache))
            .collect()
    }

    /// Whether the rule, `Ends` and `Never` hold on `cones`, each read off its own run.
    fn hold(ts: &TransitionSystem, cones: Vec<TransitionSystem>) -> [bool; 3] {
        let caps = Caps::VERIFY.without_views().with_cell_budget(false);
        let Ok([rule, ends, never]) = <[TransitionSystem; 3]>::try_from(cones) else {
            panic!("three checks");
        };
        let rule = match rule.decide_alone(ts, caps, &RULE) {
            crate::lifecycle::Alone::Decided(run) => run.diags.is_empty(),
            _ => panic!("the engine decides the rule's cone"),
        };
        let at = |sys: &TransitionSystem, name: &str| {
            (sys.properties().iter().position(|p| p.name == name)).expect("its property")
        };
        let i = at(&ends, "Ends");
        let ends = ends
            .run_live(caps, true)
            .decide_liveness(i, Fairness::Plain);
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
}
