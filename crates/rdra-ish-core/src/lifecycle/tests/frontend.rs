//! Claim F1 of docs/theory/frontend.md: the system a model builds does not depend on how its
//! text is laid out. Formatting the source, moving its declarations among its statements,
//! spreading its items over several files, and renaming its declarations consistently build the
//! same system, up to the renaming: the same variables and domains, actions, rules, initial states, reachable states,
//! labelled edges, violated rules and deadlocks.
//!
//! Every engine and the semantic reference read the `SemanticModel` that `build_model` returns
//! (claim I1 names it shared), so a fault there that drops, merges or misreads a declaration
//! moves them all alike. A fault that depends on the order or the spelling of the declarations
//! shows here as two layouts of one model that build different systems. Each system is
//! explored naively and read by names alone (`Canon`), never through the builder's ids, so two
//! builds compare whatever order their tables are in.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::num::NonZeroU8;

use super::{repo_root, Bounds, Caps, Scope, TransitionSystem};
use crate::analysis::{build_model, build_model_items};
use crate::lifecycle::diag::Severity;
use crate::lifecycle::expr::State;
use crate::lifecycle::types::VarId;
use crate::lifecycle::StateDiag;
use crate::location::SourceId;
use crate::model::SemanticModel;
use rdra_ish_syntax::ast::{Ast, Item, Kind};
use rdra_ish_syntax::parser::lex;
use rdra_ish_syntax::token::Token;
use rdra_ish_syntax::{format_source, parse};

/// The largest system compared; a model past it at the bound is skipped and counted.
const MOST_STATES: usize = 600;

/// A state by names: `(var name, slot, value text)` for every var and slot.
type Named = Vec<(String, usize, String)>;

/// A built system, read by names alone.
#[derive(Debug, PartialEq, Eq)]
struct Canon {
    /// Each var's name and its domain's values.
    vars: BTreeSet<(String, Vec<String>)>,
    actions: BTreeSet<String>,
    rules: BTreeSet<String>,
    initial: BTreeSet<Named>,
    states: BTreeSet<Named>,
    edges: BTreeSet<(Named, String, Named)>,
    /// What a full run of the checker reports: violated rules and deadlocks.
    findings: BTreeSet<String>,
}

/// `text` with `strip` removed everywhere, in its own case and in lowercase: the inverse of
/// the renaming, applied to names.
fn unrename(text: &str, strip: &str) -> String {
    if strip.is_empty() {
        text.to_string()
    } else {
        text.replace(strip, "").replace(&strip.to_lowercase(), "")
    }
}

impl Canon {
    /// `None` past `MOST_STATES` states.
    fn of(ts: &TransitionSystem, strip: &str) -> Option<Canon> {
        let name = |v: VarId| unrename(&ts.var_name(v), strip);
        let vars: Vec<(VarId, usize)> = ts
            .var_ids()
            .map(|v| {
                let slots = ts.var(v).kind.entity().map_or(1, |e| ts.slots(e));
                (v, slots)
            })
            .collect();
        let named = |s: &State| -> Named {
            let mut out: Named = vars
                .iter()
                .flat_map(|&(v, slots)| {
                    (0..slots).map(move |k| {
                        let value = s.get(ts, v, k);
                        (name(v), k, unrename(&ts.value_text(v, value), strip))
                    })
                })
                .collect();
            out.sort();
            out
        };
        let mut canon = Canon {
            vars: vars
                .iter()
                .map(|&(v, _)| {
                    let size = ts.var(v).domain.size(ts);
                    let values = (0..size)
                        .map(|x| crate::lifecycle::types::Value(x as u8))
                        .map(|x| unrename(&ts.value_text(v, x), strip))
                        .collect();
                    (name(v), values)
                })
                .collect(),
            actions: ts
                .actions()
                .iter()
                .map(|a| unrename(&a.name, strip))
                .collect(),
            rules: (ts.invariants().iter().map(|r| &r.name))
                .chain(ts.after_asserts().iter().map(|r| &r.name))
                .map(|n| unrename(n, strip))
                .collect(),
            initial: BTreeSet::new(),
            states: BTreeSet::new(),
            edges: BTreeSet::new(),
            findings: BTreeSet::new(),
        };
        let mut seen: HashMap<State, Named> = HashMap::new();
        let mut queue = VecDeque::new();
        for s in ts.initial_states() {
            let n = named(&s);
            canon.initial.insert(n.clone());
            if seen.insert(s.clone(), n).is_none() {
                queue.push_back(s);
            }
        }
        while let Some(s) = queue.pop_front() {
            let from = seen[&s].clone();
            for m in ts.moves(&s) {
                let to = match seen.get(&m.next) {
                    Some(n) => n.clone(),
                    None => {
                        let n = named(&m.next);
                        seen.insert(m.next.clone(), n.clone());
                        queue.push_back(m.next);
                        n
                    }
                };
                let act = unrename(&ts.actions()[m.act.index()].name, strip);
                canon.edges.insert((from.clone(), act, to));
            }
            if seen.len() > MOST_STATES {
                return None;
            }
        }
        canon.states = seen.into_values().collect();
        let run = ts.clone().run(Caps::new(usize::MAX, 1 << 20));
        assert!(
            run.complete,
            "a run of {} states stopped",
            canon.states.len()
        );
        for d in &run.diags {
            let text = match &d.diag {
                StateDiag::ConstraintViolated { name, .. } => format!("violated {name}"),
                StateDiag::AfterAssertViolated { name, .. } => format!("violated {name}"),
                StateDiag::Deadlock {
                    entity,
                    column,
                    value,
                    ..
                } => format!("deadlock {entity}.{column} = {value}"),
                _ => continue,
            };
            canon.findings.insert(unrename(&text, strip));
        }
        Some(canon)
    }
}

