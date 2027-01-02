//! Canonical source formatter for the RDRA-ish DSL.

use chumsky::error::Simple;

use crate::ast::*;
use crate::parser::parse;
use crate::token::Token;
use unicode_width::UnicodeWidthStr;

/// The widest line, in display columns, that keeps a declaration and its description on one
/// line. Columns are counted as a terminal shows them: an East Asian wide or fullwidth
/// character (most Japanese text) is two columns, others one. Trailing comments do not count.
const MAX_WIDTH: usize = 120;

#[derive(Debug)]
pub struct FormatError {
    pub parse_errors: Vec<Simple<Token>>,
}

/// Parse and pretty-print `src` into canonical RDRA-ish source.
pub fn format_source(src: &str) -> Result<String, FormatError> {
    let (ast, errors) = parse(src);
    if !errors.is_empty() {
        return Err(FormatError {
            parse_errors: errors,
        });
    }
    Ok(format_ast(&ast))
}

/// Pretty-print an already-parsed AST, with its comments.
pub fn format_ast(ast: &Ast) -> String {
    let mut items: Vec<Vec<Line>> = ast.items.iter().map(item_lines).collect();
    let mut end_of_file = Vec::new();
    for comment in &ast.comments {
        place_comment(ast, comment, &mut items, &mut end_of_file);
    }

    let mut out = String::new();
    for (index, lines) in items.iter().enumerate() {
        if index > 0 && blank_line_between(ast, &items, index - 1) {
            out.push('\n');
        }
        for line in lines {
            for above in &line.above {
                out.push_str(line.comment_indent);
                push_comment_line(&mut out, above);
            }
            out.push_str(&line.text);
            for comment in &line.trailing {
                out.push(' ');
                out.push_str(comment);
            }
            out.push('\n');
        }
    }
    if !end_of_file.is_empty() && !items.is_empty() {
        out.push('\n');
    }
    if let Some((last, rest)) = end_of_file.split_last() {
        for comment in rest {
            push_comment_line(&mut out, comment);
        }
        out.push_str(&last.text);
        out.push('\n');
    }
    out
}

/// Whether a blank line separates item `prev` from the item after it.
///
/// Consecutive imports form one block with no blank line inside it, and a blank line
/// follows the module line and the import block. An item that prints on several lines is
/// set off by blank lines. Between two one-line items the author's grouping stands: a
/// blank line there is kept (several collapse to one), and none is added.
fn blank_line_between(ast: &Ast, items: &[Vec<Line>], prev: usize) -> bool {
    let (before, after) = (&ast.items[prev], &ast.items[prev + 1]);
    match (before, after) {
        (Item::Import(_), Item::Import(_)) => false,
        (Item::Module(..) | Item::Import(_), _) => true,
        _ => {
            items[prev].len() > 1
                || items[prev + 1].len() > 1
                || source_blank_after(ast, item_span(before).end)
        }
    }
}

/// Whether the source has a blank line after the item ending at `end`, past the comments
/// that trail it on its last line.
fn source_blank_after(ast: &Ast, end: usize) -> bool {
    let src = &ast.source;
    let mut at = end;
    loop {
        at += src[at..].len() - src[at..].trim_start_matches([' ', '\t']).len();
        match ast.comments.iter().find(|comment| comment.span.start == at) {
            Some(comment) => at = comment.span.end,
            None => return blank_line_follows(src, at),
        }
    }
}

/// One output line of an item.
struct Line {
    text: String,
    /// Source offset of the node this line prints. Comments attach only to anchored lines;
    /// lines without a span of their own (metadata, a property's formula) have none.
    anchor: Option<usize>,
    /// Indentation of a comment on its own line above this one.
    comment_indent: &'static str,
    above: Vec<OwnLineComment>,
    trailing: Vec<String>,
}

impl Line {
    fn new(text: String, anchor: Option<usize>, comment_indent: &'static str) -> Self {
        Line {
            text,
            anchor,
            comment_indent,
            above: Vec::new(),
            trailing: Vec::new(),
        }
    }
}

struct OwnLineComment {
    text: String,
    /// The source has a blank line after the comment. Kept only between top-level items.
    blank_after: bool,
}

