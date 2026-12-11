//! `diagram` CLI command.

use std::path::Path;

use anyhow::{Context, Result};
use clap::ValueEnum;
use rdra_ish_core::model::{NodeRef, RelKind, SemanticModel};
use rdra_ish_emit::{
    mermaid::{
        BusinessMermaidEmitter, ConditionMermaidEmitter, ContextMermaidEmitter, ErMermaidEmitter,
        EventMermaidEmitter, FlowMermaidEmitter, InformationMermaidEmitter, RdraMermaidEmitter,
        RequirementMermaidEmitter, RobustnessMermaidEmitter, ScreenMermaidEmitter,
        SequenceMermaidEmitter, StateMermaidEmitter, UsecaseMermaidEmitter,
    },
    unknown_diagram_filter_kinds, EmitError, Filter, Scope, StateView, View,
};
use rdra_ish_syntax::ast::Kind;
use std::fs;

use crate::cli::{DiagramArgs, DiagramKind};
use crate::lifecycle_gate::{Gated, Output};
use crate::session::Session;

/// Mermaid's default `maxTextSize`: a diagram with more characters is not rendered.
const MERMAID_MAX_TEXT: usize = 50_000;
/// Mermaid's default `maxEdges`: a flowchart with more edges is not rendered.
const MERMAID_MAX_EDGES: usize = 500;

/// What one diagram draws: its scope, and the entities `--entity` names for the kinds that
/// read them.
struct Shot {
    scope: Scope,
    entities: Vec<String>,
}

pub fn run_diagram(args: DiagramArgs) -> Result<()> {
    let session = Session::load(&args.inputs)?;
    if let Some(text) = draw(&session, args)? {
        print!("{text}");
    }
    Ok(())
}

