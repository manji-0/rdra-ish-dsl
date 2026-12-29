//! Go: `<Dto>`, a struct whose `UnmarshalJSON` checks what it reads, so a value read by
//! `encoding/json`, its v2 or a framework over them has passed, and `<Api>Contract` per operation.
//! The file imports the standard library and the domain package alone. It reads with
//! `encoding/json/v2`, so it needs [`GO_VERSION`]; the domain code does not.

use rdra_ish_core::model::{DtoOrder, Number, TextFormat};

use super::super::api_ir::{
    ApiBoundaryModel, ApiDecl, DtoDecl, DtoField, Operand, PathParam, Test,
};
use super::super::go::{block, doc, import_group, scalar, struct_decl, Line, COMPARE_DECIMALS};
use super::super::ir::{FieldType, ListDecl, Scalar};
use super::super::{
    one_line, string_literal as quoted, text_format, type_ident, CodegenError, Lang, Names,
};
use super::{
    called, claim, not_spelled, out_of_range, refusal, refusals, routes, validators, DtoBinding,
};

/// The first Go release with `encoding/json/v2`.
pub const GO_VERSION: (u32, u32) = (1, 27);

pub(super) fn print(
    api: &ApiBoundaryModel,
    binding: &DtoBinding,
    header: &str,
) -> Result<String, CodegenError> {
    let mut names = Names::default();
    claim(
        &mut names,
        "the file's own types",
        ["DtoError".to_string(), "ApiContract".to_string()],
    )?;
    // The package has this name in the file whatever its own is: `data` or `errors` would meet a
    // local or an import of it.
    let domain = "domain";
    let mut dtos = String::new();
    for dto in &api.dtos {
        claim(
            &mut names,
            &format!("dto {}", dto.id),
            [dto.name.clone(), format!("{}Wire", dto.name)],
        )?;
        // A type has one member of a name, field or method.
        let mut members = Names::default();
        claim(
            &mut members,
            "a method of every DTO",
            ["Wire", "UnmarshalJSON"].map(String::from),
        )?;
        for f in &dto.fields {
            claim(
                &mut members,
                &format!("field {}.{}", dto.id, f.field.wire),
                [f.field.pascal.clone()],
            )?;
        }
        for list in &dto.lists {
            claim(
                &mut members,
                &format!("field {}.{}", dto.id, list.wire),
                [list.pascal.clone()],
            )?;
        }
        print_dto(dto, domain, &mut dtos);
    }
    let mut apis = String::new();
    let mut paths = String::new();
    if !api.apis.is_empty() {
        apis.push_str(CONTRACT);
    }
    for op in &api.apis {
        let mut taken = vec![format!("{}Contract", op.name)];
        if !op.path_params.is_empty() {
            taken.push(format!("{}PathParams", op.name));
            taken.push(format!("Read{}PathParams", op.name));
        }
        for (name, dtos) in alternatives(op) {
            if dtos.len() > 1 {
                taken.push(format!("Parse{name}"));
                taken.push(name);
            }
        }
        claim(&mut names, &format!("api {}", op.id), taken)?;
        print_api(op, &api.dtos, &mut apis);
        if !op.path_params.is_empty() {
            print_path_params(op, domain, &mut paths);
        }
    }
    if !api.apis.is_empty() {
        let taken = routes::names(Lang::Go).map(String::from);
        claim(&mut names, "the routes of the APIs", taken)?;
        paths.push_str(&routes::print(Lang::Go, &api.apis));
    }
    if api.refuses() {
        let taken = refusals::names(Lang::Go).iter().map(|n| n.to_string());
        claim(
            &mut names,
            "the answers to the errors of the use cases",
            taken,
        )?;
        paths.push_str(&refusals::print(Lang::Go, &api.errors, domain));
    }
    // The names of the domain package's own, with the prefix of this file's.
    let decimals = (COMPARE_DECIMALS.replace("compareDecimals", "rdraCompareDecimals"))
        .replace("decimalOf", "rdraDecimalOf");
    let mut all = HELPERS.to_vec();
    all.push(("rdraCompareDecimals", &decimals));
    let formats = TextFormat::ALL.map(text_format::go_dto);
    all.extend(formats.iter().map(|(name, code)| (*name, code.as_str())));
    let helpers = called(&all, &format!("{dtos}{apis}{paths}"));

    let mut out = header.to_string();
    out.push_str(&format!(
        "\n// Package {} holds the DTOs of the model's APIs as JSON holds them.\npackage {0}\n",
        binding.package
    ));
    // The operations name no package, and a comment or a path of the model may look as if.
    let code: String = (helpers.lines().chain(dtos.lines()).chain(paths.lines()))
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect();
    let segments = api.apis.iter().any(|op| !op.path_params.is_empty());
    let uses = |package: &str| {
        code.contains(&format!("{package}."))
            || match package {
                "errors" => segments,
                "http" => !api.apis.is_empty(),
                _ => false,
            }
    };
    let std: Vec<(&str, String)> = [
        ("bytes", "bytes"),
        ("cmp", "cmp"),
        ("encoding/json/jsontext", "jsontext"),
        ("encoding/json/v2", "json"),
        ("errors", "errors"),
        ("fmt", "fmt"),
        ("log/slog", "slog"),
        ("math", "math"),
        ("net/http", "http"),
        ("slices", "slices"),
        ("strconv", "strconv"),
        ("strings", "strings"),
        ("unicode/utf8", "utf8"),
    ]
    .into_iter()
    .filter(|(_, name)| uses(name))
    .map(|(path, _)| (path, String::new()))
    .collect();
    let own = uses(domain).then(|| {
        let last = binding.domain.rsplit('/').next();
        let alias = if last == Some(domain) && binding.domain_package == domain {
            String::new()
        } else {
            format!("{domain} ")
        };
        (binding.domain.as_str(), alias)
    });
    if !std.is_empty() || own.is_some() {
        out.push_str("\nimport (\n");
        let (has_std, has_own) = (!std.is_empty(), own.is_some());
        if has_std {
            let group = import_group(std);
            // `import_group` closes the block.
            out.push_str(if has_own {
                group.trim_end_matches(")\n")
            } else {
                &group
            });
        }
        if has_std && has_own {
            out.push('\n');
        }
        if has_own {
            out.push_str(&import_group(own));
        }
    }
    out.push('\n');
    out.push_str(&helpers);
    out.push_str(&dtos);
    out.push_str(&apis);
    out.push_str(&paths);
    Ok(out)
}

