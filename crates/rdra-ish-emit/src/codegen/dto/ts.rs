//! TypeScript: `<Dto>`, a type and an object of one name as the domain code writes its scalars.
//! The object parses the wire, encodes a value, and is a Standard Schema
//! (<https://standardschema.dev>), the interface frameworks take a validator of any library by.
//! The file imports the domain code alone.

use rdra_ish_core::model::{DtoOrder, TextFormat};

use super::super::api_ir::{ApiBoundaryModel, ApiDecl, DtoDecl, DtoField, Operand, Test};
use super::super::ir::{FieldType, ListDecl, Scalar};
use super::super::string_literal as quoted;
use super::super::ts::{doc, property as plain_property, COMPARE_DATE_TIMES, COMPARE_DECIMALS};
use super::super::{text_format, CodegenError, Lang, Names};
use super::{
    called, claim, not_spelled, out_of_range, refusal, refusals, routes, validators, wrong_length,
    DtoBinding,
};

pub(super) fn print(
    api: &ApiBoundaryModel,
    binding: &DtoBinding,
    header: &str,
) -> Result<String, CodegenError> {
    let mut names = Names::default();
    claim(
        &mut names,
        "the interface of a DTO",
        ["DtoIssue".to_string(), "DtoSchema".to_string()],
    )?;
    let mut body = String::new();
    for dto in &api.dtos {
        claim(
            &mut names,
            &format!("dto {}", dto.id),
            [dto.name.clone(), format!("{}Wire", dto.name)],
        )?;
        print_dto(dto, &mut body);
    }
    for op in &api.apis {
        let mut taken = vec![format!("{}Contract", op.name)];
        if !op.path_params.is_empty() {
            taken.push(format!("{}PathParams", op.name));
        }
        claim(&mut names, &format!("api {}", op.id), taken)?;
        print_api(op, &mut body);
    }
    if !api.apis.is_empty() {
        let taken = routes::names(Lang::TypeScript).map(String::from);
        claim(&mut names, "the routes of the APIs", taken)?;
        body.push_str(&routes::print(Lang::TypeScript, &api.apis));
    }
    if api.refuses() {
        let taken = refusals::names(Lang::TypeScript)
            .iter()
            .map(|n| n.to_string());
        claim(
            &mut names,
            "the answers to the errors of the use cases",
            taken,
        )?;
        body.push_str(&refusals::print(Lang::TypeScript, &api.errors, "domain"));
    }

    let mut out = header.to_string();
    out.push_str(&format!(
        "\nimport * as domain from {};\n{}\n{INTERFACE}",
        quoted(&binding.domain),
        validators::imports(api)
    ));
    // An id of a DateTime key is text of another brand.
    let times = COMPARE_DATE_TIMES.replace(": DateTime", ": string");
    let mut helpers = HELPERS.to_vec();
    helpers.push(("$compareDateTimes)", &times));
    helpers.push(("$compareDecimals", COMPARE_DECIMALS));
    let formats = TextFormat::ALL.map(text_format::ts);
    helpers.extend(formats.map(|c| (c.name, c.code)));
    out.push_str(&called(&helpers, &body));
    out.push_str(&body);
    Ok(out)
}

const INTERFACE: &str = r#"/**
 * Why a value from the wire is no value of a DTO: the field, and a reason that never holds the value. The path of a
 * field in a list has the place of its item: `["lines", 0, "note"]`.
 */
export type DtoIssue = Readonly<{ message: string; path: readonly (string | number)[] }>;

/**
 * What reads a `T` from its JSON value `Wire`: with `parse` or `parseJson`, or through any framework that takes
 * a Standard Schema (https://standardschema.dev).
 */
export type DtoSchema<T, Wire> = Readonly<{
  parse: (value: unknown) => domain.Result<T, readonly DtoIssue[]>;
  /** `parse` of a JSON text. It refuses a field given twice, of which JSON.parse keeps the last. */
  parseJson: (text: string) => domain.Result<T, readonly DtoIssue[]>;
  "~standard": Readonly<{
    version: 1;
    vendor: "rdra-ish";
    validate: (value: unknown) => Readonly<{ value: T; issues?: undefined }> | Readonly<{ issues: readonly DtoIssue[] }>;
    types?: Readonly<{ input: Wire; output: T }> | undefined;
  }>;
}>;

