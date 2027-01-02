//! CLI export artifact dispatch.

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroU8;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rdra_ish_core::lifecycle::{
    has_errors, Bounds, Built, Caps, Cone, EntId, Scope, Severity, Target, TransitionSystem,
};
use rdra_ish_core::SemanticModel;
use rdra_ish_emit::{
    asyncapi::AsyncApiJsonEmitter,
    dbml::DbmlEmitter,
    json_schema::JsonSchemaEmitter,
    mermaid::ErMermaidEmitter,
    openapi::OpenApiJsonEmitter,
    sql::SqlEmitter,
    tla::{self, PrintMode, TlaBundle},
    View,
};

use crate::cli::{ExportKind, SqlDialect};
use crate::lifecycle_gate::{gate, Lifecycle, Output, Reads};
use crate::load::load_clean;
use crate::memory::generator_run;
use crate::state_findings::Finding;

/// What an export kind writes: an artifact its emitter prints, or the TLA+ bundle, which is
/// built from the transition system and is not an [`Emitter`].
pub enum Export {
    Artifact(Output, &'static str),
    Tla,
}

pub fn export_output(kind: &ExportKind, dialect: SqlDialect) -> Export {
    match kind {
        ExportKind::Openapi => {
            Export::Artifact(Output::declared(OpenApiJsonEmitter), "openapi.json")
        }
        ExportKind::Asyncapi => {
            Export::Artifact(Output::declared(AsyncApiJsonEmitter), "asyncapi.json")
        }
        ExportKind::Dbml => Export::Artifact(Output::declared(DbmlEmitter), "schema.dbml"),
        ExportKind::Sql => Export::Artifact(
            Output::declared(SqlEmitter {
                dialect: dialect.dialect(),
            }),
            "schema.sql",
        ),
        ExportKind::JsonSchema => {
            Export::Artifact(Output::declared(JsonSchemaEmitter), "json-schema.json")
        }
        ExportKind::MermaidEr => Export::Artifact(Output::declared(ErMermaidEmitter), "er.mmd"),
        ExportKind::Tla => Export::Tla,
    }
}

pub(crate) fn run_export(
    inputs: &[PathBuf],
    kind: &ExportKind,
    out: &Path,
    (instance_count, instances, int_range_max): (u32, &[InstanceOverride], u32),
    dialect: SqlDialect,
) -> Result<()> {
    let (program, model, manifest) = load_clean(inputs)?;
    let run = generator_run(&model, manifest.as_ref())?;
    // An artifact gates by what its emitter reads. The TLA+ export gates after `tla_export`,
    // whose build errors stop it first.
    match export_output(kind, dialect) {
        Export::Artifact(output, ext) => {
            let content = output
                .gate(&Lifecycle::new(&program, &model, run))?
                .emit(&model, &View::whole())?;
            let out_path = if out.extension().is_some() {
                out.to_path_buf()
            } else {
                out.with_extension(ext)
            };
            fs::write(&out_path, &content)
                .with_context(|| format!("failed to write {}", out_path.display()))?;
            println!("wrote {}", out_path.display());
            Ok(())
        }
        Export::Tla => {
            let module_name =
                tla_file(out).map_or_else(|| "RdraSpec".to_string(), |(_, stem)| stem);
            let bounds = verify_bounds(
                (instance_count, instances, int_range_max),
                manifest.as_ref(),
                &model,
            )?;
            let TlaExport {
                whole: bundle,
                state_models,
            } = tla_export(&model, bounds, &module_name)?;
            gate(&Lifecycle::new(&program, &model, run), Reads::System)?;
            write_tla(out, bundle, state_models)
        }
    }
}

/// `-o X.tla`: the directory the file sits in (`.` for a bare name) and its module name `X`.
pub(crate) fn tla_file(out: &Path) -> Option<(PathBuf, String)> {
    if !out.extension().is_some_and(|e| e == "tla") {
        return None;
    }
    let stem = out
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("RdraSpec")
        .to_string();
    let dir = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Some((dir, stem))
}

/// Write the bundle where `-o` points: `X.tla` and its `X.cfg`, `X.cfg` and its `X.tla`, or
/// the bundle's own module name under a directory. The state-model modules go beside it.
/// When the print-time checks fault any module (`TlaBundle::faults`), nothing is written.
fn write_tla(out: &Path, bundle: TlaBundle, state_models: Vec<(TlaBundle, String)>) -> Result<()> {
    for b in std::iter::once(&bundle).chain(state_models.iter().map(|(b, _)| b)) {
        if !b.faults.is_empty() {
            bail!(
                "the TLA+ module {} does not print the system (a tool bug): {}",
                b.module_name,
                b.faults.join("; ")
            );
        }
    }
    let ext = out.extension();
    let (tla_path, cfg_path) = if ext.is_some_and(|e| e == "tla") {
        (out.to_path_buf(), out.with_extension("cfg"))
    } else if ext.is_some_and(|e| e == "cfg") {
        (out.with_extension("tla"), out.to_path_buf())
    } else {
        let dir = if out.is_dir() || ext.is_none() {
            out.to_path_buf()
        } else {
            out.parent().unwrap_or(Path::new(".")).to_path_buf()
        };
        if !dir.exists() {
            fs::create_dir_all(&dir)
                .with_context(|| format!("failed to create {}", dir.display()))?;
        }
        (
            dir.join(format!("{}.tla", bundle.module_name)),
            dir.join(format!("{}.cfg", bundle.module_name)),
        )
    };
    let dir = match tla_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let mut files = vec![(tla_path, bundle.tla), (cfg_path, bundle.cfg)];
    for (sm, witnesses) in state_models {
        files.push((dir.join(format!("{}.tla", sm.module_name)), sm.tla));
        files.push((dir.join(format!("{}.cfg", sm.module_name)), sm.cfg));
        let cfg = sm
            .witness_cfg
            .expect("a state-model module has a witness cfg");
        files.push((dir.join(format!("{witnesses}.cfg")), cfg));
    }
    for (path, text) in &files {
        fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))?;
    }
    for (path, _) in &files {
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// `--instances <Entity>=<n>`: the slot count of one entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceOverride {
    pub entity: String,
    pub count: NonZeroU8,
}

