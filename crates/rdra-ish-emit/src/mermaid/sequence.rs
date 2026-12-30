//! The シーケンス図 (`--kind sequence`): what one use case does, in order. The starter calls
//! the screen, the screen calls each control, the guards decide whether the work runs, each
//! control reads and writes its entities one transaction at a time, and the events it raises
//! reach the external systems and the controls of the use cases they trigger.

use super::omitted_linked_kinds;
use super::robustness::controls_of;
use super::usecase::scoped_use_cases;
use crate::diagram_common::{contract_id, reachable_for_scope, Diagram, Header, NodeScope};
use crate::{EmitError, Emitter, Scope, View};
use rdra_ish_core::analysis::{applied_bodies, condition_body_display};
use rdra_ish_core::business_flow::{buc_use_cases, bucs_of_use_case};
use rdra_ish_core::model::{
    EffectValue, EntityKey, NodeRef, RelKind, SemanticModel, SetValue, TimeBase, UseCaseKey,
};
use rdra_ish_core::{
    actors_for_usecase, infer_usecase_transactions, screen_navigations, triggered_use_cases,
    TxGroup, TxKind, UsecaseTx,
};
use std::collections::HashSet;

pub struct SequenceMermaidEmitter;

/// Text safe in a participant alias, a message, or an `alt` line: `;` ends a statement.
fn text(raw: &str) -> String {
    raw.replace(';', ",")
        .replace('"', "#quot;")
        .replace('\n', " ")
}

fn label(model: &SemanticModel, node: &NodeRef) -> String {
    text(model.node_label(node).unwrap_or_default())
}

fn effect_value(value: &EffectValue) -> String {
    match value {
        EffectValue::EnumVariant(variant) => variant.clone(),
        EffectValue::Bool(flag) => flag.to_string(),
        EffectValue::Int(number) => number.to_string(),
        EffectValue::Present => "set".to_string(),
        EffectValue::Null => "null".to_string(),
    }
}

/// What the use case does to `entity` on a write: the operation, the lifecycle moves, and
/// the other columns it sets.
fn write_label(
    model: &SemanticModel,
    usecase: UseCaseKey,
    entity: EntityKey,
    operation: &str,
) -> String {
    let transitions: Vec<_> = model
        .state_transitions
        .iter()
        .filter(|t| t.usecase == usecase && t.entity == entity)
        .collect();
    let chosen = choices(model, usecase, entity);
    let mut parts: Vec<String> = transitions
        .iter()
        .filter(|t| {
            !chosen
                .iter()
                .any(|(column, from, _)| *column == t.column && *from == t.from)
        })
        .map(|t| {
            format!(
                "{} {} -> {}{}",
                t.column,
                model.value_display(entity, &t.column, &t.from),
                model.value_display(entity, &t.column, &t.to),
                arm_guard(model, t)
            )
        })
        .collect();
    parts.extend(
        model
            .column_effects
            .iter()
            .filter(|e| e.origin == usecase && e.entity == entity)
            .filter(|e| !transitions.iter().any(|t| t.column == e.column))
            .map(|e| {
                let set = match &e.value {
                    SetValue::Value(v) => format!("{}={}", e.column, effect_value(v)),
                    SetValue::Copy(source) => format!(
                        "{}={}.{}",
                        e.column, model.entities[source.entity].id, source.column
                    ),
                    SetValue::Add(k) => format!(
                        "{}={}{}",
                        e.column,
                        e.column,
                        SetValue::offset_text(*k).replace(' ', "")
                    ),
                    SetValue::AddColumn {
                        base,
                        amount,
                        minus,
                    } => format!(
                        "{}={}{}{}.{}",
                        e.column,
                        base.as_ref().map_or_else(
                            || e.column.clone(),
                            |b| format!("{}.{}", model.entities[b.entity].id, b.column)
                        ),
                        if *minus { '-' } else { '+' },
                        model.entities[amount.entity].id,
                        amount.column
                    ),
                    SetValue::Time { base, shift } => format!(
                        "{}={}{}",
                        e.column,
                        match base {
                            TimeBase::Now => "now".to_string(),
                            TimeBase::Own => e.column.clone(),
                            TimeBase::Column(c) =>
                                format!("{}.{}", model.entities[c.entity].id, c.column),
                        },
                        shift.map_or_else(String::new, |d| d.offset_text().replace(' ', ""))
                    ),
                };
                // A `sets(..).when(Cond)` value, with its guard as a `chooses` value shows it.
                match e.guard {
                    Some(ck) => format!("{set} [{}]", model.conditions[ck].label),
                    None => set,
                }
            }),
    );
    // A `chooses`: the actor picks one of the variation's values, or of the listed ones, or
    // gives a value of the column's type.
    parts.extend(
        model
            .column_choices
            .iter()
            .filter(|c| c.origin == usecase && c.entity == entity)
            .map(|c| match chosen_values(model, c) {
                // The caller gives a value of a type with no values to list.
                none if none.is_empty() => format!("{} = input", c.column),
                values => format!("{} in ({})", c.column, values.join(", ")),
            }),
    );
    if parts.is_empty() {
        operation.to_string()
    } else {
        text(&format!("{operation} {}", parts.join(", ")))
    }
}