const CONTRACT: &str = r#"// ApiContract is an operation of the model's APIs; a field the model leaves out is empty.
type ApiContract struct {
	ID          string
	Method      string
	Path        string
	Auth        string
	Idempotency string
	Mode        string
	Permissions []string
}

"#;

/// The private functions of the file, each printed when it is called.
const HELPERS: &[(&str, &str)] = &[
    (
        "DtoError{",
        r#"// DtoError is why a value from the wire is no value of a DTO: the field, such as note, or
// lines[0].note for one of an item in a list, empty for the whole value, and a reason that never
// holds the value. errors.As finds the first of several.
type DtoError struct {
	Field  string
	Reason string
}

// Error names the field and the reason.
func (e *DtoError) Error() string {
	if e.Field == "" {
		return e.Reason
	}
	return e.Field + ": " + e.Reason
}

"#,
    ),
    (
        "rdraDecode(",
        r#"// rdraDecode reads the fields of data into wire: each by its exact name, once.
// The errors of encoding/json/v2 can hold the value, so a DtoError stands for one.
func rdraDecode(data []byte, wire any) error {
	if jsontext.Value(data).Kind() != jsontext.KindBeginObject {
		return &DtoError{Reason: "not an object"}
	}
	err := json.Unmarshal(data, wire)
	if err == nil {
		return nil
	}
	var semantic *json.SemanticError
	var syntactic *jsontext.SyntacticError
	switch {
	case errors.Is(err, jsontext.ErrDuplicateName) && errors.As(err, &syntactic):
		return &DtoError{Field: rdraShort(rdraPath(syntactic.JSONPointer)), Reason: "given twice"}
	case errors.As(err, &semantic):
		return &DtoError{Field: semantic.JSONPointer.LastToken(), Reason: "a value of another JSON type"}
	}
	return &DtoError{Reason: "not JSON"}
}

"#,
    ),
    (
        "rdraOthers(",
        r#"// rdraOthers adds to errs the first ten of the fields that are not of the DTO: a request can hold
// a million.
func rdraOthers(errs *[]error, others jsontext.Value) {
	if others == nil {
		return
	}
	fields := jsontext.NewDecoder(bytes.NewReader(others))
	if _, err := fields.ReadToken(); err != nil {
		return
	}
	for range 10 {
		name, err := fields.ReadToken()
		if err != nil || name.Kind() != jsontext.KindString {
			return
		}
		*errs = append(*errs, &DtoError{Field: rdraShort(name.String()), Reason: "not a field"})
		if fields.SkipValue() != nil {
			return
		}
	}
}

"#,
    ),
    (
        "rdraClosest(",
        r#"// rdraRefusal is why a value is not the DTO name, which has the fields takes and cannot lack needs.
type rdraRefusal struct {
	name         string
	err          error
	takes, needs []string
}

// rdraClosest is reason and the errors of the closest DTO: the one of which data lacks the fewest
// fields and has the fewest others, then the one with the fewest errors.
func rdraClosest(data []byte, reason string, refusals ...rdraRefusal) error {
	var fields map[string]jsontext.Value
	if json.Unmarshal(data, &fields) != nil || fields == nil {
		return refusals[0].err
	}
	closest, least := refusals[0], math.MaxInt
	for _, of := range refusals {
		wrong := 0
		for name := range fields {
			if !slices.Contains(of.takes, name) {
				wrong++
			}
		}
		for _, name := range of.needs {
			if _, ok := fields[name]; !ok {
				wrong++
			}
		}
		if wrong < least || wrong == least && len(rdraEach(of.err)) < len(rdraEach(closest.err)) {
			closest, least = of, wrong
		}
	}
	first := &DtoError{Reason: reason + "; closest to " + closest.name}
	return errors.Join(append([]error{first}, rdraEach(closest.err)...)...)
}

"#,
    ),
    (
        "rdraEach(",
        r#"// rdraEach is the errors that err joins, or err alone.
func rdraEach(err error) []error {
	if several, ok := err.(interface{ Unwrap() []error }); ok {
		return several.Unwrap()
	}
	return []error{err}
}

"#,
    ),
    (
        "rdraShort(",
        r#"// rdraShort is name, cut after 100 characters: a request can hold a megabyte of one.
func rdraShort(name string) string {
	size := 0
	for at := range name {
		if size == 100 {
			return name[:at] + "…"
		}
		size++
	}
	return name
}

"#,
    ),
    (
        "rdraPath(",
        r#"// rdraPath is the place in the JSON that p points at as a DtoError names it.
func rdraPath(p jsontext.Pointer) string {
	var path strings.Builder
	for token := range p.Tokens() {
		switch _, err := strconv.Atoi(token); {
		case err == nil:
			path.WriteString("[" + token + "]")
		case path.Len() > 0:
			path.WriteString("." + token)
		default:
			path.WriteString(token)
		}
	}
	return path.String()
}

"#,
    ),
    (
        "rdraList[",
        r#"// rdraList reads the items of *wire, of which there have to be min to max. It adds to errs that
// there is no list, that there are more or fewer items, or what is wrong with the first ten that
// are none: a request can hold a million.
func rdraList[T any, P interface {
	*T
	UnmarshalJSON([]byte) error
}](errs *[]error, field string, wire *[]jsontext.Value, min, max int, reason string) []T {
	if wire == nil {
		*errs = append(*errs, &DtoError{Field: field, Reason: "missing"})
		return nil
	}
	if len(*wire) < min || len(*wire) > max {
		*errs = append(*errs, &DtoError{Field: field, Reason: reason})
		return nil
	}
	items := make([]T, len(*wire))
	faults := 0
	for i, data := range *wire {
		err := P(&items[i]).UnmarshalJSON(data)
		if err == nil {
			continue
		}
		for _, err := range rdraEach(err) {
			at := &DtoError{Field: fmt.Sprintf("%s[%d]", field, i), Reason: err.Error()}
			if own, ok := err.(*DtoError); ok {
				at.Reason = own.Reason
				if own.Field != "" {
					at.Field += "." + own.Field
				}
			}
			*errs = append(*errs, at)
		}
		if faults++; faults == 10 {
			break
		}
	}
	return items
}

"#,
    ),
    (
        "rdraOptionalList[",
        r#"// rdraOptionalList is rdraList for a field that can be left out or null: nil then.
func rdraOptionalList[T any, P interface {
	*T
	UnmarshalJSON([]byte) error
}](errs *[]error, field string, wire *[]jsontext.Value, min, max int, reason string) *[]T {
	if wire == nil {
		return nil
	}
	return new(rdraList[T, P](errs, field, wire, min, max, reason))
}

"#,
    ),
    (
        "rdraWires(",
        r#"// rdraWires is what to write as JSON for items: [] for none, a nil slice too.
func rdraWires[T interface{ Wire() W }, W any](items []T) []W {
	wires := make([]W, len(items))
	for i, item := range items {
		wires[i] = item.Wire()
	}
	return wires
}

"#,
    ),
    (
        "rdraOptionalWires(",
        r#"func rdraOptionalWires[T interface{ Wire() W }, W any](items *[]T) *[]W {
	if items == nil {
		return nil
	}
	return new(rdraWires(*items))
}

"#,
    ),
    (
        "rdraRequired(",
        r#"// rdraRequired is what parse makes of *wire. It adds to errs that there is none, or reason in
// place of the error of parse, which can hold the value unless it is a DtoError.
func rdraRequired[A, B any](errs *[]error, field string, wire *A, parse func(A) (B, error), reason string) B {
	if value := rdraOptional(errs, field, wire, parse, reason); value != nil {
		return *value
	}
	*errs = append(*errs, &DtoError{Field: field, Reason: "missing"})
	var none B
	return none
}

"#,
    ),
    (
        "rdraOptional(",
        r#"// rdraOptional is rdraRequired for a field that can be left out or null: nil then.
func rdraOptional[A, B any](errs *[]error, field string, wire *A, parse func(A) (B, error), reason string) *B {
	if wire == nil {
		return nil
	}
	value, err := parse(*wire)
	if err != nil {
		if own, ok := err.(*DtoError); ok {
			reason = own.Reason
		}
		*errs = append(*errs, &DtoError{Field: field, Reason: reason})
	}
	return &value
}

"#,
    ),
    (
        "rdraAny[",
        r#"func rdraAny[T any](value T) (T, error) { return value, nil }

"#,
    ),
    (
        "rdraThen(",
        r#"func rdraThen[A, B, C any](first func(A) (B, error), second func(B) (C, error)) func(A) (C, error) {
	return func(wire A) (C, error) {
		value, err := first(wire)
		if err != nil {
			var none C
			return none, err
		}
		return second(value)
	}
}