"#;

/// The private functions of the file, each printed when it is called.
const HELPERS: &[(&str, &str)] = &[
    (
        "$Read<",
        r#"/** Reads one field: the value, or why it is none. */
type $Read<T> = (value: unknown) => domain.Result<T, domain.InvalidValue>;

"#,
    ),
    (
        "$Object",
        r#"/** The fields of an object from the wire, and what is wrong with them so far. */
type $Object = Readonly<{ fields: Readonly<globalThis.Record<string, unknown>>; issues: DtoIssue[] }>;

"#,
    ),
    (
        "$schema<",
        r#"function $schema<T, Wire>(parse: DtoSchema<T, Wire>["parse"]): DtoSchema<T, Wire> {
  return {
    parse,
    parseJson: (text) => {
      const json = $json(text);
      return json.ok ? parse(json.value) : json;
    },
    "~standard": {
      version: 1,
      vendor: "rdra-ish",
      validate: (value) => {
        const parsed = parse(value);
        return parsed.ok ? { value: parsed.value } : { issues: parsed.error };
      },
    },
  };
}

"#,
    ),
    (
        "$json(",
        r#"/** The value of a JSON text in which no object gives a field twice. */
function $json(text: string): domain.Result<unknown, readonly DtoIssue[]> {
  let value: unknown;
  try {
    value = globalThis.JSON.parse(text);
  } catch {
    return { ok: false, error: [{ message: "not JSON", path: [] }] };
  }
  // JSON.parse takes a Buffer that came as an `any`, and the scan below would find no field in it.
  if (typeof text !== "string") {
    return { ok: false, error: [{ message: "not a string", path: [] }] };
  }
  // The objects and lists that are open, each with the names it has had and where in it the text is.
  const open: { names: globalThis.Set<string> | null; at: string | number }[] = [];
  let name = false;
  // The text is JSON, so a string after a brace or a comma of its object is a name. No regular
  // expression: one overflows the stack on a string of some megabytes.
  for (let i = 0; i < text.length; i++) {
    const char = text.charCodeAt(i);
    const inside = open[open.length - 1];
    if (char === 34 /* " */) {
      const start = i;
      let escaped = false;
      for (i++; text.charCodeAt(i) !== 34; i++) {
        if (text.charCodeAt(i) === 92 /* \ */) {
          escaped = true;
          i++;
        }
      }
      if (name && inside?.names) {
        const field = escaped ? globalThis.String(globalThis.JSON.parse(text.slice(start, i + 1))) : text.slice(start + 1, i);
        inside.at = field;
        if (inside.names.has(field)) {
          const path = open.slice(0, 20).map(({ at }) => (typeof at === "number" ? at : $short(at)));
          return { ok: false, error: [{ message: "given twice", path }] };
        }
        inside.names.add(field);
      }
    } else if (char === 123 /* { */) {
      open.push({ names: new globalThis.Set(), at: "" });
    } else if (char === 91 /* [ */) {
      open.push({ names: null, at: 0 });
    } else if (char === 125 /* } */ || char === 93 /* ] */) {
      open.pop();
    } else if (char === 44 /* , */ && typeof inside?.at === "number") {
      inside.at++;
    }
    if (char === 123 || char === 44 || char === 58 /* : */) {
      name = char !== 58;
    }
  }
  return { ok: true, value };
}

"#,
    ),
    (
        "$short(",
        r#"/** `name`, cut after 100 characters: a request can hold a megabyte of one. */
function $short(name: string): string {
  if (name.length <= 100) {
    return name;
  }
  const characters = globalThis.Array.from(name.slice(0, 202));
  return characters.length > 100 ? `${characters.slice(0, 100).join("")}…` : name;
}

"#,
    ),
    (
        "$has(",
        r#"/** Whether the value from the wire has the field itself: a prototype can have one of its name. */
function $has(object: $Object, name: string): boolean {
  return globalThis.Object.prototype.hasOwnProperty.call(object.fields, name);
}

"#,
    ),
    (
        "$oneOf<",
        r#"/**
 * The value of the first of `schemas` that takes it, or the issues of the closest: the one of which the value lacks the
 * fewest fields and has the fewest others, then the one with the fewest issues.
 */
function $oneOf<T, Wire>(schemas: readonly (readonly [string, DtoSchema<T, Wire>])[]): DtoSchema<T, Wire> {
  return $schema<T, Wire>((value) => {
    let closest: Readonly<{ name: string; issues: readonly DtoIssue[]; fields: number }> | null = null;
    for (const [name, schema] of schemas) {
      const parsed = schema.parse(value);
      if (parsed.ok) {
        return parsed;
      }
      const issues = parsed.error;
      if (issues[0]?.message === "not an object" && issues[0].path.length === 0) {
        return parsed;
      }
      const fields = issues.filter((i) => i.path.length === 1 && (i.message === "missing" || i.message === "not a field")).length;
      if (closest === null || fields < closest.fields || (fields === closest.fields && issues.length < closest.issues.length)) {
        closest = { name, issues, fields };
      }
    }
    const names = schemas.map(([name]) => name).join(", ");
    const message = `not one of ${names}; closest to ${closest?.name}`;
    return { ok: false, error: [{ message, path: [] }, ...(closest?.issues ?? [])] };
  });
}

"#,
    ),
    (
        "$object(",
        r#"/** The fields of `value`, with an issue for each of the first ten that are not of `names`: a request can hold a million. */
function $object(value: unknown, names: readonly string[]): domain.Result<$Object, readonly DtoIssue[]> {
  // The tag of an array is another, and so is that of a Map, a FormData or a Promise nobody awaited: they have no
  // fields, so a DTO whose fields can all be left out would take them.
  if (typeof value !== "object" || value === null || globalThis.Object.prototype.toString.call(value) !== "[object Object]") {
    return { ok: false, error: [{ message: "not an object", path: [] }] };
  }
  const issues: DtoIssue[] = [];
  for (const name of globalThis.Object.keys(value)) {
    if (issues.length < 10 && !names.includes(name)) {
      issues.push({ message: "not a field", path: [$short(name)] });
    }
  }
  return { ok: true, value: { fields: value as $Object["fields"], issues } };
}

"#,
    ),
    (
        "$field(",
        r#"function $field<T>(object: $Object, name: string, read: $Read<T>): domain.Result<T, domain.InvalidValue> {
  const value = $has(object, name) ? object.fields[name] : undefined;
  const parsed = $refusedText(value) ?? read(value === 0 ? 0 : value); // -0 becomes 0
  if (!parsed.ok) {
    object.issues.push({ message: $has(object, name) ? parsed.error.reason : "missing", path: [name] });
  }
  return parsed;
}

