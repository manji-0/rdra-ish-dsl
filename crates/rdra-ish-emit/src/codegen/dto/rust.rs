//! The serde codecs: `<Dto>`, which `serde` reads and writes through `<Dto>Wire`, so that a
//! value of it has passed every check, and a module per operation with its method, path and
//! bodies.

use rdra_ish_core::model::{CmpOpModel, DtoOrder, Number, TextFormat};

use super::super::api_ir::{
    ApiBoundaryModel, ApiDecl, DtoDecl, DtoField, Operand, PathParam, Test,
};
use super::super::ir::{FieldType, ListDecl, Scalar};
use super::super::rust::{doc, fn_ident, ident, list_doc, list_type, COMPARE_DECIMALS};
use super::super::string_literal as quoted;
use super::super::{snake, text_format, CodegenError, Lang, Names};
use super::{
    called, claim, not_spelled, out_of_range, refusal, refusals, routes, validators, DtoBinding,
};

const STRING: &str = "::std::string::String";
const OPTION: &str = "::core::option::Option";
const RESULT: &str = "::core::result::Result";
const FMT: &str = "::core::fmt";
const SERDE: &str = "::serde::Serialize, ::serde::Deserialize";

pub(super) fn print(
    api: &ApiBoundaryModel,
    binding: &DtoBinding,
    header: &str,
) -> Result<String, CodegenError> {
    let mut names = Names::default();
    claim(&mut names, "the error of a DTO", ["DtoError".to_string()])?;
    let domain = &binding.domain;
    let mut body = String::new();
    for dto in &api.dtos {
        claim(
            &mut names,
            &format!("dto {}", dto.id),
            [dto.name.clone(), format!("{}Wire", dto.name)],
        )?;
        print_dto(dto, domain, &mut body);
    }
    for op in &api.apis {
        claim(&mut names, &format!("api {}", op.id), [fn_ident(&op.id)])?;
        print_api(op, binding, &mut body);
    }
    if !api.apis.is_empty() {
        let taken = routes::names(Lang::Rust).map(String::from);
        claim(&mut names, "the routes of the APIs", taken)?;
        body.push_str(&routes::print(Lang::Rust, &api.apis));
    }
    if api.refuses() {
        let taken = refusals::names(Lang::Rust).iter().map(|n| n.to_string());
        claim(
            &mut names,
            "the answers to the errors of the use cases",
            taken,
        )?;
        body.push_str(&refusals::print(Lang::Rust, &api.errors, domain));
    }
    let mut out = header.to_string();
    out.push_str("\n//! The DTOs of the model's APIs as `serde` reads and writes them, and the APIs' operations.\n\n");
    for dto in api.dtos.iter().filter(|dto| dto.validated) {
        let module = validators::stem(dto);
        claim(
            &mut names,
            &format!("the validator of {}", dto.id),
            [module.clone()],
        )?;
        // From this file's directory, whatever module it is.
        out.push_str(&format!("#[path = \"{module}.rs\"]\nmod {module};\n\n"));
    }
    if body.contains("DtoError") {
        out.push_str(ERROR);
    }
    let formats = TextFormat::ALL.map(text_format::rust);
    let mut helpers = HELPERS.to_vec();
    helpers.extend(formats.map(|c| (c.name, c.code)));
    out.push_str(&called(&helpers, &body));
    out.push_str(&body);
    Ok(out)
}

const ERROR: &str = r#"/// Why a value from the wire is no value of a DTO. It never holds the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtoError {
    /// The field, as the wire names it: `note`, or `lines[0].note` for one of an item in a list.
    pub field: ::std::borrow::Cow<'static, str>,
    /// What is wrong with it.
    pub reason: &'static str,
}

impl ::core::fmt::Display for DtoError {
    fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
        write!(f, "{}: {}", self.field, self.reason)
    }
}

impl ::std::error::Error for DtoError {}

"#;

/// The private functions of the file, each printed when it is called.
const HELPERS: &[(&str, &str)] = &[
    (
        "rdra_object(",
        r#"/// The `T` a JSON object holds. The `Deserialize` serde derives takes an array of the values too.
fn rdra_object<'de, T, D>(from: D) -> ::core::result::Result<T, D::Error>
where
    T: ::serde::Deserialize<'de> + RdraFields,
    D: ::serde::Deserializer<'de>,
{
    struct Object<T>(::core::marker::PhantomData<T>);
    impl<'de, T: ::serde::Deserialize<'de> + RdraFields> ::serde::de::Visitor<'de> for Object<T> {
        type Value = T;

        fn expecting(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: ::serde::de::MapAccess<'de>>(self, map: A) -> ::core::result::Result<T, A::Error> {
            let mut map = RdraMap { map, named: false };
            T::deserialize(::serde::de::value::MapAccessDeserializer::new(&mut map))
                .map_err(|error| rdra_refused::<T, A>(error, map))
        }
    }
    from.deserialize_map(Object(::core::marker::PhantomData))
}

"#,
    ),
    (
        "RdraMap",
        r#"/// An object that is read, and whether a name is read whose value is not: after an error in a name.
struct RdraMap<A> {
    map: A,
    named: bool,
}

impl<'de, A: ::serde::de::MapAccess<'de>> ::serde::de::MapAccess<'de> for RdraMap<A> {
    type Error = A::Error;

    fn next_key_seed<K: ::serde::de::DeserializeSeed<'de>>(&mut self, seed: K) -> ::core::result::Result<::core::option::Option<K::Value>, A::Error> {
        self.named = true;
        let name = self.map.next_key_seed(seed)?;
        self.named = name.is_some();
        ::core::result::Result::Ok(name)
    }

    fn next_value_seed<V: ::serde::de::DeserializeSeed<'de>>(&mut self, seed: V) -> ::core::result::Result<V::Value, A::Error> {
        self.named = false;
        self.map.next_value_seed(seed)
    }
}

