//! The reference twin of what the Houdini rounds leave out (`consecution`): the rounds as they
//! were before, every step asked about every member it may break on every pass, under the
//! whole set. A `shadow` build runs them after the fast rounds, on the same solvers started
//! over, and panics when the two keep different sets.

use std::collections::BTreeSet;

use super::super::encode::{Enc, Frame, Unsupported};
use super::super::smt::Script;
use super::super::{activate, initiation, run_each, violated_each, Asked};
use super::super::{Candidate, Fall, Origin, Sat, Set, Solver, SolverError};
use crate::lifecycle::types::ActId;

/// What the rounds read (`prove_round`).
pub(in super::super) struct Rounds<'a> {
    pub enc: &'a Enc<'a>,
    pub cands: &'a [Candidate],
    pub wait: &'a [u8],
    pub initial: &'a Result<Script, Unsupported>,
    pub steps: &'a [Script],
    pub joining: &'a [Script],
    pub breaks: &'a dyn Fn(usize, &Candidate) -> bool,
}

/// Holds `fast`, the set the rounds kept, to the set these rounds keep.
pub(in super::super) fn check<S: Solver + Send>(
    solvers: &mut [S],
    start: &Script,
    rounds: &Rounds,
    fast: &Set,
) -> Result<(), SolverError> {
    run_each(solvers, start.text())?;
    let slow = houdini(solvers, rounds)?;
    let differ: Vec<String> = (0..rounds.cands.len())
        .filter(|k| fast.contains(*k) != slow.contains(*k))
        .map(|k| {
            let c = &rounds.cands[k];
            format!(
                "{:?}: kept {}, the reference fell for {:?}",
                c.origin,
                fast.contains(k),
                slow.fell[k]
            )
        })
        .collect();
    assert!(
        differ.is_empty(),
        "shadow: the Houdini rounds kept another set than the reference: {}",
        differ.join("; ")
    );
    crate::shadow::compared(crate::shadow::Twin::Consecution);
    Ok(())
}

/// The rounds with nothing left out, on solvers that were just sent the preamble.
pub(in super::super) fn houdini<'a, S: Solver + Send>(
    solvers: &mut [S],
    rounds: &Rounds<'a>,
) -> Result<Set<'a>, SolverError> {
    let Rounds {
        enc,
        cands,
        wait,
        initial,
        steps,
        joining,
        breaks,
    } = *rounds;
    let last = wait.iter().copied().max().unwrap_or(0);
    let members = |t: u8| -> Vec<usize> { (0..cands.len()).filter(|k| wait[*k] == t).collect() };
    let mut set = Set {
        fell: vec![None; cands.len()],
        wait,
        joined: 0,
    };
    initiation(solvers, enc, cands, &members(0), initial, &mut set.fell)?;

    // The lemmas that wait: most models prove every rule without them, and they are many.
    let at_start: BTreeSet<usize> = (0..cands.len())
        .filter(|k| set.fell[*k].is_some())
        .collect();
    // Consecution, until a round removes nothing: the kept set is then inductive. When a rule
    // fell after initiation, the next lemmas that wait join, the rules that fell come back
    // (the set that broke one lacked them), and it runs once more.
    loop {
        loop {
            let before = set.fallen();
            for (a, step) in steps.iter().enumerate() {
                let hit: Vec<usize> = (0..cands.len())
                    .filter(|k| set.contains(*k) && breaks(a, &cands[*k]))
                    .collect();
                if hit.is_empty() {
                    continue;
                }
                // The set is asserted once for the step, so a candidate that falls here
                // still stands for the step's other checks, on one solver or on several.
                let mut scope = step.clone();
                let all: Vec<usize> = (0..cands.len()).filter(|k| set.contains(*k)).collect();
                scope.append(&activate(cands, &all));
                let answers =
                    violated_each(solvers, enc, cands, &hit, &scope, Asked::Whole, Frame::Post)?;
                for (k, (sat, _)) in hit.into_iter().zip(answers) {
                    let fall = match sat {
                        Sat::Unsat => continue,
                        Sat::Sat => Fall::Step(ActId::at_index(a)),
                        Sat::Unknown => Fall::GaveUp(Some(ActId::at_index(a))),
                    };
                    set.fell[k] = Some(fall);
                }
            }
            if set.fallen() == before {
                break;
            }
        }
        let open = cands.iter().enumerate().any(|(k, c)| {
            matches!(c.origin, Origin::Rule(_)) && set.fell[k].is_some() && !at_start.contains(&k)
        });
        // The next wait with a lemma that holds initially joins; none left ends the proof.
        let mut joins = false;
        while open && !joins && set.joined < last {
            set.joined += 1;
            let these = members(set.joined);
            if these.is_empty() {
                continue;
            }
            run_each(solvers, joining[usize::from(set.joined) - 1].text())?;
            initiation(solvers, enc, cands, &these, initial, &mut set.fell)?;
            joins = these.iter().any(|k| set.fell[*k].is_none());
        }
        if !joins {
            break;
        }
        for (k, c) in cands.iter().enumerate() {
            if matches!(c.origin, Origin::Rule(_)) && !at_start.contains(&k) {
                set.fell[k] = None;
            }
        }
    }
    Ok(set)
}