"#,
    ),
    (
        "$list(",
        r#"/**
 * A field that holds `min` to `max` items, each of which `item` reads. An issue names an item by its place, and only the
 * first ten that are none have any.
 */
function $list<T, Wire>(
  object: $Object,
  name: string,
  item: DtoSchema<T, Wire>,
  min: number,
  max: number,
  reason: string,
): domain.Result<readonly T[], domain.InvalidValue> {
  const value = $has(object, name) ? object.fields[name] : undefined;
  const wires: readonly unknown[] | null = globalThis.Array.isArray(value) ? value : null;
  if (wires === null || wires.length < min || wires.length > max) {
    const message = !$has(object, name) ? "missing" : wires === null ? "not a list" : reason;
    object.issues.push({ message, path: [name] });
    return $refused("List", message);
  }
  const items: T[] = [];
  let faults = 0;
  for (const [i, wire] of wires.entries()) {
    const parsed = item.parse(wire);
    if (parsed.ok) {
      items.push(parsed.value);
      continue;
    }
    object.issues.push(...parsed.error.map((issue) => ({ message: issue.message, path: [name, i, ...issue.path] })));
    if (++faults === 10) {
      break;
    }
  }
  return faults === 0 ? { ok: true, value: items } : $refused("List", reason);
}

"#,
    ),
    (
        "$optionalList(",
        r#"/** `$list`, or null for a field left out or null. */
function $optionalList<T, Wire>(
  object: $Object,
  name: string,
  item: DtoSchema<T, Wire>,
  min: number,
  max: number,
  reason: string,
): domain.Result<readonly T[] | null, domain.InvalidValue> {
  return !$has(object, name) || (object.fields[name] ?? null) === null
    ? { ok: true, value: null }
    : $list(object, name, item, min, max, reason);
}

"#,
    ),
    (
        "$refusedText(",
        r#"/** Why no database holds `value` as text: PostgreSQL has no NUL, and half of a surrogate pair is no character. */
function $refusedText(value: unknown): domain.Result<never, domain.InvalidValue> | null {
  if (typeof value !== "string") {
    return null;
  }
  if (value.includes("\0")) {
    return $refused("String", "holds a NUL character");
  }
  return /\p{Surrogate}/u.test(value) ? $refused("String", "not Unicode text") : null;
}

"#,
    ),
    (
        "$refused(",
        r#"function $refused(type: string, reason: string): domain.Result<never, domain.InvalidValue> {
  return { ok: false, error: { kind: "InvalidValue", type, reason } };
}