/// The values a `chooses` lets the actor pick, by their labels: every value of the variation,
/// or the listed ones in declaration order, each with ` [label]` of its own `.when(Cond)` (UML
/// guard notation, as for an arm). A value listed twice is enabled by either line: an
/// unguarded line drops the guard, guarded lines join theirs with ` or `.
fn chosen_values(model: &SemanticModel, c: &rdra_ish_core::model::ColumnChoice) -> Vec<String> {
    let entity = c.entity;
    if c.values.is_empty() {
        return model.entities[entity]
            .columns
            .iter()
            .find(|col| col.name == c.column)
            .and_then(|col| model.column_values(col))
            .unwrap_or_default()
            .iter()
            .map(|v| model.value_display(entity, &c.column, v).to_string())
            .collect();
    }
    // Each value once: its guards' labels, `None` once an unguarded line enables it.
    let mut values: Vec<(&str, Option<Vec<&str>>)> = Vec::new();
    for v in &c.values {
        let label = v.guard.map(|ck| model.conditions[ck].label.as_str());
        match values.iter_mut().find(|(name, _)| *name == v.value) {
            Some((_, guards)) => match (guards.as_mut(), label) {
                (Some(gs), Some(l)) if !gs.contains(&l) => gs.push(l),
                (Some(_), None) => *guards = None,
                _ => {}
            },
            None => values.push((&v.value, label.map(|l| vec![l]))),
        }
    }
    values
        .into_iter()
        .map(|(v, guards)| {
            let shown = model.value_display(entity, &c.column, v);
            match guards {
                Some(gs) => format!("{shown} [{}]", gs.join(" or ")),
                None => shown.to_string(),
            }
        })
        .collect()
}

/// ` [label]` of an arm's own `.when(Cond)`, or nothing (UML guard notation, as the state
/// diagram writes it).
fn arm_guard(model: &SemanticModel, t: &rdra_ish_core::StateTransition) -> String {
    t.guard
        .map(|ck| format!(" [{}]", model.conditions[ck].label))
        .unwrap_or_default()
}

/// A choice on one column from one state: `(column, from, [(to, arm guard)])`.
type Choice = (String, String, Vec<(String, String)>);

/// The use case's choices on `entity`: each `(column, from)` with more than one arm, and the
/// `to` of each arm in declaration order with its own guard. One run takes one arm.
fn choices(model: &SemanticModel, usecase: UseCaseKey, entity: EntityKey) -> Vec<Choice> {
    let mut groups: Vec<Choice> = Vec::new();
    for t in model
        .state_transitions
        .iter()
        .filter(|t| t.usecase == usecase && t.entity == entity)
    {
        let arm = (t.to.clone(), arm_guard(model, t));
        match groups
            .iter_mut()
            .find(|(column, from, _)| *column == t.column && *from == t.from)
        {
            Some((_, _, tos)) => {
                if !tos.iter().any(|(to, _)| *to == t.to) {
                    tos.push(arm);
                }
            }
            None => groups.push((t.column.clone(), t.from.clone(), vec![arm])),
        }
    }
    groups.retain(|(_, _, tos)| tos.len() > 1);
    groups
}

/// The guards of the use case: each applied condition with a `holds` body, then the `from`
/// states of each transitioned column, each named once.
fn guards(model: &SemanticModel, usecase: UseCaseKey) -> Vec<String> {
    let conditions: Vec<String> = applied_bodies(model)
        .into_iter()
        .filter(|b| b.usecase == usecase)
        .map(|b| {
            let condition = b.cond;
            let name = &model.conditions[condition].label;
            match condition_body_display(model, condition) {
                Some(body) => format!("{name}: {body}"),
                None => name.clone(),
            }
        })
        .collect();
    // A condition that already says `Entity.column == from` makes the same state guard redundant.
    let mut froms: Vec<(EntityKey, &str, Vec<String>)> = Vec::new();
    for t in model
        .state_transitions
        .iter()
        .filter(|t| t.usecase == usecase)
    {
        let from = model
            .value_display(t.entity, &t.column, &t.from)
            .to_string();
        match froms
            .iter_mut()
            .find(|(e, column, _)| *e == t.entity && *column == t.column)
        {
            Some((_, _, values)) => {
                if !values.contains(&from) {
                    values.push(from);
                }
            }
            None => froms.push((t.entity, &t.column, vec![from])),
        }
    }
    let states = froms
        .into_iter()
        .map(|(entity, column, values)| {
            let column = format!("{}.{column}", model.entities[entity].id);
            match &values[..] {
                [one] => format!("{column} == {one}"),
                many => format!("{column} in ({})", many.join(", ")),
            }
        })
        .filter(|said| !conditions.iter().any(|condition| condition.contains(said)));
    conditions
        .iter()
        .cloned()
        .chain(states)
        .map(|guard| text(&guard))
        .collect()
}

/// The participants in the order the diagram lists them: starters, screen, controls,
/// entities, then the controls and external systems an event reaches.
#[derive(Default)]
struct Participants(Vec<(u8, NodeRef)>);

impl Participants {
    fn add(&mut self, rank: u8, node: &NodeRef) {
        if !self.0.iter().any(|(_, seen)| seen == node) {
            self.0.push((rank, node.clone()));
        }
    }

    fn ordered(mut self) -> Vec<NodeRef> {
        self.0.sort_by_key(|(rank, _)| *rank);
        self.0.into_iter().map(|(_, node)| node).collect()
    }
}

/// The lines of the diagram body, each with the indent of the block it sits in.
struct Script<'a> {
    model: &'a SemanticModel,
    lines: Vec<String>,
    depth: usize,
}

impl Script<'_> {
    fn push(&mut self, line: String) {
        self.lines
            .push(format!("{}{line}", "  ".repeat(self.depth + 1)));
    }

    fn send(&mut self, from: &NodeRef, arrow: &str, to: &NodeRef, message: &str) {
        let id = |node: &NodeRef| contract_id(self.model, node).unwrap_or_default();
        self.push(format!("{} {arrow} {}: {message}", id(from), id(to)));
    }

    fn note(&mut self, over: &NodeRef, message: &str) {
        let id = contract_id(self.model, over).unwrap_or_default();
        self.push(format!("Note over {id}: {message}"));
    }
}

/// How the actor moves through the screens of one use case: the `navigates(A, B).via(UC)`
/// edges, read as one walk and the edges the walk leaves out.
struct ScreenWalk {
    /// The walk, in the order the actor takes its edges: from `start`, at each screen the first
    /// edge out of it in declaration order not yet taken, until no untaken edge leaves the
    /// screen it is on. A cycle ends when the walk is back on a screen whose edges out are
    /// all taken.
    walk: Vec<(NodeRef, NodeRef)>,
    /// The edges the walk does not take (a branch, or a part not connected to the walk), in
    /// declaration order.
    rest: Vec<(NodeRef, NodeRef)>,
}

