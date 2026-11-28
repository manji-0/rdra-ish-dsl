//! TLA+ identifiers for every item of a system, distinct after sanitizing.

use std::collections::{BTreeMap, HashMap, HashSet};

use rdra_ish_core::lifecycle::{
    ActId, Domain, EntId, Ltl, ModelState, State, StateSlice, TransitionSystem, Value, VarId,
    VarKind,
};

use super::{render_value, sanitize_ident};

/// Identifiers the module defines itself, the TLA+ keywords, and the Integers operators.
#[rustfmt::skip]
const RESERVED: &[&str] = &[
    "vars", "Init", "Next", "Spec", "TypeOK", "InstanceCount", "IntRange", "FirstAbsent", "Cardinality", "IsFiniteSet",
    "now", "nothing", "ex", "i", "j", "Int", "Nat",
    "Print", "PrintT", "Assert", "JavaTime", "Permutations", "SortSeq", "RandomElement", "Any",
    "ToString", "TLCEval", "TLCGet", "TLCSet",
    "ASSUME", "ASSUMPTION", "AXIOM", "BOOLEAN", "CASE", "CHOOSE", "CONSTANT", "CONSTANTS",
    "DOMAIN", "ELSE", "ENABLED", "EXCEPT", "EXTENDS", "FALSE", "IF", "IN", "INSTANCE", "LAMBDA",
    "LET", "LOCAL", "MODULE", "OTHER", "STRING", "SUBSET", "THEN", "THEOREM", "TRUE",
    "UNCHANGED", "UNION", "VARIABLE", "VARIABLES", "WITH",
];

/// Names a printed module uses, indexed like the system's items.
#[derive(Clone, Debug)]
pub struct TlaNames {
    vars: Vec<String>,
    /// `<E>_Ids` per entity.
    ids: Vec<String>,
    actions: Vec<String>,
    invariants: Vec<String>,
    after: Vec<String>,
    properties: Vec<String>,
    /// `Fair_<property>` for a property with `.fair(...)`.
    fair: Vec<Option<String>>,
    /// `<property>_seen`, the latch of a `precedes` property, and `<property>_latch`, the
    /// step that sets it.
    seen: Vec<Option<(String, String)>>,
    /// The class var of a reduced cone (`TransitionSystem::reduced`), which stands for the S
    /// vars: `Rep_<var>` tables give each S var the printed module reads, and `Succ_<action>`
    /// the class moves of each S action.
    class: Option<String>,
    /// `Rep_<var>` per S var the rest reads, and `Succ_<action>` per S action, by index.
    rep: Vec<Option<String>>,
    succ: Vec<Option<String>>,
    /// `Rise`: per class and the inputs a T step leaves, the class it moves to, in a reduced
    /// cone whose S side reads inputs of T, raw or as bits.
    rise: Option<String>,
    /// The state-model checks `print_state_models` prints, by state; empty in every other
    /// module.
    states: Vec<StateCheck>,
    /// `<E>_vars` per entity with two or more state vars: the tuple of them, which `vars`
    /// and an action's `UNCHANGED` name in their place.
    groups: Vec<Option<String>>,
}

/// The entity whose slots index a per-instance var.
pub(super) fn owner_entity(kind: &VarKind) -> Option<EntId> {
    match kind {
        VarKind::Exists(e)
        | VarKind::Column { entity: e, .. }
        | VarKind::Prop { entity: e, .. }
        | VarKind::Run { entity: e, .. }
        | VarKind::Raised { entity: e, .. } => Some(*e),
        VarKind::Owner { child, .. } => Some(*child),
        VarKind::Now => None,
    }
}

/// One state of an entity's state model, and the invariants that check it: `witness` is
/// violated where the state is reached, and `deadlock` where an instance at it has no move
/// left. Each is named as `check` names the finding.
#[derive(Clone, Debug)]
pub struct StateCheck {
    pub entity: EntId,
    pub var: VarId,
    pub value: Value,
    pub witness: String,
    pub deadlock: Option<String>,
}