"#,
    ),
    (
        "rdraPlain",
        r#"// rdraPlain takes text with no NUL, which PostgreSQL holds in none.
func rdraPlain(text string) (string, error) {
	if strings.Contains(text, "\x00") {
		return "", &DtoError{Reason: "holds a NUL character"}
	}
	return text, nil
}

"#,
    ),
    (
        "rdraSegment(",
        r#"// rdraSegment is a path parameter, which a %00 or a %ff can leave no text a database holds.
func rdraSegment(errs *[]error, name, text string) string {
	if !utf8.ValidString(text) {
		*errs = append(*errs, &DtoError{Field: name, Reason: "not Unicode text"})
	} else if _, err := rdraPlain(text); err != nil {
		*errs = append(*errs, &DtoError{Field: name, Reason: "holds a NUL character"})
	}
	return text
}

"#,
    ),
    (
        "rdraUnicode",
        r#"// rdraUnicode takes text of a path, which a %ff can leave none.
func rdraUnicode(text string) (string, error) {
	if !utf8.ValidString(text) {
		return "", &DtoError{Reason: "not Unicode text"}
	}
	return text, nil
}

"#,
    ),
    (
        "rdraNumber",
        r#"// rdraNumber takes the text of an integer in the one way a path spells it.
func rdraNumber(text string) (jsontext.Value, error) {
	value, err := strconv.ParseInt(text, 10, 64)
	if err != nil || strconv.FormatInt(value, 10) != text {
		return nil, errors.New("not an integer")
	}
	return jsontext.Value(text), nil
}

"#,
    ),
    (
        "rdraText(",
        r#"// rdraText takes text of min to max characters, with no NUL.
func rdraText(min, max int) func(string) (string, error) {
	return func(text string) (string, error) {
		if _, err := rdraPlain(text); err != nil {
			return "", err
		}
		if size := utf8.RuneCountInString(text); size < min || size > max {
			return "", errors.New("too short or too long")
		}
		return text, nil
	}
}

"#,
    ),
    (
        "rdraScaled(",
        r#"// rdraScaled takes text with at most whole digits before the point and fraction after it.
func rdraScaled(whole, fraction int) func(string) (string, error) {
	return func(text string) (string, error) {
		digits := strings.TrimLeft(strings.TrimPrefix(text, "-"), "0")
		before, after, _ := strings.Cut(digits, ".")
		if len(before) > whole || len(after) > fraction {
			return "", errors.New("too many digits")
		}
		return text, nil
	}
}

"#,
    ),
    (
        "rdraInt",
        r#"// rdraInt takes a number whose value is an integer, 7.0 and 1e2 too: other languages' JSON
// readers do not tell them from 7 and 100. A float is exact up to 2^53 - 1.
func rdraInt(number jsontext.Value) (int64, error) {
	if value, err := strconv.ParseInt(string(number), 10, 64); err == nil {
		return value, nil
	}
	value, err := strconv.ParseFloat(string(number), 64)
	if err != nil || value != math.Trunc(value) || math.Abs(value) > 1<<53-1 {
		return 0, errors.New("not an integer")
	}
	return int64(value), nil
}

"#,
    ),
    (
        "rdraWhole(",
        r#"// rdraWhole returns the integer of a number that rdraInt takes, or nil for none.
func rdraWhole(number *jsontext.Value) *int64 {
	if number == nil {
		return nil
	}
	value, _ := rdraInt(*number)
	return &value
}

"#,
    ),
    (
        "rdraDigits(",
        r#"// rdraDigits is rdraWhole as decimal text.
func rdraDigits(number *jsontext.Value) *string {
	if value := rdraWhole(number); value != nil {
		return new(strconv.FormatInt(*value, 10))
	}
	return nil
}

"#,
    ),
    (
        "rdraCompare(",
        r#"// rdraCompare reports whether a op b holds by the order by: a nil meets != and nothing else.
func rdraCompare[T any](a *T, op string, b *T, by func(a, b T) int) bool {
	if a == nil || b == nil {
		return op == "!="
	}
	order := by(*a, *b)
	switch op {
	case "<":
		return order < 0
	case "<=":
		return order <= 0
	case ">":
		return order > 0
	case ">=":
		return order >= 0
	case "==":
		return order == 0
	}
	return order != 0
}

"#,
    ),
    (
        "rdraCompareBools)",
        r#"// rdraCompareBools orders false before true.
func rdraCompareBools(a, b bool) int {
	switch {
	case a == b:
		return 0
	case b:
		return -1
	}
	return 1
}

"#,
    ),
    (
        "rdraCompareTimes)",
        r#"// rdraCompareTimes orders two texts that domain.ParseDateTime takes by their instants.
func rdraCompareTimes(a, b string) int {
	return domain.DateTime(a).Compare(domain.DateTime(b))
}

"#,
    ),
    (
        "rdraHeld(",
        r#"// rdraHeld is parse, for a wire value that holds takes; reason says why it does not.
func rdraHeld[A, B any](parse func(A) (B, error), holds func(A) bool, reason string) func(A) (B, error) {
	return func(wire A) (B, error) {
		value, err := parse(wire)
		if err == nil && !holds(wire) {
			err = &DtoError{Reason: reason}
		}
		return value, err
	}
}

"#,
    ),
    (
        "rdraWithin(",
        r#"// rdraWithin takes an integer from min to max.
func rdraWithin(min, max int64) func(jsontext.Value) bool {
	return func(number jsontext.Value) bool {
		value := *rdraWhole(&number)
		return min <= value && value <= max
	}
}

"#,
    ),
    (
        "rdraBetween(",
        r#"// rdraBetween takes a decimal text whose number is from min to max; an empty bound is open.
func rdraBetween(min, max string) func(string) bool {
	return func(text string) bool {
		return (min == "" || rdraCompareDecimals(text, min) >= 0) && (max == "" || rdraCompareDecimals(text, max) <= 0)
	}
}

"#,
    ),
    (
        "rdraMarked(",
        r#"func rdraMarked[A, B any](parse func(A) (B, error)) func(A) (domain.Sensitive[B], error) {
	return func(wire A) (domain.Sensitive[B], error) {
		value, err := parse(wire)
		return domain.SensitiveOf(value), err
	}
}