impl ScreenWalk {
    /// The screen the actor starts on: the first screen, in declaration order of the edges,
    /// that no edge enters, or the `from` of the first edge when every screen is entered.
    fn start(&self) -> &NodeRef {
        &self.walk[0].0
    }

    /// The screen the actor is on after `n` edges of the walk.
    fn at(&self, n: usize) -> &NodeRef {
        match n {
            0 => self.start(),
            n => &self.walk[n - 1].1,
        }
    }

    /// Where the use case calls its controls: after the last visit of `calling`, the first
    /// screen the use case displays, or at the end of the walk when the walk never visits it.
    /// The edges before that point come before the call, the rest after the reply.
    fn call_at(&self, calling: Option<&NodeRef>) -> usize {
        (0..=self.walk.len())
            .rev()
            .find(|&n| Some(self.at(n)) == calling)
            .unwrap_or(self.walk.len())
    }
}

/// The walk of the use case's `.via(UC)` navigations, or `None` when it has none. Each distinct
/// `(from, to)` pair counts once, and every one is either on the walk or in `rest`.
fn screen_walk(model: &SemanticModel, usecase: UseCaseKey) -> Option<ScreenWalk> {
    let mut edges: Vec<(NodeRef, NodeRef)> = Vec::new();
    for nav in screen_navigations(model) {
        let edge = (NodeRef::Screen(nav.from), NodeRef::Screen(nav.to));
        if nav.via == Some(usecase) && !edges.contains(&edge) {
            edges.push(edge);
        }
    }
    let start = edges
        .iter()
        .map(|(from, _)| from)
        .find(|screen| !edges.iter().any(|(_, to)| to == *screen))
        .unwrap_or(&edges.first()?.0)
        .clone();
    let mut taken = vec![false; edges.len()];
    let mut walk = Vec::new();
    let mut at = start;
    while let Some(i) = (0..edges.len()).find(|&i| !taken[i] && edges[i].0 == at) {
        taken[i] = true;
        walk.push(edges[i].clone());
        at = edges[i].1.clone();
    }
    let rest = edges
        .into_iter()
        .zip(taken)
        .filter(|(_, taken)| !taken)
        .map(|(edge, _)| edge)
        .collect();
    Some(ScreenWalk { walk, rest })
}

/// The use case's transactions in transaction order, each with its step number when the
/// lifecycle splits the use case: as `lifecycle/build/actions.rs` does, a transaction counts
/// when it writes an entity that is not published, and the transactions are numbered from 1
/// only when more than one counts. A transaction of published rows alone has no number.
fn transaction_steps(
    model: &SemanticModel,
    tx: Option<&UsecaseTx>,
) -> Vec<(TxGroup, Option<usize>)> {
    let groups: Vec<&TxGroup> = tx.into_iter().flat_map(UsecaseTx::groups).collect();
    let counts = |g: &TxGroup| {
        g.ordered_writes
            .iter()
            .any(|w| !model.publication.is_published(w.entity))
    };
    let split = groups.iter().filter(|g| counts(g)).count() > 1;
    let mut k = 0;
    groups
        .into_iter()
        .map(|g| {
            let step = (split && counts(g)).then(|| {
                k += 1;
                k
            });
            (g.clone(), step)
        })
        .collect()
}

/// The controls of a use case in the order its sequence plays them, with its transactions
/// ([`transaction_steps`]). A split use case enters at the control of its first transaction
/// and lists its controls in the order its transactions run, then the ones that only read;
/// any other keeps the order of `robustness`.
fn played_controls(
    model: &SemanticModel,
    usecase_key: UseCaseKey,
) -> (Vec<NodeRef>, Vec<(TxGroup, Option<usize>)>) {
    let usecase = NodeRef::UseCase(usecase_key);
    let controls = controls_of(model, std::slice::from_ref(&usecase))
        .into_iter()
        .next()
        .map(|(_, own)| own)
        .unwrap_or_default();
    let transactions = infer_usecase_transactions(model)
        .into_iter()
        .find(|tx| tx.usecase == usecase_key);
    let steps = transaction_steps(model, transactions.as_ref());
    if !steps.iter().any(|(_, step)| step.is_some()) {
        return (controls, steps);
    }
    let mut ordered: Vec<NodeRef> = Vec::new();
    for (group, _) in &steps {
        let control = group_control(group, &usecase);
        if !ordered.contains(&control) {
            ordered.push(control);
        }
    }
    let readers: Vec<NodeRef> = controls
        .into_iter()
        .filter(|c| !ordered.contains(c))
        .collect();
    ordered.extend(readers);
    (ordered, steps)
}

/// The control that makes a transaction's writes: its API, or the use case for direct writes.
fn group_control(group: &TxGroup, usecase: &NodeRef) -> NodeRef {
    match group.ordered_writes.first().and_then(|w| w.via_api) {
        Some(api) => NodeRef::Api(api),
        None => usecase.clone(),
    }
}

/// The note over step `k` of a split use case: `transaction k of UC`, as `check` and `verify`
/// name the step, then `k of n` and why its writes commit together.
fn step_label(k: usize, n: usize, usecase_id: &str, kind: TxKind) -> String {
    let why = match kind {
        TxKind::Api => ", API atomic boundary",
        TxKind::Fk => ", inferred from FK",
        TxKind::Isolated => "",
    };
    text(&format!(
        "transaction {k} of {usecase_id} ({k} of {n}{why})"
    ))
}

/// The entities `control` reads, each once in declaration order.
fn draw_reads(
    model: &SemanticModel,
    control: &NodeRef,
    participants: &mut Participants,
    script: &mut Script,
) {
    let mut read: Vec<&NodeRef> = Vec::new();
    for rel in &model.relations {
        if rel.kind == RelKind::Reads
            && rel.from == *control
            && matches!(rel.to, NodeRef::Entity(_))
            && !read.contains(&&rel.to)
        {
            read.push(&rel.to);
        }
    }
    for entity in read {
        participants.add(3, entity);
        script.send(control, "->>", entity, "read");
    }
}