/// The names claimed so far, and every name the module asks for: a renamed item's `_<k>`
/// skips a name another item asks for, so `Start` taking `Start_2` cannot push a use case
/// `Start_2` to `Start_2_2`.
struct Taken {
    taken: HashSet<String>,
    wanted: HashSet<String>,
}

impl Taken {
    fn claim(&mut self, raw: &str) -> String {
        let base = sanitize_ident(raw);
        let mut name = base.clone();
        let mut n = 2;
        while is_binder(&name)
            || RESERVED.contains(&name.as_str())
            || !self.taken.insert(name.clone())
        {
            name = format!("{base}_{n}");
            n += 1;
            while self.wanted.contains(&name) {
                name = format!("{base}_{n}");
                n += 1;
            }
        }
        name
    }

    fn claim_all(&mut self, raws: &[String]) -> Vec<String> {
        raws.iter().map(|raw| self.claim(raw)).collect()
    }
}

/// `p0`, `b1`, `v2`: the printer's own bound identifiers.
fn is_binder(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some('p' | 'b' | 'v'))
        && !chars.as_str().is_empty()
        && chars.all(|c| c.is_ascii_digit())
}

impl TlaNames {
    pub fn new(ts: &TransitionSystem) -> Self {
        Self::with_state_models(ts, &[])
    }

