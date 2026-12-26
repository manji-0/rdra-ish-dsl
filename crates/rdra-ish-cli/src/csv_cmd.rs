//! `csv` CLI command.

use std::path::PathBuf;

use anyhow::{Context, Result};
use rdra_ish_emit::{
    csv::{
        ActorListCsvEmitter, ActorPermissionAuditCsvEmitter, ApiEntityMatrixCsvEmitter,
        ApiListCsvEmitter, BusinessInputCsvEmitter, EntityListCsvEmitter,
        PermissionCallableCsvEmitter, RelationMatrixCsvEmitter, ScreenConstraintCsvEmitter,
    },
    Emitter, View,
};
use std::fs;

use crate::cli::{CsvFormat, CsvKind};
use crate::lifecycle_gate::{gate, Lifecycle};
use crate::load::load_clean;
use crate::memory::generator_run;

pub fn run_csv(inputs: &[PathBuf], kind: CsvKind, format: CsvFormat, out: PathBuf) -> Result<()> {
    let (program, model, manifest) = load_clean(inputs)?;
    gate(
        &Lifecycle::new(&program, &model, generator_run(&model, manifest.as_ref())?),
        kind.reads(),
    )?;

    let view = View::whole();

    let (csv_content, ext) = match kind {
        CsvKind::Actor => (ActorListCsvEmitter.emit(&model, &view)?, "actor.csv"),
        CsvKind::Entity => (EntityListCsvEmitter.emit(&model, &view)?, "entity.csv"),
        CsvKind::Matrix => (RelationMatrixCsvEmitter.emit(&model, &view)?, "matrix.csv"),
        CsvKind::Api => (ApiListCsvEmitter.emit(&model, &view)?, "api.csv"),
        CsvKind::ApiMatrix => (
            ApiEntityMatrixCsvEmitter.emit(&model, &view)?,
            "api-matrix.csv",
        ),
        CsvKind::ScreenConstraints => (
            ScreenConstraintCsvEmitter.emit(&model, &view)?,
            "screen-constraints.csv",
        ),
        CsvKind::PermissionCallables => (
            PermissionCallableCsvEmitter.emit(&model, &view)?,
            "permission-callables.csv",
        ),
        CsvKind::ActorPermissionAudit => (
            ActorPermissionAuditCsvEmitter.emit(&model, &view)?,
            "actor-permission-audit.csv",
        ),
        CsvKind::BusinessInputs => (
            BusinessInputCsvEmitter.emit(&model, &view)?,
            "business-inputs.csv",
        ),
    };

    let (csv_content, ext) = match format {
        CsvFormat::Csv => (csv_content, ext.to_string()),
        CsvFormat::Markdown => (
            rdra_ish_emit::markdown::from_csv(&csv_content)?,
            ext.replace(".csv", ".md"),
        ),
    };

    let out_path = if out.extension().is_some() {
        out.clone()
    } else {
        out.with_extension(ext)
    };

    fs::write(&out_path, &csv_content)
        .with_context(|| format!("failed to write {}", out_path.display()))?;
    println!("wrote {}", out_path.display());

    Ok(())
}