/// The writes of one transaction, from `control`, each with an `alt` per choice of target.
fn draw_writes(
    model: &SemanticModel,
    usecase_key: UseCaseKey,
    control: &NodeRef,
    group: &TxGroup,
    participants: &mut Participants,
    script: &mut Script,
) {
    for write in &group.ordered_writes {
        let entity = NodeRef::Entity(write.entity);
        participants.add(3, &entity);
        let message = write_label(model, usecase_key, write.entity, write.kind.label());
        script.send(control, "->>", &entity, &message);
        for (column, from, tos) in choices(model, usecase_key, write.entity) {
            let shown = |v: &str| model.value_display(write.entity, &column, v).to_string();
            for (i, (to, guard)) in tos.iter().enumerate() {
                let keyword = if i == 0 { "alt" } else { "else" };
                if i > 0 {
                    script.depth -= 1;
                }
                script.push(format!(
                    "{keyword} {}",
                    text(&format!(
                        "{column} {} -> {}{guard}",
                        shown(&from),
                        shown(to)
                    ))
                ));
                script.depth += 1;
                script.send(
                    control,
                    "->>",
                    &entity,
                    &text(&format!("{column} = {}", shown(to))),
                );
            }
            script.depth -= 1;
            script.push("end".to_string());
        }
    }
}

fn raisers_of(model: &SemanticModel, event: &NodeRef) -> Vec<NodeRef> {
    let mut raisers: Vec<NodeRef> = model
        .relations
        .iter()
        .filter(|rel| rel.kind == RelKind::Raises && rel.to == *event)
        .map(|rel| rel.from.clone())
        .collect();
    raisers.dedup();
    raisers
}