    /// `new`, and the names of the state-model checks of `entities`.
    pub fn with_state_models(ts: &TransitionSystem, entities: &[EntId]) -> Self {
        let model_states: Vec<(EntId, ModelState)> = entities
            .iter()
            .flat_map(|&e| ts.state_model_states(e).into_iter().map(move |s| (e, s)))
            .collect();
        let entity = |e: EntId| ts.entity(e).id.clone();
        let properties: Vec<String> = ts.properties().iter().map(|x| x.name.clone()).collect();
        let invariants: Vec<String> = ts.invariants().iter().map(|x| x.name.clone()).collect();
        let after: Vec<String> = ts.after_asserts().iter().map(|x| x.name.clone()).collect();
        let fair: Vec<Option<String>> = ts
            .properties()
            .iter()
            .map(|x| (!x.fair.is_empty()).then(|| format!("Fair_{}", x.name)))
            .collect();
        let seen: Vec<Option<(String, String)>> = ts
            .properties()
            .iter()
            .map(|x| {
                matches!(x.formula, Ltl::Precedes(..))
                    .then(|| (format!("{}_seen", x.name), format!("{}_latch", x.name)))
            })
            .collect();
        let ids: Vec<String> = ts
            .entities()
            .iter()
            .map(|e| format!("{}_Ids", e.id))
            .collect();
        // `None` for `now`, which is reserved.
        let vars: Vec<Option<String>> = ts
            .vars()
            .iter()
            .map(|d| match &d.kind {
                VarKind::Now => None,
                VarKind::Exists(e) => Some(format!("{}_exists", entity(*e))),
                VarKind::Column {
                    entity: e, column, ..
                } => Some(format!("{}_{column}", entity(*e))),
                VarKind::Prop { entity: e, key } => Some(format!("{}_prop_{key}", entity(*e))),
                VarKind::Run { entity: e, usecase } => {
                    Some(format!("{}_run_{usecase}", entity(*e)))
                }
                VarKind::Raised {
                    entity: e,
                    event,
                    handler: None,
                } => Some(format!("{}_raised_{event}", entity(*e))),
                VarKind::Raised {
                    entity: e,
                    event,
                    handler: Some(uc),
                } => Some(format!("{}_pending_{event}_{uc}", entity(*e))),
                VarKind::Owner {
                    child,
                    parent,
                    role,
                    ..
                } => {
                    let name = role.clone().unwrap_or_else(|| entity(*parent));
                    Some(format!("{}_owner_{name}", entity(*child)))
                }
            })
            .collect();
        let actions: Vec<String> = ts.actions().iter().map(|a| a.name.clone()).collect();
        let mut taken = Taken {
            taken: HashSet::new(),
            wanted: properties
                .iter()
                .chain(&invariants)
                .chain(&after)
                .chain(fair.iter().flatten())
                .chain(seen.iter().flatten().flat_map(|(v, l)| [v, l]))
                .chain(&ids)
                .chain(vars.iter().flatten())
                .chain(&actions)
                .chain(model_states.iter().map(|(_, s)| &s.witness))
                .chain(model_states.iter().filter_map(|(_, s)| s.deadlock.as_ref()))
                .map(|n| sanitize_ident(n))
                .collect(),
        };
        // The names docs/compatibility.md ("The TLA+ export") promises are claimed first, so
        // an `<E>_Ids` set, a var, or an action spelled like one takes the suffix. Core keeps
        // the rule names apart from the properties and from each other, so a rule prints here
        // as `check` prints it.
        let properties = taken.claim_all(&properties);
        let invariants = taken.claim_all(&invariants);
        let after = taken.claim_all(&after);
        let fair = fair
            .iter()
            .map(|f| f.as_ref().map(|f| taken.claim(f)))
            .collect();
        let ids = taken.claim_all(&ids);
        let vars: Vec<String> = vars
            .iter()
            .map(|v| {
                v.as_ref()
                    .map_or_else(|| "now".to_string(), |v| taken.claim(v))
            })
            .collect();
        let actions = taken.claim_all(&actions);
        // After the actions, so a column or a use case spelled like a latch keeps its name.
        let seen = seen
            .iter()
            .map(|s| s.as_ref().map(|(v, l)| (taken.claim(v), taken.claim(l))))
            .collect();
        let class = ts.reduction().map(|_| taken.claim("S_class"));
        // Claimed last, so a model id that spells one takes no name from anything else.
        let mut rep = vec![None; vars.len()];
        let mut succ = vec![None; actions.len()];
        let rise = ts
            .reduction()
            .filter(|r| !r.inputs().is_empty() || !r.bits().is_empty())
            .map(|_| taken.claim("Rise"));
        if let Some(r) = ts.reduction() {
            for &v in r.obs() {
                rep[v.index()] = Some(taken.claim(&format!("Rep_{}", vars[v.index()])));
            }
            for &a in r.s_actions() {
                succ[a.index()] = Some(taken.claim(&format!("Succ_{}", actions[a.index()])));
            }
        }
        let states = model_states
            .into_iter()
            .map(|(entity, s)| StateCheck {
                entity,
                var: s.var,
                value: s.value,
                witness: taken.claim(&s.witness),
                deadlock: s.deadlock.map(|d| taken.claim(&d)),
            })
            .collect();
        // Claimed last of all, so a column `vars` keeps `<E>_vars` and the group takes the
        // suffix.
        let mut members = vec![0usize; ts.entities().len()];
        for v in ts.var_ids() {
            if ts.reduction().is_some_and(|r| r.is_s_var(v)) {
                continue;
            }
            if let Some(e) = owner_entity(&ts.var(v).kind) {
                members[e.index()] += 1;
            }
        }
        let groups = ts
            .entities()
            .iter()
            .zip(members)
            .map(|(e, n)| (n >= 2).then(|| taken.claim(&format!("{}_vars", e.id))))
            .collect();
        TlaNames {
            vars,
            ids,
            actions,
            invariants,
            after,
            properties,
            fair,
            seen,
            class,
            rep,
            succ,
            rise,
            states,
            groups,
        }
    }

    /// `<E>_vars`: the tuple of the entity's state vars, when it has two or more.
    pub fn group(&self, e: EntId) -> Option<&str> {
        self.groups[e.index()].as_deref()
    }