"#,
    ),
    (
        "$int",
        r#"const $int: $Read<number> = (value) =>
  typeof value === "number" && globalThis.Number.isSafeInteger(value)
    ? { ok: true, value }
    : $refused("Int", "not an integer");

"#,
    ),
    (
        "$string",
        r#"const $string: $Read<string> = (value) =>
  typeof value === "string" ? { ok: true, value } : $refused("String", "not a string");

"#,
    ),
    (
        "$boolean",
        r#"const $boolean: $Read<boolean> = (value) =>
  typeof value === "boolean" ? { ok: true, value } : $refused("Bool", "not a boolean");

"#,
    ),
    (
        "$text(",
        r#"/** `read`, for text of `min` to `max` characters, counted as a database and JSON Schema count them. */
function $text<T>(read: $Read<T>, min: number, max: number, reason: string): $Read<T> {
  return (value) => {
    // A character is one or two of the units `length` counts, so a text of more than twice `max` need not be split
    // to be counted.
    if (typeof value === "string" && (value.length > max || value.length < 2 * min)) {
      const size = value.length > 2 * max ? value.length : globalThis.Array.from(value).length;
      if (size < min || size > max) {
        return $refused("String", reason);
      }
    }
    return read(value);
  };
}

"#,
    ),
    (
        "$held(",
        r#"/** `read`, for a value that `holds` takes. */
function $held<T>(read: $Read<T>, holds: (value: T) => boolean, reason: string): $Read<T> {
  return (value) => {
    const parsed = read(value);
    return parsed.ok && !holds(parsed.value) ? $refused("Value", reason) : parsed;
  };
}

"#,
    ),
    (
        "$scaled(",
        r#"/** `read`, for a number of at most `whole` digits before the point and `fraction` after it. */
function $scaled<T extends string>(read: $Read<T>, whole: number, fraction: number, reason: string): $Read<T> {
  return (value) => {
    const parsed = read(value);
    if (!parsed.ok) {
      return $refused("Decimal", reason);
    }
    const [before = "", after = ""] = parsed.value.replace(/^-?0*/, "").split(".");
    return before.length <= whole && after.length <= fraction ? parsed : $refused("Decimal", reason);
  };
}

"#,
    ),
    (
        "$compare<",
        r#"/** Whether `a op b` holds by the order `by`: a null meets `!=` and nothing else. */
function $compare<T>(
  a: T | null,
  op: "<" | "<=" | ">" | ">=" | "==" | "!=",
  b: T | null,
  by: (a: T, b: T) => number,
): boolean {
  if (a === null || b === null) {
    return op === "!=";
  }
  const order = by(a, b);
  switch (op) {
    case "<":
      return order < 0;
    case "<=":
      return order <= 0;
    case ">":
      return order > 0;
    case ">=":
      return order >= 0;
    case "==":
      return order === 0;
    case "!=":
      return order !== 0;
  }
}

"#,
    ),
    (
        "$order)",
        r#"/** The order of two values: negative when `a` is before `b`, 0 when they are the same. */
function $order<T extends string | number | boolean>(a: T, b: T): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

"#,
    ),
    (
        "$digits(",
        r#"/** An integer as decimal text. */
function $digits(value: number | null): string | null {
  return value === null ? null : `${value}`;
}

"#,
    ),
    (
        "$null(",
        r#"/** Whether `value` is null. It narrows no type, so a check that never holds compiles as well. */
function $null(value: unknown): boolean {
  return value === null;
}

"#,
    ),
    (
        "$ofDigits(",
        r#"/** `read`, for the text of an integer, as a path holds one. */
function $ofDigits<T>(read: $Read<T>): $Read<T> {
  return (value) =>
    read(typeof value === "string" && /^(0|-?[1-9][0-9]*)$/.test(value) ? globalThis.Number(value) : value);
}

"#,
    ),
    (
        "$marked(",
        r#"function $marked<T>(read: $Read<T>): $Read<domain.Sensitive<T>> {
  return (value) => {
    const parsed = read(value);
    return parsed.ok ? { ok: true, value: domain.Sensitive.of(parsed.value) } : parsed;
  };
}