/// `diagram` on a loaded model: writes the diagram to `--out`, or every diagram under it
/// for `--all`, and returns `None`; without `--out`, returns the diagram's text.
pub(crate) fn draw(session: &Session, args: DiagramArgs) -> Result<Option<String>> {
    let DiagramArgs {
        inputs: _,
        kind,
        all,
        buc,
        event,
        usecase,
        entity,
        actor,
        node_kind,
        edge_kind,
        title,
        legend,
        out,
        format: _,
    } = args;
    let model = &session.model;
    let model_path = session.model_path.as_str();
    let dress = Dress { title, legend };

    if all {
        if !event.is_empty() {
            anyhow::bail!("--all and --event cannot be combined; pass one of them");
        }
        let scoped = !buc.is_empty() || !usecase.is_empty() || !entity.is_empty();
        if scoped || !actor.is_empty() || !node_kind.is_empty() || !edge_kind.is_empty() {
            anyhow::bail!(
                "--all writes every diagram of the model; drop --buc, --usecase, --entity, --actor, --node-kind, and --edge-kind"
            );
        }
        let Some(dir) = out else {
            anyhow::bail!("--all writes one file per diagram; pass --out <directory>");
        };
        write_all(session, dress, &dir)?;
        return Ok(None);
    }

    let named: Vec<_> = [
        ("--buc", &buc),
        ("--usecase", &usecase),
        ("--entity", &entity),
        ("--actor", &actor),
        ("--event", &event),
    ]
    .into_iter()
    .filter_map(|(flag, ids)| (!ids.is_empty()).then_some(flag))
    .collect();
    if let [first, second, ..] = named[..] {
        anyhow::bail!("{first} and {second} cannot be combined; pass one of them");
    }

    if matches!(kind, DiagramKind::Sequence)
        && (buc.is_empty() && event.is_empty() && usecase.len() != 1)
    {
        anyhow::bail!("--kind sequence needs exactly one --usecase <id>, --buc <id> for a BUC, or --event <id> for an event chain");
    }
    for buc_id in &buc {
        if !model.bucs.values().any(|b| b.id == *buc_id) {
            anyhow::bail!("unknown buc `{buc_id}`");
        }
    }
    for usecase_id in &usecase {
        if !model.use_cases.values().any(|u| u.id == *usecase_id) {
            anyhow::bail!("unknown usecase `{usecase_id}`");
        }
    }
    for entity_id in &entity {
        if !model.entities.values().any(|e| e.id == *entity_id) {
            anyhow::bail!("unknown entity `{entity_id}`");
        }
    }
    for actor_id in &actor {
        if !model.actors.values().any(|a| a.id == *actor_id) {
            anyhow::bail!("unknown actor `{actor_id}`");
        }
    }
    for event_id in &event {
        if event_node(model, event_id).is_none() {
            anyhow::bail!("unknown event `{event_id}`");
        }
    }

    let by_usecase = matches!(kind, DiagramKind::Usecase | DiagramKind::Robustness);
    if !usecase.is_empty() && !by_usecase && !matches!(kind, DiagramKind::Sequence) {
        anyhow::bail!("--usecase applies only to --kind usecase, robustness, or sequence");
    }
    if !actor.is_empty() && !by_usecase {
        anyhow::bail!("--actor applies only to --kind usecase or robustness: it draws the use cases the actor performs");
    }
    let by_entity = matches!(
        kind,
        DiagramKind::State | DiagramKind::Er | DiagramKind::Information
    );
    if !entity.is_empty() && !by_entity && !by_usecase {
        anyhow::bail!(
            "--entity applies only to --kind state (its state models), er and information (it and the entities it relates to), and usecase and robustness (the use cases that touch it)"
        );
    }
    if matches!(kind, DiagramKind::State) {
        for entity_id in &entity {
            let modeled = model.entities.iter().any(|(key, e)| {
                e.id == *entity_id
                    && e.columns
                        .iter()
                        .any(|c| model.is_lifecycle_column(key, &c.name))
            });
            if !modeled {
                anyhow::bail!("entity `{entity_id}` has no state model");
            }
        }
    }

    if (!node_kind.is_empty() || !edge_kind.is_empty()) && !matches!(kind, DiagramKind::Rdra) {
        anyhow::bail!("--node-kind and --edge-kind are currently supported only for --kind rdra");
    }
    if !node_kind.is_empty() || !edge_kind.is_empty() {
        let (unknown_nodes, unknown_edges) = unknown_diagram_filter_kinds(&node_kind, &edge_kind);
        if !unknown_nodes.is_empty() || !unknown_edges.is_empty() {
            let mut parts = Vec::new();
            if !unknown_nodes.is_empty() {
                parts.push(format!("unknown --node-kind: {}", unknown_nodes.join(", ")));
            }
            if !unknown_edges.is_empty() {
                parts.push(format!("unknown --edge-kind: {}", unknown_edges.join(", ")));
            }
            anyhow::bail!("{}", parts.join("; "));
        }
    }

    // What the diagram is about, for its title.
    let about = if !actor.is_empty() {
        labels(model, &actor, actor_label)
    } else if !entity.is_empty() {
        labels(model, &entity, entity_label)
    } else if !usecase.is_empty() {
        labels(model, &usecase, usecase_label)
    } else if !buc.is_empty() {
        labels(model, &buc, buc_label)
    } else if !event.is_empty() {
        labels(model, &event, |model, id| {
            event_node(model, id)
                .and_then(|node| model.node_label(node))
                .unwrap_or(id)
                .to_string()
        })
    } else {
        String::new()
    };

    let shot = if !usecase.is_empty() {
        Shot {
            scope: Scope::UseCases(usecase),
            entities: Vec::new(),
        }
    } else if !buc.is_empty() {
        Shot {
            scope: Scope::Bucs(buc),
            entities: Vec::new(),
        }
    } else if !event.is_empty() {
        Shot {
            scope: Scope::Events(event),
            entities: Vec::new(),
        }
    } else if !actor.is_empty() {
        let performed = use_cases_of_actors(model, &actor);
        if performed.is_empty() {
            anyhow::bail!("{} performs no use case", actor.join(", "));
        }
        Shot {
            scope: Scope::UseCases(performed),
            entities: Vec::new(),
        }
    } else if !entity.is_empty() && by_usecase {
        let touching = use_cases_touching(model, &entity);
        if touching.is_empty() {
            anyhow::bail!("no use case reads or writes {}", entity.join(", "));
        }
        Shot {
            scope: Scope::UseCases(touching),
            entities: Vec::new(),
        }
    } else {
        Shot {
            scope: Scope::Whole,
            entities: entity,
        }
    };

    if matches!(kind, DiagramKind::Event) {
        for diag in rdra_ish_core::event_diagnostics(model) {
            eprintln!("warning: {}", diag.error);
        }
    }
    let lifecycle = session.lifecycle();
    let gated = diagram_output(&kind).gate(&lifecycle)?;
    let text = render(&gated, model, &kind, shot, model_path, node_kind, edge_kind)?;
    if let Some(finding) = Finding::of(&text) {
        eprintln!("{}", finding.message(&kind));
    }
    let text = dress.apply(text, &kind, &about);
    let Some(out) = out else {
        return Ok(Some(text));
    };
    let out_path = out.with_extension("mmd");
    fs::write(&out_path, &text)
        .with_context(|| format!("failed to write {}", out_path.display()))?;
    println!("wrote {}", out_path.display());
    Ok(None)
}