impl std::str::FromStr for InstanceOverride {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let Some((entity, count)) = s.split_once('=') else {
            return Err(format!("expected <Entity>=<n>, as Loan=4, not `{s}`"));
        };
        let entity = entity.trim();
        if entity.is_empty() {
            return Err(format!("no entity before `=` in `{s}`"));
        }
        let count = count
            .trim()
            .parse::<u8>()
            .ok()
            .and_then(NonZeroU8::new)
            .ok_or_else(|| format!("the count of {entity} must be between 1 and 255"))?;
        Ok(InstanceOverride {
            entity: entity.to_string(),
            count,
        })
    }
}

/// `--instance-count`, `--int-range-max`, and `--instances` as the system's bounds; a later
/// `--instances` for one entity replaces an earlier one.
pub fn tla_bounds(
    instance_count: u32,
    int_range_max: u32,
    instances: &[InstanceOverride],
) -> Result<Bounds> {
    let bounds = checked_bounds(instance_count, int_range_max, instances)?;
    if bounds.most().get() == 1 {
        eprintln!(
            "warning: --instance-count 1 yields singleton Entity_Ids; multi-entity .along / quantifiers cannot distinguish instances"
        );
    }
    Ok(bounds)
}

/// What `verify` and `export --kind tla` run at: the flags, with `instances` under [verify]
/// in the manifest beneath them, checked against `model`.
pub fn verify_bounds(
    (instance_count, instances, int_range_max): (u32, &[InstanceOverride], u32),
    manifest: Option<&rdra_ish_core::project::Manifest>,
    model: &SemanticModel,
) -> Result<Bounds> {
    let flags = tla_bounds(instance_count, int_range_max, instances)?;
    model_bounds(
        flags,
        manifest.map(|m| &m.verify.instances),
        "verify",
        model,
    )
}

/// `--instance-count`, `--int-range-max`, and `--instances` as the system's bounds,
/// validated and silent. The entity ids are checked once the model is loaded
/// (`model_bounds`).
pub fn checked_bounds(
    instance_count: u32,
    int_range_max: u32,
    overrides: &[InstanceOverride],
) -> Result<Bounds> {
    let Some(instances) = u8::try_from(instance_count).ok().and_then(NonZeroU8::new) else {
        bail!("--instance-count must be between 1 and 255");
    };
    let int_max = match u8::try_from(int_range_max) {
        Ok(0) => bail!(
            "--int-range-max must be >= 1 (IntRange 0..0 is not a useful verification domain)"
        ),
        Ok(n) => n,
        Err(_) => bail!("--int-range-max must be at most 255"),
    };
    let mut bounds = Bounds::uniform(instances, int_max);
    for o in overrides {
        bounds.per_entity.insert(o.entity.clone(), o.count);
    }
    Ok(bounds)
}

