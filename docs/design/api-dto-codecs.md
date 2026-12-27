# API-driven DTO codecs

<!-- derived-from ../language-reference.md#api-contracts -->
<!-- derived-from ../codegen.md#types -->
<!-- constrained-by ./code-check.md -->
<!-- constrained-by ../compatibility.md -->

Status: implemented for TypeScript, Rust and Go, experimental (2026-12-27). Not done yet: the
[later steps](#later-steps).

## Summary

A model declares the boundary of its HTTP APIs: `api` with a method and a path, `dto` with typed
fields, `request`, `response` and `error_response`, and `maps_field`. `export --kind openapi` and
`--kind json-schema` project it, but `codegen` printed only a flat record per DTO in `domain`, so
a service wrote what reads a request body by hand, and `check --code` could not see it drift.

`[code.<lang>] dto` names one more file that `codegen --code` writes: each DTO with what reads it
from JSON and writes it back, and each operation with its method, path and DTOs. The domain code
does not change and imports nothing of it.

| | TypeScript | Rust | Go |
|---|---|---|---|
| Written with | no library | `serde` | `encoding/json/v2` of the standard library |
| Needs | `allowImportingTsExtensions` in the tsconfig | `serde` with `derive` | Go 1.27 in `go.mod` |
| Reads by | `<Dto>.parse`, or as a [Standard Schema](https://standardschema.dev) | `Deserialize` | `UnmarshalJSON` |
| Says why not by | every wrong field | the first wrong field | every wrong field, or the first when a value has another JSON type |

## The wire

The three languages take and refuse the same JSON, but for the first two [limits](#limits). `crates/rdra-ish-cli/tests/codegen_dto.rs`
gives each of them the same 48 requests.

| Model | JSON | Checked |
|---|---|---|
| `Int` | integer, written without a point or an exponent | TypeScript refuses one past 2^53 - 1, Rust and Go one past 64 bits |
| `String`, `String(n)` | string, without half a surrogate pair | at most `n` characters, counted as code points, as JSON Schema and PostgreSQL count them |
| `Bool` | boolean | |
| `Money`, `Decimal` | decimal text, `"1200.50"` | the parser of the domain code |
| `Decimal(p, s)` | decimal text | at most `p - s` digits before the point and `s` after it, as `numeric(p, s)` holds |
| `Date`, `DateTime` | text | the parser of the domain code, so February 30 is refused |
| `Enum(..)`, a variation | the model's spelling | one of the values |
| a field `maps_field` ties to a key | the key's value | read into the key's id type, `OrderId` |
| `@null` | `null`, or left out | written as `null` |
| `@personal`, `@secret` | the bare value | read into `Sensitive` |
| a field the DTO lacks | refused | |
| several DTOs for one body | one of them | the first that takes the value |

Only an object is a DTO. The `Deserialize` that serde derives takes an array of the values too, so the Rust
one is written out.

An error holds no value of a marked field, in any language. `serde`'s own errors quote a value of
another JSON type, so a marked field in Rust is read by a function that drops it, and Go's
`DtoError` replaces the errors of `encoding/json/v2`. A name that is not a field is shown.

## Decisions

### No library in TypeScript

The proposal was Zod. The parsers of scalars, ids and value sets are in `domain.ts` already,
which leaves a library the presence of fields, text lengths, unknown fields and the wrapping of
marked values. One DTO of 11 fields was written six ways and run on Node 22 (one run each on a
4-core container, so read the numbers as orders of magnitude):

| | min + gzip | Reads per second |
|---|---|---|
| no library | 1.8 KB | 2.5 million |
| Valibot 1.6 | 3.0 KB | 0.4 million |
| TypeBox 1.4 | 42.6 KB | 1.2 million, without the id types |
| Zod 4.6 | 92.5 KB | 0.9 million |
| Effect 4.2 | 122 KB | 0.2 million |
| ArkType 3.0 | 128 KB | 1.1 million |

All six refused the same requests. Valibot's errors held the refused value, and so did those of
`z.enum` in Zod 3. Zod counted `.max(n)` in UTF-16 units up to 4.0.0 and in code points in 4.6.7.
Ajv makes no domain types, and typia needs a compiler of its own.

Each DTO is a Standard Schema, an interface that needs no dependency. Hono, tRPC and oRPC took a
validator of this form as it is, and Fastify with a small adapter. What is lost is the composition
of schemas (`.extend`, `.pick`), which a generated file has no use for, and the plugins for one
library alone. The reader is ours to keep right, so CI compares it with a Zod schema written by
hand, on every pair of the test's requests.

### `encoding/json/v2` in Go

The owner chose v2 with a minimum version over code that also builds on Go 1.21. The checks are in
`UnmarshalJSON` and not in a `Validate` method: nobody can forget to call it, and a field left out
stays apart from one that is `0` or `false`.

`encoding/json` alone takes `"EMAIL"` for `email`, the last of two fields of one name, and text that is
not UTF-8. v2 refuses all three and reads into a struct once. Over it, go-playground/validator, ozzo-validation and
jsonschema each doubled the time or more and refused nothing further.

`codegen --code` and `check --code` stop when `go.mod` asks for less than Go 1.27. The domain code
builds on Go 1.21 as before. The DTOs are a package of their own, since `domain` has a type per DTO too.
The domain package has the name `domain` in the file whatever its own is, so that a package `data` or
`errors` meets no local of a function. A field `marshalJSON` is refused: the type has that method.
A caller on `encoding/json`, Gin, Echo or sonic reads them through `UnmarshalJSON`.

### `@null` can be left out

The proposal was a field that must be present and may be `null`. The language reference says that
`@null` makes a field optional, and OpenAPI and JSON Schema leave it out of `required`, so that
would have broken published specifications. A reader takes both, and a writer always writes the field.

### The DTO type of the file is its own

The proposal mapped the wire into the DTO records of `domain`. Those hold bare values: an
`Int` for an id and a `String` for a marked field. The file's own type has `OrderId` and
`Sensitive<String>`, so what a use case takes is what the reader gives. The records stay in `domain` as
they were.

### `[code.rust] serde` stays

`serde = true` derives on the domain types. It is independent of `dto`, which works with or without it.

## Alternatives

- **The schemas in `domain`.** The domain code would have the policy of one wire: unknown fields
  and path parameters.
- **A generator that reads the OpenAPI export.** It cannot name `OrderId` or `Sensitive`, and it is a second
  tool outside `check --code`. The export stays the specification for others.

## Limits

- A `DateTime` without seconds (`2026-11-07T09:00Z`) is refused in Rust and taken in TypeScript and Go,
  because the parsers of the domain code differ.
- TypeScript reads what `JSON.parse` left, so it cannot see that an integer was written `7.0` or that a
  field was given twice: it takes the number, and the last field. Rust and Go refuse both. Rust also
  refuses `-0`, which `serde_json` reads as a float.
- In Go, `log/slog` and `encoding/json` print a DTO inside a slice, a map or a struct as its JSON, with
  the values of its marked fields. `LogValue` is called for a DTO that is itself the logged value.
- The language has no query parameters, headers or status codes, and no DTO in a DTO or list of them.
- `dto` needs `domain`, and not `adapter`.
- No route is generated: the contracts hold what a framework needs to declare one.

## Later steps

- OpenAPI and JSON Schema still say `number` for `Money` and `Decimal`, and the code writes text.
  Saying `string` there changes the exports, so it is a change of its own.
- `codegen --format json` does not list the operations.
- `check` does not warn when `maps_field` ties a field to a column of another type. The field then
  keeps its own type.
