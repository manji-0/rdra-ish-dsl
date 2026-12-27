//! `[code.<lang>] skeletons` (docs/design/codegen-skeletons.md): where the hand-written files of
//! the service layer are, what the probe then binds without being told, and what
//! `check --code` says of the files: one that is missing, not written yet, or left over.
//!
//! Their text is read only for the mark of a function nobody has written and for the first line
//! `codegen` gave them.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use rdra_ish_core::project::{CodeTarget, Manifest};
use rdra_ish_emit::codegen::dto::{DtoBinding, GO_VERSION};
use rdra_ish_emit::codegen::skeleton::{
    skeletons, unwritten_mark, Skeleton, SkeletonBinding, HEADER, SQL_HEADER,
};
use rdra_ish_emit::codegen::Lang;

use super::go::{normalize, qualifier};
use super::{CodeDiagnostic, Target};
use crate::generated_file::stamp;
use crate::paths::{relative, shown};

/// `target` with what the skeletons' directory settles filled in where the table does not:
/// `service`, `new` and `module`, which the probe binds. The table itself without `skeletons`.
pub(crate) fn bound(name: &str, target: &CodeTarget, manifest: &Manifest) -> Result<CodeTarget> {
    let mut out = target.clone();
    let Some(dir) = &target.skeletons else {
        return Ok(out);
    };
    let table = format!("[code.{name}] in {}", shown(&manifest.path));
    let at = |p: &Path| normalize(&manifest.dir().join(p));
    let (dir_at, domain_at) = (at(dir), at(target.code_file()));
    if target.stores.is_some() {
        let ext = if name == "rust" { "rs" } else { name };
        let file = dir_at.join(format!("stores.{ext}"));
        if by_hand(&file) {
            bail!(
                "{table}: `stores` writes {}, and a hand-written file is there: move it first",
                shown(&file)
            );
        }
    }
    let (service, new) = match name {
        "ts" => (
            format!("{}#Port", dir.join("db.ts").to_string_lossy()),
            "service.testPort()".to_string(),
        ),
        "go" => {
            let import = go_import(&dir_at).with_context(|| {
                format!(
                    "{table}: no go.mod at or above `skeletons` ({})",
                    shown(&dir_at)
                )
            })?;
            let domain_dir = domain_at.parent().unwrap_or(Path::new(""));
            out.module = out.module.or_else(|| go_import(domain_dir));
            let package = qualifier(&import);
            (format!("{import}.Port"), format!("{package}.NewTestPort()"))
        }
        _ => {
            let (krate, src) = crate_of(&dir_at).with_context(|| {
                format!(
                    "{table}: no Cargo.toml above `skeletons` ({})",
                    shown(&dir_at)
                )
            })?;
            let module = |file: &Path| {
                rust_module(&krate, &src, file).with_context(|| {
                    format!(
                        "{table}: `domain` and `skeletons` are modules of one crate, under {}",
                        shown(&src)
                    )
                })
            };
            if out.module.is_none() {
                out.module = Some(module(&domain_at)?);
            }
            let db = module(&dir_at.join("db.rs"))?;
            (format!("{db}::Port"), format!("{db}::test_port()"))
        }
    };
    out.service.get_or_insert(service);
    if out.traces.is_some() {
        out.new.get_or_insert(new);
    }
    if name == "go" && dir_at.join("x").parent() == domain_at.parent() {
        bail!("{table}: `skeletons` is the directory of `domain`: the hand-written files need a package of their own");
    }
    Ok(out)
}

/// The expression that makes the skeletons' test database, for the probe's store check.
pub(super) fn test_db(t: &Target<'_>) -> Option<String> {
    let dir = normalize(&t.path(t.target.skeletons.as_ref()?));
    match t.name {
        "ts" => {
            // `service` in the probe is the module `[code.ts] service` names.
            let (file, _) = t.target.service.as_deref()?.rsplit_once('#')?;
            (normalize(&t.path(Path::new(file))) == dir.join("db.ts"))
                .then(|| "service.openTestDb()".to_string())
        }
        "go" => {
            let import = go_import(&dir)?;
            // The probe imports the service's package alone.
            (t.target.service.as_deref()?.rsplit_once('.')?.0 == import)
                .then(|| format!("{}.NewTestPort().Db", qualifier(&import)))
        }
        _ => {
            let (krate, src) = crate_of(&dir)?;
            let db = rust_module(&krate, &src, &dir.join("db.rs"))?;
            Some(format!("{db}::test_port().0"))
        }
    }
}