"#,
    ),
    (
        "rdraExposed(",
        r#"func rdraExposed[T any](value *domain.Sensitive[T]) *T {
	if value == nil {
		return nil
	}
	bare := value.Expose()
	return &bare
}

"#,
    ),
    (
        "rdraHidden(",
        r#"func rdraHidden[T any](p *T) any {
	if p == nil {
		return nil
	}
	return "[REDACTED]"
}

"#,
    ),
    (
        "rdraPointed(",
        r#"// rdraPointed returns *p, or nil: fmt prints a pointer's address.
func rdraPointed[T any](p *T) any {
	if p == nil {
		return nil
	}
	return *p
}

"#,
    ),
];

/// The type of a field of the DTO without its pointer and `Sensitive`.
fn bare_type(f: &DtoField, domain: &str) -> String {
    match &f.field.ty {
        FieldType::Id(name) | FieldType::Enum(name) => format!("{domain}.{name}"),
        FieldType::Scalar(s @ (Scalar::Int | Scalar::Bool | Scalar::String)) => {
            scalar(*s).to_string()
        }
        FieldType::Scalar(s) => format!("{domain}.{}", s.name()),
    }
}

fn optional(ty: String, f: &DtoField) -> String {
    if f.field.nullable {
        format!("*{ty}")
    } else {
        ty
    }
}