    /// `Rise`: the table of class moves a T step's inputs make, in a reduced cone whose S
    /// side reads inputs.
    pub fn rise_table(&self) -> Option<&str> {
        self.rise.as_deref()
    }

    /// The state-model checks of the module, in entity and `state_model_states` order.
    pub fn states(&self) -> &[StateCheck] {
        &self.states
    }

    /// The class var of a reduced cone.
    pub fn class(&self) -> Option<&str> {
        self.class.as_deref()
    }

    /// The module's state variables: every var outside S, then the class var of a reduced
    /// cone.
    pub fn state_vars(&self, ts: &TransitionSystem) -> Vec<String> {
        let r = ts.reduction();
        ts.var_ids()
            .filter(|v| !r.is_some_and(|r| r.is_s_var(*v)))
            .map(|v| self.vars[v.index()].clone())
            .chain(self.class.clone())
            .collect()
    }

    /// `Rep_<var>`: the table an S var reads by class.
    pub fn rep_table(&self, v: VarId) -> &str {
        self.rep[v.index()]
            .as_deref()
            .expect("an S var the rest reads")
    }

    /// `Succ_<action>`: an S action's class moves.
    pub fn succ_table(&self, a: ActId) -> &str {
        self.succ[a.index()].as_deref().expect("an S action")
    }

    pub fn var(&self, v: VarId) -> &str {
        &self.vars[v.index()]
    }

    pub fn vars(&self) -> &[String] {
        &self.vars
    }

    pub fn ids(&self, e: EntId) -> &str {
        &self.ids[e.index()]
    }

    pub fn action(&self, a: ActId) -> &str {
        &self.actions[a.index()]
    }

    pub fn invariant(&self, i: usize) -> &str {
        &self.invariants[i]
    }

    pub fn after(&self, i: usize) -> &str {
        &self.after[i]
    }

    pub fn property(&self, i: usize) -> &str {
        &self.properties[i]
    }

    /// The operator that conjoins the fairness `properties()[i]` assumes, if it lists any.
    pub fn fair(&self, i: usize) -> Option<&str> {
        self.fair[i].as_deref()
    }

    /// The latch var of `properties()[i]`, a `precedes`, and the operator of the step that
    /// sets it.
    pub fn seen(&self, i: usize) -> Option<(&str, &str)> {
        self.seen[i].as_ref().map(|(v, l)| (v.as_str(), l.as_str()))
    }

    pub fn invariant_index(&self, name: &str) -> Option<usize> {
        self.invariants.iter().position(|n| n == name)
    }

    pub fn after_index(&self, name: &str) -> Option<usize> {
        self.after.iter().position(|n| n == name)
    }

    /// The action a TLC trace label names.
    /// The action a step label names: its own name, or a `bound_action` of a `print_bound`
    /// module.
    pub fn action_index(&self, ts: &TransitionSystem, label: &str) -> Option<ActId> {
        Some(self.bound_action_index(ts, label)?.0)
    }

    fn named_action(&self, ts: &TransitionSystem, label: &str) -> Option<ActId> {
        let i = self.actions.iter().position(|n| n == label)?;
        ts.action_ids().nth(i)
    }

    /// The operator `print_bound` defines for action `a` at `slots`, each param's slot from
    /// 0: `<action>_at_<id>_<id>..`, with TLA ids from 1.
    pub fn bound_action(&self, a: ActId, slots: &[u8]) -> String {
        let mut out = format!("{}_at", self.action(a));
        for s in slots {
            out.push_str(&format!("_{}", s + 1));
        }
        out
    }