"#,
    ),
    (
        "$optional(",
        r#"/** `read`, or null for a field left out or null. */
function $optional<T>(read: $Read<T>): $Read<T | null> {
  return (value) => (value === undefined || value === null ? { ok: true, value: null } : read(value));
}

"#,
    ),
];

/// `test` over the locals `$0`, `$1` and so on, once each holds the value of its field.
fn holds(test: &Test, fields: &[DtoField]) -> String {
    let join = |tests: &[Test], with: &str| {
        let parts: Vec<String> = (tests.iter())
            .map(|t| format!("({})", holds(t, fields)))
            .collect();
        parts.join(with)
    };
    match test {
        Test::Not(inner) => format!("!({})", holds(inner, fields)),
        Test::And(tests) => join(tests, " && "),
        Test::Or(tests) => join(tests, " || "),
        Test::Null(i) => format!("$null(${i}.value)"),
        Test::Compare {
            order,
            left,
            op,
            right,
        } => {
            let field = |i: usize| {
                let bare = match (fields[i].marked(), fields[i].field.nullable) {
                    (true, true) => "?.expose() ?? null",
                    (true, false) => ".expose()",
                    (false, _) => "",
                };
                match (order, fields[i].wire) {
                    (DtoOrder::Decimal, Scalar::Int) => format!("$digits(${i}.value{bare})"),
                    _ => format!("${i}.value{bare}"),
                }
            };
            let right = match right {
                Operand::Field(i) => field(*i),
                Operand::Literal(text) => match order {
                    DtoOrder::Int | DtoOrder::Bool => text.clone(),
                    DtoOrder::Decimal | DtoOrder::Text | DtoOrder::Time => quoted(text),
                },
            };
            let (ty, by) = match order {
                DtoOrder::Int => ("number", "$order"),
                DtoOrder::Bool => ("boolean", "$order"),
                DtoOrder::Text => ("string", "$order"),
                DtoOrder::Decimal => ("string", "$compareDecimals"),
                DtoOrder::Time => ("string", "$compareDateTimes"),
            };
            format!(
                "$compare<{ty}>({}, \"{}\", {right}, {by})",
                field(*left),
                op.as_str()
            )
        }
    }
}

/// The name of a member in a type or an object. `__proto__: v` in an object sets its prototype.
fn property(name: &str) -> String {
    if name == "__proto__" {
        "[\"__proto__\"]".to_string()
    } else {
        plain_property(name)
    }
}

/// The expression that reads a field of a DTO.
fn read(f: &DtoField) -> String {
    let mut read = match (&f.field.ty, f.wire) {
        (FieldType::Id(name) | FieldType::Enum(name), _) => format!("domain.{name}.parse"),
        (_, Scalar::Int) => "$int".to_string(),
        (_, Scalar::Bool) => "$boolean".to_string(),
        (_, Scalar::String) => "$string".to_string(),
        (_, scalar) => format!("domain.{}.parse", scalar.name()),
    };
    if let Some((whole, fraction)) = f.digits() {
        read = format!(
            "$scaled({read}, {whole}, {fraction}, {})",
            quoted(&refusal(f))
        );
    }
    if let Some(range) = &f.range {
        let bounds = [(&range.min, ">="), (&range.max, "<=")];
        let tests: Vec<String> = (bounds.into_iter())
            .filter_map(|(bound, op)| {
                let bound = bound.as_ref()?;
                Some(match f.wire {
                    Scalar::Int => format!("n {op} {bound}"),
                    _ => format!("$compareDecimals(n, \"{bound}\") {op} 0"),
                })
            })
            .collect();
        read = format!(
            "$held({read}, (n) => {}, {})",
            tests.join(" && "),
            quoted(&out_of_range(range))
        );
    }
    if let Some(reason) = wrong_length(f) {
        let max = (f.detail.length).map_or("globalThis.Infinity".to_string(), |n| n.to_string());
        read = format!(
            "$text({read}, {}, {max}, {})",
            f.detail.min_length.unwrap_or(0),
            quoted(&reason)
        );
    }
    if let Some(format) = f.format {
        let reason = quoted(&not_spelled(format));
        let is = text_format::ts(format).name;
        read = format!("$held({read}, {is}, {reason})");
    }
    if f.marked() {
        read = format!("$marked({read})");
    }
    if f.field.nullable {
        read = format!("$optional({read})");
    }
    read
}