fn push_comment_line(out: &mut String, comment: &OwnLineComment) {
    out.push_str(&comment.text);
    out.push('\n');
    if comment.blank_after {
        out.push('\n');
    }
}

/// Attach `comment` to the output line it annotates.
///
/// A trailing comment stays at the end of the line that prints the node it follows on the
/// same source line. Any other comment goes on its own line above the next anchored line
/// of the item that contains it, or above the item when that item has no later anchored
/// line (its metadata lines carry no spans). Between items it goes above the next item,
/// and after the last item to the end of the file. Each placement reads back to itself,
/// so a second `fmt` changes nothing.
fn place_comment(
    ast: &Ast,
    comment: &Comment,
    items: &mut [Vec<Line>],
    end_of_file: &mut Vec<OwnLineComment>,
) {
    let src = &ast.source;
    let start = comment.span.start;
    let text = src[comment.span.clone()].trim_end().to_string();
    // A newline inside a string between them does not count: the formatter writes a comment
    // that trails a multi-line label after it, on the label's last line.
    let same_line = |anchor: usize| lines_outside_strings(&src[anchor..start]).nth(1).is_none();

    if comment.trailing {
        let preceding = anchored(items)
            .filter(|&(_, _, anchor)| anchor <= start)
            .last();
        if let Some((item, line, anchor)) = preceding {
            // Only comments from the anchor's own source line trail it, in source order, so
            // a `//` comment is always the last on its line.
            if same_line(anchor) {
                items[item][line].trailing.push(text);
            } else {
                items[item][0].above.push(OwnLineComment {
                    text,
                    blank_after: false,
                });
            }
            return;
        }
    }

    let container = ast
        .items
        .iter()
        .position(|item| item_span(item).contains(&start));
    let following = anchored(items).find(|&(_, _, anchor)| anchor > start);
    let (item, line) = match (container, following) {
        (Some(item), Some((next, line, _))) if next == item => (item, line),
        (Some(item), _) => (item, 0),
        (None, Some((item, line, _))) => (item, line),
        (None, None) => {
            let blank_after = blank_line_follows(src, comment.span.end);
            end_of_file.push(OwnLineComment { text, blank_after });
            return;
        }
    };
    let blank_after = container.is_none() && blank_line_follows(src, comment.span.end);
    items[item][line]
        .above
        .push(OwnLineComment { text, blank_after });
}

/// Every anchored line as `(item index, line index, anchor)`, in output order.
fn anchored(items: &[Vec<Line>]) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
    items.iter().enumerate().flat_map(|(item, lines)| {
        lines
            .iter()
            .enumerate()
            .filter_map(move |(line, l)| l.anchor.map(|anchor| (item, line, anchor)))
    })
}

fn blank_line_follows(src: &str, end: usize) -> bool {
    let rest = &src[end..];
    let gap = &rest[..rest.len() - rest.trim_start().len()];
    gap.matches('\n').count() >= 2
}

fn item_span(item: &Item) -> &Span {
    match item {
        Item::Module(_, span) => span,
        Item::Import(import) => &import.span,
        Item::Instance(instance) => &instance.span,
        Item::Predicate(predicate) => &predicate.span,
        Item::Property(prop) => &prop.span,
    }
}

/// The lines of `item`. The first line is anchored at the item; an instance also anchors
/// each column or variation value line and its closing brace.
fn item_lines(item: &Item) -> Vec<Line> {
    let text = match item {
        Item::Instance(instance) => return instance_lines(instance),
        Item::Module(name, _) => format!("module {}", format_dotted_name(name)),
        Item::Import(import) => format_import(import),
        Item::Predicate(predicate) => format_predicate(predicate),
        Item::Property(prop) => format_property(prop),
    };
    let start = item_span(item).start;
    lines_outside_strings(&text)
        .enumerate()
        .map(|(index, line)| Line::new(line.to_string(), (index == 0).then_some(start), ""))
        .collect()
}

/// The lines of printed text, split only at a newline outside a string literal: a label that
/// spans lines stays in one `Line`, so a comment that trails it is written after the closing
/// quote, never inside the string. A string has no escapes, so each `"` opens or closes one.
fn lines_outside_strings(text: &str) -> impl Iterator<Item = &str> {
    let mut in_string = false;
    text.split(move |c| {
        if c == '"' {
            in_string = !in_string;
        }
        c == '\n' && !in_string
    })
    .filter(|line| !line.is_empty())
}