/// The system `model` builds at `bounds`, if the build reports no error and has no clock.
fn build(model: &SemanticModel, bounds: &Bounds) -> Option<TransitionSystem> {
    let built = TransitionSystem::build(model, bounds.clone(), &Scope::ALL);
    let refused = (built.diags.iter()).any(|d| d.diag.severity() == Severity::Error);
    (!refused && built.ts.now().is_none()).then_some(built.ts)
}

/// The model of `items`, each with its file, if it builds without an error diagnostic.
fn model_of(items: &[(SourceId, Item)]) -> Option<SemanticModel> {
    let (model, diags) = build_model_items(items);
    diags.iter().all(|d| d.is_warning).then_some(model)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// The prefix the renaming puts before every declared name. Neither it nor its lowercase
/// occurs in a model, so `unrename` undoes it.
const PREFIX: &str = "Qx";

/// `src` with every identifier token that names a declaration renamed to `PREFIX` + it, and
/// every token that starts with a declared name in lowercase and `_` (the key column
/// `<parent>_id` a relate derives from its parent's name, and any column so named) renamed to
/// start with the lowercase of the new name. Names in strings and the words of the grammar are
/// left alone.
fn renamed(src: &str, ast: &Ast) -> String {
    let declared: BTreeSet<&str> = (ast.items.iter())
        .filter_map(|item| match item {
            Item::Instance(i) => Some(i.id.as_str()),
            Item::Property(p) => Some(p.id.as_str()),
            _ => None,
        })
        .collect();
    let key_prefix = |w: &str| {
        declared
            .iter()
            .map(|d| format!("{}_", d.to_lowercase()))
            .filter(|p| w.starts_with(p.as_str()))
            .max_by_key(String::len)
    };
    let mut out = String::new();
    let mut at = 0;
    for (token, span) in lex(src).tokens {
        let Token::Ident(w) = &token else {
            continue;
        };
        let new = if declared.contains(w.as_str()) {
            format!("{PREFIX}{w}")
        } else if key_prefix(w).is_some() {
            format!("{}{w}", PREFIX.to_lowercase())
        } else {
            continue;
        };
        out.push_str(&src[at..span.start]);
        out.push_str(&new);
        at = span.end;
    }
    out.push_str(&src[at..]);
    out
}

/// The models of every corpus case and formal-verification sample, each named by its path from
/// the repository root, which is also the key its shard is drawn by (`super::in_shard`).
fn models() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for dir in [
        "crates/rdra-ish-cli/tests/engine_corpus",
        "samples/formal-verification",
    ] {
        let mut paths: Vec<_> = std::fs::read_dir(repo_root().join(dir))
            .expect("a model directory")
            .map(|entry| entry.expect("an entry").path())
            .filter(|p| p.extension().is_some_and(|x| x == "rdra"))
            .collect();
        paths.sort();
        for path in paths {
            let src = std::fs::read_to_string(&path).expect("a model");
            let file = path.file_name().expect("a name").to_string_lossy();
            out.push((format!("{dir}/{file}"), src));
        }
    }
    out
}

