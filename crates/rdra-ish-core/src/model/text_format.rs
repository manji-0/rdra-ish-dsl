//! `@format(..)`: what the text of a column or a DTO field spells.

use super::TypeDetail;

/// What `@format(..)` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFormat {
    /// An email address, by the grammar of HTML's `<input type="email">`.
    Email,
    /// A UUID of RFC 9562: one of its versions and its variant, or the nil or the max UUID.
    Uuid,
    /// 32 hex digits as a UUID groups them, of any version and variant: some of Microsoft's GUIDs
    /// have another.
    Guid,
    /// A ULID: 128 bits in Crockford's base 32.
    Ulid,
    /// Base64 of RFC 4648, section 4, with its padding, in the one spelling of the bytes.
    Base64,
}

/// The characters of a UUID as text.
pub const UUID_LENGTH: usize = 36;
/// The characters of a ULID.
pub const ULID_LENGTH: usize = 26;

impl TextFormat {
    pub const ALL: [Self; 5] = [
        Self::Email,
        Self::Uuid,
        Self::Guid,
        Self::Ulid,
        Self::Base64,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        (Self::ALL.into_iter()).find(|format| format.as_str() == name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TextFormat::Email => "email",
            TextFormat::Uuid => "uuid",
            TextFormat::Guid => "guid",
            TextFormat::Ulid => "ulid",
            TextFormat::Base64 => "base64",
        }
    }

    /// `@format(email)`, as the model writes it.
    pub fn display(self) -> String {
        format!("@format({})", self.as_str())
    }

    pub fn words(self) -> &'static str {
        match self {
            TextFormat::Email => "an email address",
            TextFormat::Uuid => "a UUID",
            TextFormat::Guid => "a GUID",
            TextFormat::Ulid => "a ULID",
            TextFormat::Base64 => "base64 text",
        }
    }

    /// The regular expression of the format, that JavaScript, Go, Rust and PostgreSQL read alike.
    pub fn pattern(self) -> &'static str {
        match self {
            TextFormat::Email => {
                "^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?([.][a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$"
            }
            TextFormat::Uuid => {
                "^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}|00000000-0000-0000-0000-000000000000|[fF]{8}-[fF]{4}-[fF]{4}-[fF]{4}-[fF]{12})$"
            }
            TextFormat::Guid => {
                "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$"
            }
            TextFormat::Ulid => "^[0-7][0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{25}$",
            TextFormat::Base64 => {
                "^([A-Za-z0-9+/]{4})*([A-Za-z0-9+/][AQgw]==|[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=)?$"
            }
        }
    }

    /// Whether a column with the lengths of `detail` has room for one of its texts that is not
    /// empty: `a@b` is the shortest email address.
    pub fn admits(self, detail: TypeDetail) -> bool {
        match self {
            TextFormat::Email => detail.length.is_none_or(|max| max >= 3),
            TextFormat::Uuid | TextFormat::Guid => detail.takes_characters(UUID_LENGTH),
            TextFormat::Ulid => detail.takes_characters(ULID_LENGTH),
            TextFormat::Base64 => {
                let shortest = (detail.min_length.unwrap_or(0).max(1)).checked_next_multiple_of(4);
                shortest.is_some_and(|n| detail.length.is_none_or(|max| n <= max))
            }
        }
    }

    /// The format of the texts that have both; `None` where none has. Every UUID is a GUID.
    pub fn and(self, other: Self) -> Option<Self> {
        match (self, other) {
            (a, b) if a == b => Some(a),
            (Self::Uuid, Self::Guid) | (Self::Guid, Self::Uuid) => Some(Self::Uuid),
            _ => None,
        }
    }

    /// Whether `text` has the format: what [`Self::pattern`] matches.
    pub fn takes(self, text: &str) -> bool {
        let bytes = text.as_bytes();
        match self {
            TextFormat::Email => is_email(text),
            TextFormat::Uuid => {
                let one = |b: &u8, digit: u8| *b == b'-' || b.eq_ignore_ascii_case(&digit);
                is_guid(bytes)
                    && (matches!(
                        (bytes[14], bytes[19]),
                        (b'1'..=b'8', b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
                    ) || bytes.iter().all(|b| one(b, b'0'))
                        || bytes.iter().all(|b| one(b, b'f')))
            }
            TextFormat::Guid => is_guid(bytes),
            TextFormat::Ulid => {
                let digit = |b: &u8| {
                    b.is_ascii_alphanumeric()
                        && !matches!(b.to_ascii_uppercase(), b'I' | b'L' | b'O' | b'U')
                };
                bytes.len() == ULID_LENGTH && bytes[0] <= b'7' && bytes.iter().all(digit)
            }
            TextFormat::Base64 => {
                let digit = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/');
                // The bits of the last digit past the last byte are 0.
                let (body, last) = match bytes {
                    [body @ .., b'=', b'='] => (body, &b"AQgw"[..]),
                    [body @ .., b'='] => (body, &b"AEIMQUYcgkosw048"[..]),
                    _ => (bytes, &b""[..]),
                };
                bytes.len().is_multiple_of(4)
                    && body.iter().all(digit)
                    && (last.is_empty() || body.last().is_some_and(|b| last.contains(b)))
            }
        }
    }
}