fn format_property(prop: &PropertyDecl) -> String {
    let formula = match &prop.formula {
        AstTemporalFormula::Always(expr) => format!("always({})", format_expr(expr)),
        AstTemporalFormula::Eventually(expr) => format!("eventually({})", format_expr(expr)),
        AstTemporalFormula::CanReach(expr) => format!("can_reach({})", format_expr(expr)),
        AstTemporalFormula::LeadsTo {
            antecedent,
            consequent,
        } => format!(
            "leads_to({}, {})",
            format_expr(antecedent),
            format_expr(consequent)
        ),
        AstTemporalFormula::Stable(expr) => format!("stable({})", format_expr(expr)),
        AstTemporalFormula::Unchanged { columns, when } => {
            let columns: Vec<String> = columns.iter().map(format_operand).collect();
            let when = when
                .as_ref()
                .map_or(String::new(), |e| format!(".when({})", format_expr(e)));
            format!("unchanged({}){when}", columns.join(", "))
        }
        AstTemporalFormula::Precedes { first, then } => {
            format!("precedes({}, {})", format_expr(first), format_expr(then))
        }
    };
    let chain: String = prop.chain.iter().map(format_chain_call).collect();
    let formula = format!("{formula}{chain}");
    match &prop.label {
        Some(label) => format!(
            "property {} {}\n  {}",
            prop.id,
            quote_string(label),
            formula
        ),
        None => format!("property {}\n  {}", prop.id, formula),
    }
}

fn format_dotted_name(name: &DottedName) -> String {
    name.0.join(".")
}