/// A layout of a model: its name, its items each with its file, and the prefix its names carry.
type Layout = (&'static str, Vec<(SourceId, Item)>, &'static str);

/// Each layout of `src` that must build the same system.
fn layouts(src: &str, rng: &mut Rng) -> Vec<Layout> {
    let (ast, _) = parse(src);
    let one_file = |ast: &Ast| -> Vec<(SourceId, Item)> {
        ast.items.iter().cloned().map(|item| (0, item)).collect()
    };
    let mut out = Vec::new();

    let formatted = format_source(src).expect("an error-free source formats");
    out.push(("formatted", one_file(&parse(&formatted).0), ""));

    // The declarations move anywhere; the statements keep their order, which names the rules
    // (`Forbidden_<E>_<n>`) and orders a split use case's groups (`invokes` order).
    let items = one_file(&ast);
    let (mut decls, stmts): (Vec<_>, Vec<_>) =
        (items.into_iter()).partition(|(_, item)| matches!(item, Item::Instance(_)));
    rng.shuffle(&mut decls);
    let mut reordered = stmts;
    for decl in decls {
        let at = rng.below(reordered.len() + 1);
        reordered.insert(at, decl);
    }
    out.push(("declarations reordered", reordered.clone(), ""));

    let files = 2 + rng.below(3);
    let spread = (reordered.into_iter())
        .map(|(_, item)| (rng.below(files), item))
        .collect();
    out.push(("spread over files", spread, ""));

    let (renamed_ast, errors) = parse(&renamed(src, &ast));
    assert!(
        errors.is_empty(),
        "the renamed source has errors: {errors:?}"
    );
    out.push(("renamed", one_file(&renamed_ast), PREFIX));

    let (clashing_ast, errors) = parse(&clashing(src, &ast));
    assert!(
        errors.is_empty(),
        "the clashing source has errors: {errors:?}"
    );
    out.push(("actors named as entities", one_file(&clashing_ast), ""));
    out
}

/// `src` with an actor of every entity's name (#689): each actor declared once is renamed to
/// the name of an entity declared once, everywhere it is written, and an actor is declared
/// for each entity left. A name resolves by the kind of the slot it is written in, so every
/// entity slot still reads the entity and every actor slot the actor, and the system is the
/// same: no actor is a variable, an action, or a rule.
fn clashing(src: &str, ast: &Ast) -> String {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for item in &ast.items {
        if let Item::Instance(i) = item {
            *count.entry(i.id.as_str()).or_default() += 1;
        }
    }
    let once = |kind: Kind| -> Vec<&str> {
        (ast.items.iter())
            .filter_map(|item| match item {
                Item::Instance(i) if i.kind == kind && count[i.id.as_str()] == 1 => {
                    Some(i.id.as_str())
                }
                _ => None,
            })
            .collect()
    };
    let (entities, actors) = (once(Kind::Entity), once(Kind::Actor));
    let to: HashMap<&str, &str> = actors
        .iter()
        .copied()
        .zip(entities.iter().copied())
        .collect();
    let mut out = String::new();
    let mut at = 0;
    for (token, span) in lex(src).tokens {
        let Token::Ident(w) = &token else {
            continue;
        };
        let Some(new) = to.get(w.as_str()) else {
            continue;
        };
        out.push_str(&src[at..span.start]);
        out.push_str(new);
        at = span.end;
    }
    out.push_str(&src[at..]);
    for entity in entities.iter().skip(to.len()) {
        out.push_str(&format!("\nactor {entity} \"{entity}\"\n"));
    }
    out
}

