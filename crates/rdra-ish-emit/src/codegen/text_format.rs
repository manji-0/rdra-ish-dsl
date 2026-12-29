//! What the generated code checks a `@format(..)` by: one function per format and language, each
//! one pass over the text without a regular expression where that is slower. They take what
//! [`TextFormat::takes`] takes.

use rdra_ish_core::model::TextFormat;

use super::ir::{DomainModel, Expr};
use super::limit::Limit;

/// A function of the generated code, by the name its callers write.
#[derive(Clone, Copy)]
pub(super) struct Check {
    pub name: &'static str,
    pub code: &'static str,
}

/// The formats that the conditions of the functions of `domain` check.
pub(super) fn checked(domain: &DomainModel) -> impl Iterator<Item = TextFormat> + '_ {
    TextFormat::ALL.into_iter().filter(|format| {
        let checks = |c: &Expr| {
            matches!(c, Expr::Takes { column, .. }
                if matches!(&column.limit, Limit::Text { format: Some(f), .. } if f == format))
        };
        (domain.fns.iter()).any(|f| f.conditions.iter().any(|c| checks(&c.expr)))
    })
}

pub(super) fn ts(format: TextFormat) -> Check {
    match format {
        TextFormat::Email => Check {
            name: "$isEmail",
            code: r#"/** Whether `text` is an email address as the HTML standard defines one for `<input type="email">`. */
function $isEmail(text: string): boolean {
  const at = text.indexOf("@");
  const label = (part: string): boolean => /^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?$/.test(part);
  if (at < 1 || /[^a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]/.test(text.slice(0, at))) return false;
  // One label at a time: a text of millions of dots makes no array of them.
  let from = at + 1;
  for (let dot = text.indexOf(".", from); dot >= 0; dot = text.indexOf(".", from)) {
    if (!label(text.slice(from, dot))) return false;
    from = dot + 1;
  }
  return label(text.slice(from));
}

"#,
        },
        TextFormat::Uuid => Check {
            name: "$isUuid",
            code: r#"/** Whether `text` is a UUID of RFC 9562, in either case: one of its versions and its variant, or the nil or the max UUID. */
function $isUuid(text: string): boolean {
  return (
    text.length === 36 &&
    (/^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(text) ||
      /^(?:0{8}-0{4}-0{4}-0{4}-0{12}|f{8}-f{4}-f{4}-f{4}-f{12})$/i.test(text))
  );
}

"#,
        },
        TextFormat::Guid => Check {
            name: "$isGuid",
            code: r#"/** Whether `text` is 32 hex digits, in either case, as a UUID groups them. */
function $isGuid(text: string): boolean {
  return text.length === 36 && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text);
}

"#,
        },
        TextFormat::Ulid => Check {
            name: "$isUlid",
            code: r#"/** Whether `text` is a ULID, in either case: 128 bits in Crockford's base 32. */
function $isUlid(text: string): boolean {
  return text.length === 26 && /^[0-7][0-9a-hjkmnp-tv-z]{25}$/i.test(text);
}

"#,
        },
        TextFormat::Base64 => Check {
            name: "$isBase64",
            code: r#"/** Whether `text` is base64 with its padding (RFC 4648, section 4), and no bit is set past the last byte. */
function $isBase64(text: string): boolean {
  if (text.length % 4 !== 0) return false;
  const pad = text.endsWith("==") ? 2 : text.endsWith("=") ? 1 : 0;
  const last = pad === 0 || (pad === 1 ? "AEIMQUYcgkosw048" : "AQgw").includes(text.charAt(text.length - pad - 1));
  // A search for one other character: a repeated group would need a stack as long as the text.
  return last && !/[^A-Za-z0-9+/]/.test(pad === 0 ? text : text.slice(0, -pad));
}

"#,
        },
    }
}