fn format_import(import: &ImportDecl) -> String {
    let path = format_dotted_name(&import.path);
    match &import.kind {
        ImportKind::All => format!("import {}", path),
        ImportKind::Alias(alias) => format!("import {} as {}", path, alias),
        ImportKind::Select(items) => {
            let items = items
                .iter()
                .map(|item| match &item.alias {
                    Some(alias) => format!("{} as {}", item.name, alias),
                    None => item.name.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("import {}.{{{}}}", path, items)
        }
    }
}

fn instance_lines(instance: &InstanceDecl) -> Vec<Line> {
    let bare = BareValues(std::cell::RefCell::new(instance.bare_values.clone()));
    let header = format!(
        "{} {} {}",
        instance.kind.name(),
        instance.id,
        quote_string(&instance.label)
    );
    let mut metadata = Vec::new();
    if let Some(description) = &instance.description {
        metadata.push(format!(
            "  description {}",
            meta_value(&bare, "description", description)
        ));
    }
    metadata.extend(format_requirement_metadata(instance, &bare));
    metadata.extend(format_adr_metadata(instance, &bare));
    metadata.extend(format_api_metadata(instance, &bare));
    metadata.extend(format_nfr_metadata(instance, &bare));
    metadata.extend(format_field_metadata(instance, &bare));
    metadata.extend(format_usecase_metadata(instance, &bare));
    if let Some(table) = &instance.table {
        metadata.push(format!("  table {}", meta_value(&bare, "table", table)));
    }
    if let Some(rows) = &instance.rows {
        metadata.push(format!("  rows {}", meta_value(&bare, "rows", rows)));
    }

    let body: Vec<(String, usize)> = if !instance.columns.is_empty() {
        instance
            .columns
            .iter()
            .map(|column| (format_column(column), column.span.start))
            .collect()
    } else {
        instance
            .variation_values
            .iter()
            .map(|value| {
                let text = match &value.label {
                    Some(label) => format!("{} {}", value.value, quote_string(label)),
                    None => value.value.clone(),
                };
                (text, value.span.start)
            })
            .collect()
    };
    let opener = if body.is_empty() { "" } else { " {" };
    // `@per(Parent)` closes the header, before the body: on the declaration's last line when
    // that is the header, else on a line of its own.
    let per = (instance.per.as_ref()).map(|parent| format!("@per({})", format_qref(parent)));
    let per_width = per.as_ref().map_or(0, |p| p.len() + 1);

    // A declaration whose only clause is its description keeps it on its own line while
    // the line fits; any other clause goes on an indented line of its own.
    let mut lines = vec![Line::new(header, Some(instance.span.start), "")];
    match &metadata[..] {
        // `  description …` with one of its two indenting spaces kept as the separator.
        [description]
            if instance.description.is_some()
                && lines[0].text.width() + description[1..].width() + per_width + opener.len()
                    <= MAX_WIDTH =>
        {
            lines[0].text.push_str(&description[1..]);
        }
        _ => lines.extend(metadata.into_iter().map(|text| Line::new(text, None, ""))),
    }
    if let Some(per) = per {
        match lines.as_mut_slice() {
            [header] => {
                header.text.push(' ');
                header.text.push_str(&per);
            }
            _ => lines.push(Line::new(format!("  {per}"), None, "")),
        }
    }

    if !body.is_empty() {
        let last = lines.len() - 1;
        lines[last].text.push_str(opener);
        for (text, anchor) in body {
            lines.push(Line::new(format!("  {text}"), Some(anchor), "  "));
        }
        lines.push(Line::new(
            "}".to_string(),
            Some(instance.span.end - 1),
            "  ",
        ));
    }
    lines
}

fn format_requirement_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &instance.requirement.priority {
        lines.push(format!(
            "  priority {}",
            meta_value(bare, "priority", value)
        ));
    }
    for value in &instance.requirement.sources {
        lines.push(format!("  source {}", meta_value(bare, "source", value)));
    }
    for value in &instance.requirement.stakeholders {
        lines.push(format!(
            "  stakeholder {}",
            meta_value(bare, "stakeholder", value)
        ));
    }
    if let Some(value) = &instance.requirement.owner {
        lines.push(format!("  owner {}", meta_value(bare, "owner", value)));
    }
    for value in &instance.requirement.acceptance_criteria {
        lines.push(format!(
            "  acceptance_criteria {}",
            meta_value(bare, "acceptance_criteria", value)
        ));
    }
    if let Some(value) = &instance.requirement.status {
        lines.push(format!("  status {}", meta_value(bare, "status", value)));
    }
    if let Some(value) = &instance.requirement.risk {
        lines.push(format!("  risk {}", meta_value(bare, "risk", value)));
    }
    if let Some(value) = &instance.requirement.rationale {
        lines.push(format!(
            "  rationale {}",
            meta_value(bare, "rationale", value)
        ));
    }
    lines
}

fn format_adr_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &instance.adr.status {
        lines.push(format!(
            "  adr_status {}",
            meta_value(bare, "adr_status", value)
        ));
    }
    for value in &instance.adr.context {
        lines.push(format!("  context {}", meta_value(bare, "context", value)));
    }
    if let Some(value) = &instance.adr.decision {
        lines.push(format!(
            "  decision {}",
            meta_value(bare, "decision", value)
        ));
    }
    for value in &instance.adr.consequences {
        lines.push(format!(
            "  consequence {}",
            meta_value(bare, "consequence", value)
        ));
    }
    for value in &instance.adr.accepted_options {
        lines.push(format!(
            "  accepted {}",
            meta_value(bare, "accepted", value)
        ));
    }
    for value in &instance.adr.rejected_options {
        lines.push(format!(
            "  rejected {}",
            meta_value(bare, "rejected", value)
        ));
    }
    for value in &instance.adr.reasons {
        lines.push(format!("  reason {}", meta_value(bare, "reason", value)));
    }
    lines
}

fn format_api_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &instance.api.method {
        lines.push(format!("  method {}", meta_value(bare, "method", value)));
    }
    if let Some(value) = &instance.api.path {
        lines.push(format!("  path {}", meta_value(bare, "path", value)));
    }
    if let Some(value) = &instance.api.idempotency {
        lines.push(format!(
            "  idempotency {}",
            meta_value(bare, "idempotency", value)
        ));
    }
    if let Some(value) = &instance.api.mode {
        lines.push(format!("  mode {}", meta_value(bare, "mode", value)));
    }
    if let Some(value) = &instance.api.auth_scheme {
        lines.push(format!("  auth {}", meta_value(bare, "auth", value)));
    }
    lines
}

