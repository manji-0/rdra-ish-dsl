//! The TypeScript printer, in the Kamae shapes of docs/design/algebraic-codegen.md
//! ("Generated code style"): `type` aliases with `Readonly` properties, state unions
//! discriminated by `kind`, companion objects, branded scalars and ids made only by `parse`,
//! a self-contained `Result`, errors as values, and no `as` but `as const`.

use super::ir::{
    Amount, ChangedRows, DateLine, DateLocal, DomainModel, EachTotal, Expr, Field, FieldType,
    FnDecl, FnInput, InputType, Limit, Local, Operand, RecordDecl, RecordKind, RowKey, Scalar,
    Step, SumDecl, SENSITIVE,
};
use super::limit::LARGEST_INT;
use super::{header_lines, obligation_lines, one_line, string_literal, text_format, Options};
use rdra_ish_core::model::{SetValue, TextFormat};

/// What the printers below read of the model.
struct Cx<'a> {
    domain: &'a DomainModel,
    /// Not `--no-seal`: the state types carry the module's brand.
    seal: bool,
}

/// The property a sealed state has and only this module can write.
const SEAL: &str = "[$sealed]: true";

impl Cx<'_> {
    /// The property a column `wire` has on a value of type `ty`: its domain name
    /// (`Field.name`) on a state type, its name otherwise.
    fn prop_of(&self, ty: &str, wire: &str) -> String {
        for sum in &self.domain.sums {
            if sum.name == ty || sum.variants.iter().any(|v| v.name == ty) {
                return sum_prop(sum, wire);
            }
        }
        property(wire)
    }
}

/// The property of a field on the type that declares it: its domain name, which is the
/// column's except `kind_` for a column `kind` of a state type (`kind` tells the states apart).
fn dprop(field: &Field) -> String {
    property(&field.name)
}

/// The property of the column `wire` on the states of `sum`.
fn sum_prop(sum: &SumDecl, wire: &str) -> String {
    sum.variants
        .iter()
        .flat_map(|v| v.fields.iter().chain(&v.always_null))
        .find(|f| f.wire == wire)
        .map_or_else(|| property(wire), dprop)
}

pub(super) fn print(
    domain: &DomainModel,
    options: &Options,
    traces: Option<&super::conformance::Traces>,
) -> String {
    let cx = Cx {
        domain,
        seal: options.seal,
    };
    let mut head = String::new();
    for line in header_lines(options) {
        head.push_str(&comment(&line));
    }
    head.push_str("//\n");
    for line in obligation_lines(domain) {
        head.push_str(&comment(&line));
    }
    for line in super::conformance_lines(domain, traces, "conform", "ConformancePort") {
        head.push_str(&comment(&line));
    }
    head.push('\n');

    let mut out = String::new();
    print_results(&mut out);
    let mut body = String::new();
    print_scalars(domain, &mut body);
    if domain.has_marks() {
        body.push_str(SENSITIVE_CLASS);
    }
    print_ceilings(domain, &mut body);
    print_records(&cx, &mut body);
    print_sums(&cx, &mut body);
    print_rows(&cx, &mut body);
    print_functions(&cx, &mut body);
    print_validators(&cx, &mut body);
    print_dispatchers(&cx, &mut body);
    super::writes::ts::print(domain, &mut body);
    super::ts_port::print_port(domain, options.skeletons, &mut body);
    if options.skeletons {
        super::service::ts::print(domain, &mut body);
    }
    out.push_str(&helpers(&body));
    out.push_str(&body);
    while out.ends_with("\n\n") {
        out.pop();
    }
    head + &out
}

pub(super) fn field_type(ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(s) => scalar(*s).to_string(),
        FieldType::Enum(name) | FieldType::Id(name) => name.clone(),
    }
}

/// The redacting wrapper. `#value` makes the class nominal and keeps the value out of every
/// generic traversal: `console.log`, `JSON.stringify`, a spread.
const SENSITIVE_CLASS: &str = r#"// ── Personal data and secrets ──

/**
 * The value of a `@personal` or `@secret` column. Printed, joined to a string, or turned into
 * JSON, it is `[REDACTED]`; `expose()` reads it. Two of them are never `===`, and Node's
 * `isDeepStrictEqual` does not compare what they hold: compare what `expose()` returns.
 */
export class Sensitive<T> {
  readonly #value: T;
  private constructor(value: T) {
    this.#value = value;
  }
  static of<T>(value: T): Sensitive<T> {
    return new Sensitive(value);
  }
  /** The value itself. */
  expose(): T {
    return this.#value;
  }
  toString(): string {
    return "[REDACTED]";
  }
  toJSON(): string {
    return "[REDACTED]";
  }
  /** What Node's `util.inspect`, and so `console.log`, prints. */
  [Symbol.for("nodejs.util.inspect.custom")](): string {
    return "[REDACTED]";
  }
}

"#;

/// The type of a field where it is declared: a marked column's is wrapped in a domain type.
fn typed(field: &Field) -> String {
    or_null(
        wrapped_type(field_type(&field.ty), field.wrapped),
        field.nullable,
    )
}

/// `ty`, or `Sensitive<ty>`.
pub(super) fn wrapped_type(ty: String, wrapped: bool) -> String {
    if wrapped {
        format!("{SENSITIVE}<{ty}>")
    } else {
        ty
    }
}

/// The value of `place` as a comparison reads it: out of its wrapper, and `undefined` where a
/// wrapped one is null, which equals no value as null does.
fn value(place: &str, nullable: bool, wrapped: bool) -> String {
    match (wrapped, nullable) {
        (false, _) => place.to_string(),
        (true, false) => format!("{place}.expose()"),
        (true, true) => format!("{place}?.expose()"),
    }
}

/// `place`, which holds a value `from` a wrapper or not, as a field `to` one or not has it.
pub(super) fn rewrap(place: String, nullable: bool, from: bool, to: bool) -> String {
    match (from, to, nullable) {
        (true, false, true) => format!("{place}?.expose() ?? null"),
        (true, false, false) => format!("{place}.expose()"),
        (false, true, true) => format!("{place} === null ? null : {SENSITIVE}.of({place})"),
        (false, true, false) => format!("{SENSITIVE}.of({place})"),
        _ => place,
    }
}

/// The type of a column, with `| null` when it is nullable.
pub(super) fn column_type(ty: &FieldType, nullable: bool) -> String {
    or_null(field_type(ty), nullable)
}

/// The type of a function input (a value's, or a list of rows), with `| null` when it is
/// nullable.
fn input_type(input: &FnInput) -> String {
    let ty = match &input.ty {
        InputType::Value(ty) => wrapped_type(field_type(ty), input.wrapped),
        InputType::Rows(name) => format!("readonly {name}[]"),
    };
    or_null(ty, input.nullable)
}

/// `ty`, or `ty | null` when it is nullable.
pub(super) fn or_null(ty: String, nullable: bool) -> String {
    if nullable {
        format!("{ty} | null")
    } else {
        ty
    }
}

fn scalar(s: Scalar) -> &'static str {
    match s {
        Scalar::Int => "number",
        Scalar::String => "string",
        Scalar::Bool => "boolean",
        other => other.name(),
    }
}

/// A property name as written: bare when it is an ASCII identifier, quoted otherwise.
pub(super) fn property(name: &str) -> String {
    let mut chars = name.chars();
    let plain = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if plain {
        name.to_string()
    } else {
        string_literal(name)
    }
}

/// A function name: camelCase of the PascalCase name, with a reserved word given a trailing `_`.
pub(super) fn fn_name(pascal: &str) -> String {
    binding(super::camel(pascal))
}

/// A parameter or local name: camelCase of the snake_case name, with a reserved word given
/// a trailing `_`.
pub(super) fn local(snake_name: &str) -> String {
    binding(super::camel(&super::type_ident(snake_name)))
}

/// The type of the one object a transition function, a dispatcher and a contract member take
/// their arguments as, so that a caller names each and cannot swap two of one type (#461).
/// `params` is `(name, type)` per argument, each named as [`local`] binds it.
pub(super) fn args_type(params: &[(String, String)]) -> String {
    let fields: Vec<String> = params
        .iter()
        .map(|(name, ty)| format!("{name}: {ty}"))
        .collect();
    format!("Readonly<{{ {} }}>", fields.join("; "))
}

/// The parameter that takes `params` as one object and binds those `used` reads; empty when
/// there is no argument.
pub(super) fn args_param(params: &[(String, String)], used: impl Fn(&str) -> bool) -> String {
    if params.is_empty() {
        return String::new();
    }
    let bound: Vec<&str> = params
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| used(name))
        .collect();
    let pattern = if bound.is_empty() {
        "_args".to_string()
    } else {
        format!("{{ {} }}", bound.join(", "))
    };
    format!("{pattern}: {}", args_type(params))
}

/// The object that gives each `(name, value)` to a parameter of [`args_param`]; empty when
/// there is no argument.
pub(super) fn args_value(args: &[(String, String)]) -> String {
    if args.is_empty() {
        return String::new();
    }
    let fields: Vec<String> = args
        .iter()
        .map(|(name, value)| {
            if name == value {
                name.clone()
            } else {
                format!("{name}: {value}")
            }
        })
        .collect();
    format!("{{ {} }}", fields.join(", "))
}