/// The nearest go.mod to `dir`: its directory and text.
fn go_mod(dir: &Path) -> Option<(&Path, String)> {
    dir.ancestors()
        .find_map(|d| Some((d, std::fs::read_to_string(d.join("go.mod")).ok()?)))
}

/// The Go release a go.mod asks for: its `go` line's; `None` without one.
fn go_version(text: &str) -> Option<(u32, u32)> {
    let version = text.lines().find_map(|l| {
        let mut words = l.split_whitespace();
        (words.next() == Some("go")).then(|| words.next())?
    })?;
    let mut parts = version.split('.');
    let mut number = || -> Option<u32> {
        let part = parts.next()?;
        let digits = part.find(|c: char| !c.is_ascii_digit());
        part[..digits.unwrap_or(part.len())].parse().ok()
    };
    Some((number()?, number()?))
}

/// The import path of the package in `dir`: the module of the nearest go.mod, and the way down.
fn go_import(dir: &Path) -> Option<String> {
    let (root, text) = go_mod(dir)?;
    let module = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("module "))?
        .split("//")
        .next()?
        .trim()
        .trim_matches('"')
        .to_string();
    Some(match relative(root, dir) {
        rel if rel.is_empty() => module,
        rel => format!("{module}/{rel}"),
    })
}

/// The name of the library crate `path` is in, and its `src` directory.
fn crate_of(path: &Path) -> Option<(String, PathBuf)> {
    let (root, text) = path
        .ancestors()
        .find_map(|d| Some((d, std::fs::read_to_string(d.join("Cargo.toml")).ok()?)))?;
    let name_in = |table: &str| {
        text.lines()
            .map(str::trim)
            .skip_while(|l| *l != table)
            .skip(1)
            .take_while(|l| !l.starts_with('['))
            .find_map(|l| {
                let (key, value) = l.split_once('=')?;
                (key.trim() == "name").then(|| value.split('#').next().unwrap_or(value))
            })
            .map(|v| v.trim().trim_matches('"').replace('-', "_"))
    };
    let name = name_in("[lib]").or_else(|| name_in("[package]"))?;
    Some((name, root.join("src")))
}