/// The type of a field of the DTO, and of its JSON value.
fn types(f: &DtoField) -> (String, String) {
    let ty = match &f.field.ty {
        FieldType::Id(name) | FieldType::Enum(name) => format!("domain.{name}"),
        FieldType::Scalar(Scalar::Int) => "number".to_string(),
        FieldType::Scalar(Scalar::Bool) => "boolean".to_string(),
        FieldType::Scalar(Scalar::String) => "string".to_string(),
        FieldType::Scalar(s) => format!("domain.{}", s.name()),
    };
    let wire = match (&f.field.ty, f.wire) {
        (FieldType::Enum(_), _) => ty.clone(),
        (_, Scalar::Int) => "number".to_string(),
        (_, Scalar::Bool) => "boolean".to_string(),
        _ => "string".to_string(),
    };
    let null = if f.field.nullable { " | null" } else { "" };
    let ty = if f.marked() {
        format!("domain.Sensitive<{ty}>")
    } else {
        ty
    };
    (format!("{ty}{null}"), format!("{wire}{null}"))
}

/// The type of a list of the DTO, and of its JSON value.
fn list_types(list: &ListDecl) -> (String, String) {
    let null = if list.nullable { " | null" } else { "" };
    let of = |suffix: &str| format!("readonly {}{suffix}[]{null}", list.of);
    (of(""), of("Wire"))
}

fn read_list(list: &ListDecl) -> String {
    format!(
        "{}(object.value, {}, {}, {}, {}, {})",
        if list.nullable {
            "$optionalList"
        } else {
            "$list"
        },
        quoted(&list.wire),
        list.of,
        list.min.unwrap_or(0),
        (list.max).map_or("globalThis.Infinity".to_string(), |n| n.to_string()),
        quoted(&list.wrong_size())
    )
}

/// What reads the field `name` of `object`, by `read`.
fn read_field(name: &str, read: &str) -> String {
    format!("$field(object.value, {}, {read})", quoted(name))
}

/// What to call the reader `read` of the field `i` of `of` by. One that calls make is a constant in
/// `out`, made once and not for each value.
fn made(of: &str, i: usize, read: String, out: &mut String) -> String {
    if !read.contains('(') {
        return read;
    }
    let name = format!("${of}_{i}");
    out.push_str(&format!("const {name} = {read};\n"));
    name
}

/// `(value) => { .. }`, which parses an object of `fields`: each its name and what reads it.
/// The value has to meet `checks` as well: the field of each, why it refuses, and the condition it
/// refuses on.
/// The locals are `$0`, `$1` and so on: a name of the wire need not be one of TypeScript.
fn parser(
    fields: &[(&str, String)],
    checks: &[(&str, String, String)],
    validator: Option<&DtoDecl>,
    out: &mut String,
) {
    let names: Vec<String> = fields.iter().map(|(name, _)| quoted(name)).collect();
    out.push_str(&format!(
        "(value) => {{\n    const object = $object(value, [{}]);\n    if (!object.ok) {{\n      return object;\n    }}\n",
        names.join(", ")
    ));
    for (i, (_, read)) in fields.iter().enumerate() {
        out.push_str(&format!("    const ${i} = {read};\n"));
    }
    let refused: String = (0..fields.len()).map(|i| format!(" || !${i}.ok")).collect();
    let values: Vec<String> = fields
        .iter()
        .enumerate()
        .map(|(i, (name, _))| format!("{}: ${i}.value", property(name)))
        .collect();
    out.push_str(&format!(
        "    if (object.value.issues.length > 0{refused}) {{\n      return {{ ok: false, error: object.value.issues }};\n    }}\n"
    ));
    for (field, reason, breaks) in checks {
        out.push_str(&format!(
            "    if ({breaks}) {{\n      object.value.issues.push({{ message: {}, path: [{}] }});\n    }}\n",
            quoted(reason),
            quoted(field)
        ));
    }
    if !checks.is_empty() {
        out.push_str("    if (object.value.issues.length > 0) {\n      return { ok: false, error: object.value.issues };\n    }\n");
    }
    let value = object_literal(&values);
    match validator {
        None => out.push_str(&format!("    return {{ ok: true, value: {value} }};\n  }}")),
        Some(dto) => out.push_str(&format!(
            "    const dto: {} = {value};\n    const issues = {}(dto);\n    return issues.length > 0 ? {{ ok: false, error: issues }} : {{ ok: true, value: dto }};\n  }}",
            dto.name,
            validators::function(dto)
        )),
    }
}