    /// The action and binding a step label of a `print_bound` module names: an action with
    /// no params, or a class move, by its own name and no binding; any other by
    /// `bound_action`.
    pub fn bound_action_index(
        &self,
        ts: &TransitionSystem,
        label: &str,
    ) -> Option<(ActId, Option<Vec<u8>>)> {
        if let Some(a) = self.named_action(ts, label) {
            return Some((a, None));
        }
        let mut found = None;
        for a in ts.action_ids() {
            let Some(rest) = label.strip_prefix(&format!("{}_at_", self.action(a))) else {
                continue;
            };
            let slots: Option<Vec<u8>> = (rest.split('_'))
                .map(|id| id.parse::<u8>().ok()?.checked_sub(1))
                .collect();
            match slots {
                Some(s) if s.len() == ts.actions()[a.index()].params.len() => {
                    assert!(found.is_none(), "{label} names two bound actions");
                    found = Some((a, Some(s)));
                }
                _ => {}
            }
        }
        found
    }

    /// The key of each slot: `name[k]` (TLA index, from 1) per instance, bare `now`, and the
    /// class var of a reduced cone in place of its S vars.
    pub fn slot_keys(&self, ts: &TransitionSystem) -> Vec<String> {
        let r = ts.reduction();
        let mut out = Vec::new();
        for (i, d) in ts.vars().iter().enumerate() {
            if r.is_some_and(|r| r.is_s_var(VarId::at_index(i))) {
                continue;
            }
            let name = &self.vars[i];
            match d.kind {
                VarKind::Now => out.push(name.clone()),
                _ => out.extend((1..=ts.slots_of(&d.kind)).map(|k| format!("{name}[{k}]"))),
            }
        }
        out.extend(self.class.clone());
        out
    }

    /// A reached state as TLC prints it: slot key to value text.
    pub fn canon(&self, ts: &TransitionSystem, state: &StateSlice) -> BTreeMap<String, String> {
        let r = ts.reduction();
        let mut out = BTreeMap::new();
        for var in ts.var_ids() {
            if r.is_some_and(|r| r.is_s_var(var)) {
                continue;
            }
            let d = ts.var(var);
            let name = &self.vars[var.index()];
            match d.kind {
                VarKind::Now => {
                    out.insert(name.clone(), render_value(&d.domain, state.get(ts, var, 0)));
                }
                _ => {
                    for slot in 0..ts.slots_of(&d.kind) {
                        out.insert(
                            format!("{name}[{}]", slot + 1),
                            render_value(&d.domain, state.get(ts, var, slot)),
                        );
                    }
                }
            }
        }
        if let (Some(r), Some(class)) = (r, &self.class) {
            let c = r
                .class(ts, state)
                .expect("a reduced state holds a representative");
            out.insert(class.clone(), (c + 1).to_string());
        }
        out
    }

    /// The inverse of `canon`: each slot's value is the one whose text `render_value` prints,
    /// so the two cannot drift. `None` when a key is missing or extra, or a text is no value
    /// of its var's domain.
    pub fn decode(&self, ts: &TransitionSystem, canon: &BTreeMap<String, String>) -> Option<State> {
        self.decoder(ts).decode(canon)
    }