// The models in shards by name, so that each test stays in a pull request's 10 s a test; the
// floor over all of them on main
// (`layout_and_names_do_not_change_the_built_system_on_the_whole_corpus`).
shards!(layouts_do_not_change_the_system, of 6:
    layout_and_names_do_not_change_the_built_system_shard_0 = 0,
    layout_and_names_do_not_change_the_built_system_shard_1 = 1,
    layout_and_names_do_not_change_the_built_system_shard_2 = 2,
    layout_and_names_do_not_change_the_built_system_shard_3 = 3,
    layout_and_names_do_not_change_the_built_system_shard_4 = 4,
    layout_and_names_do_not_change_the_built_system_shard_5 = 5,
);

/// The shard counts of the tests of this file, for `every_model_is_in_one_shard`.
const LAYOUT_SHARDS: usize = 6;
const UNKNOWN_NAME_SHARDS: usize = 12;

fn layouts_do_not_change_the_system(shard: usize, of: usize) {
    assert_eq!(of, LAYOUT_SHARDS);
    let (compared, refused) = compare_layouts(|name| super::in_shard(name, shard, of));
    assert!(compared >= 1, "compared no model, left out {refused:?}");
}

/// Every model, on main only (.config/nextest.toml): the floor over the whole corpus, which no
/// shard can hold without breaking when a case is added.
#[test]
fn layout_and_names_do_not_change_the_built_system_on_the_whole_corpus() {
    let (compared, refused) = compare_layouts(|_| true);
    assert!(
        compared > 80,
        "compared {compared} models, left out {refused:?}"
    );
}

/// Each model `keep` admits, built in each of its layouts and compared with the first; fails on
/// a difference. How many it compared, and per reason how many it left out.
fn compare_layouts(keep: impl Fn(&str) -> bool) -> (usize, BTreeMap<&'static str, usize>) {
    let bounds = Bounds::uniform(NonZeroU8::new(2).expect("2 > 0"), 3);
    let mut compared = 0;
    let mut refused: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for (name, src) in models().into_iter().filter(|(name, _)| keep(name)) {
        let mut refuse = |why| *refused.entry(why).or_insert(0) += 1;
        // A generator of each model's own, drawn from its name, so that its layouts are the same
        // whatever shard it is in and whatever models are added beside it.
        let mut rng = Rng(0x7C15_9E37_79B9_7F4A ^ super::fnv1a(&name));
        let (ast, errors) = parse(&src);
        if !errors.is_empty() {
            refuse("parse errors");
            continue;
        }
        let (model, diags) = build_model(&ast);
        if diags.iter().any(|d| !d.is_warning) {
            refuse("model errors");
            continue;
        }
        let Some(ts) = build(&model, &bounds) else {
            refuse("the build refuses it or it has a clock");
            continue;
        };
        let Some(base) = Canon::of(&ts, "") else {
            refuse("past MOST_STATES states");
            continue;
        };
        compared += 1;
        for (layout, items, strip) in layouts(&src, &mut rng) {
            let Some(other) = model_of(&items) else {
                wrong.push(format!("{name}, {layout}: the model has errors"));
                continue;
            };
            let Some(ts) = build(&other, &bounds) else {
                wrong.push(format!("{name}, {layout}: the build refuses it"));
                continue;
            };
            match Canon::of(&ts, strip) {
                Some(canon) if canon == base => {}
                Some(canon) => wrong.push(format!(
                    "{name}, {layout}: {}",
                    first_difference(&base, &canon)
                )),
                None => wrong.push(format!("{name}, {layout}: past {MOST_STATES} states")),
            }
        }
    }
    eprintln!("layouts: {compared} models compared, left out {refused:?}");
    assert!(
        wrong.is_empty(),
        "{} layouts differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    (compared, refused)
}

/// The shards of this file's tests partition the models: each is in exactly one shard.
#[test]
fn every_model_is_in_one_shard() {
    let models = models();
    let names = || models.iter().map(|(name, _)| name.as_str());
    super::assert_keys_partition(names(), LAYOUT_SHARDS);
    super::assert_keys_partition(names(), UNKNOWN_NAME_SHARDS);
}

/// The first part of two canons that differs, for the failure message.
fn first_difference(a: &Canon, b: &Canon) -> String {
    fn diff<T: Ord + std::fmt::Debug>(
        what: &str,
        a: &BTreeSet<T>,
        b: &BTreeSet<T>,
    ) -> Option<String> {
        (a != b).then(|| {
            let only_a: Vec<_> = a.difference(b).take(2).collect();
            let only_b: Vec<_> = b.difference(a).take(2).collect();
            format!("{what}: only before {only_a:?}; only after {only_b:?}")
        })
    }
    diff("vars", &a.vars, &b.vars)
        .or_else(|| diff("actions", &a.actions, &b.actions))
        .or_else(|| diff("rules", &a.rules, &b.rules))
        .or_else(|| diff("findings", &a.findings, &b.findings))
        .or_else(|| diff("initial states", &a.initial, &b.initial))
        .or_else(|| diff("states", &a.states, &b.states))
        .or_else(|| diff("edges", &a.edges, &b.edges))
        .unwrap_or_default()
}

/// Every sample and corpus file under 20 KB, each with its path from the repository root, in
/// one order on every machine.
fn small_sources() -> Vec<(String, String)> {
    let mut sources = Vec::new();
    let mut stack = vec![
        "samples".to_string(),
        "crates/rdra-ish-cli/tests/engine_corpus".to_string(),
    ];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(repo_root().join(&dir)).expect("a directory") {
            let path = entry.expect("an entry").path();
            let file = path.file_name().expect("a name").to_string_lossy();
            let key = format!("{dir}/{file}");
            if path.is_dir() {
                stack.push(key);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                let src = std::fs::read_to_string(&path).expect("a file");
                if src.len() < 20_000 {
                    sources.push((key, src));
                }
            }
        }
    }
    sources.sort();
    sources
}