"#,
    ),
    (
        "rdra_refused::<",
        r#"/// `error`, which reading a `T` from `map` gave. Where it is of a field that is not of `T`, it names the
/// first ten: `serde` stops at one. It is cut where it is long: `serde` writes the name of such a
/// field and a value of another type into it, and a request can hold a megabyte of either.
fn rdra_refused<'de, T: RdraFields, A: ::serde::de::MapAccess<'de>>(error: A::Error, mut map: RdraMap<A>) -> A::Error {
    use ::serde::de::MapAccess;
    let text = error.to_string();
    // What `serde` expected comes last, and is as long as the model makes it.
    let last = [", expected ", ", there are no fields"].iter().filter_map(|tail| text.rfind(tail)).max();
    let (head, tail) = text.split_at(last.unwrap_or(text.len()));
    // The error of a field inside a value of this object reads the same, and leaves no value to go on from.
    let name = head.strip_prefix("unknown field ").filter(|_| map.named);
    let short = rdra_short(head, 150);
    let mut more = ::std::string::String::new();
    let mut names = 1;
    while name.is_some() && names < 10 && map.next_value::<::serde::de::IgnoredAny>().is_ok() {
        let ::core::result::Result::Ok(::core::option::Option::Some(name)) = map.next_key::<::std::string::String>() else {
            break;
        };
        if !T::FIELDS.iter().any(|(field, _)| *field == name) {
            more += &::std::format!(", `{}`", rdra_short(&name, 100));
            names += 1;
        }
    }
    match name {
        ::core::option::Option::Some(name) if names > 1 => {
            ::serde::de::Error::custom(::std::format!("unknown fields {}{more}{tail}", rdra_short(name, 100)))
        }
        _ if short.len() == head.len() => error,
        _ => ::serde::de::Error::custom(::std::format!("{short}{tail}")),
    }
}

"#,
    ),
    (
        "rdra_short(",
        r#"/// `text`, cut after `most` characters.
fn rdra_short(text: &str, most: usize) -> ::std::borrow::Cow<'_, str> {
    match text.char_indices().nth(most) {
        ::core::option::Option::Some((cut, _)) => ::std::format!("{}…", &text[..cut]).into(),
        ::core::option::Option::None => text.into(),
    }
}

"#,
    ),
    (
        "RdraFields",
        r#"/// The fields of a DTO as the wire names them, and whether one can not be left out.
trait RdraFields {
    const FIELDS: &'static [(&'static str, bool)];
}

"#,
    ),
    (
        "rdra_closest(",
        r#"/// The name of a DTO, its fields, and why it refused a value.
type RdraRefusal<'a> = (&'a str, &'a [(&'a str, bool)], ::serde::de::value::Error);

/// Why `value` is none of the DTOs that refused it: the error of the closest, of which it lacks the
/// fewest fields and has the fewest others.
fn rdra_closest(value: &RdraJson, refusals: &[RdraRefusal]) -> ::std::string::String {
    let fields = match value {
        RdraJson::Object(fields) => fields.as_slice(),
        _ => return refusals.first().map(|(_, _, error)| error.to_string()).unwrap_or_default(),
    };
    let has = |name: &str| fields.iter().any(|(field, _)| field == name);
    let wrong = |of: &[(&str, bool)]| {
        of.iter().filter(|(name, needed)| *needed && !has(name)).count()
            + fields.iter().filter(|(field, _)| !of.iter().any(|(name, _)| name == field)).count()
    };
    let names: ::std::vec::Vec<&str> = refusals.iter().map(|(name, _, _)| *name).collect();
    let closest = refusals.iter().min_by_key(|(_, of, _)| wrong(of));
    closest.map_or_else(::std::string::String::new, |(name, _, error)| {
        ::std::format!("not one of {}; closest to {name}: {error}", names.join(", "))
    })
}

"#,
    ),
    (
        "RdraJson",
        r#"/// A JSON value that is kept to be read as one DTO after another.
enum RdraJson {
    Null,
    Bool(bool),
    Int(i64),
    Large(u64),
    Float(f64),
    Text(::std::string::String),
    List(::std::vec::Vec<RdraJson>),
    Object(::std::vec::Vec<(::std::string::String, RdraJson)>),
}

impl<'de> ::serde::Deserialize<'de> for RdraJson {
    fn deserialize<D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<Self, D::Error> {
        struct Json;
        impl<'de> ::serde::de::Visitor<'de> for Json {
            type Value = RdraJson;

            fn expecting(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str("a JSON value")
            }

            fn visit_unit<E>(self) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Null)
            }

            fn visit_none<E>(self) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Null)
            }

            fn visit_some<D: ::serde::Deserializer<'de>>(self, from: D) -> ::core::result::Result<RdraJson, D::Error> {
                ::serde::Deserialize::deserialize(from)
            }

            fn visit_bool<E>(self, value: bool) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Bool(value))
            }

            fn visit_i64<E>(self, value: i64) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Int(value))
            }

            fn visit_u64<E>(self, value: u64) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Large(value))
            }

            fn visit_f64<E>(self, value: f64) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Float(value))
            }

            fn visit_str<E>(self, value: &str) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Text(value.into()))
            }

            fn visit_string<E>(self, value: ::std::string::String) -> ::core::result::Result<RdraJson, E> {
                ::core::result::Result::Ok(RdraJson::Text(value))
            }

            fn visit_seq<A: ::serde::de::SeqAccess<'de>>(self, mut items: A) -> ::core::result::Result<RdraJson, A::Error> {
                let mut list = ::std::vec::Vec::new();
                while let ::core::option::Option::Some(item) = items.next_element()? {
                    list.push(item);
                }
                ::core::result::Result::Ok(RdraJson::List(list))
            }

            fn visit_map<A: ::serde::de::MapAccess<'de>>(self, mut map: A) -> ::core::result::Result<RdraJson, A::Error> {
                let mut fields = ::std::vec::Vec::new();
                while let ::core::option::Option::Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                ::core::result::Result::Ok(RdraJson::Object(fields))
            }
        }
        from.deserialize_any(Json)
    }
}