    /// `decode` for many states: every key and value text is rendered once.
    pub fn decoder<'a>(&self, ts: &'a TransitionSystem) -> Decoder<'a> {
        let vars = ts
            .var_ids()
            .map(|var| {
                let d = ts.var(var);
                let name = &self.vars[var.index()];
                let keys = match d.kind {
                    VarKind::Now => vec![name.clone()],
                    _ => (1..=ts.slots_of(&d.kind))
                        .map(|k| format!("{name}[{k}]"))
                        .collect(),
                };
                let mut values = HashMap::new();
                for v in (0..d.domain.size(ts)).map(Value::at) {
                    values.entry(render_value(&d.domain, v)).or_insert(v);
                }
                (keys, values)
            })
            .collect();
        Decoder {
            ts,
            vars,
            class: self.class.clone(),
            latches: self.seen.iter().flatten().map(|(v, _)| v.clone()).collect(),
        }
    }

    /// What makes these names no injective and total naming of what the module of `ts`
    /// prints (C35 of docs/design/certificate-plan.md), one line per fault, each starting
    /// with its clause; empty when there is none. It reads the system, not how
    /// `with_state_models` chose the names:
    ///
    /// - `Total`: each item of the system has a name, and an optional name (a `Fair_`, a
    ///   latch, the class var and its tables, `Rise`, an `<E>_vars`) is there exactly where
    ///   the system needs it;
    /// - `Distinct`: each name is an identifier that is neither reserved nor one of the
    ///   printer's binders, and no two items share one;
    /// - `Keys`: each printed slot has a key of its own, one key per slot;
    /// - `Values`: no two values of a var's domain print as one text, so the decoder, which
    ///   keeps the first value per text, reads each back as itself.
    pub fn faults(&self, ts: &TransitionSystem) -> Vec<String> {
        let mut out = self.total_faults(ts);
        if !out.is_empty() {
            // The other clauses index the names by the system's items.
            return out;
        }
        out.extend(self.distinct_faults(ts));
        out.extend(self.key_faults(ts));
        out.extend(self.value_faults(ts));
        out
    }

    fn total_faults(&self, ts: &TransitionSystem) -> Vec<String> {
        let r = ts.reduction();
        let properties = ts.properties();
        let mut members = vec![0usize; ts.entities().len()];
        for v in ts.var_ids().filter(|v| !r.is_some_and(|r| r.is_s_var(*v))) {
            if let Some(e) = owner_entity(&ts.var(v).kind) {
                members[e.index()] += 1;
            }
        }
        let checks = [
            ("a var", self.vars.len() == ts.vars().len()),
            ("an `<E>_Ids` set", self.ids.len() == ts.entities().len()),
            ("an action", self.actions.len() == ts.actions().len()),
            (
                "an invariant",
                self.invariants.len() == ts.invariants().len(),
            ),
            (
                "an after-assert",
                self.after.len() == ts.after_asserts().len(),
            ),
            ("a property", self.properties.len() == properties.len()),
            (
                "a `Fair_` operator",
                self.fair.len() == properties.len()
                    && (properties.iter().zip(&self.fair))
                        .all(|(p, f)| f.is_some() != p.fair.is_empty()),
            ),
            (
                "a `precedes` latch",
                self.seen.len() == properties.len()
                    && (properties.iter().zip(&self.seen))
                        .all(|(p, s)| s.is_some() == matches!(p.formula, Ltl::Precedes(..))),
            ),
            ("the class var", self.class.is_some() == r.is_some()),
            (
                "a `Rep_` table",
                self.rep.len() == ts.vars().len()
                    && ts.var_ids().all(|v| {
                        self.rep[v.index()].is_some() == r.is_some_and(|r| r.obs().contains(&v))
                    }),
            ),
            (
                "a `Succ_` table",
                self.succ.len() == ts.actions().len()
                    && ts.action_ids().all(|a| {
                        self.succ[a.index()].is_some()
                            == r.is_some_and(|r| r.s_actions().contains(&a))
                    }),
            ),
            (
                "the `Rise` table",
                self.rise.is_some()
                    == r.is_some_and(|r| !r.inputs().is_empty() || !r.bits().is_empty()),
            ),
            (
                "an `<E>_vars` tuple",
                self.groups.len() == members.len()
                    && (self.groups.iter().zip(&members)).all(|(g, n)| g.is_some() == (*n >= 2)),
            ),
        ];
        checks
            .into_iter()
            .filter(|(_, ok)| !ok)
            .map(|(what, _)| format!("Total: the name of {what} is missing or extra"))
            .collect()
    }

    fn distinct_faults(&self, ts: &TransitionSystem) -> Vec<String> {
        let mut out = Vec::new();
        let mut all: Vec<(&str, &str)> = Vec::new();
        for (v, n) in ts.var_ids().zip(&self.vars) {
            match ts.var(v).kind {
                // The clock is the one var the printer spells itself.
                VarKind::Now if n != "now" => {
                    out.push(format!("Distinct: the clock var is `{n}`, not `now`"));
                }
                VarKind::Now => {}
                _ => all.push(("var", n)),
            }
        }
        fn named<'n>(
            what: &'static str,
            names: &'n [String],
        ) -> impl Iterator<Item = (&'static str, &'n str)> + 'n {
            names.iter().map(move |n| (what, n.as_str()))
        }
        all.extend(named("`<E>_Ids` set", &self.ids));
        all.extend(named("action", &self.actions));
        all.extend(named("invariant", &self.invariants));
        all.extend(named("after-assert", &self.after));
        all.extend(named("property", &self.properties));
        all.extend(
            self.fair
                .iter()
                .flatten()
                .map(|n| ("`Fair_` operator", n.as_str())),
        );
        for (v, l) in self.seen.iter().flatten() {
            all.extend([("latch", v.as_str()), ("latch step", l.as_str())]);
        }
        all.extend(self.class.iter().map(|n| ("class var", n.as_str())));
        all.extend(
            self.rep
                .iter()
                .flatten()
                .map(|n| ("`Rep_` table", n.as_str())),
        );
        all.extend(
            self.succ
                .iter()
                .flatten()
                .map(|n| ("`Succ_` table", n.as_str())),
        );
        all.extend(self.rise.iter().map(|n| ("`Rise` table", n.as_str())));
        for s in &self.states {
            all.push(("witness", s.witness.as_str()));
            all.extend(s.deadlock.iter().map(|d| ("deadlock", d.as_str())));
        }
        all.extend(
            self.groups
                .iter()
                .flatten()
                .map(|n| ("var tuple", n.as_str())),
        );
        let mut seen: HashMap<&str, &str> = HashMap::new();
        for (what, n) in all {
            let ident = n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && n.chars().any(|c| c.is_ascii_alphabetic());
            if !ident || RESERVED.contains(&n) || is_binder(n) {
                out.push(format!("Distinct: the {what} `{n}` is no free identifier"));
            }
            if let Some(other) = seen.insert(n, what) {
                out.push(format!("Distinct: a {other} and a {what} are both `{n}`"));
            }
        }
        out
    }

    fn key_faults(&self, ts: &TransitionSystem) -> Vec<String> {
        let r = ts.reduction();
        let mut out = Vec::new();
        let keys = self.slot_keys(ts);
        let width = ts
            .var_ids()
            .filter(|v| !r.is_some_and(|r| r.is_s_var(*v)))
            .map(|v| ts.slots_of(&ts.var(v).kind))
            .sum::<usize>()
            + usize::from(r.is_some());
        if keys.len() != width {
            out.push(format!(
                "Keys: {} keys for {width} printed slots",
                keys.len()
            ));
        }
        let mut unique = HashSet::new();
        for k in &keys {
            if !unique.insert(k.as_str()) {
                out.push(format!("Keys: two slots have the key `{k}`"));
            }
        }
        out
    }

    fn value_faults(&self, ts: &TransitionSystem) -> Vec<String> {
        let mut out = Vec::new();
        let mut domains: Vec<&Domain> = Vec::new();
        for v in ts.var_ids() {
            let d = &ts.var(v).domain;
            if domains.contains(&d) {
                continue;
            }
            domains.push(d);
            if let Some(text) = shared_text(d, d.size(ts)) {
                out.push(format!(
                    "Values: two values of the domain of `{}` print as {text}",
                    self.vars[v.index()]
                ));
            }
        }
        out
    }
}