fn object_literal(members: &[String]) -> String {
    if members.is_empty() {
        "{}".to_string()
    } else {
        format!("{{ {} }}", members.join(", "))
    }
}

/// The key of a field in an object, and the field of `value`.
fn member(name: &str) -> (String, String) {
    let key = property(name);
    let at = match key.chars().next() {
        Some('"') => format!("value[{key}]"),
        Some('[') => format!("value{key}"),
        _ => format!("value.{key}"),
    };
    (key, at)
}

fn print_dto(dto: &DtoDecl, out: &mut String) {
    let n = &dto.name;
    let mut lines = dto.doc.clone();
    lines.push(format!("The DTO {}, checked.", dto.id));
    out.push_str(&doc(&lines, ""));
    out.push_str(&format!("export type {n} = Readonly<{{\n"));
    for f in &dto.fields {
        out.push_str(&doc(&f.field.doc, "  "));
        out.push_str(&format!("  {}: {};\n", property(&f.field.wire), types(f).0));
    }
    for list in &dto.lists {
        out.push_str(&doc(&list.doc, "  "));
        out.push_str(&format!(
            "  {}: {};\n",
            property(&list.wire),
            list_types(list).0
        ));
    }
    out.push_str("}>;\n\n");

    let bare = if dto.redacts() {
        ", with the values of its marked fields bare: do not log one"
    } else {
        ""
    };
    out.push_str(&doc(&[format!("{n} as JSON holds it{bare}.")], ""));
    out.push_str(&format!("export type {n}Wire = Readonly<{{\n"));
    for f in &dto.fields {
        out.push_str(&format!(
            "  {}{}: {};\n",
            property(&f.field.wire),
            if f.field.nullable { "?" } else { "" },
            types(f).1
        ));
    }
    for list in &dto.lists {
        out.push_str(&format!(
            "  {}{}: {};\n",
            property(&list.wire),
            if list.nullable { "?" } else { "" },
            list_types(list).1
        ));
    }
    out.push_str("}>;\n\n");

    let mut readers = String::new();
    let reads: Vec<String> = (dto.fields.iter().enumerate())
        .map(|(i, f)| made(n, i, read(f), &mut readers))
        .collect();
    if !readers.is_empty() {
        out.push_str(&readers);
        out.push('\n');
    }
    out.push_str(&doc(
        &[format!(
            "Reads {n} from its JSON value with `parse`, or as a Standard Schema. `encode` makes the JSON value, with every field; it checks nothing."
        )],
        "",
    ));
    let fields: Vec<(&str, String)> = (dto.fields.iter().zip(&reads))
        .map(|(f, read)| (f.field.wire.as_str(), read_field(&f.field.wire, read)))
        .chain((dto.lists.iter()).map(|l| (l.wire.as_str(), read_list(l))))
        .collect();
    out.push_str(&format!(
        "export const {n}: DtoSchema<{n}, {n}Wire> & Readonly<{{ encode: (value: {n}) => {n}Wire }}> = {{\n  ...$schema<{n}, {n}Wire>("
    ));
    let checks: Vec<(&str, String, String)> = (dto.checks.iter())
        .map(|c| {
            (
                c.field.as_str(),
                c.reason(),
                holds(&c.holds.clone().negated(), &dto.fields),
            )
        })
        .collect();
    parser(&fields, &checks, dto.validated.then_some(dto), out);
    let arg = if dto.is_empty() { "" } else { "value" };
    let members: Vec<String> = dto
        .fields
        .iter()
        .map(|f| {
            let (key, at) = member(&f.field.wire);
            let bare = match (f.marked(), f.field.nullable) {
                (false, _) => at,
                (true, false) => format!("{at}.expose()"),
                (true, true) => format!("{at}?.expose() ?? null"),
            };
            format!("{key}: {bare}")
        })
        .chain(dto.lists.iter().map(|l| {
            let (key, at) = member(&l.wire);
            let of = &l.of;
            match l.nullable {
                false => format!("{key}: {at}.map((item) => {of}.encode(item))"),
                true => format!("{key}: {at}?.map((item) => {of}.encode(item)) ?? null"),
            }
        }))
        .collect();
    out.push_str(&format!(
        "),\n  encode: ({arg}) => ({}),\n}};\n\n",
        object_literal(&members)
    ));
}

