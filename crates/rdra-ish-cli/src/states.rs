//! `states` CLI command.

use std::path::PathBuf;

use anyhow::{bail, Result};
use rdra_ish_core::lifecycle::{
    derive_screen_states, derive_states_built, has_errors, Bounds, BoundsLine, Caps, Rows, Scope,
    Severity, Site, TransitionSystem, UnknownId,
};
use rdra_ish_core::{fingerprint, format_location, ResolvedProgram, SemanticModel};
use rdra_ish_emit::screen_state;
use rdra_ish_emit::state_pattern::{render_csv, render_json, render_table};

use crate::cli::{BoundsArgs, CapArgs, ScopeArgs, ScreenStatesArgs, StatesFormat};
use crate::load::load_clean;
use crate::memory::{enforce, Budgeted};
use crate::state_findings::{state_diag_message, Finding};

pub fn run_states(
    inputs: &[PathBuf],
    format: StatesFormat,
    bounds: &BoundsArgs,
    caps: &CapArgs,
    scope: &ScopeArgs,
    screen: &ScreenStatesArgs,
) -> Result<()> {
    let (program, model, manifest) = load_clean(inputs)?;
    let bounds = bounds.bounds(&model, manifest.as_ref())?;
    enforce(caps.memory, manifest.as_ref(), Budgeted::Check);
    let caps = caps.caps(&bounds);
    let scope = scope.resolve(&model)?;
    if screen.screens || !screen.screen.is_empty() {
        return run_screens(
            (inputs, &program),
            &model,
            bounds,
            caps,
            &scope,
            screen,
            format,
        );
    }
    let locate = |site: &Site| format_location(&program, site.span.as_ref()?);

    // Exit on structured severity (not string scan) so csv and json also fail-closed.
    let (report, ts) = derive_states_built(&model, &scope, bounds, caps, Rows::Listed);
    eprintln!("{}", report.bounds_line(&model));
    for d in report.unattributed() {
        eprintln!("{}", Finding::new(d, &[], state_diag_message(d)));
    }
    for (ids, d) in report.outside_views(&model) {
        let message = format!("{}: {}", ids.join(", "), state_diag_message(d));
        eprintln!("{}", Finding::new(d, &ids, message));
    }
    let not_checked = report.not_checked(&ts, &model);
    if !not_checked.is_empty() {
        eprintln!("{not_checked}");
    }

    // The table prints each entity's diagnostics under it; csv has no place for them, so they
    // go to stderr as `check` prints them.
    if matches!(format, StatesFormat::Csv) {
        for r in &report.views {
            for d in &r.diagnostics {
                let message = format!(
                    "state derivation for entity '{}': {}",
                    r.entity_id,
                    state_diag_message(d)
                );
                eprintln!("{}", Finding::new(d, &[&r.entity_id], message));
            }
        }
    }

    let output = match format {
        StatesFormat::Table => render_table(&report.views, &model),
        StatesFormat::Csv => render_csv(&report.views)?,
        StatesFormat::Json => render_json(&report.views, &model, &locate)?,
    };
    print!("{}", output);

    if report.has_errors() {
        std::process::exit(1);
    }

    Ok(())
}

fn run_screens(
    (inputs, program): (&[PathBuf], &ResolvedProgram),
    model: &SemanticModel,
    bounds: Bounds,
    caps: Caps,
    scope: &Scope,
    screen: &ScreenStatesArgs,
    format: StatesFormat,
) -> Result<()> {
    let mut keys = Vec::new();
    if screen.screens {
        if model.screens.is_empty() {
            bail!("model declares no screens");
        }
        keys.extend(model.screens.keys());
    } else {
        for id in &screen.screen {
            let key = model
                .screens
                .iter()
                .find_map(|(key, screen)| (screen.id == *id).then_some(key))
                .ok_or_else(|| UnknownId {
                    kind: "screen",
                    id: id.clone(),
                })?;
            keys.push(key);
        }
    }
    keys.sort_by_key(|key| &model.screens[*key].id);
    keys.dedup();
    let built = TransitionSystem::build(model, bounds.clone(), scope);
    let bounds_line = BoundsLine {
        bounds,
        ints: built.ts.ints().clone(),
        caps: Some(caps),
        tla: false,
        scope: scope.line(model, &built.selection),
    };
    eprintln!("{bounds_line}");
    for d in &built.diags {
        let ids: Vec<_> = d
            .entities
            .iter()
            .map(|k| model.entities[*k].id.as_str())
            .collect();
        eprintln!(
            "{}",
            Finding::new(&d.diag, &ids, state_diag_message(&d.diag))
        );
    }
    if has_errors(&built.diags) {
        std::process::exit(1);
    }
    let views = derive_screen_states(model, &built.ts, scope, &keys, caps);
    if matches!(format, StatesFormat::Csv) {
        for view in &views {
            for d in &view.diagnostics {
                let message = format!("screen '{}': {}", view.screen_id, state_diag_message(d));
                eprintln!("{}", Finding::new(d, &[&view.screen_id], message));
            }
        }
    }
    let output = match format {
        StatesFormat::Table => screen_state::render_table(&views),
        StatesFormat::Csv => screen_state::render_csv(&views)?,
        StatesFormat::Json => {
            let inputs = inputs
                .iter()
                .map(|path| crate::paths::shown(path))
                .collect::<Vec<_>>()
                .join(" ");
            let model_hash = fingerprint::program_hash(program);
            screen_state::render_json(
                &views,
                model,
                &|site| format_location(program, site.span.as_ref()?),
                &screen_state::JsonContext {
                    inputs: &inputs,
                    model_hash: &model_hash,
                    bounds_line: &bounds_line,
                    scope,
                    screens: &screen.screen,
                },
            )?
        }
    };
    print!("{output}");
    if views.iter().any(|v| {
        v.truncated
            || v.diagnostics
                .iter()
                .any(|d| d.severity() == Severity::Error)
    }) {
        std::process::exit(1);
    }
    Ok(())
}