/// `bounds` from the flags with `table`, the `instances` of the command's `rdra.toml`
/// section (`section` names it), beneath them: a flag replaces the table's count of its
/// entity. Every id the flags or the table name must be an entity of `model`. An entity that
/// neither names gets the slots one call needs of it ([`Bounds::with_roles`]).
pub fn model_bounds(
    mut bounds: Bounds,
    table: Option<&std::collections::BTreeMap<String, NonZeroU8>>,
    section: &str,
    model: &SemanticModel,
) -> Result<Bounds> {
    let known = |id: &str| model.entities.values().any(|e| e.id == id);
    let ids = || {
        let mut ids: Vec<&str> = model.entities.values().map(|e| e.id.as_str()).collect();
        ids.sort_unstable();
        ids.join(", ")
    };
    if let Some(id) = bounds.per_entity.keys().find(|id| !known(id)) {
        bail!(
            "--instances names {id}, which is no entity of the model; the entities are {}",
            ids()
        );
    }
    for (id, n) in table.into_iter().flatten() {
        if !known(id) {
            bail!(
                "rdra.toml: `instances` under [{section}] names {id}, which is no entity of the model; the entities are {}",
                ids()
            );
        }
        bounds.per_entity.entry(id.clone()).or_insert(*n);
    }
    Ok(bounds.with_roles(model))
}

/// What `export --kind tla` writes: the whole system in Check mode, and a module per entity
/// cone with the state-model checks `verify` gets from BFS, each with the stem of its
/// `_witnesses` cfg.
pub struct TlaExport {
    pub whole: TlaBundle,
    pub state_models: Vec<(TlaBundle, String)>,
}

/// The export after the `checked_system` gate. The whole module keeps the name `-o` gives it.
pub fn tla_export(model: &SemanticModel, bounds: Bounds, module_name: &str) -> Result<TlaExport> {
    let built = checked_system(model, bounds, &Scope::ALL)?;
    let whole = tla::print(&built.ts, PrintMode::Check, module_name);
    let mut modules = Modules::default();
    modules.claim(&whole.module_name);
    let state_models = state_model_specs(&built.ts, &mut modules);
    Ok(TlaExport {
        whole,
        state_models,
    })
}

/// One `StateModel_<E>` module per entity cone whose entities have a state model, `E` the
/// first of them: the cone as `verify`'s BFS explores it (`explore_targets_reduced`), so TLC
/// reaches the states the BFS reaches. Entities with one cone share its module, and the
/// reduction keeps the seeds of all of them, as there.
fn state_model_specs(ts: &TransitionSystem, modules: &mut Modules) -> Vec<(TlaBundle, String)> {
    let mut groups: Vec<(Cone, Vec<EntId>)> = Vec::new();
    for e in ts.entity_ids() {
        let cone = ts.target_cone(Target::Entity(e));
        match groups.iter_mut().find(|(c, _)| *c == cone) {
            Some((_, shared)) => shared.push(e),
            None => groups.push((cone, vec![e])),
        }
    }
    let mut out = Vec::new();
    for (cone, shared) in groups {
        let Some(first) = shared
            .iter()
            .find(|e| !ts.state_model_states(**e).is_empty())
        else {
            continue;
        };
        let seeds = shared.iter().map(|e| ts.target_seed(Target::Entity(*e)));
        let sub = ts.reduced_cone(&cone, seeds, Caps::VERIFY);
        let local: Vec<EntId> = shared
            .iter()
            .map(|e| {
                let key = ts.entity(*e).key;
                sub.entity_ids()
                    .find(|x| sub.entity(*x).key == key)
                    .expect("an entity is in its own cone")
            })
            .collect();
        let module = modules.claim(&format!("StateModel_{}", ts.entity(*first).id));
        let witnesses = modules.claim(&format!("{module}_witnesses"));
        out.push((tla::print_state_models(&sub, &local, &module), witnesses));
    }
    out
}

/// The module and cfg names one run writes into its directory. A name an earlier one took
/// gets the first free `_<k>`, k from 2, so no file or its `.states` and `.tmp` dirs
/// overwrite another's; a run whose names collide with nothing keeps every name. Names are
/// kept apart ignoring ASCII case, as a file system that folds case would see them
/// (`Cone_Ready.tla` and `Cone_ready.tla` are one file on macOS and Windows).
#[derive(Default)]
pub(crate) struct Modules {
    claimed: BTreeSet<String>,
    /// Nothing writes or runs the modules (`unread`).
    unread: bool,
}

