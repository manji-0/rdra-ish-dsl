//! What the service must keep running (#338): `verify` reads a liveness property on the runs
//! where nothing that can run waits for ever, and no type or transaction gives that.

use rdra_ish_core::business_flow::buc_use_cases;
use rdra_ish_core::location::LocatedSpan;
use rdra_ish_core::model::{NodeRef, RelKind, TemporalFormula, UseCaseKey};
use rdra_ish_core::SemanticModel;

use super::ir::{Obligation, ObligationSubject, UseCaseDecl};
use super::one_line;

/// `Fair_<Property>` per `eventually` and `leads_to`, and `Timer_<Timer>` per timer that starts
/// a use case that writes. `usecases` have their actions.
pub(super) fn obligations(
    model: &SemanticModel,
    usecases: &[UseCaseDecl],
    site: &dyn Fn(&LocatedSpan) -> Option<String>,
) -> Vec<Obligation> {
    let id = |uc: UseCaseKey| model.use_cases[uc].id.clone();
    let mut out = Vec::new();
    for p in &model.temporal_properties {
        if !matches!(
            p.formula,
            TemporalFormula::Eventually(_) | TemporalFormula::LeadsTo { .. }
        ) {
            continue;
        }
        let fair: Vec<String> = p.fair.iter().map(|uc| id(*uc)).collect();
        let what = if fair.is_empty() {
            "while some use case can run, one does: a service that stops with work left breaks it"
                .to_string()
        } else {
            format!(
                "a use case it names ({}) that can run on a row, and stays able to, runs on that row in the end: start it again after a failure or a restart (a queue with retries, a scheduler, or a list a person works off), and leave no row out",
                fair.join(", ")
            )
        };
        out.push(Obligation {
            name: format!("Fair_{}", p.id),
            subject: ObligationSubject {
                usecases: fair,
                ..ObligationSubject::of("fairness")
            },
            checked: false,
            text: format!(
                "the property {} (\"{}\") holds only where {what}.",
                p.id,
                one_line(&p.label)
            ),
            site: p.site.as_ref().and_then(site),
        });
    }
    for (key, timer) in &model.timers {
        let mut starts: Vec<String> = Vec::new();
        let mut at = None;
        for r in &model.relations {
            if r.kind != RelKind::Triggers || r.from != NodeRef::Timer(key) {
                continue;
            }
            let ucs = match r.to {
                NodeRef::UseCase(uc) => vec![uc],
                NodeRef::Buc(buc) => buc_use_cases(model, buc),
                _ => continue,
            };
            for uc in ucs.into_iter().map(id) {
                let writes = usecases.iter().any(|u| u.id == uc && !u.actions.is_empty());
                if writes && !starts.contains(&uc) {
                    starts.push(uc);
                    at = at.or_else(|| r.site.as_ref().and_then(site));
                }
            }
        }
        if starts.is_empty() {
            continue;
        }
        out.push(Obligation {
            name: format!("Timer_{}", timer.id),
            text: format!(
                "the timer {} (\"{}\") is a scheduler of the service, which starts {} on each row whose time has come, and again after a failure or a missed firing. The functions check only the conditions the model states: a time that the timer's label alone gives is the scheduler's to check.",
                timer.id,
                one_line(&timer.label),
                starts.join(", ")
            ),
            subject: ObligationSubject {
                usecases: starts,
                ..ObligationSubject::of("timer")
            },
            checked: false,
            site: at,
        });
    }
    out
}