impl<'de> ::serde::de::IntoDeserializer<'de> for &'de RdraJson {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> ::serde::Deserializer<'de> for &'de RdraJson {
    type Error = ::serde::de::value::Error;

    fn deserialize_any<V: ::serde::de::Visitor<'de>>(self, visitor: V) -> ::core::result::Result<V::Value, Self::Error> {
        match self {
            RdraJson::Null => visitor.visit_unit(),
            RdraJson::Bool(value) => visitor.visit_bool(*value),
            RdraJson::Int(value) => visitor.visit_i64(*value),
            RdraJson::Large(value) => visitor.visit_u64(*value),
            RdraJson::Float(value) => visitor.visit_f64(*value),
            RdraJson::Text(value) => visitor.visit_borrowed_str(value),
            RdraJson::List(items) => visitor.visit_seq(::serde::de::value::SeqDeserializer::new(items.iter())),
            RdraJson::Object(fields) => visitor.visit_map(::serde::de::value::MapDeserializer::new(
                fields.iter().map(|(name, value)| (name.as_str(), value)),
            )),
        }
    }

    fn deserialize_option<V: ::serde::de::Visitor<'de>>(self, visitor: V) -> ::core::result::Result<V::Value, Self::Error> {
        match self {
            RdraJson::Null => visitor.visit_none(),
            value => visitor.visit_some(value),
        }
    }

    ::serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit unit_struct
        newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

"#,
    ),
    (
        "RdraInt",
        r#"/// An integer: any number whose value is one, `7.0` and `1e2` too, since other languages' JSON
/// readers do not tell them from `7` and `100`. `serde_json` can round a float past 2^53 / 10 to another integer, so one is
/// refused there.
struct RdraInt(i64);

impl<'de> ::serde::Deserialize<'de> for RdraInt {
    fn deserialize<D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<Self, D::Error> {
        struct Number;
        impl<'de> ::serde::de::Visitor<'de> for Number {
            type Value = RdraInt;

            fn expecting(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str("an integer")
            }

            fn visit_i64<E: ::serde::de::Error>(self, value: i64) -> ::core::result::Result<RdraInt, E> {
                ::core::result::Result::Ok(RdraInt(value))
            }

            fn visit_u64<E: ::serde::de::Error>(self, value: u64) -> ::core::result::Result<RdraInt, E> {
                i64::try_from(value).map(RdraInt).map_err(E::custom)
            }

            fn visit_f64<E: ::serde::de::Error>(self, value: f64) -> ::core::result::Result<RdraInt, E> {
                if value.fract() == 0.0 && value.abs() <= 900_719_925_474_099.0 {
                    ::core::result::Result::Ok(RdraInt(value as i64))
                } else {
                    ::core::result::Result::Err(E::custom("not an integer"))
                }
            }

            /// `serde_json` with `arbitrary_precision` gives a number as a map of its text.
            fn visit_map<A: ::serde::de::MapAccess<'de>>(self, mut map: A) -> ::core::result::Result<RdraInt, A::Error> {
                use ::serde::de::Error;
                let not = || A::Error::custom("not an integer");
                match map.next_entry::<::std::string::String, ::std::string::String>()? {
                    ::core::option::Option::Some((key, text)) if key == "$serde_json::private::Number" => match text.parse() {
                        ::core::result::Result::Ok(value) => self.visit_i64(value),
                        ::core::result::Result::Err(_) => self.visit_f64(text.parse().map_err(|_| not())?),
                    },
                    _ => ::core::result::Result::Err(not()),
                }
            }
        }
        // `deserialize_i64` would refuse a float that an enum of several DTOs has buffered.
        from.deserialize_any(Number)
    }
}

"#,
    ),
    (
        "\"rdra_int\"",
        r#"/// The error leaves out the value, which `serde` would quote.
fn rdra_int<'de, D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<i64, D::Error> {
    <RdraInt as ::serde::Deserialize>::deserialize(from)
        .map(|value| value.0)
        .map_err(|_| ::serde::de::Error::custom("not an integer"))
}

"#,
    ),
    (
        "\"rdra_int_or_null\"",
        r#"fn rdra_int_or_null<'de, D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<::core::option::Option<i64>, D::Error> {
    <::core::option::Option<RdraInt> as ::serde::Deserialize>::deserialize(from)
        .map(|value| value.map(|value| value.0))
        .map_err(|_| ::serde::de::Error::custom("not an integer"))
}

"#,
    ),
    (
        "\"rdra_marked\"",
        r#"/// The JSON value of a marked field. `serde` quotes a value of another type in its error.
fn rdra_marked<'de, T, D>(from: D) -> ::core::result::Result<T, D::Error>
where
    T: ::serde::Deserialize<'de>,
    D: ::serde::Deserializer<'de>,
{
    T::deserialize(from).map_err(|_| ::serde::de::Error::custom("a value of another JSON type"))
}

"#,
    ),
    (
        "RdraItem<",
        r#"/// An item of a list, which is an object like the DTO that holds it.
struct RdraItem<T>(T);

impl<'de, T: ::serde::Deserialize<'de> + RdraFields> ::serde::Deserialize<'de> for RdraItem<T> {
    fn deserialize<D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<Self, D::Error> {
        rdra_object(from).map(Self)
    }
}