impl Modules {
    /// The names of a run that writes no module and starts no TLC. `print` then gives the
    /// names alone. A debug or `shadow` build prints the text all the same, for the
    /// print-time checks.
    pub(crate) fn unread() -> Self {
        Modules {
            unread: !cfg!(any(debug_assertions, feature = "shadow")),
            ..Modules::default()
        }
    }

    /// The module `name` of `ts`, or its names alone when nothing reads the module.
    pub(crate) fn print(&self, ts: &TransitionSystem, mode: PrintMode, name: &str) -> TlaBundle {
        match self.unread {
            true => tla::print_names(ts, name),
            false => tla::print(ts, mode, name),
        }
    }

    pub(crate) fn claim(&mut self, want: &str) -> String {
        let base = tla::module_name_of(want);
        let mut name = base.clone();
        let mut k = 2;
        while !self.claimed.insert(name.to_ascii_lowercase()) {
            name = format!("{base}_{k}");
            k += 1;
        }
        name
    }

    /// The `n`th rerun cfg of `module`: `<module>_rest<n>.cfg`, unless that is another
    /// module's cfg. Rerun names cannot collide with each other: each ends in its own
    /// module's name, `_rest<n>`, and the suffix this adds.
    pub(crate) fn rest_cfg(&self, module: &str, n: usize) -> String {
        let base = format!("{module}_rest{n}");
        let mut name = base.clone();
        let mut k = 2;
        while self.claimed.contains(&name.to_ascii_lowercase()) {
            name = format!("{base}_{k}");
            k += 1;
        }
        format!("{name}.cfg")
    }
}

/// Builds the transition system of `scope` at `bounds` and reports its diagnostics. Any Error
/// diagnostic stops the command, the gate `states` and `check` apply too; an error the
/// scope defers is in `selection.deferred` and does not.
pub fn checked_system(model: &SemanticModel, bounds: Bounds, scope: &Scope) -> Result<Built> {
    let built = TransitionSystem::build(model, bounds, scope);
    for d in &built.diags {
        if d.diag.severity() == Severity::Info {
            continue;
        }
        let ids: Vec<&str> = d
            .entities
            .iter()
            .map(|ek| model.entities[*ek].id.as_str())
            .collect();
        let message = if ids.is_empty() {
            d.diag.to_string()
        } else {
            format!("{}: {}", ids.join(", "), d.diag)
        };
        eprintln!("{}", Finding::new(&d.diag, &ids, message));
    }
    if has_errors(&built.diags) {
        bail!("the lifecycle model has errors; no TLA+ written");
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module the print-time checks fault is not written, nor any module beside it, and the
    /// error names the module and its faults. A debug build panics at the print itself, so
    /// the fault is set by hand on a module that printed without one.
    #[test]
    fn export_writes_nothing_when_a_module_is_faulted() {
        let case = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/engine_corpus/cone_fold_key_dropped.rdra");
        let model = rdra_ish_core::load_project(&[case], None)
            .expect("the case loads")
            .model;
        let export = |faulted: bool| {
            let mut e = tla_export(&model, Bounds::VERIFY, "RdraSpec").expect("it prints");
            assert!(e.whole.faults.is_empty());
            assert!(e.state_models.iter().all(|(b, _)| b.faults.is_empty()));
            if faulted {
                let (last, _) = e.state_models.last_mut().expect("a state-model module");
                last.faults
                    .push("Succ: cell 13 of Succ_Use is not class 12's moves".to_string());
            }
            e
        };
        let dir = std::env::temp_dir().join(format!("rdra-ish-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let e = export(true);
        let module = e.state_models.last().expect("one").0.module_name.clone();
        let err = write_tla(&dir, e.whole, e.state_models).expect_err("a faulted module");
        assert_eq!(
            err.to_string(),
            format!("the TLA+ module {module} does not print the system (a tool bug): Succ: cell 13 of Succ_Use is not class 12's moves")
        );
        assert!(!dir.exists(), "nothing is written");
        let e = export(false);
        write_tla(&dir, e.whole, e.state_models).expect("no fault, so it writes");
        assert!(dir.join("RdraSpec.tla").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