fn render(
    gated: &Gated,
    model: &SemanticModel,
    kind: &DiagramKind,
    shot: Shot,
    model_path: &str,
    node_kind: Vec<String>,
    edge_kind: Vec<String>,
) -> Result<String> {
    let view = View {
        state: StateView {
            entities: shot.entities,
        },
        scope: shot.scope,
        filter: match kind {
            DiagramKind::Er => Filter::Er,
            _ => Filter::None,
        },
        model_path: Some(model_path.to_string()),
        node_kinds: Vec::new(),
        edge_kinds: Vec::new(),
    }
    .with_graph_filters(node_kind, edge_kind);
    Ok(gated.emit(model, &view)?)
}

/// `--all`: the review set, one file per diagram under `dir`. The whole-model kinds that
/// stay readable at any size, each BUC's use case, robustness, flow, and sequence diagrams,
/// and each entity's state models. A diagram with nothing to draw is left out.
fn write_all(session: &Session, dress: Dress, dir: &Path) -> Result<()> {
    let model = &session.model;
    let model_path = session.model_path.as_str();
    fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let mut bucs: Vec<&str> = model.bucs.values().map(|b| b.id.as_str()).collect();
    bucs.sort_unstable();
    let mut modeled: Vec<&str> = model
        .entities
        .iter()
        .filter(|(key, e)| {
            e.columns
                .iter()
                .any(|c| model.is_lifecycle_column(*key, &c.name))
        })
        .map(|(_, e)| e.id.as_str())
        .collect();
    modeled.sort_unstable();

    let whole = [
        DiagramKind::Context,
        DiagramKind::Requirement,
        DiagramKind::Business,
        DiagramKind::Information,
        DiagramKind::Condition,
        DiagramKind::Er,
        DiagramKind::Screen,
        DiagramKind::Event,
        DiagramKind::State,
    ];
    let per_buc = [
        DiagramKind::Usecase,
        DiagramKind::Robustness,
        DiagramKind::Flow,
        DiagramKind::Sequence,
    ];
    let lifecycle = session.lifecycle();
    let mut written = 0;
    let mut empty = 0;
    let mut write = |kind: &DiagramKind, gated: &Gated, name: String, shot: Shot, about: &str| {
        let text = match render(gated, model, kind, shot, model_path, Vec::new(), Vec::new()) {
            Ok(text) => text,
            // A sequence diagram of a BUC without use cases.
            Err(err) if matches!(err.downcast_ref(), Some(EmitError::NoSequence)) => {
                empty += 1;
                return Ok(());
            }
            Err(err) => return Err(err.context(format!("failed to draw {name}"))),
        };
        let finding = Finding::of(&text);
        if matches!(finding, Some(Finding::NothingToDraw)) {
            empty += 1;
            return Ok(());
        }
        let path = dir.join(format!("{name}.mmd"));
        if let Some(finding) = finding {
            eprintln!("{}: {}", path.display(), finding.message(kind));
        }
        fs::write(&path, dress.apply(text, kind, about))
            .with_context(|| format!("failed to write {}", path.display()))?;
        println!("wrote {}", path.display());
        written += 1;
        anyhow::Ok(())
    };
    for kind in whole.iter().chain(&per_buc) {
        let name = kind_name(kind);
        // A model with lifecycle errors has no state diagram; the rest are still written.
        let gated = match diagram_output(kind).gate(&lifecycle) {
            Ok(gated) => gated,
            Err(err) => {
                eprintln!("note: --kind {name} is left out: {err}");
                continue;
            }
        };
        if whole.iter().any(|k| kind_name(k) == name) {
            let shot = Shot {
                scope: Scope::Whole,
                entities: Vec::new(),
            };
            write(kind, &gated, name.to_string(), shot, "")?;
            if matches!(kind, DiagramKind::State) {
                for entity in &modeled {
                    let shot = Shot {
                        scope: Scope::Whole,
                        entities: vec![entity.to_string()],
                    };
                    let about = entity_label(model, entity);
                    write(kind, &gated, format!("{name}__{entity}"), shot, &about)?;
                }
            }
        } else {
            for buc in &bucs {
                let shot = Shot {
                    scope: Scope::Bucs(vec![buc.to_string()]),
                    entities: Vec::new(),
                };
                let about = buc_label(model, buc);
                write(kind, &gated, format!("{name}__{buc}"), shot, &about)?;
            }
        }
    }
    println!(
        "wrote {written} diagrams to {} ({empty} with nothing to draw left out)",
        dir.display()
    );
    Ok(())
}