// The files in shards by path, so that each test stays in a pull request's 10 s a test.
shards!(model_and_build_return, of 6:
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_0 = 0,
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_1 = 1,
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_2 = 2,
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_3 = 3,
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_4 = 4,
    the_model_and_the_build_return_on_truncated_and_mutated_samples_shard_5 = 5,
);

/// The shard count of the test above, for `every_small_source_is_in_one_shard`.
const RETURN_SHARDS: usize = 6;

/// The shards above partition the files under 20 KB: each is in exactly one shard.
#[test]
fn every_small_source_is_in_one_shard() {
    let sources = small_sources();
    super::assert_keys_partition(sources.iter().map(|(key, _)| key.as_str()), RETURN_SHARDS);
}

/// Claim F2: `build_model` returns without panicking on every AST the parser returns, the
/// best-effort AST of an input with errors included, which the language server builds as the
/// user types; and the build returns on every model without an error. The inputs are a prefix
/// and a mutation of every sample and corpus file under 20 KB in shard `shard` of `of`, as in
/// claim S2's test (`syntax/tests/totality.rs`), each call under a watchdog.
fn model_and_build_return(shard: usize, of: usize) {
    use std::sync::mpsc;
    use std::time::Duration;

    assert_eq!(of, RETURN_SHARDS);
    let sources = small_sources();
    assert!(sources.len() > 100, "found only {} files", sources.len());
    let sources: Vec<_> = (sources.into_iter())
        .filter(|(key, _)| super::in_shard(key, shard, of))
        .collect();
    assert!(!sources.is_empty(), "shard {shard} of {of} holds no file");
    const WORDS: &[&str] = &[
        "entity",
        "usecase",
        "creates(",
        "relate(",
        "forbidden(",
        ")",
        "(",
        ",",
        "{",
        "}",
        ".",
        "->",
        "@unique(",
        "Order",
        "status",
        "1..*",
        "N:1",
        "transitions(",
    ];
    // `RDRA_F2_ROUNDS=<n>` draws `n` prefixes and mutations of each file instead of one, for
    // a longer search by hand.
    let rounds: usize = std::env::var("RDRA_F2_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    let mut inputs = Vec::new();
    for (key, src) in &sources {
        // A generator of each file's own, drawn from its path, so that its inputs are the same
        // whatever shard it is in and whatever files are added beside it.
        let mut rng = Rng(0x94D0_49BB_1331_11EB ^ super::fnv1a(key));
        for _ in 0..rounds {
            let mut cut = rng.below(src.len() + 1);
            while !src.is_char_boundary(cut) {
                cut -= 1;
            }
            inputs.push(src[..cut].to_string());
            let mut end = (cut + rng.below(40)).min(src.len());
            while !src.is_char_boundary(end) {
                end -= 1;
            }
            let mut mutated = src[..cut].to_string();
            match rng.below(3) {
                0 => {}
                1 => mutated.push_str(&src[cut..end].repeat(2)),
                _ => mutated.push_str(WORDS[rng.below(WORDS.len())]),
            }
            mutated.push_str(&src[end..]);
            inputs.push(mutated);
        }
    }
    let total = inputs.len();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let bounds = Bounds::uniform(NonZeroU8::new(1).expect("1 > 0"), 3);
        for (i, src) in inputs.into_iter().enumerate() {
            let outcome = std::panic::catch_unwind(|| {
                let (ast, _) = parse(&src);
                let (model, diags) = build_model(&ast);
                if diags.iter().all(|d| d.is_warning) {
                    let _ = TransitionSystem::build(&model, bounds.clone(), &Scope::ALL);
                }
            });
            tx.send((i, src, outcome.is_ok())).expect("the test waits");
        }
    });
    for _ in 0..total {
        match rx.recv_timeout(Duration::from_secs(20)) {
            Ok((_, _, true)) => {}
            Ok((i, src, false)) => panic!("input {i} panicked:\n{src}"),
            Err(_) => panic!("a call did not return within 20 s"),
        }
    }
    worker.join().expect("the worker ends");
}