/// One use case's messages, appended to `script`, with its participants: who starts it, its
/// screen and controls, the guards, the reads and writes, and the events it raises. Returns
/// the participant the use case enters at.
fn play(
    model: &SemanticModel,
    usecase_key: UseCaseKey,
    event_scope: Option<&NodeScope>,
    participants: &mut Participants,
    script: &mut Script,
) -> Option<NodeRef> {
    let usecase = NodeRef::UseCase(usecase_key);
    let (controls, steps) = played_controls(model, usecase_key);
    let split = steps.iter().any(|(_, step)| step.is_some());
    let first = controls.first();
    let uc_label = label(model, &usecase);
    let reaching = |rel_to: &NodeRef| {
        model
            .relations
            .iter()
            .filter(|rel| rel.kind == RelKind::Triggers && rel.to == *rel_to)
            .filter(|rel| event_scope.is_none_or(|scope| scope.contains(&rel.from)))
            .map(|rel| rel.from.clone())
            .collect::<Vec<_>>()
    };

    // Who starts the use case: its performers, or what triggers it.
    let triggered = triggered_use_cases(model).contains(&usecase_key);
    let performers: Vec<NodeRef> = actors_for_usecase(model, usecase_key)
        .into_iter()
        .map(NodeRef::Actor)
        .collect();
    let mut triggers: Vec<_> = if triggered {
        reaching(&usecase)
    } else {
        Vec::new()
    };
    if event_scope.is_some() {
        for buc in bucs_of_use_case(model, usecase_key) {
            triggers.extend(reaching(&NodeRef::Buc(buc)));
        }
    }
    let mut starters: Vec<(NodeRef, NodeRef)> = Vec::new();
    for trigger in &triggers {
        match trigger {
            NodeRef::Event(_) => starters.extend(
                raisers_of(model, trigger)
                    .into_iter()
                    .filter(|raiser| event_scope.is_none_or(|scope| scope.contains(raiser)))
                    .map(|raiser| (raiser, trigger.clone())),
            ),
            _ => starters.push((trigger.clone(), trigger.clone())),
        }
    }
    starters.sort_by_key(|(from, _)| contract_id(model, from));
    starters.dedup();

    // The screen that calls the controls: where the use case's navigations end, else the
    // first screen it displays.
    let displayed = model
        .relations
        .iter()
        .find(|rel| rel.kind == RelKind::Displays && rel.from == usecase)
        .map(|rel| rel.to.clone());
    let walk = screen_walk(model, usecase_key);
    // How many edges of the walk come before the call; the rest follow the reply.
    let call_at = walk.as_ref().map(|w| w.call_at(displayed.as_ref()));
    let screen = match (&walk, call_at) {
        (Some(walk), Some(n)) => Some(walk.at(n).clone()),
        _ => displayed,
    };

    for node in performers
        .iter()
        .chain(starters.iter().map(|(from, _)| from))
    {
        participants.add(0, node);
    }
    match &walk {
        Some(walk) => {
            for (from, to) in walk.walk.iter().chain(&walk.rest) {
                participants.add(1, from);
                participants.add(1, to);
            }
        }
        None => {
            if let Some(screen) = &screen {
                participants.add(1, screen);
            }
        }
    }
    for control in &controls {
        participants.add(2, control);
    }

    let entry = walk
        .as_ref()
        .map(ScreenWalk::start)
        .or(screen.as_ref())
        .or(first);
    if let Some(entry) = entry {
        for actor in &performers {
            script.send(actor, "->>", entry, &uc_label);
        }
    }
    // The actor moves along the walk up to the call.
    if let (Some(walk), Some(n)) = (&walk, call_at) {
        for (from, to) in &walk.walk[..n] {
            script.send(from, "->>", to, &label(model, to));
        }
    }
    if let Some(control) = first {
        for (from, event) in &starters {
            script.send(from, "->>", control, &label(model, event));
        }
    }
    if let (Some(screen), Some(control)) = (&screen, first) {
        let call = if *control == usecase {
            uc_label.clone()
        } else {
            label(model, control)
        };
        script.send(screen, "->>", control, &call);
    }

    // Whoever receives the reply: the screen, else the first starter.
    let caller = screen
        .clone()
        .or_else(|| performers.first().cloned())
        .or_else(|| starters.first().map(|(from, _)| from.clone()));

    let guard_texts = guards(model, usecase_key);
    let guarded = !guard_texts.is_empty();
    if guarded {
        script.push(format!("alt {}", guard_texts.join(" and ")));
        script.depth += 1;
    }

    if split {
        // One transaction after another, in the order the lifecycle runs them: the screen
        // calls each control when its first transaction starts, after the controls that only
        // read, and a note numbers each transaction as `check` and `verify` name it.
        let id = &model.use_cases[usecase_key].id;
        let total = steps.iter().filter(|(_, step)| step.is_some()).count();
        let mut called: Vec<&NodeRef> = first.into_iter().collect();
        let mut read: Vec<NodeRef> = Vec::new();
        let writers: Vec<NodeRef> = steps
            .iter()
            .map(|(group, _)| group_control(group, &usecase))
            .collect();
        for control in controls.iter().filter(|c| !writers.contains(c)) {
            if let Some(screen) = screen.as_ref().filter(|_| !called.contains(&control)) {
                script.send(screen, "->>", control, &label(model, control));
                called.push(control);
            }
            draw_reads(model, control, participants, script);
            read.push(control.clone());
        }
        for ((group, step), control) in steps.iter().zip(&writers) {
            if let Some(screen) = screen.as_ref().filter(|_| !called.contains(&control)) {
                script.send(screen, "->>", control, &label(model, control));
                called.push(control);
            }
            match step {
                Some(k) => script.note(control, &step_label(*k, total, id, group.kind)),
                None => {
                    if let Some(frame) = group.kind.frame_label() {
                        script.note(control, frame);
                    }
                }
            }
            if !read.contains(control) {
                draw_reads(model, control, participants, script);
                read.push(control.clone());
            }
            draw_writes(model, usecase_key, control, group, participants, script);
        }
    } else {
        if let Some(screen) = &screen {
            for control in controls.iter().skip(1) {
                script.send(screen, "->>", control, &label(model, control));
            }
        }
        for control in &controls {
            let own_api = match control {
                NodeRef::Api(key) => Some(*key),
                _ => None,
            };
            draw_reads(model, control, participants, script);
            for (group, _) in steps.iter().filter(|(g, _)| {
                g.ordered_writes
                    .first()
                    .is_some_and(|write| write.via_api == own_api)
            }) {
                if let Some(frame) = group.kind.frame_label() {
                    script.note(control, frame);
                }
                draw_writes(model, usecase_key, control, group, participants, script);
            }
        }
    }

    // The events the use case raises, and the controls and systems they reach.
    if let Some(control) = first {
        for raise in model
            .relations
            .iter()
            .filter(|rel| rel.kind == RelKind::Raises && rel.from == usecase)
        {
            let event = label(model, &raise.to);
            let targets: Vec<NodeRef> = model
                .relations
                .iter()
                .filter(|rel| rel.kind == RelKind::Triggers && rel.from == raise.to)
                .flat_map(|rel| match &rel.to {
                    NodeRef::UseCase(target) => played_controls(model, *target)
                        .0
                        .into_iter()
                        .take(1)
                        .collect(),
                    NodeRef::Buc(buc) if event_scope.is_some() => buc_use_cases(model, *buc)
                        .into_iter()
                        .filter_map(|target| played_controls(model, target).0.into_iter().next())
                        .collect(),
                    target @ NodeRef::ExtSystem(_) => vec![target.clone()],
                    _ => Vec::new(),
                })
                .collect();
            if targets.is_empty() {
                script.note(control, &format!("raises {event}"));
            }
            for target in &targets {
                participants.add(4, target);
                script.send(control, "-)", target, &event);
            }
        }
    }

    if let (Some(control), Some(caller)) = (first, &caller) {
        script.send(control, "-->>", caller, "done");
    }
    // The edges of the walk after the call: where the actor goes once the use case is done,
    // then, as an `opt`, the edges the walk leaves out (a branch, or an edge off the walk).
    if let (Some(walk), Some(n)) = (&walk, call_at) {
        for (from, to) in &walk.walk[n..] {
            script.send(from, "->>", to, &label(model, to));
        }
        if !walk.rest.is_empty() {
            script.push("opt other navigation".to_string());
            script.depth += 1;
            for (from, to) in &walk.rest {
                script.send(from, "->>", to, &label(model, to));
            }
            script.depth -= 1;
            script.push("end".to_string());
        }
    }
    if guarded {
        script.depth -= 1;
        script.push("else guard fails".to_string());
        script.depth += 1;
        match (first, &caller) {
            (Some(control), Some(caller)) => script.send(control, "-->>", caller, "rejected"),
            (Some(control), None) => script.note(control, "rejected"),
            _ => {}
        }
        script.depth -= 1;
        script.push("end".to_string());
    }

    entry.cloned().or(caller)
}

/// The use cases a sequence diagram draws, in the order it plays them: one named use case,
/// or the use cases of the named BUCs in the order the model first places them (`contains`
/// or a step's `covers`), each after the use cases whose events trigger it.
fn played(model: &SemanticModel, scope: &Scope) -> Vec<UseCaseKey> {
    let scoped = scoped_use_cases(model, scope);
    if !matches!(scope, Scope::Bucs(_)) {
        return scoped;
    }
    let placed = |key: UseCaseKey| {
        let node = NodeRef::UseCase(key);
        model
            .relations
            .iter()
            .position(|rel| {
                matches!(rel.kind, RelKind::Contains | RelKind::Covers) && rel.to == node
            })
            .unwrap_or(usize::MAX)
    };
    let mut rest = scoped;
    rest.sort_by_key(|key| (placed(*key), model.use_cases[*key].id.clone()));
    // The use cases of the scope whose raised events trigger `key`.
    let starters = |key: UseCaseKey| -> Vec<UseCaseKey> {
        let node = NodeRef::UseCase(key);
        model
            .relations
            .iter()
            .filter(|rel| rel.kind == RelKind::Triggers && rel.to == node)
            .flat_map(|rel| raisers_of(model, &rel.from))
            .filter_map(|raiser| match raiser {
                NodeRef::UseCase(k) if k != key => Some(k),
                _ => None,
            })
            .collect()
    };
    let mut order: Vec<UseCaseKey> = Vec::new();
    while !rest.is_empty() {
        // The first use case none of whose starters is still to come; a cycle plays in
        // placement order.
        let at = rest
            .iter()
            .position(|key| !starters(*key).iter().any(|s| rest.contains(s)))
            .unwrap_or(0);
        order.push(rest.remove(at));
    }
    order
}