/// What a reader of the diagram should know before rendering it: that it draws nothing, or
/// that Mermaid's default limits refuse it.
enum Finding {
    NothingToDraw,
    TooLarge { chars: usize, edges: Option<usize> },
}

impl Finding {
    fn of(text: &str) -> Option<Finding> {
        if text.lines().any(|l| l.trim() == "%% kinds: (none)") {
            return Some(Finding::NothingToDraw);
        }
        let chars = text.chars().count();
        let flowchart = text.lines().any(|l| l.starts_with("flowchart"));
        let edges = flowchart.then(|| {
            text.lines()
                .filter(|l| !l.trim_start().starts_with("%%"))
                .filter(|l| ["-->", "-.->", "==>", "---"].iter().any(|a| l.contains(a)))
                .count()
        });
        (chars > MERMAID_MAX_TEXT || edges.unwrap_or(0) > MERMAID_MAX_EDGES)
            .then_some(Finding::TooLarge { chars, edges })
    }

    fn message(&self, kind: &DiagramKind) -> String {
        let name = kind_name(kind);
        match self {
            Finding::NothingToDraw => format!(
                "note: nothing to draw: the model declares nothing --kind {name} draws in this scope"
            ),
            Finding::TooLarge { chars, edges } => {
                let narrow = match kind {
                    DiagramKind::Usecase | DiagramKind::Robustness => {
                        "--buc, --usecase, --actor, or --entity"
                    }
                    DiagramKind::Er | DiagramKind::Information => "--buc or --entity",
                    DiagramKind::Rdra => {
                        "--buc, --node-kind, or --edge-kind, or use a narrower --kind"
                    }
                    _ => "--buc",
                };
                let size = match edges {
                    Some(edges) => format!("{chars} characters and {edges} edges"),
                    None => format!("{chars} characters"),
                };
                format!(
                    "warning: this diagram has {size}; Mermaid's defaults stop at {MERMAID_MAX_TEXT} characters (maxTextSize) and {MERMAID_MAX_EDGES} edges (maxEdges), so it does not render as is. Narrow it with {narrow}, or raise the limits in the renderer's config"
                )
            }
        }
    }
}

/// `--title` and `--legend`: what a rendered diagram shows of itself. The `%%` header says
/// the same to a reader of the text, and a renderer drops it.
#[derive(Clone, Copy)]
struct Dress {
    title: bool,
    legend: bool,
}

impl Dress {
    fn apply(self, text: String, kind: &DiagramKind, about: &str) -> String {
        let mut text = text;
        if self.legend {
            text = with_legend(text);
        }
        if self.title {
            let name = kind_title(kind);
            let title = if about.is_empty() {
                name.to_string()
            } else {
                format!("{name}: {about}")
            };
            // YAML front matter; a double-quoted scalar escapes `\` and `"`.
            let quoted = title.replace('\\', "\\\\").replace('"', "\\\"");
            text = format!("---\ntitle: \"{quoted}\"\n---\n{text}");
        }
        text
    }
}

/// A flowchart with a `凡例` subgraph that holds one node per node class it styles, before
/// its `classDef` lines. Other diagram types have no node classes and stay as they are.
fn with_legend(text: String) -> String {
    if !text.lines().any(|l| l.starts_with("flowchart")) {
        return text;
    }
    let classes: Vec<&str> = text
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("classDef "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    let Some(at) = text.find("\n  classDef ") else {
        return text;
    };
    let mut legend = String::from("\n  subgraph legend[\"凡例\"]");
    for class in &classes {
        legend.push_str(&format!("\n    legend__{class}[\"{class}\"]:::{class}"));
    }
    legend.push_str("\n  end");
    let mut out = text.clone();
    out.insert_str(at, &legend);
    out
}

fn labels(
    model: &SemanticModel,
    ids: &[String],
    label: impl Fn(&SemanticModel, &str) -> String,
) -> String {
    ids.iter()
        .map(|id| label(model, id))
        .collect::<Vec<_>>()
        .join("、")
}

fn buc_label(model: &SemanticModel, id: &str) -> String {
    model
        .bucs
        .values()
        .find(|b| b.id == id)
        .map_or_else(|| id.to_string(), |b| b.label.clone())
}

fn event_node<'a>(model: &'a SemanticModel, id: &str) -> Option<&'a NodeRef> {
    model.symbols.lookup_qualified(&Kind::Event, id)
}

