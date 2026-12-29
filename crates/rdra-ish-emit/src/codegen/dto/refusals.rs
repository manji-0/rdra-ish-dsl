//! What an HTTP service answers for an error of a use case: a status, a code and a text. It is the
//! default, which a service overrides in the one function of its own that calls it. The status of
//! each case is the design's (docs/design/algebraic-codegen.md#not-found-and-store-failures).
//!
//! No text holds what the store said or the id of a row, which can be a marked value: each is of the
//! model or fixed.

use super::super::ir::UseCaseErrorDecl;
use super::super::Lang;

/// The names the section takes in the file.
pub(super) fn names(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::TypeScript => &["ApiFailure", "ApiRefusal", "apiRefusal"],
        Lang::Rust => &["ApiFailure", "ApiRefusal"],
        Lang::Go => &["ApiRefusal", "ApiRefusalOf"],
    }
}

/// The cases of `e` beside the ones every error has.
fn cases(e: &UseCaseErrorDecl) -> Vec<&'static str> {
    let mut cases = vec!["NotEnabled", "NotFound"];
    cases.extend(e.rejects.then_some("Rejected"));
    cases.extend(e.invalid_argument.then_some("InvalidArgument"));
    cases.push("StoreFailed");
    cases
}

/// The section for the use cases whose errors are `errors`. `domain` is the domain code as the file
/// names it.
pub(super) fn print(lang: Lang, errors: &[UseCaseErrorDecl], domain: &str) -> String {
    match lang {
        Lang::TypeScript => TYPESCRIPT.to_string(),
        Lang::Go => GO.to_string(),
        Lang::Rust => {
            let mut out = RUST.replace("{domain}", domain);
            let payloads = [
                "NotEnabled",
                "NotFound",
                "Rejected",
                "InvalidArgument",
                "StoreFailed",
            ];
            for case in payloads {
                out.push_str(&format!(
                    "\nimpl ::core::convert::From<{domain}::{case}> for ApiFailure {{\n    fn from(e: {domain}::{case}) -> Self {{\n        Self::{case}(e)\n    }}\n}}\n"
                ));
            }
            for e in errors {
                let arms: String = (cases(e).iter())
                    .map(|case| {
                        format!(
                            "            {domain}::{}::{case}(e) => Self::{case}(e),\n",
                            e.name
                        )
                    })
                    .collect();
                out.push_str(&format!(
                    "\nimpl ::core::convert::From<{domain}::{0}> for ApiFailure {{\n    fn from(e: {domain}::{0}) -> Self {{\n        match e {{\n{arms}        }}\n    }}\n}}\n",
                    e.name
                ));
            }
            out
        }
    }
}

const TYPESCRIPT: &str = r#"
/** Why a use case did not run: the error of any of them. */
export type ApiFailure =
  | domain.NotEnabled
  | domain.NotFound
  | domain.Rejected
  | domain.InvalidArgument
  | domain.StoreFailed;

/**
 * What an HTTP service answers for a failure. `code` is the failure's kind, or the id of the condition that rejected
 * the call. `detail` is of the model: it never holds the id of a row or what the store said.
 */
export type ApiRefusal = Readonly<{ status: number; code: string; detail: string }>;

/**
 * The answer to `failure`, for the body your API sends. Where you want another one, look at `failure` before you call
 * this. Log a StoreFailed yourself: the answer says nothing of its cause.
 */
export function apiRefusal(failure: ApiFailure): ApiRefusal {
  switch (failure.kind) {
    case "NotEnabled": {
      const labels = (failure.conditions ?? []).map((c) => c.label).join("; ");
      return { status: 409, code: failure.kind, detail: labels === "" ? "not possible in the current state" : labels };
    }
    case "NotFound":
      return { status: 404, code: failure.kind, detail: `no ${failure.entity} has this id` };
    case "Rejected":
      return { status: 422, code: failure.condition, detail: failure.label };
    case "InvalidArgument":
      return { status: 400, code: failure.kind, detail: "the arguments do not fit together" };
    case "StoreFailed":
      return { status: 500, code: failure.kind, detail: "" };
  }
}
"#;