shards!(unknown_names_are_reported, of 12:
    an_unknown_name_in_place_of_any_reference_is_reported_shard_0 = 0,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_1 = 1,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_2 = 2,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_3 = 3,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_4 = 4,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_5 = 5,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_6 = 6,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_7 = 7,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_8 = 8,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_9 = 9,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_10 = 10,
    an_unknown_name_in_place_of_any_reference_is_reported_shard_11 = 11,
);

/// Claim F3: no reference is ignored without a word. In an error-free model, each occurrence
/// of a declared name or column outside its own declaration is replaced, one at a time, by a
/// name nothing declares; `build_model` must then report an error or a warning. A replacement
/// it accepts silently is a reference the front end never resolved. The models in shards by
/// name, so that each test stays in a pull request's 10 s a test; the floor over all of them
/// on main (`an_unknown_name_in_place_of_any_reference_is_reported_on_the_whole_corpus`).
fn unknown_names_are_reported(shard: usize, of: usize) {
    assert_eq!(of, UNKNOWN_NAME_SHARDS);
    let (probed, refused) = probe_unknown_names(|name| super::in_shard(name, shard, of));
    assert!(probed >= 1, "probed no reference, left out {refused:?}");
}

/// Every model, on main only (.config/nextest.toml): the floor over the whole corpus, which no
/// shard can hold without breaking when a case is added.
#[test]
fn an_unknown_name_in_place_of_any_reference_is_reported_on_the_whole_corpus() {
    let (probed, _) = probe_unknown_names(|_| true);
    // 2,117 on 2026-11-29; more than 500 in each of the two halves the test once ran in.
    assert!(probed > 1_000, "probed only {probed} references");
}

/// Token `n` is in the second argument of a `refines(..)` chain's `.maps(low, high)`: a name
/// of the refined model, another file, which the front end does not read. `rdra-ish refines`
/// resolves it against that model (`RefinesUnknownName`; `refines_cli.rs`,
/// `mapping_errors_are_reported_before_the_search`).
fn names_the_refined_model(tokens: &[(Token, std::ops::Range<usize>)], n: usize) -> bool {
    let (mut depth, mut comma) = (0usize, false);
    for m in (0..n).rev() {
        match &tokens[m].0 {
            Token::RParen => depth += 1,
            Token::LParen if depth > 0 => depth -= 1,
            Token::LParen => {
                return comma
                    && matches!(tokens.get(m.wrapping_sub(1)), Some((Token::Ident(w), _)) if w == "maps");
            }
            Token::Comma if depth == 0 => comma = true,
            _ => {}
        }
    }
    false
}

