//! The parts of a system that a proof can take one at a time (#992, docs/theory/z3.md, "Parts").
//!
//! Two entities are in one part when a key, a candidate or an action reads or writes both, and
//! so is the clock with what is read or written beside it. No candidate and no step of one part
//! then names anything of another, so a check needs only its own part's declarations, steps and
//! candidates, and z3 instantiates no quantifier of the rest.
//!
//! The split goes by entity, not by var: a step declares a row of each entity it takes, and an
//! entity's vars share its existence.
//!
//! The parts take turns, each on every solver. Side by side, each on solvers of its own, they
//! took as long on a model of five samples and longer on clinic-ops and oidc-auth: how long a
//! part takes is not known before it runs, so solvers sat idle while the longest one ended.

use std::collections::BTreeMap;

use super::encode::{Enc, Nodes};
use super::smt::Script;
use super::Candidate;
use crate::lifecycle::cone::VarSet;
use crate::lifecycle::types::{Domain, EntId};
use crate::lifecycle::TransitionSystem;

#[cfg(all(feature = "shadow", not(kani)))]
pub(super) mod reference;

/// A part, with the candidates that read it.
pub(super) struct Part {
    pub nodes: Nodes,
    /// Each candidate's index among all of the round's, ascending.
    pub ids: Vec<usize>,
    pub cands: Vec<Candidate>,
    /// Per candidate, its stage (`mine::Mined::wait`).
    pub wait: Vec<u8>,
}

impl Part {
    /// Per action of the system, its step; empty for one of another part, which breaks no
    /// candidate of this one.
    pub(super) fn steps(&self, enc: &Enc) -> Vec<Script> {
        (enc.ts.actions().iter().zip(action_nodes(enc.ts)))
            .map(|(a, nodes)| match nodes.is_subset(&self.nodes) {
                true => enc.step(a).commands,
                false => Script::default(),
            })
            .collect()
    }
}

/// Per action, the entities (and the clock) its step names: its params', what its guards read,
/// and what it writes.
fn action_nodes(ts: &TransitionSystem) -> Vec<Nodes> {
    (ts.actions().iter())
        .map(|a| {
            let mut vars = ts.action_writes(a);
            for g in &a.guards {
                ts.pred_reads(&g.pred, &mut vars);
            }
            if let Some(each) = a.each() {
                ts.pred_reads(&each.matches, &mut vars);
                vars.extend(each.value_reads());
            }
            let params = a.params.iter().map(|p| Some(p.entity));
            nodes_of(ts, &vars).chain(params).collect()
        })
        .collect()
}

fn nodes_of<'a>(
    ts: &'a TransitionSystem,
    vars: &'a VarSet,
) -> impl Iterator<Item = Option<EntId>> + 'a {
    vars.iter().map(|v| ts.var_entity(*v))
}

/// Sets of nodes, those that share one merged.
#[derive(Default)]
struct Merged(Vec<Nodes>);

impl Merged {
    fn join(&mut self, mut nodes: Nodes) {
        if nodes.is_empty() {
            return;
        }
        self.0.retain_mut(|part| {
            let apart = part.is_disjoint(&nodes);
            if !apart {
                nodes.append(part);
            }
            apart
        });
        self.0.push(nodes);
    }
}

/// The entities and the clock, joined by the keys and the actions of the system.
fn system_nodes(ts: &TransitionSystem) -> Merged {
    let mut merged = Merged::default();
    for v in ts.var_ids() {
        let mut nodes = Nodes::from([ts.var_entity(v)]);
        if let Domain::Instance { parent, .. } = ts.var(v).domain {
            nodes.insert(Some(parent));
        }
        merged.join(nodes);
    }
    for nodes in action_nodes(ts) {
        merged.join(nodes);
    }
    merged
}

/// The parts some candidate reads, in the order of their first candidates. A candidate that
/// reads nothing is in a part of no entity.
pub(super) fn split(ts: &TransitionSystem, cands: &[Candidate], wait: &[u8]) -> Vec<Part> {
    let mut merged = system_nodes(ts);
    for c in cands {
        merged.join(nodes_of(ts, &c.reads).collect());
    }
    // Per merged set, by its first node; `None` for a candidate that reads nothing.
    let mut parts: BTreeMap<Option<Option<EntId>>, Part> = BTreeMap::new();
    for (k, c) in cands.iter().enumerate() {
        let read = nodes_of(ts, &c.reads).next();
        let nodes = read.and_then(|n| merged.0.iter().find(|part| part.contains(&n)));
        let part = parts
            .entry(nodes.and_then(|n| n.first().copied()))
            .or_insert_with(|| Part {
                nodes: nodes.cloned().unwrap_or_default(),
                ids: Vec::new(),
                cands: Vec::new(),
                wait: Vec::new(),
            });
        part.ids.push(k);
        part.cands.push(c.clone());
        part.wait.push(wait[k]);
    }
    let mut parts: Vec<Part> = parts.into_values().collect();
    parts.sort_by_key(|p| p.ids[0]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entities of each part, by name.
    fn parts_of(model: &str) -> Vec<Vec<String>> {
        let ts =
            crate::lifecycle::tests::system_from(model, crate::lifecycle::types::Bounds::VERIFY);
        let mut merged = system_nodes(&ts).0;
        merged.sort();
        (merged.iter())
            .map(|part| {
                (part.iter())
                    .map(|e| e.map_or("the clock".to_string(), |e| ts.entity(e).id.clone()))
                    .collect()
            })
            .collect()
    }

    const TWO: &str = "entity A \"a\" { id: Int @pk  s: Enum(x, y) @default(x) }\n\
        entity B \"b\" { id: Int @pk  s: Enum(x, y) @default(x) }\n\
        usecase Go \"go\"\nusecase Do \"do\"\n\
        transitions(Go, A.s, x -> y)\ntransitions(Do, B.s, x -> y)\n";

    #[test]
    fn entities_are_in_one_part_when_a_key_or_an_action_joins_them() {
        assert_eq!(parts_of(TWO), [["A"], ["B"]]);
        // The action writes A and reads B, though no rule reads both.
        let guarded =
            format!("{TWO}condition Ready \"r\"\nholds(Ready, B.s == y)\napplies_to(Ready, Go)\n");
        assert_eq!(parts_of(&guarded), [["A", "B"]]);
        let keyed = format!("{TWO}relate(A, B, 0..*:1)\n");
        assert_eq!(parts_of(&keyed), [["A", "B"]]);
    }
}