pub(super) fn rust(format: TextFormat) -> Check {
    match format {
        TextFormat::Email => Check {
            name: "rdra_is_email",
            code: r##"/// Whether `text` is an email address as the HTML standard defines one for `<input type="email">`.
fn rdra_is_email(text: &str) -> bool {
    let atom = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    text.split_once('@')
        .is_some_and(|(local, domain)| !local.is_empty() && local.bytes().all(atom) && domain.split('.').all(label))
}

"##,
        },
        TextFormat::Uuid => Check {
            name: "rdra_is_uuid",
            code: r##"/// Whether `text` is a UUID of RFC 9562, in either case: one of its versions and its variant, or the nil or the max UUID.
fn rdra_is_uuid(text: &str) -> bool {
    let bytes = text.as_bytes();
    let all = |digit: u8| bytes.iter().all(|b| *b == b'-' || b.to_ascii_lowercase() == digit);
    // Four hyphens in their places, and hex digits beside them: without a branch per byte.
    let (held, hyphens) = bytes.iter().fold((true, 0), |(held, n), b| (held & (b.is_ascii_hexdigit() | (*b == b'-')), n + u8::from(*b == b'-')));
    bytes.len() == 36
        && held
        && hyphens == 4
        && [8, 13, 18, 23].iter().all(|at| bytes[*at] == b'-')
        && (matches!((bytes[14], bytes[19]), (b'1'..=b'8', b'8' | b'9' | b'a' | b'b' | b'A' | b'B')) || all(b'0') || all(b'f'))
}

"##,
        },
        TextFormat::Guid => Check {
            name: "rdra_is_guid",
            code: r##"/// Whether `text` is 32 hex digits, in either case, as a UUID groups them.
fn rdra_is_guid(text: &str) -> bool {
    let bytes = text.as_bytes();
    // Four hyphens in their places, and hex digits beside them: without a branch per byte.
    let (held, hyphens) = bytes.iter().fold((true, 0), |(held, n), b| (held & (b.is_ascii_hexdigit() | (*b == b'-')), n + u8::from(*b == b'-')));
    bytes.len() == 36 && held && hyphens == 4 && [8, 13, 18, 23].iter().all(|at| bytes[*at] == b'-')
}

"##,
        },
        TextFormat::Ulid => Check {
            name: "rdra_is_ulid",
            code: r##"/// Whether `text` is a ULID, in either case: 128 bits in Crockford's base 32.
fn rdra_is_ulid(text: &str) -> bool {
    let digit = |b: u8| b.is_ascii_alphanumeric() & !matches!(b.to_ascii_uppercase(), b'I' | b'L' | b'O' | b'U');
    text.len() == 26 && text.as_bytes()[0] <= b'7' && text.bytes().fold(true, |held, b| held & digit(b))
}

"##,
        },
        TextFormat::Base64 => Check {
            name: "rdra_is_base64",
            code: r##"/// Whether `text` is base64 with its padding (RFC 4648, section 4), and no bit is set past the last byte.
fn rdra_is_base64(text: &str) -> bool {
    let (body, last) = match text.as_bytes() {
        [body @ .., b'=', b'='] => (body, "AQgw"),
        [body @ .., b'='] => (body, "AEIMQUYcgkosw048"),
        body => (body, ""),
    };
    let digit = |b: &u8| b.is_ascii_alphanumeric() | (*b == b'+') | (*b == b'/');
    text.len() & 3 == 0
        && (last.is_empty() || body.last().is_some_and(|b| last.as_bytes().contains(b)))
        // Without a branch per byte, so that the compiler checks many at once.
        && body.chunks(64).all(|part| part.iter().fold(true, |held, b| held & digit(b)))
}

"##,
        },
    }
}

