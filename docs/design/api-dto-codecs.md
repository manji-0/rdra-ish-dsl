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
| Reads by | `<Dto>.parse`, `<Dto>.parseJson`, or as a [Standard Schema](https://standardschema.dev) | `Deserialize` | `UnmarshalJSON` |
| Says why not by | every wrong field | the first wrong field | every wrong field, or the first when a value has another JSON type |

## The wire

The three languages take and refuse the same JSON, but for the [limits](#limits). `crates/rdra-ish-cli/tests/codegen_dto.rs`
gives each of them the same 61 requests.

| Model | JSON | Checked |
|---|---|---|
| `Int` | a number whose value is an integer: `7`, and also `7.0` and `-0` | TypeScript refuses one past 2^53 - 1, Rust and Go one past 64 bits |
| `String`, `String(m..n)` | string, without a NUL character or half a surrogate pair | `m` to `n` characters, counted as code points, as JSON Schema and PostgreSQL count them |
| `Bool` | boolean | |
| `Money`, `Decimal` | decimal text, `"1200.50"`, as OpenAPI and JSON Schema say | the parser of the domain code |
| `Decimal(p, s)` | decimal text | at most `p - s` digits before the point and `s` after it, as `numeric(p, s)` holds |
| `@range(a..b)` | | by value, both ends included; the error says the range and not the value |
| `@format(..)` | | the grammar of the [format](../language-reference.md#text-formats), in one pass |
| `Date`, `DateTime` | text | the parser of the domain code, so February 30, the year 0000 and the offset `+16:00` are refused |
| `Enum(..)`, a variation | the model's spelling | one of the values |
| a field `maps_field` ties to a key | the key's value | read into the key's id type, `OrderId` |
| a field `maps_field` ties to a column | | the `@range`, the length and the `@format` of the column as well |
| `List(D, m..n)` | an array | `m` to `n` items, each a `D` |
| a `{param}` `maps_field` ties to a column | text of a path | as a field tied to it; an integer in its one spelling, not `007` or `7.0` |
| `@null` | `null`, or left out | written as `null` |
| `@check(..)` on a field | | once every field is right; a null operand meets no comparison but `!=`, as in a rule |
| `@personal`, `@secret` | the bare value | read into `Sensitive` |
| a field the DTO lacks | refused | |
| several DTOs for one body | one of them | the first that takes the value |

Only an object is a DTO. In TypeScript `parse` takes any value, and refuses a `Map`, a `FormData` or a `Promise`
nobody awaited: they have no fields of their own, and read as a DTO whose fields are all left out. The `Deserialize` that serde derives takes an array of the values too, so the Rust
one is written out.

An error holds no value of a marked field, in any language. `serde`'s own errors quote a value of
another JSON type, so a marked field in Rust is read by a function that drops it, and Go's
`DtoError` replaces the errors of `encoding/json/v2`. A name that is not a field is shown, up to 100
characters: a request can hold a megabyte of one, and its refusal goes to the client and to logs. In Rust the text is
`serde`'s own, so the reader cuts what comes before the names `serde` expected at 150 characters, which bounds a value of
another JSON type too. The path of a field given twice stops at 20 steps in TypeScript.

Each language names the first ten fields that are not of the DTO. `serde` stops at one, so the Rust reader goes on through the
names of the object once it is refused: `` unknown fields `a`, `b`, expected .. ``. TypeScript and Go name the other wrong fields beside them.

Where a body is one of several DTOs, the error is that of the closest one: the body lacks the fewest of its fields and has the
fewest others. Of two as close, TypeScript and Go take the one with fewer faults, and Rust, which knows the first
fault alone, the first in the contract. `serde`'s own `untagged` drops every error, so the Rust reader keeps the JSON itself and
reads each DTO from it.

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

The owner asked to attack the generated reader and to move to Zod or ArkType if it did not hold. The
three read the same 1,452 values, 121 for each field type, and the same objects and texts (2026-12-27, Zod 4.6.7,
ArkType 3.0.11, with the types each has for this, `z.iso.date()` and `string.date.iso` among them):

| | Generated | Zod | ArkType |
|---|---|---|---|
| `7.654` or `1000` for `Decimal(5, 2)` | refused | needs a refinement | needs a refinement |
| a NUL, half a surrogate pair | refused | taken | taken |
| `2026-W01-1` for a date, 2^53 for an integer | refused | refused | taken |
| five emoji for `String(5)` | taken | taken | refused |
| a field given twice in the text | refused by `parseJson` | taken | taken |
| `[]`, for fields that can all be left out | refused | refused | taken |
| a `Map` or a `Promise` for the same | refused | taken | taken |

The attack found six faults in the reader, and each took a few lines to fix. With a library the digits, the NUL and
the repeated names would still be code of ours. 200,000 random texts with nested, escaped and repeated names gave the
answer of a second JSON reader each time. So the file stays without a library.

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

### Integers are read by value

JSON Schema calls `7.0` an integer, some writers print one so, and `JSON.parse` leaves no trace of it. Rust and Go
refused it at first, and Rust `-0` too. Reading by value gives one answer without a scan of the text
in TypeScript.

### A NUL character is no text

PostgreSQL refuses U+0000 in any text, so a request with one got past the reader and failed at the insert. SQLite stores
it, but `length` and other functions stop there. The readers refuse it in every string field, bounded or not,
and in a path parameter, where it comes as `%00`. Other control characters are text to both databases.

OpenAPI and JSON Schema do not say so. It would take a `pattern` on every string, and some generators
read a pattern in a dialect of their own, for a character no client means to send.

### `parseJson` in TypeScript

`parse` takes a value, as frameworks give one. `parseJson` takes the text, where a field given twice still
shows. Two readers of one request that keep different ones of the two can be played against each other.

### `Wire()` in Go

`log/slog` calls `LogValue` for a value it logs, and `encoding/json` for one inside a slice or a map. A DTO whose
`MarshalJSON` wrote the marked values bare put them in the log that way. A DTO now marshals its marked fields as
`"[REDACTED]"`, as it does in TypeScript and as the records of `domain` do, and `Wire()` gives what to write. Every DTO has it, so a mark added later changes no response that is written through it.
In Rust `Serialize` writes the values, since a web framework calls it on the value; loggers use `Debug`,
which redacts.

### A service's own validators

A model cannot say everything of a request: that a note holds no link, that an address is of one company.
`validate = ["CreateOrderRequest"]` names the DTOs with a validator that the service writes. Three forms were
weighed:

| Form | Why not, or why |
|---|---|
| A function that combines a DTO with a check, called where the DTO is used | `CreateOrderContract` and `serde` still give the reader without it, and nothing shows a handler that forgot |
| A method the reader looks for (Go), a trait (Rust) | No one form serves the three languages, and Go would pass over a method of the wrong signature in silence |
| A file per DTO that the generated reader calls | Chosen. Every way to read goes through it, and a missing or a wrong function does not compile |

The table names each DTO, since most need no validator. The file is one that `codegen --code` writes once, as the
[skeletons](./codegen-skeletons.md#the-choices) are, and is beside the DTOs' file because Go needs it in the package.

- It is called last, on the DTO and not on its JSON, so it repeats no check and sees a marked value only by `expose`.
- A union of bodies still takes the first DTO that accepts the value, so a refusal by a validator, like one by a
  `@check`, passes the value to the next DTO.
- It returns the errors the reader returns. It is not `async` and gets no context: a rule on a row has to run in
  the transaction of the use case. It changes no value, so what is written is what was read.
- `Wire`, `encode` and `Serialize` do not call it, as they check nothing.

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

### `@check` waits for the fields

A `@check` compares values, so it runs once each field has its type. An error names the field the
check is on and quotes the expression, which holds names and literals of the model and no value.
Numbers compare by value and times by instant, with code the file holds itself: the domain package
compares two values of one type, and a check may compare an `Int` with a `Decimal`, or two id types.
In TypeScript and Go a function tests the nulls, not the condition itself: written out,
`a == null or a != b` tests `a` for null twice, which `go vet` refuses, and `a == null and b > a` does
not compile in TypeScript, where `a` has no value left to compare.

A check that reads `now` has no answer in a reader. `check` warns of it, and of a
comparison of a field with itself or of two value sets that share no value (`DtoCheckNotRead`).

## Alternatives

- **The schemas in `domain`.** The domain code would have the policy of one wire: unknown fields
  and path parameters.
- **A generator that reads the OpenAPI export.** It cannot name `OrderId` or `Sensitive`, and it is a second
  tool outside `check --code`. The export stays the specification for others.

## Limits

- TypeScript refuses an integer past 2^53 - 1, since its `number` holds none exactly. Rust and Go
  take 64 bits: a service in them can have such ids, and refusing them would only move the loss.
- A framework that calls `JSON.parse` itself, as those that take a Standard Schema do, hands on the last of two
  fields of one name, and nothing after it can tell. `parseJson` reads the text and refuses them.
- Rust refuses an integer written with a point or an exponent past 2^53 / 10, about 9 * 10^14.
  `serde_json` read `9007199254740991.0` as `9007199254740990`, and a visitor sees only that.
- `serde` names no field for a value of another JSON type, and no place in a list for one or for a field left out.
- The language has no query parameters, headers or status codes. A DTO holds another only in a list, and a list holds
  only DTOs.
- `dto` needs `domain`, and not `adapter`.
- No route is generated: the contracts hold what a framework needs to declare one.

## Later steps

- `codegen --format json` does not list the operations.
- `check` warns when `maps_field` ties a field to a column of another type only where the column has a
  value condition (`DtoConditionNotInherited`). The field keeps its own type.