"#,
    ),
    (
        "\"rdra_items\"",
        r#"fn rdra_items<'de, T, D>(from: D) -> ::core::result::Result<::std::vec::Vec<T>, D::Error>
where
    T: ::serde::Deserialize<'de> + RdraFields,
    D: ::serde::Deserializer<'de>,
{
    let items = <::std::vec::Vec<RdraItem<T>> as ::serde::Deserialize>::deserialize(from)?;
    ::core::result::Result::Ok(items.into_iter().map(|item| item.0).collect())
}

"#,
    ),
    (
        "\"rdra_items_or_null\"",
        r#"fn rdra_items_or_null<'de, T, D>(from: D) -> ::core::result::Result<::core::option::Option<::std::vec::Vec<T>>, D::Error>
where
    T: ::serde::Deserialize<'de> + RdraFields,
    D: ::serde::Deserializer<'de>,
{
    let items = <::core::option::Option<::std::vec::Vec<RdraItem<T>>> as ::serde::Deserialize>::deserialize(from)?;
    ::core::result::Result::Ok(items.map(|items| items.into_iter().map(|item| item.0).collect()))
}

"#,
    ),
    (
        "rdra_list(",
        r#"/// The items of `wire`, when `size` holds how many there are. The error of one names it by its place.
fn rdra_list<W, T>(
    wire: ::std::vec::Vec<W>,
    size: impl ::core::ops::RangeBounds<usize>,
    error: DtoError,
) -> ::core::result::Result<::std::vec::Vec<T>, DtoError>
where
    T: ::core::convert::TryFrom<W, Error = DtoError>,
{
    if !size.contains(&wire.len()) {
        return ::core::result::Result::Err(error);
    }
    (wire.into_iter().enumerate())
        .map(|(i, item)| {
            T::try_from(item).map_err(|of| DtoError {
                field: ::std::format!("{}[{i}].{}", error.field, of.field).into(),
                reason: of.reason,
            })
        })
        .collect()
}

"#,
    ),
    (
        "rdra_text(",
        r#"/// `text`, when it has no NUL, which PostgreSQL holds in no text, and `size` holds its number of characters.
fn rdra_text(text: ::std::string::String, size: impl ::core::ops::RangeBounds<usize>, error: DtoError) -> ::core::result::Result<::std::string::String, DtoError> {
    if text.contains('\0') {
        ::core::result::Result::Err(DtoError { reason: "holds a NUL character", ..error })
    } else if !size.contains(&text.chars().count()) {
        ::core::result::Result::Err(error)
    } else {
        ::core::result::Result::Ok(text)
    }
}

"#,
    ),
    (
        "rdra_segment\"",
        r#"/// The text of a path parameter, which holds no NUL.
fn rdra_segment<'de, D: ::serde::Deserializer<'de>>(from: D) -> ::core::result::Result<::std::string::String, D::Error> {
    let text = <::std::string::String as ::serde::Deserialize>::deserialize(from)?;
    if text.contains('\0') {
        ::core::result::Result::Err(::serde::de::Error::custom("holds a NUL character"))
    } else {
        ::core::result::Result::Ok(text)
    }
}

"#,
    ),
    (
        "rdra_digits(",
        r#"/// The integer `text` spells, in the one way a path spells it.
fn rdra_digits(text: &str, error: DtoError) -> ::core::result::Result<i64, DtoError> {
    match text.parse::<i64>() {
        ::core::result::Result::Ok(value) if value.to_string() == text => ::core::result::Result::Ok(value),
        _ => ::core::result::Result::Err(error),
    }
}

"#,
    ),
    (
        "rdra_parsed(",
        r#"/// The value `text` spells.
fn rdra_parsed<T: ::core::str::FromStr>(text: &str, error: DtoError) -> ::core::result::Result<T, DtoError> {
    text.parse().map_err(|_| error)
}

"#,
    ),
    (
        "rdra_owned::<",
        r#"/// The value `text` spells, which holds it.
fn rdra_owned<T: ::core::convert::TryFrom<::std::string::String>>(text: ::std::string::String, error: DtoError) -> ::core::result::Result<T, DtoError> {
    T::try_from(text).map_err(|_| error)
}

"#,
    ),
    (
        "rdra_scaled::<",
        r#"/// The number `text` spells, when it has at most `whole` digits before the point and `fraction` after it.
fn rdra_scaled<T: ::core::convert::TryFrom<::std::string::String>>(text: ::std::string::String, whole: usize, fraction: usize, error: DtoError) -> ::core::result::Result<T, DtoError> {
    let digits = text.trim_start_matches('-').trim_start_matches('0');
    let (before, after) = digits.split_once('.').unwrap_or((digits, ""));
    if before.len() <= whole && after.len() <= fraction {
        T::try_from(text).map_err(|_| error)
    } else {
        ::core::result::Result::Err(error)
    }
}

"#,
    ),
    (
        "rdra_within(",
        r#"/// `value`, when it is in `range`.
fn rdra_within(value: i64, range: impl ::core::ops::RangeBounds<i64>, error: DtoError) -> ::core::result::Result<i64, DtoError> {
    if range.contains(&value) {
        ::core::result::Result::Ok(value)
    } else {
        ::core::result::Result::Err(error)
    }
}

"#,
    ),
    (
        "rdra_between(",
        r#"/// `value`, when the number that its `text` spells is from `min` to `max`.
fn rdra_between<T>(
    value: T,
    text: fn(&T) -> &str,
    min: ::core::option::Option<&str>,
    max: ::core::option::Option<&str>,
    error: DtoError,
) -> ::core::result::Result<T, DtoError> {
    if min.is_some_and(|min| rdra_compare_decimals(text(&value), min).is_lt())
        || max.is_some_and(|max| rdra_compare_decimals(text(&value), max).is_gt())
    {
        ::core::result::Result::Err(error)
    } else {
        ::core::result::Result::Ok(value)
    }
}

"#,
    ),
    (
        "rdra_order(",
        r#"/// The order `by` gives two values, or `None` where one is null.
fn rdra_order<T: ?Sized>(
    left: ::core::option::Option<&T>,
    right: ::core::option::Option<&T>,
    by: impl ::core::ops::Fn(&T, &T) -> ::core::cmp::Ordering,
) -> ::core::option::Option<::core::cmp::Ordering> {
    ::core::option::Option::Some(by(left?, right?))
}

"#,
    ),
    (
        "rdra_spelled(",
        r#"/// `text`, when it has the format that `is` checks.
fn rdra_spelled(text: ::std::string::String, is: fn(&str) -> bool, error: DtoError) -> ::core::result::Result<::std::string::String, DtoError> {
    if is(&text) {
        ::core::result::Result::Ok(text)
    } else {
        ::core::result::Result::Err(error)
    }
}

"#,
    ),
    ("rdra_compare_decimals", COMPARE_DECIMALS),
];