/// The probes of each model `keep` admits; fails on a silent one. How many it probed, and per
/// reason how many models it left out.
fn probe_unknown_names(keep: impl Fn(&str) -> bool) -> (usize, BTreeMap<&'static str, usize>) {
    let mut silent = Vec::new();
    let mut probed = 0;
    let mut refused: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (name, src) in models().into_iter().filter(|(name, _)| keep(name)) {
        let (ast, errors) = parse(&src);
        if !errors.is_empty() {
            *refused.entry("parse errors").or_insert(0) += 1;
            continue;
        }
        let (_, diags) = build_model(&ast);
        if diags.iter().any(|d| !d.is_warning) {
            *refused.entry("model errors").or_insert(0) += 1;
            continue;
        }
        let warnings = diags.len();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for item in &ast.items {
            if let Item::Instance(i) = item {
                names.insert(i.id.clone());
                names.extend(i.columns.iter().map(|c| c.name.clone()));
            }
        }
        let tokens = lex(&src).tokens;
        // One probe per name and the kinds of the tokens around it: the same reference in the
        // same position resolves the same way.
        let mut contexts = BTreeSet::new();
        let kind = |at: Option<&(Token, std::ops::Range<usize>)>| {
            at.map(|(t, _)| format!("{:?}", std::mem::discriminant(t)))
        };
        for (n, (token, span)) in tokens.iter().enumerate() {
            let Token::Ident(w) = token else { continue };
            if !names.contains(w) {
                continue;
            }
            let before = n.checked_sub(1).and_then(|m| tokens.get(m));
            if !contexts.insert((w.clone(), kind(before), kind(tokens.get(n + 1)))) {
                continue;
            }
            // A declaration's own name: `kind Name "label"` or `name:` in an entity body.
            let declares = n > 0
                && matches!(
                    tokens[n - 1].0,
                    Token::Actor
                        | Token::ExtSystem
                        | Token::System
                        | Token::Requirement
                        | Token::Adr
                        | Token::Goal
                        | Token::Nfr
                        | Token::Quality
                        | Token::Constraint
                        | Token::Business
                        | Token::Buc
                        | Token::Flow
                        | Token::Step
                        | Token::UseCase
                        | Token::Screen
                        | Token::Field
                        | Token::Event
                        | Token::Entity
                        | Token::Api
                        | Token::Dto
                        | Token::Timer
                        | Token::Medium
                        | Token::Permission
                        | Token::Variation
                        | Token::Condition
                        | Token::Property
                )
                || tokens
                    .get(n + 1)
                    .is_some_and(|(t, _)| matches!(t, Token::Colon));
            if declares || names_the_refined_model(&tokens, n) {
                continue;
            }
            let probe = format!("{}Zq9{}", &src[..span.start], &src[span.end..]);
            let (ast, errors) = parse(&probe);
            if !errors.is_empty() {
                continue;
            }
            probed += 1;
            let (_, diags) = build_model(&ast);
            if diags.iter().all(|d| d.is_warning) && diags.len() <= warnings {
                let line = src[..span.start].matches('\n').count() + 1;
                let text = src.lines().nth(line - 1).unwrap_or("").trim();
                silent.push(format!("{name}:{line}: `{w}` in `{text}`"));
            }
        }
    }
    eprintln!("unknown names: {probed} references probed, left out {refused:?}");
    assert!(
        silent.is_empty(),
        "{} silent:\n{}",
        silent.len(),
        silent.join("\n")
    );
    (probed, refused)
}

/// Claim F4's regression: a property that compares two Int columns with `!=` reads both, even
/// when nothing else reads `lim` as a number. Before, `lim` had no var and the atom read
/// `False`, so `Holds` was violated and `Broken` held.
#[test]
fn a_property_comparing_two_int_columns_reads_both() {
    let src = r#"
entity Item "i" { id: Int @pk  qty: Int @default(1)  lim: Int @default(2) }
usecase Add "a"
creates(Add, Item)
property Holds always(Item.qty != lim)
property Broken always(not (Item.qty != lim))
"#;
    let ts = super::system_from(src, Bounds::VERIFY);
    let verdict = |name: &str| {
        let i = (ts.properties().iter())
            .position(|p| p.name == name)
            .unwrap_or_else(|| panic!("no property {name}"));
        ts.decide_property(i, Caps::VERIFY, Caps::VERIFY)
    };
    assert!(matches!(
        verdict("Holds"),
        crate::lifecycle::PropertyVerdict::Holds
    ));
    assert!(matches!(
        verdict("Broken"),
        crate::lifecycle::PropertyVerdict::Violated(_)
    ));
}