fn format_nfr_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &instance.nfr.metric {
        lines.push(format!("  metric {}", meta_value(bare, "metric", value)));
    }
    if let Some(value) = &instance.nfr.baseline {
        lines.push(format!(
            "  baseline {}",
            meta_value(bare, "baseline", value)
        ));
    }
    if let Some(value) = &instance.nfr.target {
        lines.push(format!("  target {}", meta_value(bare, "target", value)));
    }
    if let Some(value) = &instance.nfr.window {
        lines.push(format!("  window {}", meta_value(bare, "window", value)));
    }
    if let Some(value) = &instance.nfr.slo {
        lines.push(format!("  slo {}", meta_value(bare, "slo", value)));
    }
    if let Some(value) = &instance.nfr.availability {
        lines.push(format!(
            "  availability {}",
            meta_value(bare, "availability", value)
        ));
    }
    if let Some(value) = &instance.nfr.resilience {
        lines.push(format!(
            "  resilience {}",
            meta_value(bare, "resilience", value)
        ));
    }
    if let Some(value) = &instance.nfr.audit {
        lines.push(format!("  audit {}", meta_value(bare, "audit", value)));
    }
    if let Some(value) = &instance.nfr.logging {
        lines.push(format!("  logging {}", meta_value(bare, "logging", value)));
    }
    if let Some(value) = &instance.nfr.retention {
        lines.push(format!(
            "  retention {}",
            meta_value(bare, "retention", value)
        ));
    }
    if let Some(value) = &instance.nfr.privacy {
        lines.push(format!("  privacy {}", meta_value(bare, "privacy", value)));
    }
    lines
}

fn format_field_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(value) = &instance.field.access {
        lines.push(format!("  access {}", meta_value(bare, "access", value)));
    }
    if let Some(value) = instance.field.required {
        lines.push(format!("  required {}", bool_cell(value)));
    }
    if let Some(value) = &instance.field.source {
        lines.push(format!("  source {}", meta_value(bare, "source", value)));
    }
    lines
}

fn format_usecase_metadata(instance: &InstanceDecl, bare: &BareValues) -> Vec<String> {
    let mut lines = Vec::new();
    for value in &instance.usecase.preconditions {
        lines.push(format!(
            "  precondition {}",
            meta_value(bare, "precondition", value)
        ));
    }
    for value in &instance.usecase.guards {
        lines.push(format!("  guard {}", meta_value(bare, "guard", value)));
    }
    for value in &instance.usecase.postconditions {
        lines.push(format!(
            "  postcondition {}",
            meta_value(bare, "postcondition", value)
        ));
    }
    for value in &instance.usecase.alternatives {
        lines.push(format!(
            "  alternative {}",
            meta_value(bare, "alternative", value)
        ));
    }
    for value in &instance.usecase.errors {
        lines.push(format!("  error {}", meta_value(bare, "error", value)));
    }
    lines
}

fn format_column(column: &Column) -> String {
    let mut out = format!("{}: {}", column.name, format_col_type(&column.col_type));
    if !column.type_args.is_empty() {
        let args: Vec<String> = column.type_args.iter().map(format_type_arg).collect();
        out.push_str(&format!("({})", args.join(", ")));
    }
    for annotation in &column.annotations {
        out.push(' ');
        out.push_str(&format_annotation(annotation));
    }
    out
}

pub fn format_type_arg(arg: &TypeArg) -> String {
    match arg {
        TypeArg::Int(s) | TypeArg::Ident(s) => s.clone(),
        TypeArg::Range(min, max) => format!("{min}..{}", max.as_deref().unwrap_or("*")),
    }
}

/// `@range(1..100)`, with `*` for a bound the range leaves open.
pub fn format_range(min: Option<&str>, max: Option<&str>) -> String {
    format!("@range({}..{})", min.unwrap_or("*"), max.unwrap_or("*"))
}