/// `test` over the fields of `wire`, whose texts need not be of their types yet: it panics on none.
fn holds(test: &Test, fields: &[DtoField], domain: &str) -> String {
    let join = |tests: &[Test], with: &str| {
        let parts: Vec<String> = (tests.iter())
            .map(|t| format!("({})", holds(t, fields, domain)))
            .collect();
        parts.join(with)
    };
    let at = |i: usize| format!("wire.{}", ident(&fields[i].field.wire));
    match test {
        Test::Not(inner) => match **inner {
            Test::Null(i) => format!("{}.is_some()", at(i)),
            _ => format!("!({})", holds(inner, fields, domain)),
        },
        Test::And(tests) => join(tests, " && "),
        Test::Or(tests) => join(tests, " || "),
        Test::Null(i) => format!("{}.is_none()", at(*i)),
        Test::Compare {
            order,
            left,
            op,
            right,
        } => {
            let field = |i: usize| {
                let (at, nullable) = (at(i), fields[i].field.nullable);
                match (fields[i].wire, nullable) {
                    (Scalar::Int, false) if *order == DtoOrder::Decimal => {
                        format!("{OPTION}::Some({at}.to_string().as_str())")
                    }
                    (Scalar::Int, true) if *order == DtoOrder::Decimal => {
                        format!("{at}.map(|v| v.to_string()).as_deref()")
                    }
                    (Scalar::Int | Scalar::Bool, false) => format!("{OPTION}::Some(&{at})"),
                    (Scalar::Int | Scalar::Bool, true) => format!("{at}.as_ref()"),
                    (_, false) => format!("{OPTION}::Some({at}.as_str())"),
                    (_, true) => format!("{at}.as_deref()"),
                }
            };
            let right = match right {
                Operand::Field(i) => field(*i),
                Operand::Literal(text) => match order {
                    DtoOrder::Int | DtoOrder::Bool => format!("{OPTION}::Some(&{text})"),
                    DtoOrder::Decimal | DtoOrder::Text | DtoOrder::Time => {
                        format!("{OPTION}::Some({})", quoted(text))
                    }
                },
            };
            let by = match order {
                DtoOrder::Int | DtoOrder::Bool | DtoOrder::Text => {
                    "::core::cmp::Ord::cmp".to_string()
                }
                DtoOrder::Decimal => "rdra_compare_decimals".to_string(),
                DtoOrder::Time => format!(
                    "|a: &str, b: &str| a.parse::<{domain}::DateTime>().ok().cmp(&b.parse().ok())"
                ),
            };
            // `!=` holds where the two are not equal, null included.
            let (not, is) = match op {
                CmpOpModel::Lt => ("", "is_lt"),
                CmpOpModel::Le => ("", "is_le"),
                CmpOpModel::Gt => ("", "is_gt"),
                CmpOpModel::Ge => ("", "is_ge"),
                CmpOpModel::Ne | CmpOpModel::NotIn => ("!", "is_eq"),
                CmpOpModel::Eq | CmpOpModel::In => ("", "is_eq"),
            };
            format!(
                "{not}rdra_order({}, {right}, {by}).is_some_and(::core::cmp::Ordering::{is})",
                field(*left)
            )
        }
    }
}

fn wire_type(f: &DtoField) -> String {
    let ty = match f.wire {
        Scalar::Int => "i64",
        Scalar::Bool => "bool",
        _ => STRING,
    };
    optional(ty.to_string(), f)
}

fn field_type(f: &DtoField, domain: &str) -> String {
    let ty = match &f.field.ty {
        FieldType::Enum(name) | FieldType::Id(name) => format!("{domain}::{name}"),
        FieldType::Scalar(Scalar::Int) => "i64".to_string(),
        FieldType::Scalar(Scalar::Bool) => "bool".to_string(),
        FieldType::Scalar(Scalar::String) => STRING.to_string(),
        FieldType::Scalar(s) => format!("{domain}::{}", s.name()),
    };
    let ty = if f.marked() {
        format!("{domain}::Sensitive<{ty}>")
    } else {
        ty
    };
    optional(ty, f)
}

fn optional(ty: String, f: &DtoField) -> String {
    if f.field.nullable {
        format!("{OPTION}<{ty}>")
    } else {
        ty
    }
}

/// `#[allow(non_snake_case)]` before a type with a field the model spells otherwise.
fn allow_names(dto: &DtoDecl) -> &'static str {
    let fields = dto.fields.iter().map(|f| &f.field.wire);
    let mut names = fields.chain(dto.lists.iter().map(|l| &l.wire));
    if names.any(|name| name.chars().any(char::is_uppercase)) {
        "#[allow(non_snake_case)] // the model's spelling of a field\n"
    } else {
        ""
    }
}