/// A name a declaration binds: the words strict-mode TypeScript reserves there take a
/// trailing `_`. A property name needs no escape (see [`property`]).
pub(super) fn binding(name: String) -> String {
    const RESERVED: [&str; 46] = [
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "new",
        "null",
        "return",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        // Reserved in strict mode, which a module is.
        "implements",
        "interface",
        "let",
        "package",
        "private",
        "protected",
        "public",
        "static",
        "yield",
        "await",
    ];
    // Strict mode forbids binding the first two, though neither is a keyword. The others the
    // module calls or reads.
    const USED: [&str; 6] = [
        "arguments",
        "eval",
        "undefined",
        "globalThis",
        "assertNever",
        "unimplementedLine",
    ];
    if RESERVED.contains(&name.as_str()) || USED.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

/// What a parser holds the column `wire` by: `$` and the name, with a trailing `_` where a
/// helper of the module has the name.
pub(super) fn column_var(wire: &str) -> String {
    const HELPERS: [&str; 21] = [
        "isDate",
        "isDateTime",
        "isEmail",
        "isUuid",
        "isGuid",
        "isUlid",
        "isBase64",
        "compareDateTimes",
        "compareDecimals",
        "invalidValue",
        "isObject",
        "int",
        "string",
        "boolean",
        "nullable",
        "column",
        "written",
        "calculate",
        "whole",
        "truth",
        "sumDecimals",
    ];
    if HELPERS.contains(&wire) {
        format!("${wire}_")
    } else {
        format!("${wire}")
    }
}

fn comment(line: &str) -> String {
    if line.is_empty() {
        "//\n".to_string()
    } else {
        format!("// {line}\n")
    }
}

pub(super) fn doc(lines: &[String], indent: &str) -> String {
    let lines: Vec<String> = lines
        .iter()
        .map(|l| one_line(l).replace("*/", "* /"))
        .filter(|l| !l.is_empty())
        .collect();
    match lines.as_slice() {
        [] => String::new(),
        [one] => format!("{indent}/** {one} */\n"),
        many => {
            let mut out = format!("{indent}/**\n");
            for line in many {
                out.push_str(&format!("{indent} * {line}\n"));
            }
            out.push_str(&format!("{indent} */\n"));
            out
        }
    }
}

/// The cases of a union type, one per line, each with its trailing comment, the last ended by `;`.
pub(super) fn union(cases: impl Iterator<Item = (String, String)>) -> String {
    let cases: Vec<_> = cases.collect();
    let mut out = String::new();
    for (i, (case, comment)) in cases.iter().enumerate() {
        let end = if i + 1 == cases.len() { ";" } else { "" };
        out.push_str(&format!("  | {case}{end}{comment}\n"));
    }
    out
}

pub(super) fn doc1(line: &str) -> String {
    doc(&[line.to_string()], "")
}

/// `return { ok: false, error: <error> };` at `indent`.
/// The `Rejected` of a condition.
fn rejected(id: &str, label: &str, site: Option<&str>) -> String {
    format!(
        "{{ kind: \"Rejected\", condition: {}, label: {}, site: {} }}",
        string_literal(id),
        string_literal(label),
        site.map_or("null".to_string(), string_literal)
    )
}

fn fail(indent: &str, error: &str) -> String {
    format!("{indent}return {{ ok: false, error: {error} }};\n")
}

// ── Results and errors ───────────────────────────────────────────────────────

fn print_results(out: &mut String) {
    out.push_str("// ── Results and errors ──\n\n");
    out.push_str(&doc(
        &[
            "The outcome of a call that can fail: its value, or an error value. No generated function throws.".to_string(),
        ],
        "",
    ));
    out.push_str(
        "export type Result<T, E> = Readonly<{ ok: true; value: T }> | Readonly<{ ok: false; error: E }>;\n\n",
    );
    out.push_str(&doc1(
        "Makes a Result: `Result.ok(value)`, `Result.err(error)`.",
    ));
    out.push_str("export const Result = {\n");
    out.push_str("  ok: <T>(value: T): Result<T, never> => ({ ok: true, value }),\n");
    out.push_str("  err: <E>(error: E): Result<never, E> => ({ ok: false, error }),\n");
    out.push_str("} as const;\n\n");
    out.push_str(&doc(
        &[
            "Ends a `switch` that has a case for every value: the compiler fails it when a value has none.".to_string(),
            "It throws only if a value outside the type gets in, which the types rule out.".to_string(),
        ],
        "",
    ));
    out.push_str("export function assertNever(value: never): never {\n");
    out.push_str("  throw new globalThis.Error(`rdra-ish: a value outside its type: ${globalThis.JSON.stringify(value)}`);\n");
    out.push_str("}\n\n");
    out.push_str(&doc1(
        "A value that is not one of its type's: the type's name, and why.",
    ));
    out.push_str(
        "export type InvalidValue = Readonly<{ kind: \"InvalidValue\"; type: string; reason: string }>;\n\n",
    );
    out.push_str(&doc(
        &[
            "A row that is not one of its type's: the entity, the column (null when the value is no".to_string(),
            "object at all), and why, such as a column its state rules out.".to_string(),
        ],
        "",
    ));
    out.push_str(
        "export type InvalidRow = Readonly<{ kind: \"InvalidRow\"; entity: string; column: string | null; reason: string }>;\n\n",
    );
}

/// The check of a Date's text.
const IS_DATE: &str = r#"/** Whether `text` is `YYYY-MM-DD`, of a day the calendar has. It has no year 0, and PostgreSQL takes none. */
function $isDate(text: string): boolean {
  if (!/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(text)) return false;
  // The number of two digits, whose codes start at 48.
  const two = (at: number): number => text.charCodeAt(at) * 10 + text.charCodeAt(at + 1) - 528;
  const [year, month, day] = [two(0) * 100 + two(2), two(5), two(8)];
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const short = month === 4 || month === 6 || month === 9 || month === 11;
  const days = month === 2 ? (leap ? 29 : 28) : short ? 30 : 31;
  return year >= 1 && month >= 1 && month <= 12 && day >= 1 && day <= days;
}

"#;

/// The check of a DateTime's text.
const IS_DATE_TIME: &str = r#"/** Whether `text` is a date, a time of day (`THH:MM`, then `:SS` and a fraction of up to nine digits if given), and `Z` or an offset under 16 hours, in the years 1 to 9999 also in UTC: a database holds no other. */
function $isDateTime(text: string): boolean {
  const time = /^T([01][0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9](\.[0-9]{1,9})?)?(Z|[+-](0[0-9]|1[0-5]):[0-5][0-9])$/;
  if (!$isDate(text.slice(0, 10)) || !time.test(text.slice(10))) return false;
  if (!/^(0001|9999)/.test(text)) return true;
  const [at, fraction] = $instant(text);
  const [first] = $instant("0001-01-01T00:00Z");
  const [last] = $instant("9999-12-31T23:59:59Z");
  // PostgreSQL rounds a fraction to six digits.
  return at >= first && (at < last || (at === last && fraction < "9999995"));
}

"#;

/// The order of two DateTimes by instant: their texts have offsets and may leave out seconds.
pub(super) const COMPARE_DATE_TIMES: &str = r#"/** The order of two instants: negative when `a` is before `b`, 0 when they are the same, positive when `a` is after. */
function $compareDateTimes(a: DateTime, b: DateTime): number {
  const [x, xf] = $instant(a);
  const [y, yf] = $instant(b);
  return x - y || (xf < yf ? -1 : xf > yf ? 1 : 0);
}

/** The seconds of a date and time on one scale for every offset, and the digits of its fraction without trailing zeros. */
function $instant(text: string): readonly [number, string] {
  const num = (from: number, to: number): number => globalThis.Number(text.slice(from, to));
  const floor = globalThis.Math.floor;
  const zone = text.slice(16).search(/[Z+-]/) + 16;
  const [second = "", fraction = ""] = text.slice(17, zone).split(".");
  const minutes = text[zone] === "Z" ? 0 : num(zone + 1, zone + 3) * 60 + num(zone + 4, zone + 6);
  const offset = text[zone] === "-" ? -minutes : minutes;
  // Days on the proleptic Gregorian calendar, with a year that starts in March.
  const month = (num(5, 7) + 9) % 12;
  const year = num(0, 4) + 400 - (month >= 10 ? 1 : 0);
  const days = 365 * year + floor(year / 4) - floor(year / 100) + floor(year / 400) + floor((153 * month + 2) / 5) + num(8, 10);
  // A loop: a regular expression for the zeros takes quadratic time where a digit follows them.
  let end = fraction.length;
  while (fraction[end - 1] === "0") end -= 1;
  return [((days * 24 + num(11, 13)) * 60 + num(14, 16) - offset) * 60 + globalThis.Number(second), fraction.slice(0, end)];
}

"#;

/// The order of two decimal texts by the number each writes.
pub(super) const COMPARE_DECIMALS: &str = r#"/** The order of two decimal texts by number: negative when `a` is less than `b`, 0 when they are equal, positive when `a` is more. */
function $compareDecimals(a: string, b: string): number {
  const [x, xWhole, xFraction] = $decimal(a);
  const [y, yWhole, yFraction] = $decimal(b);
  if (x !== y) return x - y;
  const order = (p: string, q: string): number => (p < q ? -1 : p > q ? 1 : 0);
  // Without leading zeros the longer whole part is the larger one.
  const size = xWhole.length - yWhole.length || order(xWhole, yWhole) || order(xFraction, yFraction);
  return size === 0 ? 0 : x * size;
}

/** The sign of a decimal text, and the digits of its whole part and of its fraction without the zeros that do not count. */
function $decimal(text: string): readonly [number, string, string] {
  const [digits = "", decimals = ""] = text.replace("-", "").split(".");
  const whole = digits.replace(/^0+/, "");
  // A loop: a regular expression for the zeros takes quadratic time where a digit follows them.
  let end = decimals.length;
  while (decimals[end - 1] === "0") end -= 1;
  const fraction = decimals.slice(0, end);
  return [whole === "" && fraction === "" ? 0 : text.startsWith("-") ? -1 : 1, whole, fraction];
}

"#;

/// A `@derived` number, calculated on the digits: a binary fraction holds no cent exactly.
const CALCULATE: &str = r#"/** `a` `op` `b`, rounded half away from zero to `scale` digits after the point, as a database rounds: undefined where it does not fit in `precision` digits, or a number in it has more than 38. A null is none declared. */
function $calculate(a: string, op: "+" | "-" | "*", b: string, precision: number | null, scale: number | null): string | undefined {
  const power = (n: number): bigint => globalThis.BigInt("1" + "0".repeat(n));
  const zero = globalThis.BigInt(0);
  const size = (n: bigint): bigint => (n < zero ? -n : n);
  const units = (text: string): readonly [bigint, number] => {
    const [whole = "", fraction = ""] = text.split(".");
    return [globalThis.BigInt(whole + fraction), fraction.length];
  };
  const [[x, xScale], [y, yScale]] = [units(a), units(b)];
  const digits = op === "*" ? xScale + yScale : xScale > yScale ? xScale : yScale;
  if (xScale > 38 || yScale > 38) {
    return undefined;
  }
  const left = op === "*" ? x : x * power(digits - xScale);
  const right = op === "*" ? y : y * power(digits - yScale);
  const exact = op === "+" ? left + right : op === "-" ? left - right : left * right;
  if ([left, right, exact].some((n) => size(n) >= power(38))) {
    return undefined;
  }
  const kept = scale === null || scale > digits ? digits : scale;
  const unit = power(digits - kept);
  const rounded = (size(exact) + unit / globalThis.BigInt(2)) / unit;
  const text = globalThis.String(rounded).padStart(kept + 1, "0");
  const whole = text.slice(0, text.length - kept);
  const fraction = text.slice(text.length - kept).padEnd(scale ?? 0, "0");
  if (precision !== null && whole !== "0" && whole.length > precision - (scale ?? 0)) {
    return undefined;
  }
  return (exact < zero && rounded > zero ? "-" : "") + whole + (fraction === "" ? "" : `.${fraction}`);
}

"#;

/// A sum of amounts of any size, on the digits.
const SUM_DECIMALS: &str = r#"/** The sum of decimal texts, exact at any size. */
function $sumDecimals(texts: readonly string[]): string {
  const parts = texts.map((text) => {
    const [whole = "", fraction = ""] = text.split(".");
    return { whole, fraction };
  });
  const places = parts.reduce((most, { fraction }) => (fraction.length > most ? fraction.length : most), 0);
  const zero = globalThis.BigInt(0);
  const sum = parts.reduce((n, { whole, fraction }) => n + globalThis.BigInt(whole + fraction.padEnd(places, "0")), zero);
  const digits = globalThis.String(sum < zero ? -sum : sum).padStart(places + 1, "0");
  const point = digits.length - places;
  return (sum < zero ? "-" : "") + digits.slice(0, point) + (places > 0 ? `.${digits.slice(point)}` : "");
}

"#;

const WHOLE: &str = r#"/** `n` as an Int, or undefined where it is past what an Int holds exactly. */
function $whole(n: number): number | undefined {
  return globalThis.Number.isSafeInteger(n) ? n + 0 : undefined;
}

"#;

/// A date moved by some time. The calendar is the text's own: no library, and no time zone but the
/// one the text has.
const MOVED: &str = r#"/** The date, or the date and time, `minutes` later than `text`, in the same offset: a day is 24 hours. Undefined where it leaves the years 1 to 9999. */
function $moved<T>(type: Readonly<{ parse: (value: unknown) => Result<T, InvalidValue> }>, text: string, minutes: number): T | undefined {
  const num = (from: number, to: number): number => globalThis.Number(text.slice(from, to));
  const floor = globalThis.Math.floor;
  const two = (n: number): string => globalThis.String(n).padStart(2, "0");
  // Days on the proleptic Gregorian calendar, with a year that starts in March: day 0 is the first.
  const march = (num(5, 7) + 9) % 12;
  const from = num(0, 4) + 400 - (march >= 10 ? 1 : 0);
  const day = 365 * from + floor(from / 4) - floor(from / 100) + floor(from / 400) + floor((153 * march + 2) / 5) + num(8, 10) - 1;
  const at = (day * 24 + num(11, 13)) * 60 + num(14, 16) + minutes;
  const days = floor(at / 1440);
  // Eras of 400 years have the same days.
  const inEra = days % 146097;
  const ofEra = floor((inEra - floor(inEra / 1460) + floor(inEra / 36524) - floor(inEra / 146096)) / 365);
  const ofYear = inEra - (365 * ofEra + floor(ofEra / 4) - floor(ofEra / 100));
  const month = floor((5 * ofYear + 2) / 153);
  const year = ofEra + 400 * (floor(days / 146097) - 1) + (month >= 10 ? 1 : 0);
  const date = `${globalThis.String(year).padStart(4, "0")}-${two(((month + 2) % 12) + 1)}-${two(ofYear - floor((153 * month + 2) / 5) + 1)}`;
  const parsed = type.parse(text.length === 10 ? date : `${date}T${two(floor(at / 60) % 24)}:${two(at % 60)}${text.slice(16)}`);
  return parsed.ok ? parsed.value : undefined;
}

"#;

/// Two arguments, since TypeScript refuses the second test where the first one narrowed its type.
const TRUTH: &str = r#"/** What a comparison gives: null where a null operand makes it neither true nor false. */
function $truth(holds: boolean, fails: boolean): boolean | null {
  return holds ? true : fails ? false : null;
}

"#;

/// A number the model writes to an id, or to a Money or Decimal column. `type.parse` gives
/// the brand, so there is no type assertion or type predicate, and 0 ends the other branch, so
/// there is no throw.
const WRITTEN: &str = r#"/** A number the model writes, as a value of its type. `type.parse` accepts every one. */
function $written<T>(type: Readonly<{ parse: (value: unknown) => Result<T, InvalidValue> }>, value: unknown): T {
  const parsed = type.parse(value);
  return parsed.ok ? parsed.value : $written(type, typeof value === "number" ? 0 : "0");
}

"#;

/// Whether `body` has the identifier `name`: not only a longer one, as `$interest` has `$int`.
fn names(body: &str, name: &str) -> bool {
    body.match_indices(name).any(|(at, _)| {
        let next = body[at + name.len()..].chars().next();
        !next.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$')
    })
}

/// The private helpers `body` uses, so a strict `noUnusedLocals` build has none unused.
fn helpers(body: &str) -> String {
    const HELPERS: [(&str, &str); 16] = [
        ("$isDate", IS_DATE),
        ("$isDateTime", IS_DATE_TIME),
        ("$compareDateTimes", COMPARE_DATE_TIMES),
        ("$compareDecimals", COMPARE_DECIMALS),
        ("$written", WRITTEN),
        ("$calculate", CALCULATE),
        ("$sumDecimals", SUM_DECIMALS),
        ("$whole", WHOLE),
        ("$moved", MOVED),
        ("$truth", TRUTH),
        (
            "$invalidValue",
            "function $invalidValue(type: string, reason: string): Result<never, InvalidValue> {\n  return { ok: false, error: { kind: \"InvalidValue\", type, reason } };\n}\n\n",
        ),
        (
            "$int",
            "function $int(value: unknown): Result<number, InvalidValue> {\n  return typeof value === \"number\" && globalThis.Number.isSafeInteger(value)\n    ? { ok: true, value }\n    : $invalidValue(\"Int\", \"not an integer\");\n}\n\n",
        ),
        (
            "$string",
            "function $string(value: unknown): Result<string, InvalidValue> {\n  return typeof value === \"string\" ? { ok: true, value } : $invalidValue(\"String\", \"not a string\");\n}\n\n",
        ),
        (
            "$boolean",
            "function $boolean(value: unknown): Result<boolean, InvalidValue> {\n  return typeof value === \"boolean\" ? { ok: true, value } : $invalidValue(\"Bool\", \"not a boolean\");\n}\n\n",
        ),
        (
            "$nullable",
            "function $nullable<T>(read: (value: unknown) => Result<T, InvalidValue>): (value: unknown) => Result<T | null, InvalidValue> {\n  return (value) => (value === null ? { ok: true, value: null } : read(value));\n}\n\n",
        ),
        (
            "$column",
            "function $column(entity: string, column: string, error: InvalidValue): Result<never, InvalidRow> {\n  return { ok: false, error: { kind: \"InvalidRow\", entity, column, reason: `${error.type}: ${error.reason}` } };\n}\n\n",
        ),
    ];
    // Only ever called: the service layer holds the row of an entity `Written` by `$written`.
    const CALLED: [&str; 7] = [
        "$written",
        "$nullable",
        "$column",
        "$calculate",
        "$whole",
        "$moved",
        "$truth",
    ];
    let mut out = String::new();
    let formats = TextFormat::ALL.map(text_format::ts);
    let formats = formats.map(|c| (c.name, c.code)).into_iter();
    for (name, text) in HELPERS.into_iter().chain(formats) {
        // `$isDate` is also used by `$isDateTime`, and `$invalidValue` by the helpers that read
        // a column.
        let used = names(body, name)
            && (!CALLED.contains(&name) || body.contains(&format!("{name}(")))
            || (name == "$isDate" && names(body, "$isDateTime"))
            || (name == "$invalidValue"
                && ["$int", "$string", "$boolean"]
                    .iter()
                    .any(|h| names(body, h)));
        if used {
            out.push_str(text);
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("// ── Reading values from outside (private) ──\n\n{out}")
}

// ── Scalars, ids, value sets ─────────────────────────────────────────────────

/// The test that the text `value` is one of a prelude scalar's, and why it is not.
fn scalar_text(s: Scalar) -> (&'static str, &'static str) {
    match s {
        Scalar::Money | Scalar::Decimal => (
            "/^-?[0-9]+(\\.[0-9]+)?$/.test(value)",
            "not decimal text such as \\\"1200.50\\\"",
        ),
        Scalar::Date => ("$isDate(value)", "not a date such as \\\"2026-11-07\\\""),
        Scalar::DateTime => (
            "$isDateTime(value)",
            "not a date and time with an offset such as \\\"2026-11-07T09:00:00+09:00\\\"",
        ),
        Scalar::Int | Scalar::String | Scalar::Bool => ("", ""),
    }
}

/// The test that `value` (an `unknown`) holds a value of the scalar `s`.
fn is_scalar(s: Scalar, value: &str) -> String {
    match s {
        Scalar::Int => {
            format!("typeof {value} === \"number\" && globalThis.Number.isSafeInteger({value})")
        }
        Scalar::String => format!("typeof {value} === \"string\""),
        Scalar::Bool => format!("typeof {value} === \"boolean\""),
        other => format!("{}.is({value})", other.name()),
    }
}

/// A companion object with `is` and `parse` for the branded type `name`.
/// `compare` is the helper that orders two of them, for a type whose text orders otherwise.
fn branded_companion(name: &str, test: &str, reason: &str, compare: Option<&str>) -> String {
    let mut out = doc1(&format!(
        "Makes {name} values: `is` tells whether a value is one, `parse` returns it or why it is not.{}",
        match compare {
            Some(_) => " `compare` orders two by value, for `sort` or against 0: `<` and `===` compare the text.",
            None => "",
        }
    ));
    out.push_str(&format!("export const {name} = {{\n"));
    out.push_str(&format!(
        "  is: (value: unknown): value is {name} => {test},\n"
    ));
    out.push_str(&format!(
        "  parse: (value: unknown): Result<{name}, InvalidValue> =>\n    {name}.is(value) ? {{ ok: true, value }} : $invalidValue({}, \"{reason}\"),\n",
        string_literal(name)
    ));
    if let Some(compare) = compare {
        out.push_str(&format!(
            "  compare: (a: {name}, b: {name}): number => {compare}(a, b),\n"
        ));
    }
    out.push_str("} as const;\n\n");
    out
}

/// The ceiling of each column a use case adds to, a constant the project raises.
fn print_ceilings(domain: &DomainModel, out: &mut String) {
    let ceilings = domain.ceilings();
    if ceilings.is_empty() {
        return;
    }
    out.push_str("// ── Ceilings: the Int range the model was checked at; raise them to the project's own ──\n\n");
    for c in ceilings {
        out.push_str(&doc(&c.doc(), ""));
        out.push_str(&format!(
            "export const {} = {};\n\n",
            c.name(super::Lang::TypeScript),
            c.value()
        ));
    }
}

fn print_scalars(domain: &DomainModel, out: &mut String) {
    out.push_str("// ── Scalars: replace with the project's own types if it has them ──\n\n");
    for s in Scalar::PRELUDE {
        out.push_str(&doc(&[s.default_doc().to_string()], ""));
        out.push_str(&format!(
            "export type {0} = string & {{ readonly __brand: \"{0}\" }};\n",
            s.name()
        ));
        let (test, reason) = scalar_text(s);
        out.push_str(&branded_companion(
            s.name(),
            &format!("typeof value === \"string\" && {test}"),
            reason,
            match s {
                Scalar::Money | Scalar::Decimal => Some("$compareDecimals"),
                Scalar::DateTime => Some("$compareDateTimes"),
                _ => None,
            },
        ));
    }

    if !domain.ids.is_empty() {
        out.push_str("// ── Ids ──\n\n");
    }
    for (at, id) in domain.ids.iter().enumerate() {
        if !id.parts.is_empty() {
            print_key(id, out);
            continue;
        }
        out.push_str(&doc1(&format!("The id of entity {}.", id.entity)));
        if let Some(parent) = &id.alias {
            out.push_str(&format!("export type {} = {parent};\n", id.name));
        } else {
            out.push_str(&format!(
                "export type {0} = {1} & {{ readonly __brand: \"{0}\" }};\n",
                id.name,
                scalar(id.repr)
            ));
        }
        let reason = match id.repr {
            Scalar::Int => "not an integer".to_string(),
            Scalar::String => "not a string".to_string(),
            Scalar::Bool => "not a boolean".to_string(),
            other => format!("not a {}", other.name()),
        };
        if let Some(parent) = &id.alias {
            out.push_str(&doc1(&format!(
                "Makes {} values: `is` tells whether a value is one, `parse` returns it or why it is not.",
                id.name
            )));
            // `parent` has no value yet where its entity is a later one.
            let is = if domain.ids[at..].iter().any(|later| later.name == *parent) {
                format!(
                    "(value: unknown): value is {} => {parent}.is(value)",
                    id.name
                )
            } else {
                format!("{parent}.is")
            };
            out.push_str(&format!(
                "export const {0} = {{\n  is: {is},\n  parse: (value: unknown): Result<{0}, InvalidValue> =>\n    {parent}.is(value) ? {{ ok: true, value }} : $invalidValue({1}, \"{reason}\"),\n}} as const;\n\n",
                id.name,
                string_literal(&id.name),
            ));
        } else {
            out.push_str(&branded_companion(
                &id.name,
                &is_scalar(id.repr, "value"),
                &reason,
                None,
            ));
        }
    }

    if !domain.enums.is_empty() {
        out.push_str("// ── Value sets ──\n\n");
    }
    for decl in &domain.enums {
        out.push_str(&doc(&decl.doc, ""));
        let values: Vec<String> = decl
            .values
            .iter()
            .map(|v| string_literal(&v.wire))
            .collect();
        out.push_str(&format!("export type {} =\n", decl.name));
        out.push_str(&union(decl.values.iter().map(|value| {
            (
                string_literal(&value.wire),
                value
                    .label
                    .as_ref()
                    .map(|l| format!(" // {}", one_line(l)))
                    .unwrap_or_default(),
            )
        })));
        out.push_str(&doc1(&format!(
            "The values of {}, and `parse`, which returns one or why a value is none.",
            decl.name
        )));
        out.push_str(&format!("export const {} = {{\n", decl.name));
        out.push_str(&format!(
            "  values: [{}] as const satisfies readonly {}[],\n",
            values.join(", "),
            decl.name
        ));
        out.push_str(&format!(
            "  parse: (value: unknown): Result<{0}, InvalidValue> => {{\n    const found = {0}.values.find((v) => v === value);\n    return found === undefined ? $invalidValue({1}, \"not one of its values\") : {{ ok: true, value: found }};\n  }},\n",
            decl.name,
            string_literal(&decl.name)
        ));
        out.push_str("} as const;\n\n");
    }
}

// ── Records, states and rows ─────────────────────────────────────────────────

/// `name: type;` lines of a type's properties, each with its doc.
fn properties(fields: &[Field]) -> String {
    let mut out = String::new();
    for field in fields {
        out.push_str(&doc(&field.doc, "  "));
        out.push_str(&format!("  {}: {};\n", dprop(field), typed(field)));
    }
    out
}

/// The reader of a column's value from outside: `(value: unknown) => Result<T, InvalidValue>`.
fn reader(ty: &FieldType, nullable: bool) -> String {
    let read = match ty {
        FieldType::Scalar(Scalar::Int) => "$int".to_string(),
        FieldType::Scalar(Scalar::String) => "$string".to_string(),
        FieldType::Scalar(Scalar::Bool) => "$boolean".to_string(),
        FieldType::Scalar(s) => format!("{}.parse", s.name()),
        FieldType::Enum(name) | FieldType::Id(name) => format!("{name}.parse"),
    };
    if nullable {
        format!("$nullable({read})")
    } else {
        read
    }
}

/// `parse<Row>`: the name `derived_names` claimed for the parser of the row type `ty`.
pub(super) fn parser_name(domain: &DomainModel, ty: &str) -> String {
    fn_name(
        domain
            .derived(&format!("ts:parse:{ty}"))
            .unwrap_or(&format!("Parse{ty}")),
    )
}

/// `parse<Type>(value: unknown): Result<Type, InvalidRow>`: the boundary check of a row from a
/// store or the wire, each column read by its value type's parser.
fn row_parser(cx: &Cx<'_>, ty: &str, entity: &str, fields: &[Field]) -> String {
    let mut out = doc(
        &[format!(
            "Reads a {ty} from outside (a store, the wire): the row, or InvalidRow naming the first column that is not of its type."
        )],
        "",
    );
    let name = parser_name(cx.domain, ty);
    out.push_str(&format!(
        "export function {name}(value: unknown): Result<{ty}, InvalidRow> {{\n"
    ));
    out.push_str("  if (typeof value !== \"object\" || value === null) {\n");
    out.push_str(&fail(
        "    ",
        &format!(
            "{{ kind: \"InvalidRow\", entity: {}, column: null, reason: \"not an object\" }}",
            string_literal(entity)
        ),
    ));
    out.push_str("  }\n");
    for f in fields {
        let var = column_var(&f.wire);
        let key = string_literal(&f.wire);
        out.push_str(&format!(
            "  const {var} = {}({key} in value ? value[{key}] : undefined);\n  if (!{var}.ok) {{\n    return $column({}, {key}, {var}.error);\n  }}\n",
            reader(&f.ty, f.nullable),
            string_literal(entity),
        ));
    }
    out.push_str("  return {\n    ok: true,\n    value: {\n");
    for f in fields {
        out.push_str(&format!(
            "      {}: {}.value,\n",
            property(&f.wire),
            column_var(&f.wire)
        ));
    }
    out.push_str("    },\n  };\n}\n\n");
    out
}

/// The id of a key over several columns: an object of them, and its text for a `Map`, which
/// compares objects by identity.
fn print_key(id: &super::ir::IdDecl, out: &mut String) {
    out.push_str(&doc1(&format!(
        "The id of entity {}: the columns of its primary key.",
        id.entity
    )));
    out.push_str(&format!("export type {} = Readonly<{{\n", id.name));
    out.push_str(&properties(&id.parts));
    out.push_str("}>;\n");
    let parts: Vec<String> = id
        .parts
        .iter()
        .map(|f| format!("id.{}", property(&f.wire)))
        .collect();
    out.push_str(&format!(
        "export const {0} = {{\n  /** One text per id, to key a `Map` or a `Set` by. */\n  key: (id: {0}): string => globalThis.JSON.stringify([{1}]),\n}} as const;\n\n",
        id.name,
        parts.join(", ")
    ));
}

/// The id `key` of a row whose fields `read` reads: its key column, or an object of the key's
/// columns.
pub(super) fn key_of(key: &RowKey, read: impl Fn(&Field) -> String) -> String {
    key.column().map_or_else(
        || {
            let parts: Vec<String> = key
                .parts
                .iter()
                .map(|f| format!("{}: {}", property(&f.wire), read(f)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        },
        &read,
    )
}

/// Whether the values `a` and `b` of the type `ty` are the same, or not: by value where one value
/// has several texts, `1` and `1.00`, or one time in two zones.
fn equal(domain: &DomainModel, ty: &FieldType, a: &str, b: &str, same: bool) -> String {
    let op = if same { "===" } else { "!==" };
    match domain.scalar(ty) {
        Some(Scalar::DateTime) => format!("$compareDateTimes({a}, {b}) {op} 0"),
        Some(Scalar::Money | Scalar::Decimal) => format!("$compareDecimals({a}, {b}) {op} 0"),
        _ => format!("{a} {op} {b}"),
    }
}

/// Whether the key `child` of a row, whose text is at `at`, is the key `parent`, or not.
fn equal_keys(
    domain: &DomainModel,
    child: &Field,
    at: impl Fn(bool) -> String,
    parent: &Field,
    parent_at: &str,
    same: bool,
) -> String {
    let by_text = domain
        .scalar(&parent.ty)
        .is_none_or(|s| !s.has_several_texts());
    if !child.nullable || by_text {
        return equal(domain, &parent.ty, &at(child.nullable), parent_at, same);
    }
    let (null, join) = if same {
        ("!== null", "&&")
    } else {
        ("=== null", "||")
    };
    let equal = equal(domain, &parent.ty, &at(false), parent_at, same);
    format!("{} {null} {join} {equal}", at(true))
}

/// Whether the id `key` of a row whose fields `read` reads is not the id at `id`.
fn key_differs(
    domain: &DomainModel,
    key: &RowKey,
    read: impl Fn(&Field) -> String,
    id: &str,
) -> String {
    match key.column() {
        Some(f) => equal(domain, &f.ty, &read(f), id, false),
        None => key
            .parts
            .iter()
            .map(|f| {
                let part = format!("{id}.{}", property(&f.wire));
                equal(domain, &f.ty, &read(f), &part, false)
            })
            .collect::<Vec<_>>()
            .join(" || "),
    }
}

fn print_records(cx: &Cx<'_>, out: &mut String) {
    for kind in [RecordKind::Entity, RecordKind::Dto] {
        let records: Vec<_> = cx
            .domain
            .records
            .iter()
            .filter(|r| r.kind == kind)
            .collect();
        if records.is_empty() {
            continue;
        }
        out.push_str(match kind {
            RecordKind::Entity => "// ── Entities ──\n\n",
            RecordKind::Dto => "// ── DTOs ──\n\n",
        });
        for record in records {
            out.push_str(&doc(&record.doc, ""));
            out.push_str(&format!("export type {} = Readonly<{{\n", record.name));
            out.push_str(&properties(&record.fields));
            for list in &record.lists {
                out.push_str(&doc(&list.doc, "  "));
                let ty = or_null(format!("readonly {}[]", list.of), list.nullable);
                out.push_str(&format!("  {}: {ty};\n", property(&list.wire)));
            }
            out.push_str("}>;\n\n");
            print_record_row(record, &mut *out);
            // A store's row holds no list; the `dto` file reads such a DTO.
            if record.lists.is_empty() {
                let (row, fields) = record.stored();
                out.push_str(&row_parser(cx, row, &record.id, fields));
            }
        }
    }
}

/// `<Entity>Row` of a record with a marked column, and the companion that maps between them.
fn print_record_row(record: &RecordDecl, out: &mut String) {
    let Some(row) = &record.row else {
        return;
    };
    out.push_str(&doc(
        &[
            format!(
                "Every column of {} as a store or the wire holds it: the",
                record.id
            ),
            "values of the marked columns are bare here, so do not log one.".to_string(),
        ],
        "",
    ));
    out.push_str(&format!("export type {} = Readonly<{{\n", row.name));
    for f in &row.fields {
        out.push_str(&format!("  {}: {};\n", property(&f.wire), typed(f)));
    }
    out.push_str("}>;\n\n");
    let map = |of: &str, from: &[Field], to: &[Field]| -> String {
        (from.iter().zip(to))
            .map(|(f, t)| {
                let at = property(&f.wire);
                let v = rewrap(format!("{of}.{at}"), f.nullable, f.wrapped, t.wrapped);
                format!("    {at}: {v},\n")
            })
            .collect()
    };
    out.push_str(&doc1(&format!(
        "Maps a {} to and from its flat row {}. Neither can fail.",
        record.id, row.name
    )));
    out.push_str(&format!(
        "export const {0} = {{\n  fromRow: (row: {1}): {0} => ({{\n{2}  }}),\n  toRow: (record: {0}): {1} => ({{\n{3}  }}),\n}} as const;\n\n",
        record.name,
        row.name,
        map("row", &row.fields, &record.fields),
        map("record", &record.fields, &row.fields),
    ));
}

/// `$<sum>Tag`: the tag column's value of each state.
fn tag_table(sum: &SumDecl) -> String {
    format!("${}Tag", super::camel(&sum.name))
}

fn print_sums(cx: &Cx<'_>, out: &mut String) {
    if cx.domain.sums.is_empty() {
        return;
    }
    out.push_str("// ── Entities with states ──\n\n");
    if cx.seal {
        out.push_str(&doc(
            &[
                "The brand of the state types: the module does not export it, so code outside".to_string(),
                "cannot write a state as an object literal; only `fromRow` and the transition functions".to_string(),
                "make one. A type assertion (`as`) still gets around it.".to_string(),
            ],
            "",
        ));
        out.push_str("const $sealed: unique symbol = Symbol(\"rdra-ish state\");\n\n");
    }
    for sum in &cx.domain.sums {
        let kind = &sum.kind;
        out.push_str(&doc1(&format!(
            "The states of {}, one per value of its column {}.",
            sum.entity, sum.tag.wire
        )));
        out.push_str(&format!("export type {kind} =\n"));
        out.push_str(&union(
            sum.variants
                .iter()
                .map(|v| (string_literal(&v.value.ident), String::new())),
        ));
        out.push('\n');
        for variant in &sum.variants {
            out.push_str(&doc(&variant.doc, ""));
            out.push_str(&format!("export type {} = Readonly<{{\n", variant.name));
            out.push_str(&format!(
                "  kind: {};\n",
                string_literal(&variant.value.ident)
            ));
            if cx.seal {
                out.push_str(&format!("  {SEAL};\n"));
            }
            out.push_str(&properties(&variant.fields));
            for field in &variant.always_null {
                out.push_str(&doc(&field.doc, "  "));
                out.push_str(&format!("  {}: null;\n", dprop(field)));
            }
            out.push_str("}>;\n\n");
        }
        let mut lines = sum.doc.clone();
        lines.push("One of its states, told apart by `kind`.".to_string());
        out.push_str(&doc(&lines, ""));
        out.push_str(&format!("export type {} =\n", sum.name));
        out.push_str(&union(
            sum.variants.iter().map(|v| (v.name.clone(), String::new())),
        ));
        out.push('\n');

        let tag_ty = field_type(&sum.tag.ty);
        out.push_str(&format!("const {} = {{\n", tag_table(sum)));
        for v in &sum.variants {
            out.push_str(&format!(
                "  {}: {},\n",
                property(&v.value.ident),
                string_literal(&v.value.wire)
            ));
        }
        out.push_str(&format!(
            "}} as const satisfies Readonly<Record<{kind}, {tag_ty}>>;\n\n"
        ));

        out.push_str(&doc(
            &[
                format!(
                    "Maps a {0} between its state and its flat row {1}: `fromRow` returns the state, or",
                    sum.entity, sum.row
                ),
                "InvalidRow naming the column whose value its state rules out; `toRow` cannot fail."
                    .to_string(),
            ],
            "",
        ));
        out.push_str(&format!("export const {} = {{\n", sum.name));
        out.push_str(&format!(
            "  fromRow: (row: {}): Result<{}, InvalidRow> => {{\n    switch (row.{}) {{\n",
            sum.row,
            sum.name,
            property(&sum.tag.wire)
        ));
        for v in &sum.variants {
            out.push_str(&format!(
                "      case {}: {{\n",
                string_literal(&v.value.wire)
            ));
            let invalid = |column: &str, reason: String| {
                fail(
                    "          ",
                    &format!(
                        "{{ kind: \"InvalidRow\", entity: {}, column: {}, reason: {} }}",
                        string_literal(&sum.entity),
                        string_literal(column),
                        string_literal(&reason)
                    ),
                )
            };
            for f in &v.fields {
                let declared = sum.row_fields.iter().find(|r| r.wire == f.wire);
                if declared.is_some_and(|d| d.nullable) && !f.nullable {
                    out.push_str(&format!(
                        "        if (row.{} === null) {{\n{}        }}\n",
                        property(&f.wire),
                        invalid(&f.wire, format!("present in the state {}", v.value.wire))
                    ));
                }
            }
            for f in &v.always_null {
                out.push_str(&format!(
                    "        if (row.{} !== null) {{\n{}        }}\n",
                    property(&f.wire),
                    invalid(&f.wire, format!("null in the state {}", v.value.wire))
                ));
            }
            out.push_str("        return {\n          ok: true,\n          value: {\n");
            out.push_str(&format!(
                "            kind: {},\n",
                string_literal(&v.value.ident)
            ));
            if cx.seal {
                out.push_str(&format!("            {SEAL},\n"));
            }
            for f in &v.fields {
                let at = format!("row.{}", property(&f.wire));
                out.push_str(&format!(
                    "            {}: {},\n",
                    dprop(f),
                    rewrap(at, f.nullable, false, f.wrapped)
                ));
            }
            for f in &v.always_null {
                out.push_str(&format!("            {}: null,\n", dprop(f)));
            }
            out.push_str("          },\n        };\n      }\n");
        }
        // A tag column marked `@null` holds null in no state.
        if sum
            .row_fields
            .iter()
            .any(|f| f.wire == sum.tag.wire && f.nullable)
        {
            out.push_str("      case null:\n");
            out.push_str(&fail(
                "        ",
                &format!(
                    "{{ kind: \"InvalidRow\", entity: {}, column: {}, reason: \"null, which is no state\" }}",
                    string_literal(&sum.entity),
                    string_literal(&sum.tag.wire)
                ),
            ));
        }
        out.push_str(&format!(
            "      default:\n        return assertNever(row.{});\n    }}\n  }},\n",
            property(&sum.tag.wire)
        ));
        out.push_str(&format!(
            "  toRow: (state: {}): {} => ({{\n",
            sum.name, sum.row
        ));
        for f in &sum.row_fields {
            if f.wire == sum.tag.wire {
                out.push_str(&format!(
                    "    {}: {}[state.kind],\n",
                    property(&f.wire),
                    tag_table(sum)
                ));
            } else {
                let at = format!("state.{}", sum_prop(sum, &f.wire));
                // A state may keep null a column that no state wraps.
                let wrapped = (sum.variants.iter().flat_map(|v| &v.fields))
                    .any(|x| x.wire == f.wire && x.wrapped);
                out.push_str(&format!(
                    "    {}: {},\n",
                    property(&f.wire),
                    rewrap(at, f.nullable, wrapped, false)
                ));
            }
        }
        out.push_str("  }),\n} as const;\n\n");
    }
}

fn print_rows(cx: &Cx<'_>, out: &mut String) {
    if cx.domain.sums.is_empty() {
        return;
    }
    out.push_str("// ── Rows: the flat shape a store or the wire holds ──\n\n");
    for sum in &cx.domain.sums {
        out.push_str(&doc1(&format!(
            "Every column of {} as the data layer declares it, the tag column {} among them.",
            sum.entity, sum.tag.wire
        )));
        out.push_str(&format!("export type {} = Readonly<{{\n", sum.row));
        for field in &sum.row_fields {
            out.push_str(&format!(
                "  {}: {};\n",
                property(&field.wire),
                column_type(&field.ty, field.nullable)
            ));
        }
        out.push_str("}>;\n\n");
        out.push_str(&row_parser(cx, &sum.row, &sum.entity, &sum.row_fields));
    }
}

// ── Use cases ────────────────────────────────────────────────────────────────

fn invalid_argument(indent: &str, message: &str) -> String {
    fail(
        indent,
        &format!(
            "{{ kind: \"InvalidArgument\", message: {} }}",
            string_literal(message)
        ),
    )
}

fn print_functions(cx: &Cx<'_>, out: &mut String) {
    let domain = cx.domain;
    print_events(domain, out);
    if domain.fns.is_empty() {
        // The use cases with no printed function still have their errors (#335, G15).
        if !domain.errors.is_empty() {
            out.push_str("// ── Use cases ──\n\n");
            print_error_cases(out);
            print_errors(domain, out);
        }
        return;
    }
    print_marks(domain, out);
    out.push_str("// ── Use cases ──\n\n");
    print_error_cases(out);
    out.push_str(&doc(
        &[
            "What a row a result writes must still be when the write commits, so the store can write it".to_string(),
            "conditionally and take a write that matches no row as NotEnabled (see the obligations).".to_string(),
        ],
        "",
    ));
    out.push_str("export type ExpectedSource =\n  | Readonly<{ kind: \"absent\" }>\n  | Readonly<{ kind: \"present\" }>\n  | Readonly<{ kind: \"in\"; column: string; value: string }>;\n\n");
    if cx.domain.fns.iter().any(|f| f.each.is_some()) {
        out.push_str(&doc1("A row of a list that a call changes: the row to write, and what it must still be when it is written."));
        out.push_str(
            "export type ChangedRow<R> = Readonly<{ row: R; expected: ExpectedSource }>;\n\n",
        );
    }

    print_errors(domain, out);

    for f in &domain.fns {
        print_result(f, out);
        print_function(cx, f, out);
    }
}

/// The cases every use-case error is a union of: `NotEnabled`, `NotFound`, `Rejected`,
/// `InvalidArgument`, `StoreFailed`.
fn print_error_cases(out: &mut String) {
    out.push_str(&doc1(
        "The rows are in states the use case does not run from. A dispatcher returns it, with the conditions those states break, if any; so does a commit that finds a row changed, without them.",
    ));
    out.push_str(
        "export type NotEnabled = Readonly<{ kind: \"NotEnabled\"; usecase: string; conditions?: readonly Rejected[] }>;\n\n",
    );
    out.push_str(&doc1(
        "A row the call names does not exist. Only the service's load returns it; the functions take rows already loaded.",
    ));
    out.push_str(
        "export type NotFound = Readonly<{ kind: \"NotFound\"; usecase: string; entity: string; id: string }>;\n\n",
    );
    out.push_str(&doc1(
        "A condition of the use case did not hold: the use case does not run.",
    ));
    out.push_str("export type Rejected = Readonly<{ kind: \"Rejected\"; condition: string; label: string; site: string | null }>;\n\n");
    out.push_str(&doc(
        &[
            "The arguments break what the verified model keeps: a child row that does not name the".to_string(),
            "parent passed with it, a row that is not the event's, a column the target state keeps null".to_string(),
            "that holds a value. The model never reaches such rows; a caller that passes them has a bug.".to_string(),
        ],
        "",
    ));
    out.push_str(
        "export type InvalidArgument = Readonly<{ kind: \"InvalidArgument\"; message: string }>;\n\n",
    );
    out.push_str(&doc1(
        "The store failed: no answer of the use case. Only the service's load or commit returns it; `cause` is the store's error.",
    ));
    out.push_str(
        "export type StoreFailed = Readonly<{ kind: \"StoreFailed\"; usecase: string; cause: unknown }>;\n\n",
    );
}

/// The event types: one per event a use case raises or a triggered use case takes.
fn print_events(domain: &DomainModel, out: &mut String) {
    if !domain.events.is_empty() {
        out.push_str("// ── Events ──\n\n");
    }
    for event in &domain.events {
        out.push_str(&doc(&event.doc, ""));
        out.push_str(&format!(
            "export type {0} = Readonly<{{\n  kind: \"{0}\";\n",
            event.name
        ));
        for field in &event.fields {
            out.push_str(&format!(
                "  /** The {} row the event was raised on. */\n  {}: {};\n",
                field.entity,
                property(&field.name),
                field.id_ty
            ));
        }
        out.push_str("}>;\n\n");
    }
}

/// The run marks of the use cases split into transactions.
fn print_marks(domain: &DomainModel, out: &mut String) {
    if !domain.marks.is_empty() {
        out.push_str("// ── Run marks of use cases split into transactions ──\n\n");
    }
    for m in &domain.marks {
        out.push_str(&doc1(&format!(
            "The mark step {} of {} leaves on a {} row: the next step takes it. Store it with the row.",
            m.step, m.usecase, m.entity
        )));
        out.push_str(&format!(
            "export type {} = Readonly<{{\n  usecase: {};\n  step: {};\n  id: {};\n}}>;\n\n",
            m.name,
            string_literal(&m.usecase),
            m.step,
            m.id_ty
        ));
    }
}

/// The error type of each use case: the union of the ways it fails.
fn print_errors(domain: &DomainModel, out: &mut String) {
    for e in &domain.errors {
        let mut cases = vec!["NotEnabled", "NotFound"];
        if e.rejects {
            cases.push("Rejected");
        }
        if e.invalid_argument {
            cases.push("InvalidArgument");
        }
        cases.push("StoreFailed");
        out.push_str(&doc1(&format!(
            "What {} can fail with: NotEnabled from a dispatcher, NotFound from the service's load{}{}, StoreFailed from the service's store.",
            e.usecase,
            if e.rejects {
                ", Rejected by a condition"
            } else {
                ""
            },
            if e.invalid_argument {
                ", InvalidArgument for rows the model never reaches"
            } else {
                ""
            }
        )));
        out.push_str(&format!(
            "export type {} = {};\n\n",
            e.name,
            cases.join(" | ")
        ));
    }
}

/// The result type of `f`.
fn print_result(f: &FnDecl, out: &mut String) {
    use super::ir::OutKind;
    out.push_str(&doc1(&format!("What {} returns.", fn_name(&f.name))));
    out.push_str(&format!("export type {} = Readonly<{{\n", f.result));
    for o in &f.outputs {
        match &o.kind {
            OutKind::Row { ty, .. } => {
                out.push_str(&format!("  {}: {ty};\n", property(&o.name)));
            }
            OutKind::Deleted { id: Some(key), .. } => {
                out.push_str(&format!("  {}: {};\n", property(&o.name), key.ty));
            }
            OutKind::Deleted { id: None, .. } => {}
        }
    }
    for o in &f.outputs {
        out.push_str(&format!(
            "  {}: ExpectedSource;\n",
            property(&o.expected_name())
        ));
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        let row = f.row(list.elem);
        out.push_str(&format!(
            "  /** The {} rows the call changes, in the order it was given them. */\n  {}: readonly ChangedRow<{}>[];\n",
            row.entity,
            property(&list.field),
            row.ty
        ));
    }
    for m in &f.marks_out {
        out.push_str(&format!("  {}: {};\n", property(&m.name), m.ty));
    }
    for event in &f.raises {
        out.push_str(&format!(
            "  {}: {};\n",
            property(&super::snake(&event.ty)),
            event.ty
        ));
    }
    for (m, field) in f.marks_ended() {
        out.push_str(&format!(
            "  /** The run mark the step took and ends: delete it in the same transaction. */\n  {}: {};\n",
            property(&field),
            m.ty
        ));
    }
    out.push_str("}>;\n\n");
}

/// The arguments of the transition function `f`, `(name, type)`: its rows, run marks, event
/// and inputs.
pub(super) fn fn_params(f: &FnDecl) -> Vec<(String, String)> {
    f.rows
        .iter()
        .map(|r| (local(&r.name), r.ty.clone()))
        .chain(f.marks_in.iter().map(|m| (local(&m.name), m.ty.clone())))
        .chain(f.event_in.iter().map(|e| (local(&e.name), e.ty.clone())))
        .chain(f.inputs.iter().map(|i| (local(&i.name), input_type(i))))
        .collect()
}

/// The arguments of the dispatcher `d`, `(name, type)`: its rows, run marks and event, inputs
/// and choices.
pub(super) fn dispatcher_params(d: &super::ir::DispatchDecl) -> Vec<(String, String)> {
    d.rows
        .iter()
        .chain(&d.marks)
        .map(|(n, ty)| (local(n), ty.clone()))
        .chain(d.inputs.iter().map(|i| (local(&i.name), input_type(i))))
        .chain(d.choices.iter().map(|(n, ty)| (local(n), ty.clone())))
        .collect()
}

/// The number `l`, by the name the result and the locals after it read, and its refusal where it
/// does not fit: a safe integer for an `Int`, and else a decimal text.
fn print_local(
    l: &Local,
    // The place of a row's column.
    place: &dyn Fn(usize, &Field) -> String,
    // An input's name, and whether it is wrapped.
    input: &dyn Fn(usize) -> (String, bool),
    out: &mut String,
) {
    // A literal past the safe integers is no number of TypeScript's.
    let safe = |o: &Operand| !matches!(o, Operand::Number { n, .. } if !(-LARGEST_INT..=LARGEST_INT).contains(n));
    let whole = l.is_whole() && safe(&l.left) && safe(&l.right);
    let mut nulls = Vec::new();
    let mut side = |o: &Operand| {
        let (at, wrapped) = match o {
            Operand::Field { row, field } => (place(*row, field), field.wrapped),
            Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => input(*i),
            Operand::Local { name, .. } => (local(name), false),
            Operand::Sum { .. } => unreachable!("a local reads a sum by its parts"),
            Operand::Number { n, .. } if whole => return n.to_string(),
            Operand::Number { n, .. } => return format!("\"{n}\""),
        };
        if o.nullable() {
            nulls.push(format!("{at} === null"));
        }
        let read = value(&at, false, wrapped);
        match o.scalar() {
            Some(Scalar::Int) if !whole => format!("globalThis.String({read})"),
            _ => read,
        }
    };
    let (left, op, right) = (side(&l.left), l.op.as_str(), side(&l.right));
    let digits = |n: Option<u32>| n.map_or("null".to_string(), |n| n.to_string());
    let calculated = format!(
        "$calculate({left}, \"{op}\", {right}, {}, {})",
        digits(l.precision),
        digits(l.scale)
    );
    let value = match l.ty {
        _ if whole => format!("$whole({left} {op} {right})"),
        Scalar::Int => format!("$whole(globalThis.Number({calculated}))"),
        _ => calculated,
    };
    let value = match nulls.is_empty() {
        true => value,
        false => format!("{} ? null : {value}", nulls.join(" || ")),
    };
    let name = local(&l.name);
    out.push_str(&format!(
        "  const {name} = {value};\n  if ({name} === undefined) {{\n{}  }}\n",
        invalid_argument("    ", &l.message)
    ));
}

/// The date `d`, and its refusal where it leaves the years a date holds.
fn print_date(
    d: &DateLocal,
    place: &dyn Fn(usize, &Field) -> String,
    input: &dyn Fn(usize) -> (String, bool),
    test: &dyn Fn(&Expr) -> String,
    out: &mut String,
) {
    let value_of = |line: &DateLine| {
        let Some(base) = &line.base else {
            return "null".to_string();
        };
        let (at, wrapped) = match base {
            Operand::Field { row, field } => (place(*row, field), field.wrapped),
            Operand::Input { input: i, .. } => input(*i),
            Operand::Local { name, .. } => (local(name), false),
            _ => unreachable!("a date starts from a date"),
        };
        let read = value(&at, false, wrapped);
        let moved = match line.minutes {
            0 => read,
            minutes => format!("$moved({}, {read}, {minutes})", d.ty.name()),
        };
        match base.nullable() && moved != at {
            true => format!("{at} === null ? null : {moved}"),
            false => moved,
        }
    };
    let mut text = String::new();
    for line in &d.lines {
        let v = value_of(line);
        match &line.when {
            Some(when) if v.contains(" ? ") => {
                text.push_str(&format!("({}) ? ({v}) : ", test(when)));
            }
            Some(when) => text.push_str(&format!("({}) ? {v} : ", test(when))),
            None => text.push_str(&v),
        }
    }
    let name = local(&d.name);
    out.push_str(&format!("  const {name} = {text};\n"));
    if d.moves() {
        out.push_str(&format!(
            "  if ({name} === undefined) {{\n{}  }}\n",
            invalid_argument("    ", &d.message)
        ));
    }
}

/// The function `f`: its checks, conditions, and the result it builds.
fn print_function(cx: &Cx<'_>, f: &FnDecl, out: &mut String) {
    use super::ir::{Adapt, ArgCheck, Assigned, OutKind};
    let domain = cx.domain;
    let mut lines = f.doc.clone();
    for c in f.all_conditions() {
        lines.push(format!(
            "Requires the condition {} ({}){}; Rejected when it does not hold.",
            c.id,
            one_line(&c.label),
            c.site
                .as_ref()
                .map(|s| format!(" at {s}"))
                .unwrap_or_default()
        ));
    }
    out.push_str(&doc(&lines, ""));
    let params = fn_params(f);
    // The body comes first, so that the parameter binds only the arguments it reads.
    let body_at = out.len();
    let row = |r: usize| local(&f.row(r).name);
    let read = |r: usize, field: &Field| format!("{}.{}", row(r), dprop(field));
    let compared = |r: usize, field: &Field| value(&read(r, field), field.nullable, field.wrapped);
    let input = |i: usize| local(&f.inputs[i].name);
    let compared_input = |i: usize| (input(i), f.inputs[i].wrapped);
    for check in &f.checks {
        match check {
            ArgCheck::Link {
                child,
                child_field,
                parent,
                parent_field,
                message,
            } => {
                out.push_str(&format!(
                    "  if ({}) {{\n{}  }}\n",
                    equal_keys(
                        cx.domain,
                        child_field,
                        |null| value(&read(*child, child_field), null, child_field.wrapped),
                        parent_field,
                        &compared(*parent, parent_field),
                        false,
                    ),
                    invalid_argument("    ", message)
                ));
            }
            ArgCheck::EventRow {
                row: r,
                key,
                event_field,
                message,
            } => {
                let ev = f
                    .event_in
                    .as_ref()
                    .expect("an event row check has an event");
                out.push_str(&format!(
                    "  if ({}) {{\n{}  }}\n",
                    key_differs(
                        cx.domain,
                        key,
                        |f| read(*r, f),
                        &format!("{}.{}", local(&ev.name), property(event_field))
                    ),
                    invalid_argument("    ", message)
                ));
            }
            ArgCheck::MarkRow {
                row: r,
                key,
                mark,
                message,
            } => {
                out.push_str(&format!(
                    "  if ({}) {{\n{}  }}\n",
                    key_differs(
                        cx.domain,
                        key,
                        |f| read(*r, f),
                        &format!("{}.id", local(&f.marks_in[*mark].name))
                    ),
                    invalid_argument("    ", message)
                ));
            }
            ArgCheck::MustBeNull {
                row: r,
                field,
                message,
            } => {
                out.push_str(&format!(
                    "  if ({} !== null) {{\n{}  }}\n",
                    read(*r, field),
                    invalid_argument("    ", message)
                ));
            }
        }
    }
    for d in &f.distinct {
        let (a, b) = d.rows;
        let same = (d.key.parts.iter())
            .map(|f| equal(cx.domain, &f.ty, &read(a, f), &read(b, f), true))
            .collect::<Vec<_>>();
        out.push_str(&format!(
            "  // One row cannot be both.\n  if ({}) {{\n{}  }}\n",
            same.join(" && "),
            fail(
                "    ",
                &format!(
                    "{{ kind: \"NotEnabled\", usecase: {} }}",
                    string_literal(&f.usecase)
                )
            )
        ));
    }
    let total = |t: &EachTotal, elem: usize, rows: &str| {
        format!(
            "const {} = {rows}.reduce(($sum, {}) => $sum + {}, 0);\n",
            local(&t.name),
            row(elem),
            compared(elem, &t.amount)
        )
    };
    if let Some(each) = &f.each {
        out.push_str(&format!(
            "  // The rows the call changes.\n  const $matching = {}.filter(({}) => {});\n",
            input(each.rows.input),
            row(each.rows.elem),
            expr(cx.domain, &each.matches, &row, &compared_input)
        ));
        for t in &each.totals {
            out.push_str(&format!("  {}", total(t, each.rows.elem, "$matching")));
        }
    }
    for step in f.steps() {
        match step {
            Step::Condition(c) => out.push_str(&format!(
                "  if (!({})) {{\n{}  }}\n",
                expr(cx.domain, &c.expr, &row, &compared_input),
                fail("    ", &rejected(&c.id, &c.label, c.site.as_deref()))
            )),
            Step::Local(l) => print_local(l, &read, &compared_input, out),
            Step::Date(d) => {
                let test = |e: &Expr| expr(cx.domain, e, &row, &compared_input);
                print_date(d, &read, &compared_input, &test, out);
            }
        }
    }
    // What the verified model keeps of a written column, checked before the result is
    // built from it: a nullable source it keeps present, a second lifecycle column in a
    // state some arm moves it from.
    for o in &f.outputs {
        let OutKind::Row { fields, .. } = &o.kind else {
            continue;
        };
        for (_, assigned) in fields {
            match assigned {
                Assigned::From {
                    row: r,
                    field,
                    adapt: Adapt::Unwrap(message),
                } => out.push_str(&format!(
                    "  if ({} === null) {{\n{}  }}\n",
                    read(*r, field),
                    invalid_argument("    ", message)
                )),
                Assigned::Switch {
                    row: r,
                    field,
                    arms,
                    enum_ty,
                } if arms.len()
                    < domain
                        .enums
                        .iter()
                        .find(|e| e.name == *enum_ty)
                        .map_or(0, |e| e.values.len()) =>
                {
                    let value = read(*r, field);
                    let from: Vec<String> = arms
                        .iter()
                        .map(|(from, _)| format!("{value} === {}", string_literal(&from.wire)))
                        .collect();
                    out.push_str(&format!(
                        "  if (!({})) {{\n{}  }}\n",
                        from.join(" || "),
                        invalid_argument(
                            "    ",
                            &format!(
                                "rdra-ish: {} is in no state {} moves it from",
                                field.wire, f.usecase
                            )
                        )
                    ));
                }
                _ => {}
            }
        }
    }
    let written = |target: &Field, assigned: &Assigned| match assigned {
        Assigned::From {
            row: r,
            field,
            adapt,
        } => match adapt {
            Adapt::Same | Adapt::Wrap | Adapt::Unwrap(_) => rewrap(
                read(*r, field),
                field.nullable && !matches!(adapt, Adapt::Unwrap(_)),
                field.wrapped,
                target.wrapped,
            ),
            Adapt::AbsentNull => "null".to_string(),
        },
        Assigned::Lit { lit, .. } => rewrap(
            lit_ts(domain, lit, &target.ty),
            false,
            false,
            target.wrapped,
        ),
        Assigned::Input { input: i, .. } => rewrap(
            input(*i),
            f.inputs[*i].nullable,
            f.inputs[*i].wrapped,
            target.wrapped,
        ),
        Assigned::ParentId { row: r, field, .. } => rewrap(
            read(*r, field),
            field.nullable,
            field.wrapped,
            target.wrapped,
        ),
        Assigned::Sum { row: r, field, k } => rewrap(
            format!("{}{}", compared(*r, field), SetValue::offset_text(*k)),
            false,
            false,
            target.wrapped,
        ),
        Assigned::SumOf {
            base,
            amount,
            minus,
        } => {
            let by = |amount: &Amount| match amount {
                Amount::Field { row, field } => compared(*row, field),
                Amount::Input(i) => value(&input(*i), false, f.inputs[*i].wrapped),
                Amount::Number(n) => n.to_string(),
                Amount::Local(name) => local(name),
            };
            let v = super::ir::sum_text(&by(base), &by(amount), *minus, super::Lang::TypeScript);
            rewrap(v, false, false, target.wrapped)
        }
        Assigned::Switch {
            row: r,
            field,
            arms,
            ..
        } => {
            // The check above leaves only the arms' sources: the last
            // arm needs no test.
            let value = read(*r, field);
            let mut arms = arms.iter().rev();
            let (_, last) = arms.next().expect("a switch has an arm");
            let mut v = string_literal(&last.wire);
            for (from, to) in arms {
                v = format!(
                    "{value} === {} ? {} : {v}",
                    string_literal(&from.wire),
                    string_literal(&to.wire)
                );
            }
            format!("({v})")
        }
        Assigned::EventId { field, .. } => format!(
            "{}.{}",
            local(&f.event_in.as_ref().expect("an event id has an event").name),
            property(field)
        ),
        Assigned::MarkId { mark, .. } => {
            format!("{}.id", local(&f.marks_in[*mark].name))
        }
        Assigned::Null => "null".to_string(),
        Assigned::Derived { expr: e, fails, .. } => {
            let test = |e| expr(cx.domain, e, &row, &compared_input);
            match fails {
                                // Each value has its own wrapper, since only a name narrows.
                                Some(fails) if target.wrapped => format!(
                                    "{} ? {SENSITIVE}.of<boolean>(true) : {} ? {SENSITIVE}.of<boolean>(false) : null",
                                    test(e),
                                    test(fails)
                                ),
                                Some(fails) => format!("$truth({}, {})", test(e), test(fails)),
                                None => rewrap(test(e), false, false, target.wrapped),
                            }
        }
        Assigned::Local { name, nullable, .. } => {
            let name = local(name);
            let v = match domain.scalar(&target.ty) {
                Some(ty @ (Scalar::Money | Scalar::Decimal)) => {
                    format!("$written({}, {name})", ty.name())
                }
                _ => name.clone(),
            };
            match (*nullable, v == name && !target.wrapped) {
                (_, true) => v,
                (false, _) => rewrap(v, false, false, target.wrapped),
                (true, _) => format!(
                    "{name} === null ? null : {}",
                    rewrap(v, false, false, target.wrapped)
                ),
            }
        }
    };
    if let Some(each) = &f.each {
        let changed = |list: &ChangedRows, rows: &str| {
            let (name, entity) = (row(list.elem), &f.row(list.elem).entity);
            let fields: String = (list.writes.iter())
                .map(|(target, a)| format!(", {}: {}", dprop(target), written(target, a)))
                .collect();
            let expected = match domain.sums.iter().find(|s| s.entity == *entity) {
                Some(sum) => format!(
                    "{{ kind: \"in\", column: {}, value: {} }}",
                    string_literal(&sum.tag.wire),
                    compared(list.elem, &sum.tag)
                ),
                None => "{ kind: \"present\" }".to_string(),
            };
            format!("{rows}.push({{ row: {{ ...{name}{fields} }}, expected: {expected} }});\n")
        };
        for n in &each.named {
            let rows = changed_list(&n.rows);
            out.push_str(&format!(
                "  const {rows}: ChangedRow<{}>[] = [];\n  for (const {} of {}) {{\n    const $naming = $matching.filter(({}) => {});\n    if ($naming.length === 0) {{\n      continue;\n    }}\n",
                f.row(n.rows.elem).ty,
                row(n.rows.elem),
                input(n.rows.input),
                row(each.rows.elem),
                expr(cx.domain, &n.key, &row, &compared_input)
            ));
            for t in &n.totals {
                out.push_str(&format!("    {}", total(t, each.rows.elem, "$naming")));
            }
            for c in &n.conditions {
                out.push_str(&format!(
                    "    if (!({})) {{\n{}    }}\n",
                    expr(cx.domain, &c.expr, &row, &compared_input),
                    fail("      ", &rejected(&c.id, &c.label, c.site.as_deref()))
                ));
            }
            out.push_str(&format!("    {}  }}\n", changed(&n.rows, &rows)));
        }
        let rows = changed_list(&each.rows);
        out.push_str(&format!(
            "  const {rows}: ChangedRow<{}>[] = [];\n  for (const {} of $matching) {{\n    {}  }}\n",
            f.row(each.rows.elem).ty,
            row(each.rows.elem),
            changed(&each.rows, &rows)
        ));
    }
    out.push_str("  return {\n    ok: true,\n    value: {\n");
    for o in &f.outputs {
        match &o.kind {
            OutKind::Row {
                ty,
                tag,
                fields,
                always_null,
            } => {
                out.push_str(&format!("      {}: {{\n", property(&o.name)));
                if let Some((_, value)) = tag {
                    out.push_str(&format!(
                        "        kind: {},\n",
                        string_literal(&value.ident)
                    ));
                    if cx.seal {
                        out.push_str(&format!("        {SEAL},\n"));
                    }
                }
                for (target, assigned) in fields {
                    let v = written(target, assigned);
                    out.push_str(&format!("        {}: {v},\n", dprop(target)));
                }
                for wire in always_null {
                    out.push_str(&format!("        {}: null,\n", cx.prop_of(ty, wire)));
                }
                out.push_str("      },\n");
            }
            OutKind::Deleted {
                row: r,
                id: Some(key),
            } => {
                out.push_str(&format!(
                    "      {}: {},\n",
                    property(&o.name),
                    key_of(key, |f| read(*r, f))
                ));
            }
            OutKind::Deleted { id: None, .. } => {}
        }
    }
    for o in &f.outputs {
        let expected = match f.expected(o) {
            super::ir::Expected::Absent => "{ kind: \"absent\" }".to_string(),
            super::ir::Expected::Present => "{ kind: \"present\" }".to_string(),
            super::ir::Expected::In { column, value } => format!(
                "{{ kind: \"in\", column: {}, value: {} }}",
                string_literal(&column),
                string_literal(&value)
            ),
        };
        out.push_str(&format!(
            "      {}: {expected},\n",
            property(&o.expected_name())
        ));
    }
    for list in f.each.iter().flat_map(|e| e.lists()) {
        out.push_str(&format!(
            "      {}: {},\n",
            property(&list.field),
            changed_list(list)
        ));
    }
    let part = |s: &super::ir::MarkSource| match s {
        super::ir::MarkSource::Row { row: r, field } => read(*r, field),
        super::ir::MarkSource::Input(i) => input(*i),
        super::ir::MarkSource::Mark(k) => format!("{}.id", local(&f.marks_in[*k].name)),
        super::ir::MarkSource::Lit { lit, ty } => lit_ts(domain, lit, ty),
        super::ir::MarkSource::Key { .. } => unreachable!("a column of a key is no key"),
    };
    let source = |s: &super::ir::MarkSource| match s {
        super::ir::MarkSource::Key { parts, .. } => {
            let parts: Vec<String> = parts
                .iter()
                .map(|(f, s)| format!("{}: {}", property(&f.wire), part(s)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
        one => part(one),
    };
    for m in &f.marks_out {
        out.push_str(&format!(
            "      {}: {{ usecase: {}, step: {}, id: {} }},\n",
            property(&m.name),
            string_literal(&f.usecase),
            m.step,
            source(&m.source)
        ));
    }
    for event in &f.raises {
        let mut parts = vec![format!("kind: \"{}\"", event.ty)];
        for (field, s) in &event.ids {
            parts.push(format!("{}: {}", property(&field.name), source(s)));
        }
        out.push_str(&format!(
            "      {}: {{ {} }},\n",
            property(&super::snake(&event.ty)),
            parts.join(", ")
        ));
    }
    for (m, field) in f.marks_ended() {
        out.push_str(&format!(
            "      {}: {},\n",
            property(&field),
            local(&m.name)
        ));
    }
    out.push_str("    },\n  };\n}\n\n");
    let body = out.split_off(body_at);
    out.push_str(&format!(
        "export function {}({}): Result<{}, {}> {{\n",
        fn_name(&f.name),
        args_param(&params, |name| mentions(&body, name)),
        f.result,
        domain.error_name(&f.usecase)
    ));
    out.push_str(&body);
}

/// The variable that holds the changed rows of `list`.
fn changed_list(list: &ChangedRows) -> String {
    format!("$out_{}", list.field)
}

/// Whether `code` reads the identifier `name`: an occurrence not inside a longer identifier
/// and not a property name after a `.`.
fn mentions(code: &str, name: &str) -> bool {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    code.match_indices(name).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let after = code[at + name.len()..].chars().next();
        !before.is_some_and(|c| ident(c) || c == '.') && !after.is_some_and(ident)
    })
}

fn lit_ts(domain: &DomainModel, lit: &super::ir::Lit, ty: &FieldType) -> String {
    match (lit, ty) {
        (super::ir::Lit::Enum { value, .. }, _) => string_literal(&value.wire),
        (super::ir::Lit::Bool(b), _) => b.to_string(),
        (super::ir::Lit::Int(n), FieldType::Scalar(s @ (Scalar::Money | Scalar::Decimal))) => {
            format!("$written({}, \"{n}\")", s.name())
        }
        (super::ir::Lit::Int(n), FieldType::Id(id)) if domain.is_decimal(ty) => {
            format!("$written({id}, \"{n}\")")
        }
        (super::ir::Lit::Int(n), FieldType::Id(id)) => format!("$written({id}, {n})"),
        (super::ir::Lit::Int(n), _) => n.to_string(),
    }
}

/// `e` as a TypeScript expression. `row` gives a row's name; `input` an input's, and whether it
/// is wrapped.
fn expr(
    domain: &DomainModel,
    e: &super::ir::Expr,
    row: &dyn Fn(usize) -> String,
    input: &dyn Fn(usize) -> (String, bool),
) -> String {
    use super::ir::{CmpOp, Expr, Operand, TimeOperand};
    let place = |r: usize, field: &Field| format!("{}.{}", row(r), dprop(field));
    let read = |r: usize, field: &Field| value(&place(r, field), field.nullable, field.wrapped);
    let given = |i: usize, nullable: bool| {
        let (name, wrapped) = input(i);
        value(&name, nullable, wrapped)
    };
    // What a side of a sum holds.
    let held = |amount: &Amount| match amount {
        Amount::Field { row, field } => read(*row, field),
        Amount::Input(i) => given(*i, false),
        Amount::Number(n) => n.to_string(),
        Amount::Local(name) => local(name),
    };
    // The one value a condition holds to a limit: what to test for null, and its value.
    let one = |o: &Operand| match o {
        Operand::Field { row: r, field } => {
            let at = place(*r, field);
            let x = value(&at, false, field.wrapped);
            (at, x)
        }
        Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => {
            (input(*i).0, given(*i, false))
        }
        Operand::Local { name, .. } => (local(name), local(name)),
        Operand::Sum {
            base,
            amount,
            minus,
        } => {
            let sum =
                super::ir::sum_text(&held(base), &held(amount), *minus, super::Lang::TypeScript);
            (sum.clone(), sum)
        }
        Operand::Number { .. } => unreachable!("a limit is on a column's value"),
    };
    let cmp = |op: &CmpOp| match op {
        CmpOp::Eq => "===",
        CmpOp::Ne => "!==",
        other => other.symbol(),
    };
    match e {
        Expr::True => "true".to_string(),
        Expr::False => "false".to_string(),
        Expr::Not(inner) => format!("!({})", expr(domain, inner, row, input)),
        Expr::And(items) if items.is_empty() => "true".to_string(),
        Expr::Or(items) if items.is_empty() => "false".to_string(),
        Expr::And(items) => items
            .iter()
            .map(|i| format!("({})", expr(domain, i, row, input)))
            .collect::<Vec<_>>()
            .join(" && "),
        Expr::Or(items) => items
            .iter()
            .map(|i| format!("({})", expr(domain, i, row, input)))
            .collect::<Vec<_>>()
            .join(" || "),
        Expr::IsNull { row: r, field } => format!("{} === null", place(*r, field)),
        Expr::EnumEq {
            row: r,
            field,
            value,
        } => format!("{} === {}", read(*r, field), string_literal(&value.wire)),
        Expr::BoolEq {
            row: r,
            field,
            value,
        } => format!("{} === {value}", read(*r, field)),
        Expr::IntCmp {
            row: r,
            field,
            op,
            value,
        } => match op {
            CmpOp::Eq | CmpOp::Ne => format!("{} {} {value}", read(*r, field), cmp(op)),
            // JavaScript orders null as 0.
            _ if field.nullable => {
                let x = read(*r, field);
                format!("{} !== null && {x} {} {value}", place(*r, field), cmp(op))
            }
            _ => format!("{} {} {value}", read(*r, field), cmp(op)),
        },
        Expr::Ceiling {
            row: r,
            field,
            k,
            ceiling,
        } => ceiling.holds(&read(*r, field), *k, super::Lang::TypeScript),
        Expr::Amount {
            base,
            base_signed,
            amount,
            signed,
            ceiling,
        } => super::ir::amount_fits(
            (&held(amount), *signed),
            (&held(base), *base_signed),
            ceiling,
            super::Lang::TypeScript,
        ),
        Expr::ValueCeiling { value: of, ceiling } => {
            // Only the test for null narrows the value, so no `?.` reads it after one.
            let (at, x) = one(of);
            let top = ceiling.name(super::Lang::TypeScript);
            let within = match of.scalar() {
                Some(Scalar::Int) => format!("0 <= {x} && {x} <= {top}"),
                _ => format!(
                    "$compareDecimals({x}, \"0\") >= 0 && $compareDecimals({x}, `${{{top}}}`) <= 0"
                ),
            };
            if of.nullable() {
                format!("{at} === null || ({within})")
            } else {
                within
            }
        }
        Expr::TimeCmp { left, op, now } => {
            let now = given(*now, false);
            let (at, time, nullable) = match left {
                TimeOperand::Field { row: r, field } => {
                    (place(*r, field), read(*r, field), field.nullable)
                }
                TimeOperand::Input {
                    input: i, nullable, ..
                } => (input(*i).0, given(*i, *nullable), *nullable),
                TimeOperand::Local { name, nullable, .. } => (local(name), local(name), *nullable),
            };
            let holds = if left.is_date_time() {
                format!("$compareDateTimes({time}, {now}) {} 0", cmp(op))
            } else {
                format!("{time} {} {now}", cmp(op))
            };
            match (nullable, op) {
                (false, _) => holds,
                (true, CmpOp::Ne) => format!("{at} === null || {holds}"),
                (true, _) => format!("{at} !== null && {holds}"),
            }
        }
        Expr::Compare { left, op, right } => {
            // The name to test for null, and the value once it is not.
            let at = |o: &Operand| match o {
                Operand::Field { row: r, field } => {
                    let at = place(*r, field);
                    let read = value(&at, false, field.wrapped);
                    (at, read)
                }
                Operand::Input { input: i, .. } | Operand::Choice { input: i, .. } => {
                    (input(*i).0, given(*i, false))
                }
                Operand::Number { n, ty } => {
                    let text = match ty {
                        Scalar::Int => n.to_string(),
                        _ => format!("\"{n}\""),
                    };
                    (text.clone(), text)
                }
                Operand::Local { name, .. } => (local(name), local(name)),
                Operand::Sum {
                    base,
                    amount,
                    minus,
                } => {
                    let lang = super::Lang::TypeScript;
                    let sum = super::ir::sum_text(&held(base), &held(amount), *minus, lang);
                    (sum.clone(), sum)
                }
            };
            let ((l, l_value), (r, r_value)) = (at(left), at(right));
            let holds = match left.compared(domain) {
                Some(Scalar::DateTime) => {
                    format!("$compareDateTimes({l_value}, {r_value}) {} 0", cmp(op))
                }
                Some(Scalar::Money | Scalar::Decimal) => {
                    format!("$compareDecimals({l_value}, {r_value}) {} 0", cmp(op))
                }
                _ => format!("{l_value} {} {r_value}", cmp(op)),
            };
            let nulls = [(left, l), (right, r)];
            let mut parts: Vec<String> = (nulls.iter().filter(|(o, _)| o.nullable()))
                .map(|(_, at)| match op {
                    CmpOp::Ne => format!("{at} === null"),
                    _ => format!("{at} !== null"),
                })
                .collect();
            parts.push(holds);
            parts.join(if *op == CmpOp::Ne { " || " } else { " && " })
        }
        Expr::Takes {
            value: of,
            ty,
            column,
            ..
        } => {
            let (at, x) = one(of);
            let bounds = match &column.limit {
                Limit::Text {
                    format: Some(format),
                    ..
                } => [
                    Some(format!("{}({x})", text_format::ts(*format).name)),
                    None,
                ],
                Limit::Text { min, max, .. } => {
                    // The characters, as the DTO and the database count them.
                    let count = format!("[...{x}].length");
                    let low = (*min > 0).then(|| format!("{min} <= {count}"));
                    [low, max.map(|n| format!("{count} <= {n}"))]
                }
                Limit::Range(_) if *ty == Scalar::Int => {
                    let (min, max) = column.limit.ints();
                    let low = (min > -LARGEST_INT).then(|| format!("{min} <= {x}"));
                    [
                        low,
                        (max < LARGEST_INT || min == -LARGEST_INT).then(|| format!("{x} <= {max}")),
                    ]
                }
                Limit::Range(range) => {
                    let side = |n: &Option<_>, op: &str| {
                        n.as_ref()
                            .map(|n| format!("$compareDecimals({x}, \"{n}\") {op} 0"))
                    };
                    [side(&range.min, ">="), side(&range.max, "<=")]
                }
            };
            let within: Vec<String> = bounds.into_iter().flatten().collect();
            match (of.nullable(), within.as_slice()) {
                (false, _) => within.join(" && "),
                (true, [one]) => format!("{at} === null || {one}"),
                (true, _) => format!("{at} === null || ({})", within.join(" && ")),
            }
        }
        Expr::SumTaken { base, add, column } => {
            super::ir::sum_taken(&held(base), add, &held, column, super::Lang::TypeScript)
        }
        Expr::InputIsNull { input: i } => format!("{} === null", input(*i).0),
        Expr::LocalIsNull { name } => format!("{} === null", local(name)),
        Expr::InputEnumEq {
            input: i,
            nullable,
            value,
            ..
        } => format!(
            "{} === {}",
            given(*i, *nullable),
            string_literal(&value.wire)
        ),
        Expr::InputBoolEq {
            input: i,
            nullable,
            value,
        } => format!("{} === {value}", given(*i, *nullable)),
        Expr::KeyEq {
            child,
            child_field,
            parent,
            parent_field,
        } => equal_keys(
            domain,
            child_field,
            |null| value(&place(*child, child_field), null, child_field.wrapped),
            parent_field,
            &read(*parent, parent_field),
            true,
        ),
        Expr::Exists {
            input: i,
            elem,
            body,
        } => format!(
            "{}.some(({}) => {})",
            input(*i).0,
            row(*elem),
            expr(domain, body, row, input)
        ),
        Expr::Forall {
            input: i,
            elem,
            body,
        } => format!(
            "{}.every(({}) => {})",
            input(*i).0,
            row(*elem),
            expr(domain, body, row, input)
        ),
        Expr::Count {
            input: i,
            elem,
            body,
            op,
            n,
        } => format!(
            "{}.filter(({}) => {}).length {} {n}",
            input(*i).0,
            row(*elem),
            expr(domain, body, row, input),
            cmp(op)
        ),
        Expr::Total(t) => {
            let (decimal, count) = (t.is_decimal(), t.is_count());
            let is_text = |ty: Option<Scalar>| matches!(ty, Some(Scalar::Money | Scalar::Decimal));
            let tally = |t: &super::ir::Tally| {
                let elem = row(t.elem);
                let mut rows = input(t.input).0;
                if t.of != Expr::True {
                    rows.push_str(&format!(
                        ".filter(({elem}) => {})",
                        expr(domain, &t.of, row, input)
                    ));
                }
                if count && !decimal {
                    return format!("{rows}.length");
                }
                match &t.amount {
                    None if decimal => format!("$sumDecimals({rows}.map(() => \"1\"))"),
                    None => format!("globalThis.BigInt({rows}.length)"),
                    Some(f) if decimal => {
                        let n = read(t.elem, f);
                        let text = match &f.ty {
                            FieldType::Scalar(ty) if is_text(Some(*ty)) => n,
                            _ => format!("`${{{n}}}`"),
                        };
                        format!("$sumDecimals({rows}.map(({elem}) => {text}))")
                    }
                    Some(f) => format!(
                        "{rows}.reduce(($sum, {elem}) => $sum + globalThis.BigInt({}), globalThis.BigInt(0))",
                        read(t.elem, f)
                    ),
                }
            };
            let right = match &t.right {
                super::ir::Against::Rows(other) => tally(other),
                super::ir::Against::Value(v) => {
                    let (number, text) = match v {
                        Operand::Number { n, .. } => (n.to_string(), format!("\"{n}\"")),
                        v => {
                            let n = one(v).1;
                            let text = match is_text(v.scalar()) {
                                true => n.clone(),
                                false => format!("`${{{n}}}`"),
                            };
                            (n, text)
                        }
                    };
                    match (decimal, count) {
                        (true, _) => text,
                        (false, true) => number,
                        (false, false) => format!("globalThis.BigInt({number})"),
                    }
                }
            };
            let left = tally(&t.left);
            match decimal {
                true => format!("$compareDecimals({left}, {right}) {} 0", cmp(&t.op)),
                false => format!("{left} {} {right}", cmp(&t.op)),
            }
        }
    }
}

// ── Rule checks ──────────────────────────────────────────────────────────────

fn print_validators(cx: &Cx<'_>, out: &mut String) {
    let domain = cx.domain;
    if domain.validators.is_empty() {
        return;
    }
    out.push_str("// ── Rule checks ──\n\n");
    for v in &domain.validators {
        out.push_str(&doc1(&format!(
            "The rules a {} row breaks, by the names `check` reports: empty when it keeps them all.",
            v.ty
        )));
        let name = format!("{}RuleViolations", super::camel(&v.ty));
        if v.rules.is_empty() {
            out.push_str(&format!(
                "export function {name}(_row: {}): readonly string[] {{\n  return [];\n}}\n\n",
                v.ty
            ));
            continue;
        }
        out.push_str(&format!(
            "export function {name}(row: {}): readonly string[] {{\n  const out: string[] = [];\n",
            v.ty
        ));
        let row = |_: usize| "row".to_string();
        for rule in &v.rules {
            out.push_str(&format!(
                "  if ({}) {{\n    out.push({}); // {}\n  }}\n",
                expr(domain, &rule.expr.fails(), &row, &|_| (
                    String::new(),
                    false
                )),
                string_literal(&rule.name),
                one_line(&rule.text)
            ));
        }
        out.push_str("  return out;\n}\n\n");
    }
    for sum in &domain.sums {
        out.push_str(&doc1(&format!(
            "The rules a {} row breaks, by its state: empty when it keeps them all.",
            sum.name
        )));
        out.push_str(&format!(
            "export function {}RuleViolations(row: {}): readonly string[] {{\n  const kind = row.kind;\n  switch (kind) {{\n",
            super::camel(&sum.name),
            sum.name,
        ));
        for variant in &sum.variants {
            out.push_str(&format!(
                "    case {}:\n      return {}RuleViolations(row);\n",
                string_literal(&variant.value.ident),
                super::camel(&variant.name)
            ));
        }
        out.push_str("    default:\n      return assertNever(kind);\n  }\n}\n\n");
    }
}

// ── Dispatch ─────────────────────────────────────────────────────────────────

fn print_dispatchers(cx: &Cx<'_>, out: &mut String) {
    let domain = cx.domain;
    if domain.dispatchers.is_empty() {
        return;
    }
    out.push_str("// ── Dispatch: run a use case from whatever states its rows are in ──\n\n");
    for d in &domain.dispatchers {
        out.push_str(&doc1(&format!(
            "What {} returns when the use case runs.",
            super::camel(&d.name)
        )));
        out.push_str(&format!(
            "export type {} = {};\n\n",
            d.outcome,
            d.cases
                .iter()
                .map(|c| c.result.clone())
                .collect::<Vec<_>>()
                .join(" | ")
        ));
        out.push_str(&doc1(&format!(
            "Runs {} from whatever states its rows are in: the transition function of those states, or NotEnabled.",
            d.usecase
        )));
        let params = dispatcher_params(d);
        out.push_str(&format!(
            "export function {}({}): Result<{}, {}> {{\n",
            super::camel(&d.name),
            args_param(&params, |_| true),
            d.outcome,
            domain.error_name(&d.usecase)
        ));
        for c in &d.cases {
            let tests: Vec<String> = c
                .states
                .iter()
                .zip(&d.rows)
                .filter_map(|(s, (n, _))| {
                    let (_, _, value) = s.as_ref()?;
                    Some(format!(
                        "{}.kind === {}",
                        local(n),
                        string_literal(&value.ident)
                    ))
                })
                .chain(c.choice.iter().map(|(i, v)| {
                    format!(
                        "{} === {}",
                        local(&d.choices[*i].0),
                        string_literal(&v.wire)
                    )
                }))
                .collect();
            let function = domain
                .fns
                .iter()
                .find(|f| f.name == c.function)
                .expect("a dispatcher runs printed functions");
            let values = d
                .rows
                .iter()
                .chain(&d.marks)
                .map(|(n, _)| local(n))
                .chain(c.inputs.iter().map(|i| local(&d.inputs[*i].name)));
            let args: Vec<(String, String)> = fn_params(function)
                .into_iter()
                .map(|(name, _)| name)
                .zip(values)
                .collect();
            let call = format!("{}({})", fn_name(&c.function), args_value(&args));
            if tests.is_empty() {
                out.push_str(&format!("  return {call};\n"));
            } else {
                out.push_str(&format!(
                    "  if ({}) {{\n    return {call};\n  }}\n",
                    tests.join(" && ")
                ));
            }
        }
        let mut given = String::new();
        if !d.unmet.is_empty() {
            out.push_str("  const conditions: Rejected[] = [];\n");
            given.push_str(", conditions");
        }
        for c in &d.unmet {
            let fails: Vec<String> = (c.states.iter())
                .map(|(r, v)| {
                    format!(
                        "{}.kind === {}",
                        local(&d.rows[*r].0),
                        string_literal(&v.ident)
                    )
                })
                .collect();
            out.push_str(&format!(
                "  if ({}) {{\n    conditions.push({});\n  }}\n",
                fails.join(" || "),
                rejected(&c.id, &c.label, c.site.as_deref())
            ));
        }
        out.push_str(&fail(
            "  ",
            &format!(
                "{{ kind: \"NotEnabled\", usecase: {}{given} }}",
                string_literal(&d.usecase)
            ),
        ));
        out.push_str("}\n\n");
    }
}
