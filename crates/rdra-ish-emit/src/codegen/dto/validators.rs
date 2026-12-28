//! `[code.<lang>] validate`: one hand-written function per DTO it names, which the DTO's generated
//! reader calls last (docs/design/api-dto-codecs.md, "A service's own validators"). The file is
//! written once, beside the DTOs' file, and then its owner's.

use super::super::api_ir::{ApiBoundaryModel, DtoDecl};
use super::super::skeleton::{Skeleton, HEADER};
use super::super::{snake, string_literal as quoted, CodegenError, Lang, Names};
use super::{claim, DtoBinding};

/// What a validator's first line calls it, before the DTO's id.
const ABOUT: &str = "the validator of ";

/// The stem of the validator's file, and its module in Rust. It ends in a word that Go gives no
/// meaning in a file name, unlike `_test` or `_windows`.
pub(super) fn stem(dto: &DtoDecl) -> String {
    format!("{}_validator", snake(&dto.name))
}

/// The function's name in TypeScript and Go.
pub(super) fn function(dto: &DtoDecl) -> String {
    format!("validate{}", dto.name)
}

/// Two DTOs can share a snake form (`ABc` and `Abc`), and the DTOs' file can have a validator's
/// name: either way one file would have to be two.
pub(super) fn claim_files(
    api: &ApiBoundaryModel,
    binding: &DtoBinding,
) -> Result<(), CodegenError> {
    let mut files = Names::default();
    claim(&mut files, "the file of the DTOs", [binding.stem.clone()])?;
    for dto in api.dtos.iter().filter(|dto| dto.validated) {
        claim(&mut files, &format!("{ABOUT}{}", dto.id), [stem(dto)])?;
    }
    Ok(())
}

/// Whether a hand-written file that `about` describes is a validator.
pub fn is_validator(about: &str) -> bool {
    about.starts_with(ABOUT)
}

/// Whether `text`, a file of DTOs, calls the validator in the file of this stem: each language's
/// names it.
pub fn calls(text: &str, stem: &str) -> bool {
    text.match_indices(stem).any(|(at, _)| {
        let part = |c: char| c == '_' || c.is_alphanumeric();
        !text[..at].ends_with(part) && !text[at + stem.len()..].starts_with(part)
    })
}

/// The validators' files, by their names in the directory of the DTOs' file.
pub fn validators(api: &ApiBoundaryModel, binding: &DtoBinding, lang: Lang) -> Vec<Skeleton> {
    let validated = api.dtos.iter().filter(|dto| dto.validated);
    validated
        .map(|dto| {
            let about = format!("{ABOUT}{}", dto.id);
            let (ext, text) = match lang {
                Lang::TypeScript => ("ts", ts(dto, &binding.package)),
                Lang::Rust => ("rs", rust(dto)),
                Lang::Go => ("go", go(dto, &binding.package)),
            };
            Skeleton {
                file: format!("{}.{ext}", stem(dto)),
                subject: dto.id.clone(),
                text: format!(
                    "// {HEADER}{about}: yours to edit, and never written again.\n{text}"
                ),
                about,
                generated: false,
                values: false,
            }
        })
        .collect()
}

/// A field to show in the example: one whose value the example may name in a message, if any.
fn example(dto: &DtoDecl) -> &str {
    let field = dto.fields.iter().find(|f| !f.marked());
    let list = dto.lists.first().map(|l| l.wire.as_str());
    (field.map(|f| f.field.wire.as_str()))
        .or(list)
        .or(dto.fields.first().map(|f| f.field.wire.as_str()))
        .unwrap_or("field")
}

/// The function's comment, a line each. It has to stay true once the function is written.
const INTRO: [&str; 4] = [
    "The generated reader calls it on each value that passes the reader's own checks, and refuses",
    "one it finds a fault in. It sees the value alone: a rule on a row, the caller or the clock",
    "belongs in the use case. A reason goes to the client and to logs, so it never holds a value.",
    "It has to return: what it throws or panics with leaves the reader.",
];

fn intro(first: &str, mark: &str) -> String {
    (std::iter::once(first).chain(INTRO))
        .map(|line| format!("{mark} {line}\n"))
        .collect()
}

fn ts(dto: &DtoDecl, dtos: &str) -> String {
    let n = &dto.name;
    let doc = intro(&format!("What the service refuses a {n} for."), " *");
    format!(
        "import type {{ DtoIssue, {n} }} from {};

/**
{doc} */
export function {}(_value: {n}): readonly DtoIssue[] {{
  // For example: [{{ path: [{}], message: \"why it is refused\" }}]
  return [];
}}
",
        quoted(dtos),
        function(dto),
        quoted(example(dto))
    )
}

fn rust(dto: &DtoDecl) -> String {
    let n = &dto.name;
    let doc = intro(&format!("What the service refuses a [`{n}`] for."), "///");
    // As rustfmt orders them.
    let mut uses = ["DtoError", n];
    uses.sort_unstable();
    let result = match n.as_str() {
        "Result" => "::core::result::Result",
        _ => "Result",
    };
    format!(
        "use super::{{{}}};

{doc}pub(super) fn validate(_value: &{n}) -> {result}<(), DtoError> {{
    // For example: Err(DtoError {{ field: {}.into(), reason: \"why it is refused\" }})
    Ok(())
}}
",
        uses.join(", "),
        quoted(example(dto))
    )
}

fn go(dto: &DtoDecl, package: &str) -> String {
    let name = function(dto);
    let doc = intro(
        &format!(
            "{name} returns what the service refuses a {} for.",
            dto.name
        ),
        "//",
    );
    format!(
        "
package {package}

{doc}func {name}(value {}) []DtoError {{
	// For example: []DtoError{{{{Field: {}, Reason: \"why it is refused\"}}}}
	return nil
}}
",
        dto.name,
        quoted(example(dto))
    )
}

/// The import of each validator in the DTOs' file (TypeScript).
pub(super) fn imports(api: &ApiBoundaryModel) -> String {
    (api.dtos.iter().filter(|dto| dto.validated))
        .map(|dto| {
            let file = quoted(&format!("./{}.ts", stem(dto)));
            format!("import {{ {} }} from {file};\n", function(dto))
        })
        .collect()
}