const RUST: &str = r#"
/// Why a use case did not run: the error of any of them, by `?` or `into()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiFailure {
    /// The rows are in states the use case does not run from.
    NotEnabled({domain}::NotEnabled),
    /// A row the call names does not exist.
    NotFound({domain}::NotFound),
    /// A condition does not hold.
    Rejected({domain}::Rejected),
    /// The arguments break what the verified model keeps.
    InvalidArgument({domain}::InvalidArgument),
    /// The store failed.
    StoreFailed({domain}::StoreFailed),
}

/// What an HTTP service answers for an [`ApiFailure`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiRefusal {
    /// The HTTP status.
    pub status: u16,
    /// The failure's case, or the id of the condition that rejected the call.
    pub code: &'static str,
    /// Text of the model: it never holds the id of a row or what the store said.
    pub detail: ::std::string::String,
}

impl ApiFailure {
    /// The answer, for the body your API sends. Where you want another one, match on the failure
    /// before you call this. Log a `StoreFailed` yourself: the answer says nothing of its cause.
    pub fn refusal(&self) -> ApiRefusal {
        let (status, code, detail) = match self {
            Self::NotEnabled(e) if e.conditions.is_empty() => {
                (409, "NotEnabled", "not possible in the current state".to_string())
            }
            Self::NotEnabled(e) => {
                let labels: ::std::vec::Vec<&str> = e.conditions.iter().map(|c| c.label).collect();
                (409, "NotEnabled", labels.join("; "))
            }
            Self::NotFound(e) => (404, "NotFound", ::std::format!("no {} has this id", e.entity)),
            Self::Rejected(e) => (422, e.condition, e.label.to_string()),
            Self::InvalidArgument(_) => {
                (400, "InvalidArgument", "the arguments do not fit together".to_string())
            }
            Self::StoreFailed(_) => (500, "StoreFailed", ::std::string::String::new()),
        };
        ApiRefusal { status, code, detail }
    }
}
"#;

const GO: &str = r#"
// ApiRefusal is what an HTTP service answers for the error of a use case. Code is the case of the
// error, or the id of the condition that rejected the call. Detail is of the model: it never holds
// the id of a row or what the store said.
type ApiRefusal struct {
	Status int
	Code   string
	Detail string
}

// ApiRefusalOf returns the answer to the error of any use case, for the body your API sends. An
// error that is of none, such as that of a read, is answered as a store that failed. So answer the
// error of a request that could not be read, a DtoError or one of the JSON, before you call this.
// Where you want another answer, look at err first too. Log a failed store yourself: the answer
// says nothing of its cause.
func ApiRefusalOf(err error) ApiRefusal {
	// First, since it unwraps to what the store said.
	if _, ok := errors.AsType[*domain.StoreFailed](err); ok {
		return ApiRefusal{http.StatusInternalServerError, "StoreFailed", ""}
	}
	if e, ok := errors.AsType[*domain.NotEnabled](err); ok {
		detail := "not possible in the current state"
		for i, c := range e.Conditions {
			if i == 0 {
				detail = c.Label
			} else {
				detail += "; " + c.Label
			}
		}
		return ApiRefusal{http.StatusConflict, "NotEnabled", detail}
	}
	if e, ok := errors.AsType[*domain.NotFound](err); ok {
		return ApiRefusal{http.StatusNotFound, "NotFound", "no " + e.Entity + " has this id"}
	}
	if e, ok := errors.AsType[*domain.Rejected](err); ok {
		return ApiRefusal{http.StatusUnprocessableEntity, e.Condition, e.Label}
	}
	if _, ok := errors.AsType[*domain.InvalidArgument](err); ok {
		return ApiRefusal{http.StatusBadRequest, "InvalidArgument", "the arguments do not fit together"}
	}
	return ApiRefusal{http.StatusInternalServerError, "StoreFailed", ""}
}
"#;