fn is_guid(text: &[u8]) -> bool {
    let of = |(i, b): (usize, &u8)| match i {
        8 | 13 | 18 | 23 => *b == b'-',
        _ => b.is_ascii_hexdigit(),
    };
    text.len() == UUID_LENGTH && text.iter().enumerate().all(of)
}

fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let atom = |b: u8| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b);
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && (label.bytes()).all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    !local.is_empty() && local.bytes().all(atom) && domain.split('.').all(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_email_address_is_one_by_the_html_grammar() {
        let label = |n| "x".repeat(n);
        for text in [
            "a@b",
            "a.b+c@example.com",
            ".a..b.@example.com",
            "!#$%&'*+/=?^_`{|}~-@x-1.y",
            &format!("a@{}.com", label(63)),
        ] {
            assert!(TextFormat::Email.takes(text), "{text}");
        }
        for text in [
            "",
            "a",
            "@b",
            "a@",
            "a@@b",
            "a@b@c",
            "a@b.",
            "a@.b",
            "a@b..c",
            "a@-b",
            "a@b-",
            "a b@c",
            "a@b c",
            "a@b\n",
            "\na@b",
            "\"a\"@b",
            "é@b",
            "a@é",
            "a@b_c",
            "a@[127.0.0.1]",
            &format!("a@{}.com", label(64)),
        ] {
            assert!(!TextFormat::Email.takes(text), "{text:?}");
        }
    }

    #[test]
    fn an_id_or_base64_text_is_one_by_its_grammar() {
        use TextFormat::{Base64, Guid, Ulid, Uuid};
        for (format, takes, refuses) in [
            (
                Uuid,
                &[
                    "123e4567-e89b-42d3-a456-426614174000",
                    "0190C2E5-7B1A-7CDE-8F00-0123456789AB",
                    "00000000-0000-0000-0000-000000000000",
                    "ffffffff-ffff-ffff-ffff-ffffffffffff",
                ][..],
                &[
                    "",
                    "123e4567-e89b-02d3-a456-426614174000",
                    "123e4567-e89b-92d3-a456-426614174000",
                    "123e4567-e89b-42d3-c456-426614174000",
                    "123e4567e89b42d3a456426614174000",
                    "{123e4567-e89b-42d3-a456-426614174000}",
                    "123e4567-e89b-42d3-a456-42661417400g",
                    "123e4567-e89b-42d3-a456-426614174000\n",
                    "123e4567-e89b-42d3-a456-4266141740é",
                    "123e4567-e89b-42d3-a456_426614174000",
                    "ffffffff-ffff-ffff-ffff-fffffffffff0",
                ][..],
            ),
            (
                Guid,
                &[
                    "123e4567-e89b-02d3-c456-426614174000",
                    "123E4567-E89B-42D3-A456-426614174000",
                ],
                &[
                    "123e4567e89b42d3a456426614174000",
                    "{123e4567-e89b-42d3-a456-426614174000}",
                    "123e4567-e89b-42d3-a456-42661417400",
                ],
            ),
            (
                Ulid,
                &[
                    "01ARZ3NDEKTSV4RRFFQ69G5FAV",
                    "01arz3ndektsv4rrffq69g5fav",
                    "7ZZZZZZZZZZZZZZZZZZZZZZZZZ",
                ],
                &[
                    "",
                    "80000000000000000000000000",
                    "01ARZ3NDEKTSV4RRFFQ69G5FA",
                    "01ARZ3NDEKTSV4RRFFQ69G5FAVV",
                    "01ARZ3NDEKTSV4RRFFQ69G5FAI",
                    "01ARZ3NDEKTSV4RRFFQ69G5FAl",
                    "01ARZ3NDEKTSV4RRFFQ69G5FAO",
                    "01ARZ3NDEKTSV4RRFFQ69G5FAu",
                    "01ARZ3NDEKTSV4RRFFQ69G5F-V",
                ],
            ),
            (
                Base64,
                &["", "Zg==", "Zm8=", "Zm9v", "+/+/", "Zm9vYg=="],
                &[
                    "Z", "Zg", "Zg=", "Zh==", "Zm9=", "====", "=", "Zm9v=", "Zm9v====", "Zg==Zg==",
                    "Zm 9", "Zm9v\n", "-_-_", "Zm9é",
                ],
            ),
        ] {
            for text in takes {
                assert!(format.takes(text), "{format:?} {text:?}");
            }
            for text in refuses {
                assert!(!format.takes(text), "{format:?} {text:?}");
            }
        }
    }

    #[test]
    fn a_format_needs_room_for_one_of_its_texts() {
        let admits = |format: TextFormat, min_length: u32, length: u32| {
            format.admits(TypeDetail {
                min_length: Some(min_length),
                length: Some(length),
                ..TypeDetail::default()
            })
        };
        for (format, held, not) in [
            (TextFormat::Uuid, (36, 36), (37, 50)),
            (TextFormat::Guid, (1, 40), (1, 35)),
            (TextFormat::Ulid, (26, 26), (27, 30)),
            (TextFormat::Base64, (5, 8), (5, 7)),
            (TextFormat::Base64, (0, 4), (0, 3)),
        ] {
            assert!(admits(format, held.0, held.1), "{format:?} {held:?}");
            assert!(!admits(format, not.0, not.1), "{format:?} {not:?}");
        }
    }
}