fn print_dto(dto: &DtoDecl, domain: &str, out: &mut String) {
    let n = &dto.name;
    let wire = format!("{n}Wire");
    let mut lines = dto.doc.clone();
    lines.push(format!(
        "The DTO {}. serde reads and writes it as [`{wire}`], so a value read is checked.",
        dto.id
    ));
    out.push_str(&doc(&lines, ""));
    out.push_str(&format!(
        "#[derive(Debug, Clone, PartialEq, Eq, ::serde::Serialize)]\n#[serde(into = \"{wire}\")]\n{}pub struct {n} {{\n",
        allow_names(dto)
    ));
    for f in &dto.fields {
        out.push_str(&field_doc(f));
        out.push_str(&format!(
            "    pub {}: {},\n",
            ident(&f.field.wire),
            field_type(f, domain)
        ));
    }
    for list in &dto.lists {
        out.push_str(&list_doc(list));
        out.push_str(&format!(
            "    pub {}: {},\n",
            ident(&list.wire),
            list_type(list, "")
        ));
    }
    out.push_str("}\n\n");

    let marked = dto.fields.iter().any(DtoField::marked);
    out.push_str(&format!(
        "/// [`{n}`] as JSON holds it{}.\n#[derive({}Clone, PartialEq, Eq, {SERDE})]\n#[serde(deny_unknown_fields)]\n{}pub struct {wire} {{\n",
        if dto.redacts() {
            ", with the values of its marked fields bare"
        } else {
            ""
        },
        if marked { "" } else { "Debug, " },
        allow_names(dto)
    ));
    for f in &dto.fields {
        out.push_str(&field_doc(f));
        out.push_str(&rename(&f.field.wire, &ident(&f.field.wire), "    "));
        let with = match (f.wire, f.field.nullable, f.marked()) {
            (Scalar::Int, false, _) => Some("rdra_int"),
            (Scalar::Int, true, _) => Some("rdra_int_or_null"),
            (_, _, true) => Some("rdra_marked"),
            _ => None,
        };
        if let Some(with) = with {
            // `deserialize_with` would refuse a field left out.
            let default = if f.field.nullable { "default, " } else { "" };
            out.push_str(&format!(
                "    #[serde({default}deserialize_with = \"{with}\")]\n"
            ));
        }
        out.push_str(&format!(
            "    pub {}: {},\n",
            ident(&f.field.wire),
            wire_type(f)
        ));
    }
    for list in &dto.lists {
        out.push_str(&list_doc(list));
        out.push_str(&rename(&list.wire, &ident(&list.wire), "    "));
        out.push_str(match list.nullable {
            true => "    #[serde(default, deserialize_with = \"rdra_items_or_null\")]\n",
            false => "    #[serde(deserialize_with = \"rdra_items\")]\n",
        });
        out.push_str(&format!(
            "    pub {}: {},\n",
            ident(&list.wire),
            list_type(list, "Wire")
        ));
    }
    out.push_str("}\n\n");
    if marked {
        print_debug(&wire, dto, domain, out);
    }

    let names: String = (dto.wire_fields().iter())
        .map(|(name, needed)| format!("({}, {needed}), ", quoted(name)))
        .collect();
    out.push_str(&format!(
        "impl RdraFields for {wire} {{\n    const FIELDS: &'static [(&'static str, bool)] = &[{}];\n}}\n\n",
        names.trim_end_matches(", ")
    ));
    out.push_str(&format!(
        "impl<'de> ::serde::Deserialize<'de> for {n} {{\n    fn deserialize<D: ::serde::Deserializer<'de>>(from: D) -> {RESULT}<Self, D::Error> {{\n        let wire: {wire} = rdra_object(from)?;\n        wire.try_into().map_err(::serde::de::Error::custom)\n    }}\n}}\n\n"
    ));
    let place = if dto.is_empty() { "_" } else { "" };
    let read: String = dto
        .fields
        .iter()
        .map(|f| assign(&f.field.wire, read(f, domain)))
        .chain(dto.lists.iter().map(|l| assign(&l.wire, read_list(l))))
        .collect();
    let done = if dto.validated {
        format!("{}::validate(&dto).map(|()| dto)", validators::stem(dto))
    } else {
        format!("{RESULT}::Ok(dto)")
    };
    let body = if dto.checks.is_empty() {
        match dto.validated {
            false => format!("        {RESULT}::Ok(Self {{\n{read}        }})\n"),
            true => format!("        let dto = Self {{\n{read}        }};\n        {done}\n"),
        }
    } else {
        // Reading takes the texts out of `wire`.
        let checks: String = (dto.checks.iter())
            .map(|c| {
                format!(
                    "            (\n                {},\n                {},\n            ),\n",
                    holds(&c.holds, &dto.fields, domain),
                    error(&c.field, &c.reason())
                )
            })
            .collect();
        format!(
            "        let checks = [\n{checks}        ];\n        let dto = Self {{\n{read}        }};\n        match checks.into_iter().find(|(holds, _)| !holds) {{\n            {OPTION}::Some((_, error)) => {RESULT}::Err(error),\n            {OPTION}::None => {done},\n        }}\n"
        )
    };
    let or = match (dto.checks.is_empty(), dto.validated) {
        (true, false) => "",
        (false, false) => ", or that breaks its check",
        (true, true) => ", or what its validator says",
        (false, true) => ", or that breaks its check, or what its validator says",
    };
    out.push_str(&format!(
        "impl ::core::convert::TryFrom<{wire}> for {n} {{\n    type Error = DtoError;\n\n    /// The value of `wire`, or the first field that is not of its type{or}.\n    fn try_from({place}wire: {wire}) -> {RESULT}<Self, DtoError> {{\n{body}    }}\n}}\n\n"
    ));
    let write: String = (dto.fields.iter())
        .map(|f| assign(&f.field.wire, write(f)))
        .chain(dto.lists.iter().map(|l| assign(&l.wire, write_list(l))))
        .collect();
    out.push_str(&format!(
        "impl ::core::convert::From<{n}> for {wire} {{\n    /// The value as the wire holds it. It checks nothing.\n    fn from({place}dto: {n}) -> Self {{\n        Self {{\n{write}        }}\n    }}\n}}\n\n"
    ));
}

fn field_doc(f: &DtoField) -> String {
    if f.field.doc.is_empty() {
        format!("    /// The field `{}`.\n", f.field.wire)
    } else {
        doc(&f.field.doc, "    ")
    }
}

/// `#[serde(rename = ..)]` where serde would not spell the Rust name as `wire`.
fn rename(wire: &str, name: &str, indent: &str) -> String {
    if name.trim_start_matches("r#") == wire {
        String::new()
    } else {
        format!("{indent}#[serde(rename = {})]\n", quoted(wire))
    }
}

fn print_debug(wire: &str, dto: &DtoDecl, domain: &str, out: &mut String) {
    let shown: String = (dto.fields.iter())
        .map(|f| {
            let at = format!("self.{}", ident(&f.field.wire));
            let hidden = format!("{domain}::Sensitive::new(())");
            let value = match (f.marked(), f.field.nullable) {
                (false, _) => format!("&{at}"),
                (true, false) => format!("&{hidden}"),
                (true, true) => format!("&{at}.as_ref().map(|_| {hidden})"),
            };
            format!("            .field({}, {value})\n", quoted(&f.field.wire))
        })
        .chain(dto.lists.iter().map(|l| {
            let name = quoted(&l.wire);
            format!("            .field({name}, &self.{})\n", ident(&l.wire))
        }))
        .collect();
    out.push_str(&format!(
        "/// The values of the marked fields print as `[REDACTED]`.\nimpl {FMT}::Debug for {wire} {{\n    fn fmt(&self, f: &mut {FMT}::Formatter<'_>) -> {FMT}::Result {{\n        f.debug_struct(\"{wire}\")\n{shown}            .finish()\n    }}\n}}\n\n"
    ));
}

/// The line that sets the field to `value`; the short form where that is the same place.
fn assign(wire: &str, value: String) -> String {
    format!("            {}: {value},\n", ident(wire))
}

/// The expression of a `DtoError`.
fn error(field: &str, reason: &str) -> String {
    format!(
        "DtoError {{ field: {}.into(), reason: {} }}",
        quoted(field),
        quoted(reason)
    )
}