/// The type of a field's JSON value.
fn wire_type(f: &DtoField) -> &'static str {
    match f.wire {
        Scalar::Int => "jsontext.Value",
        Scalar::Bool => "bool",
        _ => "string",
    }
}

/// The function that makes a field of the DTO, null aside, from the one of `wire`.
fn parse(f: &DtoField, domain: &str) -> String {
    let most = || match f.detail.length {
        Some(max) => max.to_string(),
        None => "math.MaxInt".to_string(),
    };
    let limit = match (f.detail.length_words(), f.digits()) {
        (Some(_), _) => Some(format!(
            "rdraText({}, {})",
            f.detail.min_length.unwrap_or(0),
            most()
        )),
        (_, Some((whole, fraction))) => Some(format!("rdraScaled({whole}, {fraction})")),
        _ => None,
    };
    let parse = match &f.field.ty {
        FieldType::Id(name) | FieldType::Enum(name) => Some(format!("{domain}.Parse{name}")),
        FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String) => None,
        FieldType::Scalar(s) => Some(format!("{domain}.Parse{}", s.name())),
    };
    let limit = match f.wire {
        Scalar::Int => Some("rdraInt".to_string()),
        Scalar::String if limit.is_none() && !matches!(f.field.ty, FieldType::Enum(_)) => {
            Some("rdraPlain".to_string())
        }
        _ => limit,
    };
    let mut read = match (limit, parse) {
        (Some(limit), Some(parse)) => format!("rdraThen({limit}, {parse})"),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => format!("rdraAny[{}]", wire_type(f)),
    };
    if let Some(range) = &f.range {
        let bound = |n: &Option<Number>, open: &str| match (n, f.wire) {
            (Some(n), Scalar::Int) => n.to_string(),
            (Some(n), _) => quoted(&n.to_string()),
            (None, _) => open.to_string(),
        };
        let within = match f.wire {
            Scalar::Int => format!(
                "rdraWithin({}, {})",
                bound(&range.min, "math.MinInt64"),
                bound(&range.max, "math.MaxInt64")
            ),
            _ => format!(
                "rdraBetween({}, {})",
                bound(&range.min, "\"\""),
                bound(&range.max, "\"\"")
            ),
        };
        read = format!(
            "rdraHeld({read}, {within}, {})",
            quoted(&out_of_range(range))
        );
    }
    if let Some(format) = f.format {
        let reason = quoted(&not_spelled(format));
        let (is, _) = text_format::go_dto(format);
        read = format!("rdraHeld({read}, {is}, {reason})");
    }
    if f.marked() {
        read = format!("rdraMarked({read})");
    }
    read
}

/// The expression that makes a field of the DTO from the one of `wire`.
fn read(f: &DtoField, domain: &str) -> String {
    let read = parse(f, domain);
    let how = if f.field.nullable {
        "rdraOptional"
    } else {
        "rdraRequired"
    };
    format!(
        "{how}(&errs, {}, wire.{}, {read}, {})",
        quoted(&f.field.wire),
        f.field.pascal,
        quoted(&refusal(f))
    )
}

/// `test` over the fields of `wire`, once each is of its type.
fn holds(test: &Test, fields: &[DtoField]) -> String {
    let join = |tests: &[Test], with: &str| {
        let parts: Vec<String> = (tests.iter())
            .map(|t| format!("({})", holds(t, fields)))
            .collect();
        parts.join(with)
    };
    let at = |i: usize| format!("wire.{}", fields[i].field.pascal);
    match test {
        Test::Not(inner) => match **inner {
            Test::Null(i) => format!("{} != nil", at(i)),
            _ => format!("!({})", holds(inner, fields)),
        },
        Test::And(tests) => join(tests, " && "),
        Test::Or(tests) => join(tests, " || "),
        Test::Null(i) => format!("{} == nil", at(*i)),
        Test::Compare {
            order,
            left,
            op,
            right,
        } => {
            let field = |i: usize| match (order, fields[i].wire) {
                (DtoOrder::Decimal, Scalar::Int) => format!("rdraDigits({})", at(i)),
                (_, Scalar::Int) => format!("rdraWhole({})", at(i)),
                _ => at(i),
            };
            let right = match right {
                Operand::Field(i) => field(*i),
                Operand::Literal(text) => match order {
                    DtoOrder::Int => format!("new(int64({text}))"),
                    DtoOrder::Bool => format!("new({text})"),
                    DtoOrder::Decimal | DtoOrder::Text | DtoOrder::Time => {
                        format!("new({})", quoted(text))
                    }
                },
            };
            let by = match order {
                DtoOrder::Int | DtoOrder::Text => "cmp.Compare",
                DtoOrder::Bool => "rdraCompareBools",
                DtoOrder::Decimal => "rdraCompareDecimals",
                DtoOrder::Time => "rdraCompareTimes",
            };
            format!(
                "rdraCompare({}, \"{}\", {right}, {by})",
                field(*left),
                op.as_str()
            )
        }
    }
}