fn usecase_label(model: &SemanticModel, id: &str) -> String {
    model
        .use_cases
        .values()
        .find(|u| u.id == id)
        .map_or_else(|| id.to_string(), |u| u.label.clone())
}

fn entity_label(model: &SemanticModel, id: &str) -> String {
    model
        .entities
        .values()
        .find(|e| e.id == id)
        .map_or_else(|| id.to_string(), |e| e.label.clone())
}

fn actor_label(model: &SemanticModel, id: &str) -> String {
    model
        .actors
        .values()
        .find(|a| a.id == id)
        .map_or_else(|| id.to_string(), |a| a.label.clone())
}

/// The ids of the use cases one of `actors` performs, directly or through a BUC.
fn use_cases_of_actors(model: &SemanticModel, actors: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = model
        .use_cases
        .iter()
        .filter(|(key, _)| {
            rdra_ish_core::actors_for_usecase(model, *key)
                .into_iter()
                .any(|a| actors.contains(&model.actors[a].id))
        })
        .map(|(_, u)| u.id.clone())
        .collect();
    ids.sort_unstable();
    ids
}

/// The ids of the use cases that read or write one of `entities`, themselves or through an
/// API they invoke.
fn use_cases_touching(model: &SemanticModel, entities: &[String]) -> Vec<String> {
    let touched = |node: &NodeRef| {
        model.relations.iter().any(|rel| {
            rel.from == *node
                && matches!(
                    rel.kind,
                    RelKind::Reads | RelKind::Creates | RelKind::Updates | RelKind::Deletes
                )
                && matches!(&rel.to, NodeRef::Entity(e) if entities.contains(&model.entities[*e].id))
        })
    };
    let mut ids: Vec<String> = model
        .use_cases
        .iter()
        .filter(|(key, _)| {
            let node = NodeRef::UseCase(*key);
            touched(&node)
                || model
                    .relations
                    .iter()
                    .any(|rel| rel.kind == RelKind::Invokes && rel.from == node && touched(&rel.to))
        })
        .map(|(_, u)| u.id.clone())
        .collect();
    ids.sort_unstable();
    ids
}

/// The `--kind` value.
fn kind_name(kind: &DiagramKind) -> String {
    kind.to_possible_value()
        .expect("no diagram kind is skipped")
        .get_name()
        .to_string()
}

/// The diagram's name as RDRA calls it, for its title.
fn kind_title(kind: &DiagramKind) -> &'static str {
    match kind {
        DiagramKind::Rdra => "RDRA",
        DiagramKind::Context => "システムコンテキスト",
        DiagramKind::Requirement => "要求モデル",
        DiagramKind::Business => "業務の流れ図",
        DiagramKind::Usecase => "UC複合図",
        DiagramKind::Robustness => "ロバストネス図",
        DiagramKind::Sequence => "シーケンス図",
        DiagramKind::Information => "情報モデル",
        DiagramKind::Condition => "バリエーション・条件",
        DiagramKind::Flow => "業務フロー",
        DiagramKind::Screen => "画面遷移図",
        DiagramKind::Er => "ER図",
        DiagramKind::State => "状態モデル",
        DiagramKind::Event => "システム間連携",
    }
}

fn diagram_output(kind: &DiagramKind) -> Output {
    match kind {
        DiagramKind::Rdra => Output::declared(RdraMermaidEmitter),
        DiagramKind::Context => Output::declared(ContextMermaidEmitter),
        DiagramKind::Requirement => Output::declared(RequirementMermaidEmitter),
        DiagramKind::Business => Output::declared(BusinessMermaidEmitter),
        DiagramKind::Usecase => Output::declared(UsecaseMermaidEmitter),
        DiagramKind::Robustness => Output::declared(RobustnessMermaidEmitter),
        DiagramKind::Sequence => Output::declared(SequenceMermaidEmitter),
        DiagramKind::Information => Output::declared(InformationMermaidEmitter),
        DiagramKind::Condition => Output::declared(ConditionMermaidEmitter),
        DiagramKind::Flow => Output::declared(FlowMermaidEmitter),
        DiagramKind::Screen => Output::declared(ScreenMermaidEmitter),
        DiagramKind::Er => Output::declared(ErMermaidEmitter),
        DiagramKind::State => Output::states(StateMermaidEmitter),
        DiagramKind::Event => Output::declared(EventMermaidEmitter),
    }
}