/// The list of the DTO, read from the wire's.
fn read_list(list: &ListDecl) -> String {
    let at = format!("wire.{}", ident(&list.wire));
    let of = |v: &str| {
        format!(
            "rdra_list({v}, {}, {})",
            span(list.min, list.max),
            error(&list.wire, &list.wrong_size())
        )
    };
    match list.nullable {
        false => format!("{}?", of(&at)),
        true => format!("{at}.map(|v| {}).transpose()?", of("v")),
    }
}

/// The list of the wire, written from the DTO's.
fn write_list(list: &ListDecl) -> String {
    let at = format!("dto.{}", ident(&list.wire));
    let of = |v: &str| format!("{v}.into_iter().map(::core::convert::Into::into).collect()");
    match list.nullable {
        false => of(&at),
        true => format!("{at}.map(|v| {})", of("v")),
    }
}

/// `1..=100`, `1..`, `..=100` or `..`.
fn span<T: std::fmt::Display>(min: Option<T>, max: Option<T>) -> String {
    let min = min.map_or(String::new(), |n| n.to_string());
    match max {
        Some(max) => format!("{min}..={max}"),
        None => format!("{min}.."),
    }
}

/// The field of the DTO, read from the wire's.
fn read(f: &DtoField, domain: &str) -> String {
    read_from(f, domain, format!("wire.{}", ident(&f.field.wire)))
}

/// The field of the DTO, read from the wire value `at`.
fn read_from(f: &DtoField, domain: &str, at: String) -> String {
    let because = |reason: &str| error(&f.field.wire, reason);
    let error = || because(&refusal(f));
    // What the check makes of the wire's value `v`, and whether it can refuse it.
    let (checked, fails) = match (&f.field.ty, f.wire) {
        (FieldType::Enum(_), _) => (format!("rdra_parsed(&{{v}}, {})", error()), true),
        (_, Scalar::Int | Scalar::Bool) => match &f.range {
            Some(range) => (
                format!(
                    "rdra_within({{v}}, {}, {})",
                    span(range.min.as_ref(), range.max.as_ref()),
                    because(&out_of_range(range))
                ),
                true,
            ),
            None => ("{v}".to_string(), false),
        },
        (_, Scalar::String) => {
            let size = span(f.detail.min_length.as_ref(), f.detail.length.as_ref());
            let mut text = format!("rdra_text({{v}}, {size}, {})", error());
            if let Some(format) = f.format {
                let error = because(&not_spelled(format));
                let is = text_format::rust(format).name;
                text += &format!(".and_then(|text| rdra_spelled(text, {is}, {error}))");
            }
            (text, true)
        }
        (_, scalar) => {
            let ty = format!("{domain}::{}", scalar.name());
            let parsed = match f.digits() {
                Some((whole, fraction)) => format!(
                    "rdra_scaled::<{ty}>({{v}}, {whole}, {fraction}, {})",
                    error()
                ),
                None => format!("rdra_owned::<{ty}>({{v}}, {})", error()),
            };
            let within = f.range.as_ref().map(|range| {
                let bound = |bound: &Option<Number>| match bound {
                    Some(n) => format!("{OPTION}::Some(\"{n}\")"),
                    None => format!("{OPTION}::None"),
                };
                format!(
                    ".and_then(|n| rdra_between(n, {ty}::as_str, {}, {}, {}))",
                    bound(&range.min),
                    bound(&range.max),
                    because(&out_of_range(range))
                )
            });
            (parsed + &within.unwrap_or_default(), true)
        }
    };
    let mut wraps = Vec::new();
    if let FieldType::Id(id) = &f.field.ty {
        wraps.push(format!("{domain}::{id}::from"));
    }
    if f.marked() {
        wraps.push(format!("{domain}::Sensitive::new"));
    }
    let of = |v: &str| {
        let checked = checked.replace("{v}", v);
        wraps.iter().fold(checked, |value, wrap| {
            if fails {
                format!("{value}.map({wrap})")
            } else {
                format!("{wrap}({value})")
            }
        })
    };
    match (f.field.nullable, fails) {
        (false, false) => of(&at),
        (false, true) => format!("{}?", of(&at)),
        (true, true) => format!("{at}.map(|v| {}).transpose()?", of("v")),
        // `Option::map` takes the function itself, as clippy asks.
        (true, false) => wraps
            .iter()
            .fold(at, |value, wrap| format!("{value}.map({wrap})")),
    }
}

/// The field of the wire, written from the DTO's.
fn write(f: &DtoField) -> String {
    write_from(f, format!("dto.{}", ident(&f.field.wire)))
}

fn write_from(f: &DtoField, at: String) -> String {
    let of = |v: &str| {
        let bare = if f.marked() {
            format!("{v}.into_exposed()")
        } else {
            v.to_string()
        };
        match (&f.field.ty, f.wire) {
            (FieldType::Id(_), Scalar::Int | Scalar::Bool) => format!("{bare}.get()"),
            (FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String), _) => bare,
            _ => format!("{bare}.to_string()"),
        }
    };
    if !f.field.nullable {
        return of(&at);
    }
    match of("v").as_str() {
        "v" => at,
        value => format!("{at}.map(|v| {value})"),
    }
}