fn format_col_type(col_type: &ColType) -> String {
    match col_type {
        ColType::Int => "Int".to_string(),
        ColType::String => "String".to_string(),
        ColType::Money => "Money".to_string(),
        ColType::DateTime => "DateTime".to_string(),
        ColType::Date => "Date".to_string(),
        ColType::Bool => "Bool".to_string(),
        ColType::Decimal => "Decimal".to_string(),
        ColType::Enum(values) => format!(
            "Enum({})",
            values
                .iter()
                .map(|value| match &value.label {
                    Some(label) => format!("{} {}", value.value, quote_string(label)),
                    None => value.value.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ColType::Named(name) => name.clone(),
    }
}

fn format_annotation(annotation: &Annotation) -> String {
    match annotation {
        Annotation::Pk => "@pk".to_string(),
        Annotation::PkComposite(columns) => format!("@pk({})", columns.join(", ")),
        Annotation::Unique => "@unique".to_string(),
        Annotation::UniqueComposite(columns) => format!("@unique({})", columns.join(", ")),
        Annotation::Index => "@index".to_string(),
        Annotation::IndexComposite(columns) => format!("@index({})", columns.join(", ")),
        Annotation::Check(expr) => format!("@check({})", format_column_expr(expr)),
        Annotation::Range { min, max } => format_range(min.as_deref(), max.as_deref()),
        Annotation::Format(name) => format!("@format({name})"),
        Annotation::Null => "@null".to_string(),
        // As written: `@default(0)` stays bare, `@default("0")` stays quoted.
        Annotation::Default { value, quoted } => {
            if *quoted {
                format!("@default({})", quote_string(value))
            } else {
                format!("@default({value})")
            }
        }
        Annotation::Label(value) => format!("@label({})", quote_string(value)),
        Annotation::SoftDelete => "@soft_delete".to_string(),
        Annotation::History => "@history".to_string(),
        Annotation::Tenant => "@tenant".to_string(),
        Annotation::Personal => "@personal".to_string(),
        Annotation::Secret => "@secret".to_string(),
        Annotation::Derived(expr) => format!("@derived({})", format_column_expr(expr)),
        Annotation::End(values) => format!("@end({})", values.join(", ")),
        Annotation::DefaultCall(f) => format!("@default({f}())"),
        Annotation::Generated(how) => format!("@generated({how})"),
        Annotation::OnUpdate(f) => format!("@on_update({f}())"),
        Annotation::Version => "@version".to_string(),
    }
}

pub(crate) fn format_predicate(predicate: &PredicateCall) -> String {
    let args = predicate
        .args
        .iter()
        .map(format_predicate_arg)
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = format!("{}({})", predicate.name, args);
    // A `refines(...)` or `overlays(...)` block says one thing per method: each on its own line.
    let sep = if matches!(predicate.name.as_str(), "refines" | "overlays") {
        "\n  "
    } else {
        ""
    };
    for chain in &predicate.chain {
        // The steps, the commit and the retries of an `.implements(U)` stay on its line.
        let glued = predicate.name == "overlays"
            && matches!(chain.name.as_str(), "by" | "commit" | "retries");
        if !glued {
            out.push_str(sep);
        }
        out.push_str(&format_chain_call(chain));
    }
    out
}

fn format_chain_call(chain: &ChainCall) -> String {
    let args = chain
        .args
        .iter()
        .map(format_predicate_arg)
        .collect::<Vec<_>>()
        .join(", ");
    format!(".{}({})", chain.name, args)
}

pub fn format_predicate_arg(arg: &PredicateArg) -> String {
    match arg {
        PredicateArg::Ref(qref) => format_qref(qref),
        PredicateArg::Lit(value) => quote_string(value),
        PredicateArg::Expr(expr) => format_expr(expr),
        PredicateArg::Transition { from, to } => format!("{} -> {to}", format_sources(from)),
        PredicateArg::Card(card) => card.clone(),
        PredicateArg::Int(n) => n.clone(),
        PredicateArg::Branches(refs) => {
            let refs: Vec<String> = refs.iter().map(format_qref).collect();
            format!("{{{}}}", refs.join(", "))
        }
    }
}

/// The sources of a transition arm as written: `a`, or `(a, b)` for a list.
pub fn format_sources(from: &[String]) -> String {
    match from {
        [one] => one.clone(),
        many => format!("({})", many.join(", ")),
    }
}

fn format_expr(expr: &Expr) -> String {
    match expr {
        Expr::Cmp(cmp) => format!(
            "{} {} {}{}",
            format_operand(&cmp.lhs),
            format_cmp_op(&cmp.op),
            format_operand(&cmp.rhs),
            cmp.offset.as_ref().map_or(String::new(), |o| format!(
                " {} {}",
                o.op.as_str(),
                format_operand(&o.amount)
            ))
        ),
        Expr::Not(inner) => format!("not ({})", format_expr(inner)),
        Expr::And(a, b) => format!("({}) and ({})", format_expr(a), format_expr(b)),
        Expr::Or(a, b) => format!("({}) or ({})", format_expr(a), format_expr(b)),
        Expr::Mark(mark) => format_mark(mark),
    }
}

/// `Door.in_run(Open)`, `Door.in_run(Open, 1)`, `Claim.raised(EvPaid)`.
pub fn format_mark(mark: &MarkCall) -> String {
    let entity = mark.entity.parts.join(".");
    match &mark.mark {
        MarkKind::InRun { usecase, step } => match step {
            Some(k) => format!("{entity}.in_run({}, {k})", usecase.parts.join(".")),
            None => format!("{entity}.in_run({})", usecase.parts.join(".")),
        },
        MarkKind::Raised { event } => format!("{entity}.raised({})", event.parts.join(".")),
    }
}

fn format_column_expr(expr: &ColumnExpr) -> String {
    match expr {
        ColumnExpr::Logical(expr) => format_expr(expr),
        ColumnExpr::Arith(arith) => format!(
            "{} {} {}",
            format_operand(&arith.lhs),
            arith.op.as_str(),
            format_operand(&arith.rhs)
        ),
    }
}

fn format_operand(operand: &Operand) -> String {
    match operand {
        Operand::Column(value) => value.clone(),
        Operand::QualifiedColumn(column) => {
            format!("{}.{}", format_qref(&column.entity), column.column)
        }
        Operand::Given(column) => {
            format!("given({}.{})", format_qref(&column.entity), column.column)
        }
        Operand::IntLit(value) => value.clone(),
        Operand::Now => "now".to_string(),
        Operand::Values(values) => format!("({})", values.join(", ")),
        Operand::Duration(DurationLit { count, name }) => format!("{name}({count})"),
        Operand::Tally(call) => {
            let of = format_qref(&call.entity);
            let first = match &call.column {
                Some(column) => format!("{of}.{column}"),
                None => of,
            };
            let conditions = (call.conditions.iter()).map(|c| format_expr(&Expr::Cmp(c.clone())));
            let args: Vec<String> = std::iter::once(first).chain(conditions).collect();
            format!("{}({})", call.word(), args.join(", "))
        }
    }
}

fn format_cmp_op(op: &CmpOp) -> &'static str {
    match op {
        CmpOp::Lt => "<",
        CmpOp::Gt => ">",
        CmpOp::Le => "<=",
        CmpOp::Ge => ">=",
        CmpOp::Eq => "==",
        CmpOp::Ne => "!=",
        CmpOp::In => "in",
        CmpOp::NotIn => "not in",
    }
}

fn format_qref(qref: &QRef) -> String {
    if let Some(kind) = &qref.kind_qualifier {
        format!("{}::{}", kind.name(), qref.parts.join("."))
    } else {
        qref.parts.join(".")
    }
}

/// The metadata values an instance wrote bare, as `(keyword, value)`, not yet printed.
struct BareValues(std::cell::RefCell<Vec<(String, String)>>);

/// A metadata value as it was written: bare when the source wrote it bare, else quoted. Each
/// bare entry is used once, so of two equal values of one clause, one bare and one quoted, one
/// prints bare.
fn meta_value(bare: &BareValues, keyword: &str, value: &str) -> String {
    let mut left = bare.0.borrow_mut();
    match left.iter().position(|(k, v)| k == keyword && v == value) {
        Some(at) => {
            left.remove(at);
            value.to_string()
        }
        None => quote_string(value),
    }
}

fn quote_string(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "'"))
}

fn bool_cell(value: bool) -> String {
    if value { "true" } else { "false" }.to_string()
}

#[cfg(test)]
mod tests;