/// `block`, one tab further in.
fn nested(lines: &[Line]) -> String {
    block(lines).lines().map(|l| format!("\t{l}\n")).collect()
}

/// `nested`, for the `key: value` lines of a composite literal, whose values gofmt stops aligning
/// where a key is over 40 characters and far longer or shorter than the ones before it
/// (`exprList` in go/printer).
fn keyed(lines: &[Line]) -> String {
    let size = |line: &Line| match line {
        Line::Cells(cells) => cells[0].len() - 1,
        Line::Comment(_) => 0,
    };
    let mut out = String::new();
    let mut start = 0;
    let mut sum = 0.0;
    for (i, line) in lines.iter().enumerate() {
        let now = size(line);
        if i > 0 && (now > 40 || size(&lines[i - 1]) > 40) {
            let mean = sum / (i - start) as f64;
            let ratio = now as f64 / ((1.0 + mean.fract()) * mean.floor().exp2());
            if ratio <= 0.4 || ratio >= 2.5 {
                out.push_str(&nested(&lines[start..i]));
                start = i;
                sum = 0.0;
            }
        }
        // go/printer's own approximation of the logarithm, as is that of its inverse above.
        let bits = usize::BITS - now.leading_zeros();
        sum += f64::from(bits) + 2.0 * (now as f64 / f64::from(bits).exp2() - 1.0);
    }
    out + &nested(&lines[start..])
}

/// `[]OrderLineRequest`, whose item has the name of the list's DTO with `suffix`.
fn list_type(list: &ListDecl, suffix: &str) -> String {
    let pointer = if list.nullable { "*" } else { "" };
    format!("{pointer}[]{}{suffix}", list.of)
}

fn read_list(list: &ListDecl) -> String {
    format!(
        "{}[{}](&errs, {}, wire.{}, {}, {}, {})",
        if list.nullable {
            "rdraOptionalList"
        } else {
            "rdraList"
        },
        list.of,
        quoted(&list.wire),
        list.pascal,
        list.min.unwrap_or(0),
        list.max
            .map_or("math.MaxInt".to_string(), |n| n.to_string()),
        quoted(&list.wrong_size())
    )
}