fn print_api(op: &ApiDecl, binding: &DtoBinding, out: &mut String) {
    let mut lines = op.doc.clone();
    lines.push(format!("The operation of the API {}.", op.id));
    out.push_str(&doc(&lines, ""));
    let name = fn_ident(&op.id);
    if name == binding.package {
        out.push_str("#[allow(clippy::module_inception)] // the file has the API's name\n");
    }
    out.push_str(&format!("pub mod {name} {{\n"));
    let text = |v: &Option<String>| match v {
        Some(v) => format!("{OPTION}::Some({})", quoted(v)),
        None => format!("{OPTION}::None"),
    };
    let permissions: Vec<String> = op.permissions.iter().map(|p| quoted(p)).collect();
    for (what, name, ty, value) in [
        ("The API's id in the model.", "ID", "&str", quoted(&op.id)),
        ("The HTTP method.", "METHOD", "&str", quoted(&op.method)),
        (
            "The path, with its parameters as `{name}`.",
            "PATH",
            "&str",
            quoted(&op.path),
        ),
        (
            "The authentication scheme.",
            "AUTH",
            "::core::option::Option<&str>",
            text(&op.auth),
        ),
        (
            "Whether a repeated call is safe.",
            "IDEMPOTENCY",
            "::core::option::Option<&str>",
            text(&op.idempotency),
        ),
        (
            "Whether the caller waits for the result.",
            "MODE",
            "::core::option::Option<&str>",
            text(&op.mode),
        ),
        (
            "The permissions a caller needs.",
            "PERMISSIONS",
            "&[&str]",
            format!("&[{}]", permissions.join(", ")),
        ),
    ] {
        out.push_str(&format!(
            "    /// {what}\n    pub const {name}: {ty} = {value};\n"
        ));
    }
    if !op.path_params.is_empty() {
        print_path_params(op, &binding.domain, out);
    }
    for (what, name, dtos) in [
        ("The body of the request", "Request", &op.request),
        ("The body of the response", "Response", &op.response),
        ("The body of an error", "ErrorResponse", &op.error_response),
    ] {
        match dtos.as_slice() {
            [] => {}
            [one] => out.push_str(&format!(
                "\n    /// {what}.\n    pub type {name} = super::{one};\n"
            )),
            many => {
                out.push_str(&format!(
                    "\n    /// {what}: one of these. A value read is the first that takes it.\n    #[allow(clippy::enum_variant_names, clippy::large_enum_variant)] // named after the DTOs\n    #[derive(Debug, Clone, PartialEq, Eq, ::serde::Serialize)]\n    #[serde(untagged)]\n    pub enum {name} {{\n"
                ));
                for dto in many {
                    out.push_str(&format!(
                        "        /// [`super::{dto}`]\n        {dto}(super::{dto}),\n"
                    ));
                }
                out.push_str("    }\n");
                let tries: String = (many.iter())
                    .map(|dto| {
                        format!(
                            "                match <super::{dto} as ::serde::Deserialize>::deserialize(&value) {{\n                    {RESULT}::Ok(dto) => return {RESULT}::Ok(Self::{dto}(dto)),\n                    {RESULT}::Err(error) => ({}, <super::{dto}Wire as super::RdraFields>::FIELDS, error),\n                }},\n",
                            quoted(dto)
                        )
                    })
                    .collect();
                out.push_str(&format!(
                    "\n    impl<'de> ::serde::Deserialize<'de> for {name} {{\n        fn deserialize<D: ::serde::Deserializer<'de>>(from: D) -> {RESULT}<Self, D::Error> {{\n            let value = <super::RdraJson as ::serde::Deserialize>::deserialize(from)?;\n            let refusals = [\n{tries}            ];\n            {RESULT}::Err(::serde::de::Error::custom(super::rdra_closest(&value, &refusals)))\n        }}\n    }}\n"
                ));
            }
        }
    }
    out.push_str("}\n\n");
}

/// A path parameter as a Rust name: snake_case, with `_` for what no name holds.
/// `PathParams`, which holds each segment as the type its text has to spell. serde reads it from the
/// texts, through `PathTexts` where one of them has a type.
fn print_path_params(op: &ApiDecl, domain: &str, out: &mut String) {
    let mut names: Vec<String> = Vec::new();
    for p in &op.path_params {
        let mut name = path_param(&p.name);
        while names.contains(&name) {
            name.push('_');
        }
        names.push(name);
    }
    let params = || op.path_params.iter().zip(&names);
    let texts: String = params()
        .map(|(p, name)| {
            format!(
                "        /// The segment `{{{}}}`.\n{}        #[serde(deserialize_with = \"super::rdra_segment\")]\n        pub {name}: {STRING},\n",
                p.name,
                rename(&p.name, name, "        ")
            )
        })
        .collect();
    let derive = format!("    #[derive(Debug, Clone, PartialEq, Eq, {SERDE})]\n");
    if op.path_params.iter().all(|p| p.typed.is_none()) {
        out.push_str(&format!(
            "\n    /// The parameters in the path.\n{derive}    #[serde(deny_unknown_fields)]\n    pub struct PathParams {{\n{texts}    }}\n"
        ));
        return;
    }
    let typed: String = params()
        .map(|(p, name)| {
            let ty = (p.typed.as_ref()).map_or(STRING.to_string(), |f| field_type(f, domain));
            format!(
                "        /// The segment `{{{}}}`.\n        pub {name}: {ty},\n",
                p.name
            )
        })
        .collect();
    let read: String = params()
        .map(|(p, name)| {
            let at = format!("wire.{name}");
            let value = match &p.typed {
                None => at,
                Some(f) if f.wire == Scalar::Int => {
                    let error = error(&p.name, &PathParam::refusal(f));
                    read_from(f, domain, format!("rdra_digits(&{at}, {error})?"))
                }
                Some(f) => read_from(f, domain, at),
            };
            format!("                {name}: {value},\n")
        })
        .collect();
    let write: String = params()
        .map(|(p, name)| {
            let at = format!("path.{name}");
            let value = match &p.typed {
                None => at,
                Some(f) if f.wire == Scalar::Int => format!("{}.to_string()", write_from(f, at)),
                Some(f) => write_from(f, at),
            };
            format!("                {name}: {value},\n")
        })
        .collect();
    out.push_str(&format!(
        "\n    use super::*;\n\n    /// The parameters in the path.\n{derive}    #[serde(try_from = \"PathTexts\", into = \"PathTexts\")]\n    pub struct PathParams {{\n{typed}    }}\n\n    /// [`PathParams`] as the path holds them.\n{derive}    #[serde(deny_unknown_fields)]\n    pub struct PathTexts {{\n{texts}    }}\n\n    impl ::core::convert::TryFrom<PathTexts> for PathParams {{\n        type Error = DtoError;\n\n        /// The value of `wire`, or the first segment that is not of its type.\n        fn try_from(wire: PathTexts) -> {RESULT}<Self, DtoError> {{\n            {RESULT}::Ok(Self {{\n{read}            }})\n        }}\n    }}\n\n    impl ::core::convert::From<PathParams> for PathTexts {{\n        fn from(path: PathParams) -> Self {{\n            Self {{\n{write}            }}\n        }}\n    }}\n"
    ));
}

fn path_param(wire: &str) -> String {
    let mut name: String = snake(wire)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name.insert(0, '_');
    }
    ident(&name)
}
