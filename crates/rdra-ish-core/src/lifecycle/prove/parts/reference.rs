//! The reference twin of a set kept a part at a time (`parts`): the Houdini rounds over the
//! whole system in one z3 context, as they were before, with nothing left out
//! (`consecution::reference`). A `shadow` build runs them after the parts, on the same solvers
//! started over, and panics when a part kept another set of the candidates it tried. A lemma
//! that waits joins here when a rule of any part is open, there only for its own part's, so the
//! lemmas a part never tried are not compared.

use super::super::consecution::reference::{houdini, Rounds};
use super::super::encode::{Enc, Step, Unsupported};
use super::super::smt::Script;
use super::super::{restart, run_each, Candidate, Settled, Solver, SolverError};
use super::Part;

/// Holds what the parts kept, `settled`, to what the rounds over all of `cands` keep.
pub(in super::super) fn check<S: Solver + Send>(
    solvers: &mut [S],
    (enc, steps, initial): (&Enc, &[Step], &Result<Script, Unsupported>),
    (cands, wait): (&[Candidate], &[u8]),
    breaks: &dyn Fn(usize, &Candidate) -> bool,
    parts: &[Part],
    settled: &[Settled],
) -> Result<(), SolverError> {
    let literals = |stage: u8| {
        let mut s = Script::default();
        for (c, _) in cands.iter().zip(wait).filter(|(_, w)| **w == stage) {
            s.append(&c.activation);
        }
        s
    };
    let mut start = restart(enc, false);
    start.append(&literals(0));
    let last = wait.iter().copied().max().unwrap_or(0);
    let joining: Vec<Script> = (1..=last).map(literals).collect();
    let steps: Vec<Script> = steps.iter().map(|s| s.commands.clone()).collect();
    run_each(solvers, start.text())?;
    let whole = houdini(
        solvers,
        &Rounds {
            enc,
            cands,
            wait,
            initial,
            steps: &steps,
            joining: &joining,
            breaks,
        },
    )?;
    let mut differ: Vec<String> = Vec::new();
    for (part, s) in parts.iter().zip(settled) {
        for k in &s.tried {
            let (id, kept) = (part.ids[*k], s.kept.contains(k));
            if kept != whole.contains(id) {
                differ.push(format!(
                    "{:?}: kept {kept}, the reference fell for {:?}",
                    cands[id].origin, whole.fell[id]
                ));
            }
        }
    }
    assert!(
        differ.is_empty(),
        "shadow: a proof by parts kept another set than one over the whole system: {}",
        differ.join("; ")
    );
    crate::shadow::compared(crate::shadow::Twin::ProofParts);
    Ok(())
}