/// The path of the module `file` holds: `shop::svc::db` for `src/svc/db.rs`.
fn rust_module(krate: &str, src: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(src).ok()?.with_extension("");
    let mut parts = vec![krate.to_string()];
    parts.extend(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    if parts.last().is_some_and(|p| p == "mod" || p == "lib") {
        parts.pop();
    }
    Some(parts.join("::"))
}

/// How the DTOs' file at `dto` names the domain code at `domain`: an import specifier, a module
/// of the same crate, or the import path of another package.
pub(crate) fn dto_binding(
    table: &str,
    lang: Lang,
    dto: &Path,
    domain: &Path,
    package: &str,
) -> Result<DtoBinding> {
    let dir = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
    match lang {
        Lang::TypeScript => Ok(DtoBinding {
            domain: super::ts::specifier(&dir(dto), domain),
            ..DtoBinding::default()
        }),
        Lang::Rust => {
            let inner = |file: &Path| {
                let (krate, src) = crate_of(file)?;
                let module = rust_module(&krate, &src, file)?;
                Some((src, module.replacen(&krate, "crate", 1)))
            };
            match (inner(dto), inner(domain)) {
                (Some((a, _)), Some((b, module))) if a == b => Ok(DtoBinding {
                    domain: module,
                    package: (dto.file_stem().unwrap_or_default().to_string_lossy()).into_owned(),
                    ..DtoBinding::default()
                }),
                _ => bail!("{table}: `dto` and `domain` are modules of one crate, under its src"),
            }
        }
        Lang::Go => {
            if dir(dto) == dir(domain) {
                bail!("{table}: `dto` is in the directory of `domain`: both have a type per DTO, so each needs a package of its own");
            }
            let import = go_import(&dir(domain))
                .with_context(|| format!("{table}: no go.mod above {}", shown(domain)))?;
            let own = dir(dto);
            let (root, text) =
                go_mod(&own).with_context(|| format!("{table}: no go.mod above {}", shown(dto)))?;
            if go_version(&text) < Some(GO_VERSION) {
                let (major, minor) = GO_VERSION;
                bail!(
                    "{table}: `dto` reads JSON with encoding/json/v2, which Go has since {major}.{minor}: run `go mod edit -go={major}.{minor}.0` in {}",
                    shown(root)
                );
            }
            let file = dto.file_name().unwrap_or_default().to_string_lossy();
            let own = crate::codegen_cmd::go_package_of(&dir(dto), &file).unwrap_or_else(|| {
                qualifier(&dir(dto).file_name().unwrap_or_default().to_string_lossy())
            });
            Ok(DtoBinding {
                domain_package: package.to_string(),
                domain: import,
                package: own,
            })
        }
    }
}

/// The files of the skeletons' directory: `(path relative to rdra.toml, file)`.
pub(super) fn all(t: &Target<'_>) -> Vec<(PathBuf, Skeleton)> {
    let (Some(dir), Some(domain)) = (&t.target.skeletons, &t.generated.domain) else {
        return Vec::new();
    };
    let dir_at = normalize(&t.path(dir));
    let domain_at = normalize(&t.path(t.target.code_file()));
    let stores = t.generated.stores.clone();
    let binding = match t.request.lang {
        Lang::TypeScript => SkeletonBinding {
            module: super::ts::specifier(&dir_at, &domain_at),
            harness: super::ts::specifier(&dir_at, &normalize(&t.path(t.target.harness_file()))),
            stores,
            ..SkeletonBinding::default()
        },
        Lang::Rust => {
            let module = t.target.module.clone().unwrap_or_default();
            let inner = module.split_once("::").map_or("", |(_, inner)| inner);
            SkeletonBinding {
                module: format!("crate::{inner}"),
                stores,
                ..SkeletonBinding::default()
            }
        }
        Lang::Go => SkeletonBinding {
            module: t.target.module.clone().unwrap_or_default(),
            package: t.request.package.clone(),
            harness: String::new(),
            stores,
            own_package: crate::codegen_cmd::go_package_of(&dir_at, "").unwrap_or_else(|| {
                qualifier(&dir_at.file_name().unwrap_or_default().to_string_lossy())
            }),
        },
    };
    skeletons(t.request.lang, domain, &binding)
        .into_iter()
        .map(|s| (dir.join(&s.file), s))
        .collect()
}

/// The skeletons: the files `codegen --code` writes once.
pub(super) fn once(t: &Target<'_>) -> Vec<(PathBuf, Skeleton)> {
    all(t).into_iter().filter(|(_, s)| !s.generated).collect()
}

/// The line of the coverage statement on the values functions: a trace holds the values of its
/// calls, so a wrong function passes a run. `None` when the model leaves no value open.
pub(super) fn not_run(t: &Target<'_>) -> Option<String> {
    let names: Vec<String> = (once(t).into_iter())
        .filter(|(_, s)| s.values)
        .map(|(_, s)| s.subject)
        .collect();
    let (functions, one) = match names.len() {
        0 => return None,
        1 => ("function", "it"),
        _ => ("functions", "one"),
    };
    Some(format!(
        "  not run: {} hand-written values {functions} ({}): the traces give the values themselves, so {one} may compute a wrong value and pass; test {} in the service",
        names.len(),
        names.join(", "),
        if names.len() == 1 { "it" } else { "them" }
    ))
}

/// The `.sql` files of `stores = "sqlx"`. They carry no fingerprint: the model's would change
/// each of them, and the statements the database sees, with every edit of the model.
pub(super) fn sql(t: &Target<'_>) -> Vec<(PathBuf, String)> {
    all(t)
        .into_iter()
        .filter(|(path, _)| is_sql(path))
        .map(|(path, s)| (path, s.text))
        .collect()
}

/// Whether `file` is one that `codegen --code` wrote once, for its owner to fill in.
pub(crate) fn by_hand(file: &Path) -> bool {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    (text.lines().next()).is_some_and(|l| l.contains(HEADER))
}

fn is_sql(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "sql")
}

/// The directory `sql` of the skeletons that `file` is in.
pub(crate) fn sql_dir(file: &Path) -> &Path {
    let sql = file.ancestors().find(|p| p.ends_with("sql"));
    sql.unwrap_or(file)
}