impl Emitter for SequenceMermaidEmitter {
    fn emit(&self, model: &SemanticModel, view: &View) -> Result<String, EmitError> {
        let usecases = match &view.scope {
            Scope::UseCases(_) | Scope::Bucs(_) | Scope::Events(_) => played(model, &view.scope),
            Scope::Whole => Vec::new(),
        };
        let one = matches!(view.scope, Scope::UseCases(_));
        let event_scope =
            matches!(view.scope, Scope::Events(_)).then(|| reachable_for_scope(model, &view.scope));
        if usecases.is_empty() || (one && usecases.len() != 1) {
            return Err(EmitError::NoSequence);
        }
        let mut participants = Participants::default();
        let mut script = Script {
            model,
            lines: Vec::new(),
            depth: 0,
        };
        for (n, usecase_key) in usecases.iter().enumerate() {
            // Several use cases: each opens with a note that numbers and names it.
            let opened = script.lines.len();
            let entry = play(
                model,
                *usecase_key,
                event_scope.as_ref(),
                &mut participants,
                &mut script,
            );
            if !one {
                let name = label(model, &NodeRef::UseCase(*usecase_key));
                if let Some(entry) = entry {
                    let id = contract_id(model, &entry).unwrap_or_default();
                    script
                        .lines
                        .insert(opened, format!("  Note over {id}: {}. {name}", n + 1));
                }
            }
        }
        let scoped: HashSet<NodeRef> = usecases.iter().map(|k| NodeRef::UseCase(*k)).collect();

        let nodes = participants.ordered();
        let mut body = String::new();
        for node in &nodes {
            let keyword = if matches!(node, NodeRef::Actor(_)) {
                "actor"
            } else {
                "participant"
            };
            body.push_str(&format!(
                "  {keyword} {} as {}\n",
                contract_id(model, node).unwrap_or_default(),
                label(model, node)
            ));
        }
        for line in &script.lines {
            body.push_str(line);
            body.push('\n');
        }

        let mut kinds: Vec<&'static str> = Vec::new();
        for node in &nodes {
            let kind = node.kind_tag();
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let drawn: HashSet<NodeRef> = nodes.into_iter().collect();
        let header = Header {
            diagram: Diagram::Sequence,
            view,
            layers: None,
            omitted: omitted_linked_kinds(model, |node| scoped.contains(node), &drawn, &kinds),
            kinds,
        };
        Ok(format!("{}sequenceDiagram\n{body}", header.render()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram_common::model_from;

    #[test]
    fn a_buc_without_use_cases_has_no_sequence() {
        let model = model_from("buc Empty \"Empty\"\n");
        let view = View {
            scope: Scope::Bucs(vec!["Empty".to_string()]),
            ..View::whole()
        };
        assert!(matches!(
            SequenceMermaidEmitter.emit(&model, &view),
            Err(EmitError::NoSequence)
        ));
    }

    const CLINIC: &str = r#"
actor Patient "Patient"
actor Clerk "Clerk"
extsystem Bank "Bank"
buc BucPay "Pay"
usecase Pay "Pay bill"
usecase Reconcile "Reconcile"
usecase Archive "Archive bill"
usecase Remind "Remind"
usecase Split "Split bill"
screen PayScreen "Pay screen"
api PayApi "Pay API"
api LedgerApi "Ledger API"
entity Bill "Bill" {
  id: Int @pk
  status: Enum(open, paid) @default(open)
  paid_at: DateTime @null
}
entity Receipt "Receipt" { id: Int @pk }
event Paid "Paid"
event Wire "Wire"
timer Nightly "Nightly"
performs(Patient, BucPay)
performs(Clerk, Remind)
contains(BucPay, Pay)
contains(BucPay, Split)
displays(Pay, PayScreen)
displays(Split, PayScreen)
invokes(Pay, PayApi)
reads(PayApi, Bill)
updates(PayApi, Bill)
creates(PayApi, Receipt)
transitions(Pay, Bill.status, open -> paid)
sets(Pay, Bill.paid_at == present)
condition Billable "Billable bill"
holds(Billable, Bill.status == open)
applies_to(Billable, Pay)
raises(Pay, Paid)
triggers(Paid, Reconcile)
triggers(Paid, Bank)
raises(Bank, Wire)
triggers(Wire, Archive)
updates(Archive, Bill)
triggers(Nightly, Remind)
invokes(Split, PayApi)
invokes(Split, LedgerApi)
updates(LedgerApi, Receipt)
"#;

    fn emit(usecase: &str) -> String {
        SequenceMermaidEmitter
            .emit(
                &model_from(CLINIC),
                &View::usecases(vec![usecase.to_string()]),
            )
            .unwrap()
    }

    fn has_in_order(text: &str, lines: &[&str]) {
        let mut rest = text;
        for line in lines {
            let at = rest
                .find(line)
                .unwrap_or_else(|| panic!("`{line}` missing or out of order in\n{text}"));
            rest = &rest[at + line.len()..];
        }
    }

    #[test]
    fn a_screen_use_case_runs_guarded_writes_and_raises_its_event() {
        let result = emit("Pay");
        assert!(
            result.starts_with("%% rdra-ish diagram=sequence scope=usecase:Pay\n"),
            "{result}"
        );
        has_in_order(
            &result,
            &[
                "sequenceDiagram\n",
                "  actor actor__Patient as Patient\n",
                "  participant screen__PayScreen as Pay screen\n",
                "  participant api__PayApi as Pay API\n",
                "  participant entity__Bill as Bill\n",
                "  participant entity__Receipt as Receipt\n",
                "  participant usecase__Reconcile as Reconcile\n",
                "  participant extsystem__Bank as Bank\n",
                "  actor__Patient ->> screen__PayScreen: Pay bill\n",
                "  screen__PayScreen ->> api__PayApi: Pay API\n",
                "  alt Billable bill: Bill.status == open\n",
                "    api__PayApi ->> entity__Bill: read\n",
                "    Note over api__PayApi: transaction (API atomic boundary)\n",
                "    api__PayApi ->> entity__Bill: update status open -> paid, paid_at=set\n",
                "    api__PayApi ->> entity__Receipt: create\n",
                "    api__PayApi -) usecase__Reconcile: Paid\n",
                "    api__PayApi -) extsystem__Bank: Paid\n",
                "    api__PayApi -->> screen__PayScreen: done\n",
                "  else guard fails\n",
                "    api__PayApi -->> screen__PayScreen: rejected\n",
                "  end\n",
            ],
        );
    }

    #[test]
    fn a_use_case_without_an_api_is_its_own_control_and_without_guards_has_no_alt() {
        let result = emit("Reconcile");
        assert!(!result.contains("alt "), "{result}");
        assert!(result.contains("  participant usecase__Reconcile as Reconcile\n"));
        let result = emit("Archive");
        assert!(
            result.contains("  usecase__Archive ->> entity__Bill: update\n"),
            "{result}"
        );
    }

    #[test]
    fn an_event_starts_a_use_case_from_its_source_and_a_timer_from_itself() {
        let result = emit("Archive");
        has_in_order(
            &result,
            &[
                "  participant extsystem__Bank as Bank\n",
                "  participant usecase__Archive as Archive bill\n",
                "  extsystem__Bank ->> usecase__Archive: Wire\n",
            ],
        );
        assert!(!result.contains("actor "), "{result}");
        let timer = emit("Remind");
        assert!(
            timer.contains("  timer__Nightly ->> usecase__Remind: Nightly\n"),
            "{timer}"
        );
        assert!(timer.contains("  actor actor__Clerk as Clerk\n"), "{timer}");
    }

    #[test]
    fn two_apis_are_two_controls_in_order() {
        let result = emit("Split");
        has_in_order(
            &result,
            &[
                "  screen__PayScreen ->> api__LedgerApi: Ledger API\n",
                "  api__LedgerApi ->> entity__Receipt: update\n",
            ],
        );
        assert!(
            result.contains("  screen__PayScreen ->> api__PayApi: Pay API\n"),
            "{result}"
        );
    }

    /// The transactions of a split use case play in transaction order, the `invokes` order:
    /// an API that writes one entity, invoked first, runs before an API that writes two.
    #[test]
    fn a_split_use_case_plays_its_transactions_in_transaction_order() {
        let model = model_from(
            r#"
actor Clerk "Clerk"
usecase Close "Close"
screen DeskScreen "Desk"
api NoteApi "Note API"
api LedgerApi "Ledger API"
entity Ledger "Ledger" { id: Int @pk }
entity Line "Line" { id: Int @pk }
entity Memo "Memo" { id: Int @pk }
relate(Line, Ledger, N:1)
performs(Clerk, Close)
displays(Close, DeskScreen)
invokes(Close, NoteApi)
invokes(Close, LedgerApi)
updates(NoteApi, Memo)
updates(LedgerApi, Ledger)
creates(LedgerApi, Line)
"#,
        );
        let text = SequenceMermaidEmitter
            .emit(&model, &View::usecases(vec!["Close".to_string()]))
            .unwrap();
        has_in_order(
            &text,
            &[
                "  participant api__NoteApi as Note API\n",
                "  participant api__LedgerApi as Ledger API\n",
                "  screen__DeskScreen ->> api__NoteApi: Note API\n",
                "  Note over api__NoteApi: transaction 1 of Close (1 of 2)\n",
                "  api__NoteApi ->> entity__Memo: update\n",
                "  screen__DeskScreen ->> api__LedgerApi: Ledger API\n",
                "  Note over api__LedgerApi: transaction 2 of Close (2 of 2, API atomic boundary)\n",
                "  api__LedgerApi ->> entity__Ledger: update\n",
                "  api__LedgerApi ->> entity__Line: create\n",
                "  api__NoteApi -->> screen__DeskScreen: done\n",
            ],
        );
    }

    /// A walk that branches: the edge out of the calling screen comes after the reply, and the
    /// branch the walk does not take sits in an `opt`. A use case without `navigates` keeps
    /// the screen it first displays.
    #[test]
    fn a_branching_walk_calls_from_the_first_displayed_screen_and_opts_the_branch() {
        let src = r#"
actor Clerk "Clerk"
usecase Decide "Decide"
screen DecisionScreen "Decision"
screen LedgerScreen "Ledger"
screen NoticeScreen "Notice"
entity Doc "Doc" { id: Int @pk }
performs(Clerk, Decide)
displays(Decide, DecisionScreen)
updates(Decide, Doc)
"#;
        let emit = |src: &str| {
            SequenceMermaidEmitter
                .emit(
                    &model_from(src),
                    &View::usecases(vec!["Decide".to_string()]),
                )
                .unwrap()
        };
        let plain = emit(src);
        assert!(
            !plain.contains("participant screen__LedgerScreen"),
            "{plain}"
        );
        assert!(
            plain.contains("  actor__Clerk ->> screen__DecisionScreen: Decide\n"),
            "{plain}"
        );
        let text = emit(&format!(
            "{src}navigates(DecisionScreen, LedgerScreen).via(Decide)\nnavigates(DecisionScreen, NoticeScreen).via(Decide)\n"
        ));
        has_in_order(
            &text,
            &[
                "  actor__Clerk ->> screen__DecisionScreen: Decide\n",
                "  screen__DecisionScreen ->> usecase__Decide: Decide\n",
                "  usecase__Decide ->> entity__Doc: update\n",
                "  usecase__Decide -->> screen__DecisionScreen: done\n",
                "  screen__DecisionScreen ->> screen__LedgerScreen: Ledger\n",
                "  opt other navigation\n",
                "    screen__DecisionScreen ->> screen__NoticeScreen: Notice\n",
                "  end\n",
            ],
        );
    }

    const CHOICE: &str = r#"
actor Board "Board"
usecase Decide "Decide"
performs(Board, Decide)
entity Doc "Doc" {
  id: Int @pk
  status: Enum(searched, file, secret, drop, held) @default(searched)
  flag: Bool @default(false)
}
updates(Decide, Doc)
transitions(Decide, Doc.status, searched -> file)
transitions(Decide, Doc.status, searched -> secret)
transitions(Decide, Doc.status, held -> drop)
sets(Decide, Doc.flag == true)
"#;

    /// An arm's own `.when(Cond)` heads its `alt` branch, and a single guarded arm carries it
    /// on the write.
    #[test]
    fn an_arm_guard_heads_its_branch() {
        let src =
            format!("{CHOICE}condition Ready \"権利取得済\"\nholds(Ready, Doc.flag == true)\n")
                .replace(
                    "transitions(Decide, Doc.status, searched -> file)",
                    "transitions(Decide, Doc.status, searched -> file).when(Ready)",
                )
                .replace(
                    "transitions(Decide, Doc.status, held -> drop)",
                    "transitions(Decide, Doc.status, held -> drop).when(Ready)",
                );
        let result = SequenceMermaidEmitter
            .emit(
                &model_from(&src),
                &View::usecases(vec!["Decide".to_string()]),
            )
            .unwrap();
        has_in_order(
            &result,
            &[
                "update status held -> drop [権利取得済], flag=true\n",
                "    alt status searched -> file [権利取得済]\n",
                "    else status searched -> secret\n",
            ],
        );
    }

    /// Arms from one state are the actor's choice: the guard names each source state once,
    /// the write carries the rest, and an `alt` holds one branch per arm.
    #[test]
    fn arms_from_one_state_are_an_alt_per_arm() {
        let result = SequenceMermaidEmitter
            .emit(
                &model_from(CHOICE),
                &View::usecases(vec!["Decide".to_string()]),
            )
            .unwrap();
        has_in_order(
            &result,
            &[
                "  alt Doc.status in (searched, held)\n",
                "    usecase__Decide ->> entity__Doc: update status held -> drop, flag=true\n",
                "    alt status searched -> file\n",
                "      usecase__Decide ->> entity__Doc: status = file\n",
                "    else status searched -> secret\n",
                "      usecase__Decide ->> entity__Doc: status = secret\n",
                "    end\n",
                "    usecase__Decide -->> actor__Board: done\n",
                "  else guard fails\n",
            ],
        );
    }

    /// A `chooses` writes the values the actor may pick: every value of the variation, or the
    /// listed ones, each with its own `.when(Cond)` guard.
    #[test]
    fn a_choice_writes_its_values_with_their_guards() {
        let base = r#"
variation Scope "範囲" {
  limited "限定"
  free "自由"
  none "なし"
}
actor Attorney "Attorney"
usecase Draft "Draft"
performs(Attorney, Draft)
entity Notice "Notice" {
  id: Int @pk
  final: Bool @default(false)
  amendment: Scope
}
updates(Draft, Notice)
condition NotFinal "最後の通知でない"
holds(NotFinal, Notice.final == false)
"#;
        let emit = |lines: &str| {
            SequenceMermaidEmitter
                .emit(
                    &model_from(&format!("{base}{lines}\n")),
                    &View::usecases(vec!["Draft".to_string()]),
                )
                .unwrap()
        };
        let any = emit("chooses(Draft, Notice.amendment)");
        assert!(
            any.contains("update amendment in (限定, 自由, なし)"),
            "{any}"
        );
        let listed = emit(
            "chooses(Draft, Notice.amendment, free).when(NotFinal)\nchooses(Draft, Notice.amendment, limited)",
        );
        assert!(
            listed.contains("update amendment in (自由 [最後の通知でない], 限定)"),
            "{listed}"
        );
    }

    #[test]
    fn a_scope_that_is_not_one_use_case_is_refused() {
        let model = model_from(CLINIC);
        let two = View::usecases(vec!["Pay".to_string(), "Split".to_string()]);
        assert!(SequenceMermaidEmitter.emit(&model, &two).is_err());
        assert!(SequenceMermaidEmitter.emit(&model, &View::whole()).is_err());
    }

    /// A BUC's use cases play in the order the model places them, a use case after the one
    /// whose event triggers it, each under a numbered note.
    #[test]
    fn a_buc_plays_its_use_cases_in_order_after_their_triggers() {
        let model = model_from(
            r#"
actor Clerk "Clerk"
buc BucShip "Ship"
usecase Notify "Notify"
usecase Pack "Pack"
usecase Bill "Bill"
entity Parcel "Parcel" { id: Int @pk }
event Packed "Packed"
contains(BucShip, Notify)
contains(BucShip, Pack)
contains(BucShip, Bill)
performs(Clerk, BucShip)
creates(Pack, Parcel)
reads(Notify, Parcel)
reads(Bill, Parcel)
raises(Pack, Packed)
triggers(Packed, Notify)
"#,
        );
        let text = SequenceMermaidEmitter
            .emit(&model, &View::bucs(vec!["BucShip".to_string()]))
            .unwrap();
        let notes: Vec<&str> = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("Note over "))
            .filter_map(|l| l.split_once(": ").map(|(_, said)| said))
            .collect();
        assert_eq!(notes, ["1. Pack", "2. Notify", "3. Bill"], "{text}");
        assert!(
            text.starts_with("%% rdra-ish diagram=sequence scope=buc:BucShip"),
            "{text}"
        );
        // Each participant is declared once, though all three use cases read the parcel.
        assert_eq!(
            text.matches("participant entity__Parcel ").count(),
            1,
            "{text}"
        );
    }
}