fn print_dto(dto: &DtoDecl, domain: &str, out: &mut String) {
    let n = &dto.name;
    // The list fields of a struct, each of the type `ty` gives.
    let lists = |ty: &dyn Fn(&ListDecl) -> String| -> Vec<Line> {
        (dto.lists.iter())
            .map(|l| {
                let tag = format!("`json:{}`", quoted(&l.wire));
                Line::Cells(vec![l.pascal.clone(), ty(l), tag])
            })
            .collect()
    };
    out.push_str(&doc(
        n,
        &[
            format!("is {}", one_line(&dto.doc.join(" "))),
            format!("The DTO {}. Reading one from JSON checks it.", dto.id),
        ],
        "",
    ));
    let mut fields = Vec::new();
    for f in &dto.fields {
        fields.extend(f.field.doc.iter().map(|d| Line::Comment(one_line(d))));
        let ty = bare_type(f, domain);
        let ty = if f.marked() {
            format!("{domain}.Sensitive[{ty}]")
        } else {
            ty
        };
        fields.push(Line::Cells(vec![
            f.field.pascal.clone(),
            optional(ty, f),
            tag(f),
        ]));
    }
    for list in &dto.lists {
        fields.extend(list.doc.iter().map(|d| Line::Comment(one_line(d))));
        let tag = format!("`json:{}`", quoted(&list.wire));
        let cells = vec![list.pascal.clone(), list_type(list, ""), tag];
        fields.push(Line::Cells(cells));
    }
    out.push_str(&struct_decl(n, &fields));

    let assigned = |value: &dyn Fn(&DtoField) -> String, list: &dyn Fn(&ListDecl) -> String| {
        let member =
            |name: &str, value: String| Line::Cells(vec![format!("{name}:"), format!("{value},")]);
        (dto.fields.iter())
            .map(|f| member(&f.field.pascal, value(f)))
            .chain(dto.lists.iter().map(|l| member(&l.pascal, list(l))))
            .collect::<Vec<Line>>()
    };
    let intro = format!(
        "// UnmarshalJSON reads v, or leaves it as it is and says what is wrong in a *DtoError, one for each\n// field when the JSON has the DTO's shape.\nfunc (v *{n}) UnmarshalJSON(data []byte) error {{\n"
    );
    let mut wire: Vec<Line> = (dto.fields.iter())
        .map(|f| {
            Line::Cells(vec![
                f.field.pascal.clone(),
                format!("*{}", wire_type(f)),
                tag(f),
            ])
        })
        .collect();
    wire.extend(lists(&|_| "*[]jsontext.Value".to_string()));
    // encoding/json/v2 puts the fields that no other member has here.
    let mut others = "Others".to_string();
    let taken = |name: &str| {
        dto.fields.iter().any(|f| f.field.pascal == name)
            || dto.lists.iter().any(|l| l.pascal == name)
    };
    while taken(&others) {
        others.push('_');
    }
    wire.push(Line::Cells(vec![
        others.clone(),
        "jsontext.Value".to_string(),
        "`json:\",embed\"`".to_string(),
    ]));
    let members = match dto.is_empty() {
        true => String::new(),
        false => format!("\n{}\t", keyed(&assigned(&|f| read(f, domain), &read_list))),
    };
    let mut checks: String = (dto.checks.iter())
        .map(|c| {
            format!(
                "\tif {} {{\n\t\terrs = append(errs, &DtoError{{Field: {}, Reason: {}}})\n\t}}\n",
                holds(&c.holds.clone().negated(), &dto.fields),
                quoted(&c.field),
                quoted(&c.reason())
            )
        })
        .collect();
    if !checks.is_empty() {
        checks.push_str("\tif len(errs) > 0 {\n\t\treturn errors.Join(errs...)\n\t}\n");
    }
    let validated = match dto.validated {
            false => String::new(),
            true => format!(
                "\t// In {}.go.\n\tfor _, err := range {}(read) {{\n\t\terrs = append(errs, &err)\n\t}}\n\tif len(errs) > 0 {{\n\t\treturn errors.Join(errs...)\n\t}}\n",
                validators::stem(dto),
                validators::function(dto)
            ),
        };
    out.push_str(&format!(
            "{intro}\tvar wire struct {{\n{}\t}}\n\tif err := rdraDecode(data, &wire); err != nil {{\n\t\treturn err\n\t}}\n\tvar errs []error\n\trdraOthers(&errs, wire.{others})\n\tread := {n}{{{members}}}\n\tif len(errs) > 0 {{\n\t\treturn errors.Join(errs...)\n\t}}\n{checks}{validated}\t*v = read\n\treturn nil\n}}\n\n",
            nested(&wire)
        ));

    let marked = dto.redacts();
    let wire = format!("{n}Wire");
    out.push_str(&format!(
        "// {wire} is {n} as JSON holds it{}.\n",
        if marked {
            ", with the values of its marked fields bare: do not log one"
        } else {
            ""
        }
    ));
    let mut types: Vec<Line> = (dto.fields.iter())
        .map(|f| {
            Line::Cells(vec![
                f.field.pascal.clone(),
                optional(bare_type(f, domain), f),
                tag(f),
            ])
        })
        .collect();
    types.extend(lists(&|l| list_type(l, "Wire")));
    out.push_str(&struct_decl(&wire, &types));
    out.push_str(&format!(
        "// Wire is what to write as JSON. It checks nothing.\nfunc (v {n}) Wire() {wire} {{\n\treturn {wire}{{"
    ));
    if !dto.is_empty() {
        let value = |f: &DtoField| {
            let at = format!("v.{}", f.field.pascal);
            match (f.marked(), f.field.nullable) {
                (false, _) => at,
                (true, false) => format!("{at}.Expose()"),
                (true, true) => format!("rdraExposed({at})"),
            }
        };
        let values = assigned(&value, &|l| match l.nullable {
            false => format!("rdraWires(v.{})", l.pascal),
            true => format!("rdraOptionalWires(v.{})", l.pascal),
        });
        out.push_str(&format!("\n{}\t", keyed(&values)));
    }
    out.push_str("}\n}\n\n");
    if marked {
        print_log_methods(dto, n, false, out);
        print_log_methods(dto, &wire, true, out);
    }
}

fn tag(f: &DtoField) -> String {
    format!("`json:{}`", quoted(&f.field.wire))
}

/// `Format` and `LogValue` of a DTO with a marked field, or of its wire type, whose values are
/// `bare`: fmt prints the address in a pointer, and `slog` would log the JSON.
fn print_log_methods(dto: &DtoDecl, ty: &str, bare: bool, out: &mut String) {
    let shown: Vec<String> = (dto.fields.iter())
        .map(|f| &f.field.pascal)
        .chain(dto.lists.iter().map(|l| &l.pascal))
        .map(|name| format!("{name}:%v"))
        .collect();
    let args: String = (dto.fields.iter())
        .map(|f| {
            let at = format!("v.{}", f.field.pascal);
            match (bare && f.marked(), f.field.nullable) {
                (false, false) => format!(", {at}"),
                (false, true) => format!(", rdraPointed({at})"),
                (true, false) => ", \"[REDACTED]\"".to_string(),
                (true, true) => format!(", rdraHidden({at})"),
            }
        })
        .chain(dto.lists.iter().map(|l| match l.nullable {
            false => format!(", v.{}", l.pascal),
            true => format!(", rdraPointed(v.{})", l.pascal),
        }))
        .collect();
    out.push_str(&format!(
        "// Format prints v with the values of its marked fields as [REDACTED].\nfunc (v {ty}) Format(f fmt.State, _ rune) {{\n\t_, _ = fmt.Fprintf(f, {}{args})\n}}\n\n// LogValue is what log/slog logs: the text Format prints.\nfunc (v {ty}) LogValue() slog.Value {{\n\treturn slog.StringValue(fmt.Sprint(v))\n}}\n\n",
        quoted(&format!("{ty}{{{}}}", shown.join(" ")))
    ));
}

/// The bodies of an operation by the name an interface over several DTOs takes. `Body` keeps
/// it apart from a DTO, which is often called `<Api>Request` itself.
fn alternatives(op: &ApiDecl) -> [(String, &[String]); 3] {
    [
        (format!("{}RequestBody", op.name), &op.request),
        (format!("{}ResponseBody", op.name), &op.response),
        (format!("{}ErrorBody", op.name), &op.error_response),
    ]
}