/// What `check --code=fresh` says of the `.sql` files: whether each is what the model generates,
/// and none is left over from a statement the stores no longer run, or from `stores = "sqlx"`.
pub(super) fn sql_fresh(t: &Target<'_>, files: &[(PathBuf, String)]) -> Result<bool> {
    let Some(skeletons) = &t.target.skeletons else {
        return Ok(true);
    };
    let dir = t.path(&skeletons.join("sql"));
    let mut fresh = true;
    let mut known = Vec::new();
    for (path, text) in files {
        let path = t.path(path);
        let held = std::fs::read_to_string(&path).unwrap_or_default();
        if held.replace("\r\n", "\n").trim_end() != text.trim_end() {
            eprintln!(
                "error: {} is not what `codegen --code` generates from the model: run it again",
                shown(&path)
            );
            fresh = false;
        }
        known.push(path);
    }
    for dir in [dir.clone(), dir.join("queries"), dir.join("reads")] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut left: Vec<PathBuf> = (entries.flatten().map(|e| e.path()))
            .filter(|p| is_sql(p) && !known.contains(p))
            .filter(|p| std::fs::read_to_string(p).is_ok_and(|text| text.starts_with(SQL_HEADER)))
            .collect();
        left.sort();
        for path in left {
            eprintln!(
                "error: {} is a generated file of a statement the code no longer runs: delete it",
                shown(&path)
            );
            fresh = false;
        }
    }
    if fresh && !files.is_empty() {
        eprintln!(
            "ok: the {} SQL files of {} are what the model generates",
            files.len(),
            shown(&dir)
        );
    }
    Ok(fresh)
}

/// The files beside them that are written on every run, stamped.
pub(super) fn generated(t: &Target<'_>) -> Vec<(PathBuf, String)> {
    all(t)
        .into_iter()
        .filter(|(path, s)| s.generated && !is_sql(path))
        .map(|(path, s)| (path, stamp(&s.text, &t.generated.model_hash)))
        .collect()
}

/// What `check --code` says of the skeletons, one finding for each kind: files that are
/// missing (an error), not written yet (a warning; an error with `deny_incomplete`), and left
/// over from an action or an entity the model no longer has (a warning).
pub(super) fn check(t: &Target<'_>, deny_incomplete: bool) -> Result<Vec<CodeDiagnostic>> {
    let Some(dir) = &t.target.skeletons else {
        return Ok(Vec::new());
    };
    let files = once(t);
    let mark = unwritten_mark(t.request.lang);
    let (mut missing, mut unwritten, mut left_over) = (Vec::new(), Vec::new(), Vec::new());
    for (path, s) in &files {
        let path = t.path(path);
        let line = format!("{} ({})", shown(&path), s.about);
        if !path.is_file() {
            missing.push(line);
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", shown(&path)))?;
        if text.contains(mark) {
            unwritten.push(line);
        }
    }
    let dir = t.path(dir);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let known = (files.iter()).any(|(p, _)| Some(p.file_name()) == Some(path.file_name()));
            if known || !path.is_file() {
                continue;
            }
            let first = std::fs::read_to_string(&path).ok();
            let first = first.as_deref().and_then(|text| text.lines().next());
            if let Some((_, about)) = first.and_then(|l| l.split_once(HEADER)) {
                let about = about.split(':').next().unwrap_or(about);
                left_over.push(format!("{} ({about})", shown(&path)));
            }
        }
    }
    left_over.sort();
    let table = format!("[code.{}]", t.name);
    let finding = |kind: &str, files: Vec<String>, what: &str, fix: &str, warning: bool| {
        (!files.is_empty()).then(|| CodeDiagnostic {
            name: format!("CodeSkeleton{kind}"),
            message: format!(
                "{table}: {} hand-written {} {what}",
                files.len(),
                if files.len() == 1 { "file" } else { "files" }
            ),
            model: None,
            code: Some(files.join("\n")),
            fix: Some(fix.to_string()),
            warning,
        })
    };
    Ok([
        finding(
            "Missing",
            missing,
            "the model needs and the directory lacks",
            "run `rdra-ish codegen --code`, which writes the missing ones and changes no other",
            false,
        ),
        finding(
            "Unwritten",
            unwritten,
            "still with a function nobody has written",
            if deny_incomplete {
                "write each function that fails as not implemented"
            } else {
                "write each function that fails as not implemented; --deny-incomplete fails the check on it"
            },
            !deny_incomplete,
        ),
        finding(
            "LeftOver",
            left_over,
            if t.target.stores.is_some() {
                "for a use case or an entity the model no longer has, or a store that `stores` generates"
            } else {
                "for a use case or an entity the model no longer has"
            },
            "move what is still needed to the file of the new name, and delete the old one",
            true,
        ),
    ]
    .into_iter()
    .flatten()
    .collect())
}
