//! `@format(email)`: what the text of a column or a DTO field spells.

use super::TypeDetail;

/// What `@format(..)` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFormat {
    /// An email address, by the grammar of HTML's `<input type="email">`.
    Email,
}

impl TextFormat {
    pub fn parse(name: &str) -> Option<Self> {
        (name == "email").then_some(TextFormat::Email)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TextFormat::Email => "email",
        }
    }

    /// `@format(email)`, as the model writes it.
    pub fn display(self) -> String {
        format!("@format({})", self.as_str())
    }

    pub fn words(self) -> &'static str {
        match self {
            TextFormat::Email => "an email address",
        }
    }

    /// The regular expression of the format, that JavaScript, Go, Rust and PostgreSQL read alike.
    pub fn pattern(self) -> &'static str {
        match self {
            TextFormat::Email => {
                "^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?([.][a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$"
            }
        }
    }

    /// Whether a column with the lengths of `detail` has room for one of its texts, `a@b` at the
    /// shortest.
    pub fn admits(self, detail: TypeDetail) -> bool {
        let TextFormat::Email = self;
        detail.length.is_none_or(|max| max >= 3)
    }

    /// Whether `text` has the format: what [`Self::pattern`] matches.
    pub fn takes(self, text: &str) -> bool {
        let TextFormat::Email = self;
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
}