fn print_api(op: &ApiDecl, all: &[DtoDecl], out: &mut String) {
    let n = &op.name;
    let mut lines = vec![format!(
        "is the operation of the API {}: {}",
        op.id,
        one_line(&op.doc.join(" "))
    )];
    for ((name, dtos), what) in alternatives(op)
        .iter()
        .zip(["request", "response", "error"])
    {
        match dtos {
            [] => {}
            [one] => lines.push(format!("Its {what} body is a [{one}].")),
            _ => lines.push(format!("Its {what} body is a [{name}].")),
        }
    }
    out.push_str(&doc(&format!("{n}Contract"), &lines, ""));
    let permissions: Vec<String> = op.permissions.iter().map(|p| quoted(p)).collect();
    let permissions =
        (!permissions.is_empty()).then(|| format!("[]string{{{}}}", permissions.join(", ")));
    let text = |v: &Option<String>| v.as_deref().map(quoted);
    let set: Vec<Line> = [
        ("ID", Some(quoted(&op.id))),
        ("Method", Some(quoted(&op.method))),
        ("Path", Some(quoted(&op.path))),
        ("Auth", text(&op.auth)),
        ("Idempotency", text(&op.idempotency)),
        ("Mode", text(&op.mode)),
        ("Permissions", permissions),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some(Line::Cells(vec![format!("{key}:"), format!("{},", value?)])))
    .collect();
    out.push_str(&format!(
        "var {n}Contract = ApiContract{{\n{}}}\n\n",
        block(&set)
    ));

    for (name, dtos) in alternatives(op) {
        if dtos.len() < 2 {
            continue;
        }
        out.push_str(&format!(
            "// {name} is one of {}.\ntype {name} interface{{ is{name}() }}\n\n",
            dtos.join(", ")
        ));
        for dto in dtos {
            out.push_str(&format!("func ({dto}) is{name}() {{}}\n\n"));
        }
        let tries: String = (dtos.iter().enumerate())
            .map(|(i, dto)| {
                format!("\tvar v{i} {dto}\n\terr{i} := v{i}.UnmarshalJSON(data)\n\tif err{i} == nil {{\n\t\treturn v{i}, nil\n\t}}\n")
            })
            .collect();
        let texts = |names: Vec<String>| match names.is_empty() {
            true => "nil".to_string(),
            false => format!("[]string{{{}}}", names.join(", ")),
        };
        let refusals: String = (dtos.iter().enumerate())
            .filter_map(|(i, name)| Some((i, all.iter().find(|dto| dto.name == *name)?)))
            .map(|(i, dto)| {
                let fields = dto.wire_fields();
                let takes = fields.iter().map(|(name, _)| quoted(name)).collect();
                let needs = (fields.iter().filter(|(_, needed)| *needed))
                    .map(|(name, _)| quoted(name))
                    .collect();
                format!(
                    "\t\trdraRefusal{{{}, err{i}, {}, {}}},\n",
                    quoted(&dto.name),
                    texts(takes),
                    texts(needs)
                )
            })
            .collect();
        out.push_str(&format!(
            "// Parse{name} returns the first of them that data is.\nfunc Parse{name}(data []byte) ({name}, error) {{\n{tries}\treturn nil, rdraClosest(data, {},\n{refusals}\t)\n}}\n\n",
            quoted(&format!("not one of {}", dtos.join(", ")))
        ));
    }
}

/// `<Api>PathParams`, each segment of the type its text has to spell, and what reads it.
fn print_path_params(op: &ApiDecl, domain: &str, out: &mut String) {
    let name = format!("{}PathParams", op.name);
    let mut fields: Vec<(String, &PathParam)> = Vec::new();
    for p in &op.path_params {
        let plain: String = (p.name.chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let mut field = type_ident(&plain);
        while fields.iter().any(|(taken, _)| *taken == field) {
            field.push('_');
        }
        fields.push((field, p));
    }
    out.push_str(&format!(
        "// {name} holds the parameters in the path of {}.\n",
        op.id
    ));
    let types: Vec<Line> = (fields.iter())
        .map(|(field, p)| {
            let ty = (p.typed.as_ref()).map_or("string".to_string(), |f| bare_type(f, domain));
            Line::Cells(vec![field.clone(), ty])
        })
        .collect();
    out.push_str(&struct_decl(&name, &types));
    let values: Vec<Line> = (fields.iter())
            .map(|(field, p)| {
                let name = quoted(&p.name);
                let read = match &p.typed {
                    None => format!("rdraSegment(&errs, {name}, value({name})),"),
                    Some(f) => {
                        let text = match f.wire {
                            Scalar::Int => "rdraNumber",
                            _ => "rdraUnicode",
                        };
                        format!(
                            "rdraRequired(&errs, {name}, new(value({name})), rdraThen({text}, {}), {}),",
                            parse(f, domain),
                            quoted(&PathParam::refusal(f))
                        )
                    }
                };
                Line::Cells(vec![format!("{field}:"), read])
            })
            .collect();
    out.push_str(&format!(
            "// Read{name} reads them with value, such as the PathValue of an *http.Request.\nfunc Read{name}(value func(name string) string) ({name}, error) {{\n\tvar errs []error\n\tread := {name}{{\n{}\t}}\n\tif len(errs) > 0 {{\n\t\treturn {name}{{}}, errors.Join(errs...)\n\t}}\n\treturn read, nil\n}}\n\n",
            keyed(&values)
        ));
}