fn print_api(op: &ApiDecl, out: &mut String) {
    let n = &op.name;
    let params = if op.path_params.is_empty() {
        "null".to_string()
    } else {
        let name = format!("{n}PathParams");
        let lines = [format!("The parameters in the path of {}.", op.id)];
        out.push_str(&doc(&lines, ""));
        out.push_str(&format!("export type {name} = Readonly<{{\n"));
        for p in &op.path_params {
            let ty = p
                .typed
                .as_ref()
                .map_or("string".to_string(), |f| types(f).0);
            out.push_str(&format!("  {}: {ty};\n", property(&p.name)));
        }
        let wire = if op.path_params.iter().any(|p| p.typed.is_some()) {
            let texts: Vec<String> = (op.path_params.iter())
                .map(|p| format!("{}: string", property(&p.name)))
                .collect();
            format!("Readonly<{{ {} }}>", texts.join("; "))
        } else {
            name.clone()
        };
        out.push_str("}>;\n\n");
        let mut readers = String::new();
        let fields: Vec<(&str, String)> = (op.path_params.iter().enumerate())
            .map(|(i, p)| {
                let read = match &p.typed {
                    None => "$string".to_string(),
                    Some(f) if f.wire == Scalar::Int => format!("$ofDigits({})", read(f)),
                    Some(f) => read(f),
                };
                let read = made(&name, i, read, &mut readers);
                (p.name.as_str(), read_field(&p.name, &read))
            })
            .collect();
        if !readers.is_empty() {
            out.push_str(&readers);
            out.push('\n');
        }
        out.push_str(&format!(
            "{}export const {name}: DtoSchema<{name}, {wire}> = $schema<{name}, {wire}>(",
            doc(&lines, "")
        ));
        parser(&fields, &[], None, out);
        out.push_str(");\n\n");
        name
    };
    let mut lines = op.doc.clone();
    lines.push(format!("The operation of the API {}.", op.id));
    out.push_str(&doc(&lines, ""));
    let text = |v: &Option<String>| v.as_deref().map_or("null".to_string(), quoted);
    let body = |dtos: &[String]| match dtos {
        [] => "null".to_string(),
        [one] => one.clone(),
        many => {
            let wires: Vec<String> = many.iter().map(|d| format!("{d}Wire")).collect();
            let schemas: Vec<String> = (many.iter())
                .map(|d| format!("[{}, {d}]", quoted(d)))
                .collect();
            format!(
                "$oneOf<{}, {}>([{}])",
                many.join(" | "),
                wires.join(" | "),
                schemas.join(", ")
            )
        }
    };
    let permissions: Vec<String> = op.permissions.iter().map(|p| quoted(p)).collect();
    out.push_str(&format!("export const {n}Contract = {{\n"));
    for (key, value) in [
        ("id", quoted(&op.id)),
        ("method", quoted(&op.method)),
        ("path", quoted(&op.path)),
        ("auth", text(&op.auth)),
        ("idempotency", text(&op.idempotency)),
        ("mode", text(&op.mode)),
        ("permissions", format!("[{}]", permissions.join(", "))),
        ("params", params),
        ("request", body(&op.request)),
        ("response", body(&op.response)),
        ("errorResponse", body(&op.error_response)),
    ] {
        out.push_str(&format!("  {key}: {value},\n"));
    }
    out.push_str("} as const;\n\n");
}