/// A text two of the first `size` values of `domain` print as, if any.
fn shared_text(domain: &Domain, size: usize) -> Option<String> {
    let mut texts = HashSet::new();
    (0..size)
        .map(|v| render_value(domain, Value::at(v)))
        .find(|text| !texts.insert(text.clone()))
}

/// `TlaNames::decode` with its tables built.
pub struct Decoder<'a> {
    ts: &'a TransitionSystem,
    /// Per var: the key of each slot, and the value each text names.
    vars: Vec<(Vec<String>, HashMap<String, Value>)>,
    class: Option<String>,
    /// The `precedes` latches, which are no state of the system: their keys are skipped.
    latches: Vec<String>,
}

impl Decoder<'_> {
    pub fn decode(&self, canon: &BTreeMap<String, String>) -> Option<State> {
        let latch = |key: &str| {
            self.latches.iter().any(|l| {
                key.strip_prefix(l.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('['))
            })
        };
        let mut used = canon.keys().filter(|k| latch(k)).count();
        // A reduced cone's S vars come from the class var's representative.
        let class: Option<u32> = match (self.ts.reduction(), &self.class) {
            (Some(r), Some(key)) => {
                let text = canon.get(key)?;
                let c = text.parse::<u32>().ok()?.checked_sub(1)?;
                (usize::try_from(c).ok()? < r.classes()).then_some(c)?;
                used += 1;
                Some(c)
            }
            _ => None,
        };
        let state = self.ts.state_from(|var, slot| {
            // An input of S is a T var the module prints as itself, though the
            // representative carries a value for it too.
            if let (Some(r), Some(c)) = (self.ts.reduction(), class) {
                if r.is_s_var(var) {
                    if let Some(v) = r.rep_value(c, var, slot) {
                        return Some(v);
                    }
                }
            }
            let (keys, values) = &self.vars[var.index()];
            let text = canon.get(&keys[slot])?;
            used += 1;
            values.get(text).copied()
        })?;
        (used == canon.len()).then_some(state)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::tla::tests::{reduced_job_cone, system, FAIR, GATE};

    /// The clause each fault starts with.
    fn clauses(faults: &[String]) -> BTreeSet<&str> {
        (faults.iter())
            .map(|f| f.split_once(':').map_or(f.as_str(), |(c, _)| c))
            .collect()
    }

    #[test]
    fn the_names_of_a_system_and_of_a_reduced_cone_have_no_fault() {
        for ts in [system(FAIR), reduced_job_cone(GATE)] {
            assert_eq!(TlaNames::new(&ts).faults(&ts), Vec::<String>::new());
        }
    }

    /// A fault planted in the names fails the clause it breaks (C35). `Keys` follows from
    /// `Distinct` on any names, so only a fault in `slot_keys` itself fails it.
    #[test]
    fn a_planted_name_fault_fails_the_clause_it_breaks() {
        let ts = system(FAIR);
        let names = TlaNames::new(&ts);
        let planted = |plant: &dyn Fn(&mut TlaNames)| {
            let mut n = names.clone();
            plant(&mut n);
            n.faults(&ts)
        };
        // Total: a `.fair` property without its operator, and a reduced cone without its
        // class var.
        let f = planted(&|n| n.fair[0] = None);
        assert_eq!(clauses(&f), BTreeSet::from(["Total"]), "{f:?}");
        let reduced = reduced_job_cone(GATE);
        let mut n = TlaNames::new(&reduced);
        n.class = None;
        let f = n.faults(&reduced);
        assert_eq!(clauses(&f), BTreeSet::from(["Total"]), "{f:?}");
        // Distinct: an action spelled as a var, and one spelled as a word the module defines.
        let var = names.vars[1].clone();
        let f = planted(&|n| n.actions[0] = var.clone());
        assert_eq!(clauses(&f), BTreeSet::from(["Distinct"]), "{f:?}");
        let f = planted(&|n| n.actions[0] = "Init".to_string());
        assert_eq!(clauses(&f), BTreeSet::from(["Distinct"]), "{f:?}");
        // Values: an Enum whose two values print alike.
        let twice = Domain::Enum(vec!["a".to_string(), "a".to_string()]);
        assert_eq!(shared_text(&twice, 2), Some("\"a\"".to_string()));
        assert_eq!(shared_text(&Domain::Existence, 3), None);
    }
}