/// Under the names of the domain package; [`go_dto`] has those of the DTO file. None needs an
/// import.
pub(super) fn go(format: TextFormat) -> Check {
    match format {
        TextFormat::Email => Check {
            name: "isEmailText",
            code: r#"// isEmailText reports whether s is an email address as the HTML standard defines one for
// <input type="email">.
func isEmailText(s string) bool {
	at := 0
	for ; at < len(s) && s[at] != '@'; at++ {
		switch b := s[at]; {
		case '0' <= b && b <= '9', 'a' <= b|0x20 && b|0x20 <= 'z':
		default:
			switch b {
			case '.', '!', '#', '$', '%', '&', '\'', '*', '+', '/', '=', '?', '^', '_', '`', '{', '|', '}', '~', '-':
			default:
				return false
			}
		}
	}
	if at == 0 || at == len(s) {
		return false
	}
	start := at + 1
	for i := start; i <= len(s); i++ {
		if i == len(s) || s[i] == '.' {
			if i == start || i-start > 63 || s[start] == '-' || s[i-1] == '-' {
				return false
			}
			start = i + 1
			continue
		}
		if b := s[i]; (b < '0' || b > '9') && (b|0x20 < 'a' || b|0x20 > 'z') && b != '-' {
			return false
		}
	}
	return true
}

"#,
        },
        TextFormat::Uuid => Check {
            name: "isUuidText",
            code: r#"// isUuidText reports whether s is a UUID of RFC 9562, in either case: one of its versions and its
// variant, or the nil or the max UUID.
func isUuidText(s string) bool {
	if len(s) != 36 {
		return false
	}
	zeros, fs := 0, 0
	for i := 0; i < len(s); i++ {
		b := s[i]
		switch {
		case i == 8 || i == 13 || i == 18 || i == 23:
			if b != '-' {
				return false
			}
		case b == '0':
			zeros++
		case b|0x20 == 'f':
			fs++
		case (b < '1' || b > '9') && (b|0x20 < 'a' || b|0x20 > 'e'):
			return false
		}
	}
	version, variant := s[14], s[19]|0x20
	of := '1' <= version && version <= '8' && (variant == '8' || variant == '9' || variant == 'a' || variant == 'b')
	return of || zeros == 32 || fs == 32
}

"#,
        },
        TextFormat::Guid => Check {
            name: "isGuidText",
            code: r#"// isGuidText reports whether s is 32 hex digits, in either case, as a UUID groups them.
func isGuidText(s string) bool {
	if len(s) != 36 {
		return false
	}
	for i := 0; i < len(s); i++ {
		b := s[i]
		if i == 8 || i == 13 || i == 18 || i == 23 {
			if b != '-' {
				return false
			}
		} else if (b < '0' || b > '9') && (b|0x20 < 'a' || b|0x20 > 'f') {
			return false
		}
	}
	return true
}

"#,
        },
        TextFormat::Ulid => Check {
            name: "isUlidText",
            code: r#"// isUlidText reports whether s is a ULID, in either case: 128 bits in Crockford's base 32.
func isUlidText(s string) bool {
	if len(s) != 26 || s[0] > '7' {
		return false
	}
	for i := 0; i < len(s); i++ {
		b := s[i] | 0x20
		letter := 'a' <= b && b <= 'z' && b != 'i' && b != 'l' && b != 'o' && b != 'u'
		if !letter && (s[i] < '0' || s[i] > '9') {
			return false
		}
	}
	return true
}

"#,
        },
        TextFormat::Base64 => Check {
            name: "isBase64Text",
            code: r#"// isBase64Text reports whether s is base64 with its padding (RFC 4648, section 4), and no bit is
// set past the last byte.
func isBase64Text(s string) bool {
	if len(s)%4 != 0 {
		return false
	}
	end, spare := len(s), byte(0)
	if end > 0 && s[end-1] == '=' {
		end, spare = end-1, 0b11
		if s[end-1] == '=' {
			end, spare = end-1, 0b1111
		}
	}
	var last byte
	for i := 0; i < end; i++ {
		switch b := s[i]; {
		case 'a' <= b && b <= 'z':
			last = b - 'a' + 26
		case 'A' <= b && b <= 'Z':
			last = b - 'A'
		case '0' <= b && b <= '9':
			last = b - '0' + 52
		case b == '+':
			last = 62
		case b == '/':
			last = 63
		default:
			return false
		}
	}
	return last&spare == 0
}

"#,
        },
    }
}

/// [`go`] under the names of the DTO file, whose own have the prefix `rdra`.
pub(super) fn go_dto(format: TextFormat) -> (&'static str, String) {
    let Check { name, code } = go(format);
    let own = match format {
        TextFormat::Email => "rdraIsEmail",
        TextFormat::Uuid => "rdraIsUuid",
        TextFormat::Guid => "rdraIsGuid",
        TextFormat::Ulid => "rdraIsUlid",
        TextFormat::Base64 => "rdraIsBase64",
    };
    (own, code.replace(name, own))
}
