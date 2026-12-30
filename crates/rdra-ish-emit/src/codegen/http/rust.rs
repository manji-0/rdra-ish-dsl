//! The runner of the HTTP check in Rust: a section of the harness.

use super::super::ir::{DomainModel, Field, FieldType, PortDecl, PortEntity, Scalar};
use super::super::rust::ident;
use super::super::rust_port::{called, parse};
use super::super::skeleton::{unwritten_mark, Skeleton, HEADER};
use super::super::{snake, string_literal, CodegenError, Lang};
use super::{
    refuse_taken, CASES_FORMAT, HTTP_FAULT, HTTP_NEVER_RAN, HTTP_OK, HTTP_UNWRITTEN, SENDER,
};

/// The types the section declares.
const TYPES: [&str; 6] = [
    "ConfHttpWant",
    "HttpPage",
    "HttpRequest",
    "HttpResponse",
    "ConfHttpCase",
    "ConfHttpValue",
];

/// The file `http_test` names, which `codegen --code` writes once. `domain`, `dto` and `db` are the
/// modules of the generated code, of the DTOs and of the database, with the name of the crate.
pub fn sender(domain: &str, dto: &str, db: &str, asynchronous: bool) -> Skeleton {
    let (about, unwritten) = (SENDER, unwritten_mark(Lang::Rust));
    let (fun, own) = match asynchronous {
        true => ("async fn", "&"),
        false => ("fn", "&mut "),
    };
    let mut modules = [
        format!("use {domain}::{{HttpRequest, HttpResponse}};\n"),
        format!("use {dto}::ApiRefusal;\n"),
        format!("use {db}::Database;\n"),
    ];
    modules.sort();
    Skeleton {
        file: String::new(),
        subject: "Http".to_string(),
        about: about.to_string(),
        text: format!(
            r#"//! {HEADER}{about}: yours to edit, and never written again.

{}
/// Whether `send` makes `request.now` the current time of the service. Without it, no call is
/// sent whose answer changes in the moment after.
pub const SETS_CLOCK: bool = false;

/// Gives a request of the model to the router of the service over `db`, in this process, and
/// returns what it answers. Add what says who `request.caller` is, such as a session or a token:
/// `request.left` has the ids that the service then finds by itself, for a list what `.by` names,
/// and `request.rows` all rows.
pub {fun} send(db: {own}Database, request: HttpRequest) -> HttpResponse {{
    let _ = (db, request);
    {unwritten}
}}

/// Whether `send` asks `api` for the page that `request.page` names. The list of any other is
/// checked on its first page alone, which has to hold all of up to 10 rows.
pub fn sends_pages(api: &str) -> bool {{
    let _ = api;
    false
}}

/// The status the service answers a refusal with. The code of one by a condition is the id of
/// the condition; a value that a DTO does not read has the code `request` and the status 400, and
/// a request with no caller the code `caller` and the status 401, where 403 passes too.
pub fn status(refusal: &ApiRefusal) -> u16 {{
    refusal.status
}}
"#,
            modules.concat()
        ),
        generated: false,
        values: false,
    }
}

/// Adds the section to `code`, or says which declaration of the model takes a name of it.
pub(in crate::codegen) fn add(
    domain: &DomainModel,
    port: &PortDecl,
    code: &mut String,
) -> Result<(), CodegenError> {
    refuse_taken(code, &TYPES, &["struct", "enum", "type", "trait"], "pub ")?;
    while !code.ends_with("\n\n") {
        code.push('\n');
    }
    code.push_str(&print(domain, port));
    Ok(())
}

/// The section, for the harness that holds the port.
fn print(domain: &DomainModel, port: &PortDecl) -> String {
    let mut out = RUNNER
        .replace("{format}", &string_literal(CASES_FORMAT))
        .replace("{fault}", HTTP_FAULT)
        .replace("{ok}", HTTP_OK)
        .replace("{never}", HTTP_NEVER_RAN)
        .replace("{unwritten}", HTTP_UNWRITTEN)
        .replace("{seed}", &called(port.asynchronous, "port", "seed(rows)"))
        .replace(
            "{snapshot}",
            &called(port.asynchronous, "port", "snapshot()"),
        );
    let (mut changed, mut rows, mut said) = (String::new(), String::new(), String::new());
    for e in &port.entities {
        let (field, entity) = (ident(&e.field), string_literal(&e.entity));
        // In the order of the key, as the cases spell it.
        let place = |p: &Field| e.columns.iter().position(|c| c.wire == p.wire);
        let keys: Vec<String> = (e.key.parts.iter().filter_map(place))
            .map(|i| i.to_string())
            .collect();
        changed.push_str(&format!(
            "    if before.{field}.len() != after.{field}.len() || before.{field}.iter().any(|row| !after.{field}.contains(row)) {{\n        return Some({entity});\n    }}\n"
        ));
        rows.push_str(&format!(
            "    if let Some(why) = conf_http_match({entity}, &after.{field}, want, &[{}], {})? {{\n        return Ok(Some(why));\n    }}\n",
            keys.join(", "),
            differs(e)
        ));
        let same: Vec<String> = (e.key.parts.iter().map(|p| ident(&p.wire)))
            .map(|part| format!("a.{part} == b.{part}"))
            .collect();
        said.push_str(&format!(
            "        Some(&{entity}) => conf_http_said(&before.{field}, &after.{field}, words, members, {}, &[{}], |a, b| {}, {}),\n",
            e.columns.len(),
            keys.join(", "),
            same.join(" && "),
            differs(e)
        ));
    }
    out.push_str(&format!(
        "/// The first entity whose rows are not the ones before.\nfn conf_http_changed(before: &StoreSnapshot, after: &StoreSnapshot) -> Option<&'static str> {{\n    let _ = (before, after);\n{changed}    None\n}}\n\n/// How the rows of the store differ from `want`, one line per row.\nfn conf_http_rows(after: &StoreSnapshot, want: &[String]) -> Result<Option<String>, String> {{\n    let _ = (after, want);\n{rows}    Ok(None)\n}}\n\n"
    ));
    out.push_str(&format!(
        "/// [`conf_http_said`] for the entity that `words` names.\nfn conf_http_of(before: &StoreSnapshot, after: &StoreSnapshot, words: &[&str], members: &::std::collections::BTreeMap<String, ConfHttpValue>) -> Result<Option<String>, String> {{\n    let _ = (before, after, members);\n    match words.first() {{\n{said}        _ => Err(\"a line of the cases is cut\".to_string()),\n    }}\n}}\n\n"
    ));
    for e in &port.entities {
        print_row(domain, e, &mut out);
    }
    qualified(&out)
}

fn differs(e: &PortEntity) -> String {
    format!("conf_http_{}_row", snake(&e.entity))
}

/// The function that compares a row of `e` with a line of the cases.
fn print_row(domain: &DomainModel, e: &PortEntity, out: &mut String) {
    let compare = |(i, column): (usize, &Field)| {
        let place = format!("row.{}", ident(&column.wire));
        let is = match column.nullable {
            true => format!("{place}.as_ref()"),
            false => format!("Some(&{place})"),
        };
        let same = match &column.ty {
            FieldType::Scalar(Scalar::DateTime) => {
                "|a, b| conf_http_same_second(a.as_str(), b.as_str())"
            }
            FieldType::Id(id) if domain.id_repr(id) == Scalar::DateTime => {
                "|a, b| conf_http_same_second(a.0.as_str(), b.0.as_str())"
            }
            _ => "|_, _| false",
        };
        format!(
            "    if let Some(why) = conf_http_column({}, {}, {is}, conf_http_at(want, {i})?, |t| {{\n        let mut conf_args = ::core::iter::once(t);\n        Ok({})\n    }}, {same})? {{\n        return Ok(Some(why));\n    }}\n",
            string_literal(&format!("{}.{}", e.entity, column.wire)),
            column.mark.is_none(),
            parse(domain, &column.ty, false)
        )
    };
    let (keys, others): (Vec<_>, Vec<_>) =
        (e.columns.iter().enumerate()).partition(|(_, c)| e.key.has(&c.wire));
    out.push_str(&format!(
        "/// How a {} row differs from the values `want`, or in its key alone.\n#[allow(unused_mut)]\nfn {}(row: &{}, want: &[ConfHttpWant<'_>], key: bool) -> Result<Option<(String, String)>, String> {{\n{}    if key {{\n        return Ok(None);\n    }}\n{}    Ok(None)\n}}\n\n",
        e.entity,
        differs(e),
        e.ty,
        keys.into_iter().map(compare).collect::<String>(),
        others.into_iter().map(compare).collect::<String>(),
    ));
}

/// `code` with the names of the prelude by their full paths, since the model's types may take the
/// short ones.
fn qualified(code: &str) -> String {
    const PATHS: [(&str, &str); 8] = [
        ("Option", "::core::option::Option"),
        ("Some", "::core::option::Option::Some"),
        ("None", "::core::option::Option::None"),
        ("Result", "::core::result::Result"),
        ("Ok", "::core::result::Result::Ok"),
        ("Err", "::core::result::Result::Err"),
        ("String", "::std::string::String"),
        ("Vec", "::std::vec::Vec"),
    ];
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    for line in code.split_inclusive('\n') {
        // A comment, and a text, say the word itself.
        if line.trim_start().starts_with("//") {
            out.push_str(line);
            continue;
        }
        let mut quoted = false;
        let mut rest = line;
        while let Some(c) = rest.chars().next() {
            let end = rest.find(|c: char| !word(c)).unwrap_or(rest.len());
            if end == 0 {
                if c == '"' && !out.ends_with(['\\', '\'']) {
                    quoted = !quoted;
                }
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            }
            let (name, after) = rest.split_at(end);
            let path =
                (PATHS.iter()).find(|(short, _)| *short == name && !quoted && !out.ends_with("::"));
            out.push_str(path.map_or(name, |(_, path)| path));
            rest = after;
        }
    }
    out
}

const RUNNER: &str = r##"// ── Conformance: the HTTP check, the calls of the model through the handlers of the service ──

/// A request that carries a call of the model. [`conform_http`] gives it to the function of the
/// service that sends it to the router.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    /// The id of the `api` in the model.
    pub api: String,
    /// `POST`, or `GET` for a list.
    pub method: String,
    /// The path, percent-encoded: `/orders/101/pay`.
    pub path: String,
    /// The body as JSON; none for an API with no request DTO.
    pub body: Option<String>,
    /// The actor that performs the use case: the service adds what says who that is, such as a
    /// token or a session. None where the model names no actor, and in a request that the service
    /// has to refuse since nobody says who calls: `left` is empty then.
    pub caller: Option<String>,
    /// What the use case takes that the request has no place for, by name: the id of a row that
    /// the service finds by itself, such as the account of a session. For a list, each column that
    /// `.by` names and the path does not, by its own name: `account_id`.
    pub left: ::std::collections::BTreeMap<String, String>,
    /// The page of a list to ask for, where `sends_pages` says so of the API; none for the page
    /// that the service shows by itself.
    pub page: Option<HttpPage>,
    /// What the store holds.
    pub rows: StoreSnapshot,
    /// The time the times of the rows are told from, in UTC: `2026-11-07T00:00:00Z`.
    pub now: String,
}

/// A page of a list. `send` puts it in the query as the service reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpPage {
    /// The most items it may hold: the limit.
    pub size: usize,
    /// How many items the pages before it had: the offset.
    pub skip: usize,
    /// The body of the page before, which may say where this one begins; none for the first. Where
    /// it says that no page follows, `send` returns [`HttpResponse::end`].
    pub last: Option<String>,
}

/// What the router answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    /// In place of an answer, where the page before is the last one of the list. A list also ends
    /// with a page of no items.
    #[allow(dead_code)]
    pub fn end() -> Self {
        Self { status: 0, body: String::new() }
    }
}

/// A request of the cases, and what the store holds before and after it.
#[derive(Default)]
struct ConfHttpCase {
    api: String,
    method: String,
    path: String,
    caller: Option<String>,
    clock: bool,
    left: ::std::collections::BTreeMap<String, String>,
    body: Option<String>,
    before: Vec<String>,
    after: Vec<String>,
    said: Vec<String>,
    maybe: Vec<String>,
    several: bool,
    /// For a list, how the body has it: the items are those of `said`.
    list: Option<String>,
}

/// Sends the calls of `cases` (the file `codegen --code` writes) through `send`, each to a fresh
/// port that holds the rows of its state, and compares the status and the rows stored with the
/// model. `sets_clock` says whether the service takes the time of a request for the current one.
/// `sends_pages` says of which APIs it asks for the further pages of a list; none where the file of
/// the service has no such function.
/// `status` gives the status of a refusal from the generated one, its code and its text. Returns
/// a line that says what it called.
///
/// # Errors
///
/// The first fault of each API, one per line, or what is wrong with `cases`.
pub fn conform_http<Port: ConformancePort>(
    mut new_port: impl ::core::ops::FnMut() -> Port,
    cases: &str,
    sets_clock: bool,
    sends_pages: Option<fn(&str) -> bool>,
    status: impl ::core::ops::Fn(u16, &str, &str) -> u16,
    send: impl ::core::ops::Fn(&mut Port, HttpRequest) -> HttpResponse,
) -> Result<String, Vec<String>> {
    let mut lines = cases.lines().enumerate();
    match lines.next() {
        Some((_, first)) if first.trim_end() == {format} => {}
        _ => return Err(::std::vec!["not a cases file of this version: generate the code and the cases again".to_string()]),
    }
    let mut case = ConfHttpCase::default();
    let mut faults: ::std::collections::BTreeMap<String, String> = ::std::collections::BTreeMap::new();
    let mut own: ::std::collections::BTreeMap<String, usize> = ::std::collections::BTreeMap::new();
    let mut unwritten: ::std::collections::BTreeMap<String, usize> = ::std::collections::BTreeMap::new();
    let mut called: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let mut ran: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    // Of which a call that the model runs is refused for a value of the service's own.
    let mut denied: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    // The lists with pages of which the first alone is asked for.
    let mut first_page: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let (mut runs, mut lists, mut refused, mut callerless) = (0_usize, 0_usize, 0_usize, 0_usize);
    let mut at_clock: ::std::collections::BTreeMap<String, usize> = ::std::collections::BTreeMap::new();
    for (n, line) in lines {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "H" => {
                let mut words = rest.split(' ');
                let mut word = || words.next().unwrap_or_default().to_string();
                case = ConfHttpCase { api: word(), method: word(), path: word(), ..ConfHttpCase::default() };
                case.caller = Some(word()).filter(|c| c != "~");
                case.clock = word() == "clock";
            }
            "L" => {
                let (name, value) = rest.split_once(' ').unwrap_or((rest, ""));
                case.left.insert(name.to_string(), value.to_string());
            }
            "B" => case.body = Some(rest.to_string()),
            "R" => case.before.push(rest.to_string()),
            "E" => case.after.push(rest.to_string()),
            "N" => case.several = true,
            "M" => case.maybe.push(rest.to_string()),
            "A" => case.said.push(rest.to_string()),
            "C" | "X" | "G" => {
                let mut case = ::core::mem::take(&mut case);
                case.list = Some(rest.to_string()).filter(|_| kind == "G");
                if faults.contains_key(&case.api) {
                    continue;
                }
                if case.clock && !sets_clock {
                    *at_clock.entry(case.api).or_insert(0) += 1;
                    continue;
                }
                let answer = if kind == "X" { Some(rest) } else { None };
                // Told apart: a handler may refuse every list of several items.
                let of = format!("{}{}", case.api, if case.several { " with several items" } else { "" });
                let has_pages = case.list.as_ref().is_some_and(|how| how.split(' ').nth(1) == Some("page"));
                let paged = has_pages && sends_pages.is_some_and(|sends| sends(&case.api));
                match conf_http_case(&mut new_port(), &case, answer, paged, &status, &send) {
                    Err(why) if why == CONF_UNIMPLEMENTED => {
                        *unwritten.entry(case.api).or_insert(0) += 1;
                    }
                    Err(why) => {
                        let mut body = case.body.as_ref().map_or(String::new(), |b| format!(" with {b}"));
                        if case.list.is_some() && !case.left.is_empty() {
                            let left: Vec<String> = case.left.iter().map(|(name, value)| format!("{name} {value}")).collect();
                            body = format!(" for {} in `request.left`", left.join(", "));
                        }
                        // A `send` of before there were lists puts none of them in the request.
                        let hint = if case.list.is_some() && !case.left.is_empty() && why.contains(" has 0 items") {
                            ". Has `send` put the value of `request.left` in the request?"
                        } else {
                            ""
                        };
                        let said = conf_http_times(&format!("{}{body}", case.path), conf_http_now());
                        let fault = format!("{fault}{}: {} {said} {why}{hint} (case at line {})", case.api, case.method, n + 1);
                        // One line, whatever the service says.
                        let fault = fault.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                        faults.insert(case.api, fault);
                    }
                    Ok(false) => {
                        called.insert(case.api);
                        if answer.is_none() {
                            denied.insert(of.clone());
                        }
                        *own.entry(of).or_insert(0) += 1;
                    }
                    Ok(true) => {
                        called.insert(case.api);
                        if answer == Some("caller") {
                            callerless += 1;
                        } else if answer.is_some() {
                            refused += 1;
                        } else if case.list.is_some() {
                            lists += 1;
                            if has_pages && !paged {
                                first_page.insert(of);
                            }
                        } else {
                            ran.insert(of);
                            runs += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !faults.is_empty() {
        return Err(faults.into_values().collect());
    }
    let each = |calls: &::std::collections::BTreeMap<String, usize>| {
        calls.iter().map(|(api, n)| format!("{api} {n}")).collect::<Vec<String>>().join(", ")
    };
    if called.is_empty() && unwritten.is_empty() {
        return Ok("{unwritten}no API can be called".to_string());
    }
    if called.is_empty() {
        return Ok("{unwritten}no request reaches a written use case: finish `send`, and the functions of the use cases".to_string());
    }
    let asked = if lists == 0 { String::new() } else { format!(", {lists} for a list") };
    let mut line = format!("{ok}{runs} calls that run{asked}, {refused} refused and {callerless} without a caller, through {} APIs", called.len());
    if !at_clock.is_empty() {
        line.push_str(&format!("; not sent, since SETS_CLOCK is false: {}", each(&at_clock)));
    }
    if !own.is_empty() {
        line.push_str(&format!("; refused for a value of the service's own, which the model cannot tell: {}", each(&own)));
        let never: Vec<&str> = denied.difference(&ran).map(String::as_str).collect();
        if !never.is_empty() {
            line.push_str(&format!("{never}{}", never.join(", ")));
        }
    }
    if !first_page.is_empty() {
        let names: Vec<&str> = first_page.iter().map(String::as_str).collect();
        let how = match sends_pages {
            Some(_) => "`sends_pages` says false for it",
            None => "the file of `send` has no `sends_pages`; add `pub fn sends_pages(api: &str) -> bool` and run `codegen --code` again",
        };
        line.push_str(&format!("; checked on its first page alone: {} ({how})", names.join(", ")));
    }
    if !unwritten.is_empty() {
        line.push_str(&format!("; stopped at a function that is not written: {}", each(&unwritten)));
    }
    Ok(line)
}

/// Sends one request: `answer` is what the model refuses it with, none for a call it runs. Whether
/// the service answers so, and not with a refusal that a value of its own may cause. A `paged` list
/// is asked for page by page too.
fn conf_http_case<Port: ConformancePort>(
    port: &mut Port,
    case: &ConfHttpCase,
    answer: Option<&str>,
    paged: bool,
    status: &impl ::core::ops::Fn(u16, &str, &str) -> u16,
    send: &impl ::core::ops::Fn(&mut Port, HttpRequest) -> HttpResponse,
) -> Result<bool, String> {
    let now = conf_http_now();
    let mut rows = StoreSnapshot::default();
    for line in &case.before {
        let line = conf_http_times(line, now);
        rows = conf_seed_row(&rows, &line.split_whitespace().collect::<Vec<_>>())?;
    }
    let request = HttpRequest {
        api: case.api.clone(),
        method: case.method.clone(),
        path: conf_http_times(&case.path, now),
        body: case.body.as_ref().map(|b| conf_http_times(b, now)),
        caller: case.caller.clone(),
        left: case.left.iter().map(|(k, v)| (k.clone(), conf_http_times(v, now))).collect(),
        page: None,
        rows: rows.clone(),
        now: conf_http_time(now),
    };
    {seed};
    let before = {snapshot};
    let response = conf_http_send(port, request.clone(), send)?;
    if let (Some(how), true, 200..300) = (&case.list, paged, response.status) {
        // A fault that the page of the service itself has is told of that one, below.
        let own = conf_http_list(&before, &case.said, how, &response.body, true);
        if own.is_ok_and(|n| n > 0 || case.said.is_empty()) {
            conf_http_pages(port, &before, &request, &case.said, how, send)?;
        }
    }
    let after = {snapshot};
    let is = response.status;
    let mut said: String = response.body.chars().take(300).collect();
    if !said.is_empty() {
        said = format!(" {said}");
    }
    let unchanged = || match conf_http_changed(&before, &after) {
        Some(entity) => Err(format!("is answered {is}, but changes the rows of {entity}")),
        None => Ok(()),
    };
    let refused_as = |refusal: &str| {
        let mut words = refusal.splitn(3, ' ');
        let mut word = || words.next().unwrap_or_default();
        let (given, code, detail) = (word(), word(), word());
        is == status(given.parse().unwrap_or_default(), code, detail)
    };
    let own = case.maybe.iter().any(|refusal| refused_as(refusal));
    let Some(answer) = answer else {
        if own {
            return unchanged().map(|()| false);
        }
        if !(200..300).contains(&is) {
            return Err(match &case.list {
                Some(_) => format!("is answered {is}{said}, and the model lists {} rows: 200", case.said.len()),
                None => format!("is answered {is}{said}, and the model runs the call"),
            });
        }
        if let Some(how) = &case.list {
            unchanged()?;
            return match conf_http_list(&before, &case.said, how, &response.body, paged) {
                Ok(0) if paged && !case.said.is_empty() => Err(format!("is answered {is}, but its list has 0 items, and the model has {}", case.said.len())),
                Ok(_) => Ok(true),
                Err(why) => Err(format!("is answered {is}, but {why}")),
            };
        }
        let want: Vec<String> = case.after.iter().map(|line| conf_http_times(line, now)).collect();
        return match conf_http_rows(&after, &want)? {
            Some(why) => Err(format!("is answered {is}, but {why}")),
            None => conf_http_body(&before, &after, &case.said, &response.body, now)
                .map(|()| true)
                .map_err(|why| format!("is answered {is}, but {why}")),
        };
    };
    let mut words = answer.splitn(4, ' ');
    let mut word = || words.next().unwrap_or_default();
    let (kind, given, code, detail) = (word(), word(), word(), word());
    let (fits, wanted) = match kind {
        "-" => ((400..500).contains(&is), "the model refuses the call: 400 to 499".to_string()),
        "request" => {
            let want = status(400, "request", "a value of the request is not of its type");
            (is == want, format!("the DTO refuses a value: {want}"))
        }
        // A service that answers another status says so for 401.
        "caller" => {
            let want = status(401, "caller", "nobody says who calls");
            (is == want || want == 401 && is == 403, format!("the request has no caller: {want}{}", if want == 401 { " or 403" } else { "" }))
        }
        _ => {
            let want = status(given.parse().unwrap_or_default(), code, detail);
            (is == want, format!("the model refuses the call: {want}, {code} ({detail})"))
        }
    };
    if !fits && own {
        return unchanged().map(|()| false);
    }
    if !fits {
        return Err(format!("is answered {is}{said}, and {wanted}"));
    }
    unchanged().map(|()| true)
}

/// What `send` returns, or why it returns nothing.
fn conf_http_send<Port>(
    port: &mut Port,
    request: HttpRequest,
    send: &impl ::core::ops::Fn(&mut Port, HttpRequest) -> HttpResponse,
) -> Result<HttpResponse, String> {
    let sent = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| conf_catch(|| send(port, request))));
    sent.unwrap_or_else(|payload| {
        let why = conf_message(&*payload).unwrap_or("no text");
        Err(format!("panics: {why}"))
    })
}

/// Asks for a list by pages of one item, and of three, so that a page begins after each of them:
/// together they have to hold the items of `said`.
fn conf_http_pages<Port>(
    port: &mut Port,
    rows: &StoreSnapshot,
    request: &HttpRequest,
    said: &[String],
    how: &str,
    send: &impl ::core::ops::Fn(&mut Port, HttpRequest) -> HttpResponse,
) -> Result<(), String> {
    for size in [1, 3] {
        let (mut skip, mut last) = (0, None);
        loop {
            let at = format!("by pages of {size}, after {skip} items,");
            let page = HttpPage { size, skip, last: last.take() };
            let is_first = page.last.is_none();
            let response = conf_http_send(port, HttpRequest { page: Some(page), ..request.clone() }, send)?;
            let is = response.status;
            if response == HttpResponse::end() && !is_first {
                break;
            }
            if !(200..300).contains(&is) {
                let body: String = response.body.chars().take(300).collect();
                return Err(format!("{at} is answered {is} {body}, and the model lists {} more rows: 200", said.len() - skip));
            }
            let items = conf_http_list(rows, &said[skip..], how, &response.body, true)
                .map_err(|why| format!("{at} is answered {is}, but {why}"))?;
            if items > size {
                return Err(format!("{at} is answered {is}, but its list has {items} items"));
            }
            if items == 0 {
                break;
            }
            skip += items;
            last = Some(response.body);
        }
        if let Some(line) = said.get(skip) {
            let name = line.split(' ').take(2).collect::<Vec<_>>().join(" ");
            return Err(format!("by pages of {size} ends after {skip} items, and the model has {}: {name} is missing", said.len()));
        }
    }
    Ok(())
}

/// Compares what the body says of the rows, a line of `said` for each, with the store.
fn conf_http_body(before: &StoreSnapshot, after: &StoreSnapshot, said: &[String], body: &str, now: i64) -> Result<(), String> {
    if said.is_empty() {
        return Ok(());
    }
    let members = conf_http_members(body).ok_or_else(|| "the body is no JSON object".to_string())?;
    for line in said {
        let line = conf_http_times(line, now);
        let words: Vec<&str> = line.split(' ').collect();
        if let Some(why) = conf_http_of(before, after, &words, &members)? {
            return Err(why);
        }
    }
    Ok(())
}

/// Compares the list that `body` holds with the items that the model says, a line of `said` for
/// each. `how` has whether they come in an order, whether the list has pages, and the member of
/// the body that holds it: `ordered page items`, with `*` for its one array. With `part` the body
/// may hold the first of them alone. Returns how many it holds.
fn conf_http_list(rows: &StoreSnapshot, said: &[String], how: &str, body: &str, part: bool) -> Result<usize, String> {
    let mut words = how.splitn(3, ' ');
    let mut word = || words.next().unwrap_or_default();
    let (ordered, pages, member) = (word() == "ordered", word() == "page", word());
    let mut items = conf_http_items(body, member)?;
    let differs = |line: &str, item: &str| {
        let words: Vec<&str> = line.split(' ').collect();
        match conf_http_members(item) {
            Some(members) => conf_http_of(rows, rows, &words, &members),
            None => Ok(Some("it is no JSON object".to_string())),
        }
    };
    let name = |line: &str| line.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let size = items.len();
    let counts = format!("its list has {size} items, and the model has {}{}", said.len(), if part { " from there on" } else { "" });
    let short = if pages { ". The first page has to hold up to 10 rows: where it is smaller, let `send` ask for more, or for the pages that `request.page` names" } else { "" };
    if ordered {
        for (i, line) in said.iter().enumerate() {
            let Some(item) = items.get(i) else {
                if part {
                    break;
                }
                return Err(format!("{counts}: {} is missing{short}", name(line)));
            };
            if let Some(why) = differs(line, item)? {
                let counts = if part || size == said.len() { String::new() } else { format!("; {counts}") };
                return Err(format!("item {} of its list is not {}: {why}{counts}", i + 1, name(line)));
            }
        }
    } else {
        for line in said {
            let mut at = None;
            for (i, item) in items.iter().enumerate() {
                if at.is_none() && differs(line, item)?.is_none() {
                    at = Some(i);
                }
            }
            let Some(at) = at else {
                return Err(format!("no item of its list is {}; {counts}{short}", name(line)));
            };
            items.remove(at);
        }
    }
    let more = if ordered { items.get(said.len()) } else { items.first() };
    match more {
        Some(item) => Err(format!("{counts}: {} is too many", item.chars().take(300).collect::<String>())),
        None => Ok(size),
    }
}

/// The items of the list that `body` is, or that is its member `member`: with `*`, its one array.
fn conf_http_items<'b>(body: &'b str, member: &str) -> Result<Vec<&'b str>, String> {
    let body = body.trim();
    if body.starts_with('[') && member == "*" {
        return conf_http_each(body).ok_or_else(|| "the body is no JSON".to_string());
    }
    let mut rest = body.strip_prefix('{').ok_or_else(|| "the body has no list: it is no JSON object".to_string())?.trim_start();
    let mut lists = Vec::new();
    // The members one by one, for the text of each array as it is.
    while let Some((name, after)) = conf_http_text(rest) {
        let value = after.trim_start().strip_prefix(':').map(|v| v.trim_start());
        let Some(value) = value else { break };
        let end = if value.starts_with('"') {
            conf_http_text(value).map(|(_, after)| value.len() - after.len())
        } else {
            conf_http_end(value)
        };
        let Some(end) = end else { break };
        if value.starts_with('[') && (member == "*" || member == name) {
            lists.push(&value[..end]);
        }
        rest = value[end..].trim_start().trim_start_matches(',').trim_start();
    }
    match (lists.as_slice(), member) {
        ([one], _) => conf_http_each(one).ok_or_else(|| "the body is no JSON".to_string()),
        ([], "*") => Err("the body has no list".to_string()),
        ([], _) => Err(format!("the body has no list `{member}`")),
        _ => Err("the body has several lists: name the one with a List(..) of the item in the response DTO".to_string()),
    }
}

/// The items of the array that `from` is.
fn conf_http_each(from: &str) -> Option<Vec<&str>> {
    let mut rest = from.strip_prefix('[')?.trim_start();
    let mut items = Vec::new();
    while !rest.starts_with(']') {
        let end = match conf_http_text(rest) {
            Some((_, after)) => rest.len() - after.len(),
            None => conf_http_end(rest)?,
        };
        items.push(rest[..end].trim());
        rest = rest[end..].trim_start();
        rest = match rest.strip_prefix(',') {
            Some(after) => after.trim_start(),
            None if rest.starts_with(']') => rest,
            None => return None,
        };
    }
    Some(items)
}

/// Compares the members that one line ties to the columns of a row: `Order 101 total=2s note=3s?`
/// is the entity, the key of the row or `+` for the one that is new, and per member the place of
/// its column, whether it is a number (or a Bool) or a text, and whether it may be null.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn conf_http_said<Row>(
    before: &[Row],
    after: &[Row],
    words: &[&str],
    members: &::std::collections::BTreeMap<String, ConfHttpValue>,
    columns: usize,
    keys: &[usize],
    same: fn(&Row, &Row) -> bool,
    differs: fn(&Row, &[ConfHttpWant<'_>], bool) -> Result<Option<(String, String)>, String>,
) -> Result<Option<String>, String> {
    let (key, fields) = match words {
        [_, key, fields @ ..] => (*key, fields),
        _ => return Err("a line of the cases is cut".to_string()),
    };
    let mut row = None;
    if key == "+" {
        row = after.iter().find(|a| !before.iter().any(|b| same(a, b)));
    } else {
        let mut want = ::std::vec![ConfHttpWant::Any; columns];
        for (at, part) in keys.iter().zip(key.split(',')) {
            want[*at] = ConfHttpWant::Text(part);
        }
        // The one a call deletes is among the rows before it.
        for each in after.iter().chain(before) {
            if row.is_none() && differs(each, &want, true)?.is_none() {
                row = Some(each);
            }
        }
    }
    let Some(row) = row else {
        return Err(format!("the store has no {} {key} to compare the body with", words[0]));
    };
    for field in fields {
        let (name, how) = field.split_once('=').unwrap_or((*field, ""));
        let nullable = how.ends_with('?');
        let how = how.trim_end_matches('?');
        let text = how.ends_with('s');
        let at: usize = how.trim_end_matches(['s', 'n']).parse().map_err(|_| "a line of the cases is cut".to_string())?;
        let is = match members.get(name) {
            Some(ConfHttpValue::Null) | None if nullable => ConfHttpWant::Null,
            Some(ConfHttpValue::Null) => return Ok(Some(format!("the body has null as `{name}`"))),
            None => return Ok(Some(format!("the body has no `{name}`"))),
            Some(ConfHttpValue::Text(is)) if text => ConfHttpWant::Text(is),
            Some(ConfHttpValue::Other(is)) if !text => ConfHttpWant::Text(is),
            Some(_) => return Ok(Some(format!("`{name}` of the body is no {}", if text { "text" } else { "number or Bool" }))),
        };
        let mut want = ::std::vec![ConfHttpWant::Any; columns];
        want[at] = is;
        match differs(row, &want, false) {
            Ok(None) => {}
            Ok(Some((stored, said))) => return Ok(Some(format!("{stored}, and `{name}` of the body is {said}"))),
            Err(why) => return Ok(Some(format!("`{name}` of the body is of another type: {why}"))),
        }
    }
    Ok(None)
}

/// A member of a JSON object: a text without its escapes, or how the JSON spells any other value.
enum ConfHttpValue {
    Null,
    Text(String),
    Other(String),
}

/// The members of the JSON object `body`.
fn conf_http_members(body: &str) -> Option<::std::collections::BTreeMap<String, ConfHttpValue>> {
    let mut rest = body.trim().strip_prefix('{')?.trim_start();
    let mut members = ::std::collections::BTreeMap::new();
    if rest == "}" {
        return Some(members);
    }
    loop {
        let (name, after) = conf_http_text(rest)?;
        rest = after.trim_start().strip_prefix(':')?.trim_start();
        let value = if rest.starts_with('"') {
            let (text, after) = conf_http_text(rest)?;
            rest = after;
            ConfHttpValue::Text(text)
        } else {
            let end = conf_http_end(rest)?;
            let value = rest[..end].trim();
            rest = &rest[end..];
            // `1.0` is a whole number in JSON too.
            let whole = value.split_once('.').filter(|(_, f)| !f.is_empty() && f.bytes().all(|b| b == b'0'));
            match value {
                "" => return None,
                "null" => ConfHttpValue::Null,
                "true" | "false" => ConfHttpValue::Other(value.to_string()),
                _ if !value.starts_with(['{', '[', '-']) && !value.starts_with(|c: ::core::primitive::char| c.is_ascii_digit()) => return None,
                _ => ConfHttpValue::Other(whole.map_or(value, |(n, _)| n).to_string()),
            }
        };
        members.insert(name, value);
        rest = rest.trim_start();
        if rest == "}" {
            return Some(members);
        }
        rest = rest.strip_prefix(',')?.trim_start();
    }
}

/// The JSON text that `from` starts with, and what follows it.
fn conf_http_text(from: &str) -> Option<(String, &str)> {
    let mut chars = from.strip_prefix('"')?.char_indices();
    let mut out = String::new();
    // The first half of a pair that spells one character.
    let mut half = None;
    while let Some((at, c)) = chars.next() {
        if c == '"' {
            return Some((out, &from[at + 2..]));
        }
        if c.is_control() || half.is_some() && c != '\\' {
            return None;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        let (_, escape) = chars.next()?;
        out.push(match escape {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'u' => {
                let mut code = 0;
                for _ in 0..4 {
                    code = code * 16 + chars.next()?.1.to_digit(16)?;
                }
                if (0xD800..0xDC00).contains(&code) {
                    half = Some(code);
                    continue;
                }
                if let Some(high) = half.take() {
                    code = 0x10000 + (high - 0xD800) * 0x400 + code.checked_sub(0xDC00).filter(|low| *low < 0x400)?;
                }
                ::core::primitive::char::from_u32(code)?
            }
            '"' | '\\' | '/' => escape,
            _ => return None,
        });
    }
    None
}

/// Where the value ends that `from` starts with, which is no text.
fn conf_http_end(from: &str) -> Option<usize> {
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    for (at, c) in from.char_indices() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => quoted = true,
            '{' | '[' => depth += 1,
            '}' | ']' | ',' if depth == 0 => return Some(at),
            '}' | ']' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The current time in whole seconds, which every database stores as they are.
fn conf_http_now() -> i64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// Whether two times are of one second: a database may keep fewer digits than the service has.
#[allow(dead_code)]
fn conf_http_same_second(a: &str, b: &str) -> bool {
    conf_http_second(a).is_some_and(|a| conf_http_second(b) == Some(a))
}

/// The second of a time such as `2026-11-07T00:00:00.5+09:00`, counted in UTC.
fn conf_http_second(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    // A year from March, so that a leap day is its last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * month + 2) / 5 + day;
    let ahead = match text.get(19..)?.rsplit_once(['+', '-']) {
        None => 0,
        Some((_, offset)) => {
            let (hours, minutes) = offset.split_once(':')?;
            let ahead = hours.parse::<i64>().ok()? * 3_600 + minutes.parse::<i64>().ok()? * 60;
            if text.contains('+') { ahead } else { -ahead }
        }
    };
    Some(days * 86_400 + number(11, 13)? * 3_600 + number(14, 16)? * 60 + number(17, 19)? - ahead)
}

/// `text` with its times: `{{d:3}}` is the date three days after `now`, `{{dt:3}}` the time then,
/// `{{m:3}}` the time three minutes after `now`.
fn conf_http_times(text: &str, now: i64) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let (mark, after) = after.split_once("}}").unwrap_or((after, ""));
        let (kind, count) = mark.split_once(':').unwrap_or((mark, "0"));
        let unit = if kind == "m" { 60 } else { 86_400 };
        let time = conf_http_time(now + unit * count.parse::<i64>().unwrap_or_default());
        out.push_str(before);
        out.push_str(if kind == "d" { &time[..10] } else { &time });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The time `seconds` after 1970 in UTC.
fn conf_http_time(seconds: i64) -> String {
    // The civil date of a day, counted in eras of 400 years that start in March.
    let days = seconds.div_euclid(86_400) + 719_468;
    let (era, of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let of_day = seconds.rem_euclid(86_400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", of_day / 3_600, of_day / 60 % 60, of_day % 60)
}

/// What a column has to hold.
#[derive(Clone, Copy, PartialEq)]
enum ConfHttpWant<'t> {
    /// Anything, or nothing.
    Any,
    /// A value of the service's own.
    Own,
    Null,
    Text(&'t str),
}

/// What the cases say a column holds: `~` is null, `+` a value of the service's own, and `?` either.
fn conf_http_want(text: &str) -> ConfHttpWant<'_> {
    match text {
        "?" => ConfHttpWant::Any,
        "+" => ConfHttpWant::Own,
        "~" => ConfHttpWant::Null,
        _ => ConfHttpWant::Text(text),
    }
}

fn conf_http_at<'t>(want: &[ConfHttpWant<'t>], column: usize) -> Result<ConfHttpWant<'t>, String> {
    want.get(column).copied().ok_or_else(|| "too few values".to_string())
}

/// How a column differs from what it has to hold. What it is, and what the other has.
fn conf_http_column<Value: ::core::cmp::PartialEq + ::core::fmt::Debug>(
    name: &str,
    shown: bool,
    is: Option<&Value>,
    want: ConfHttpWant<'_>,
    parse: impl ::core::ops::FnOnce(&str) -> Result<Value, String>,
    same: impl ::core::ops::FnOnce(&Value, &Value) -> bool,
) -> Result<Option<(String, String)>, String> {
    let said = |v: &Value| if shown { format!("{v:?}") } else { "another value".to_string() };
    let hidden = "a value that is not printed here";
    Ok(match (want, is) {
        (ConfHttpWant::Any, _) | (ConfHttpWant::Own, Some(_)) | (ConfHttpWant::Null, None) => None,
        (ConfHttpWant::Own, None) => Some((format!("{name} is null"), "a value".to_string())),
        (ConfHttpWant::Text(want), None) => Some((format!("{name} is null"), if shown { want } else { hidden }.to_string())),
        (ConfHttpWant::Null, Some(v)) => Some((format!("{name} is {}", said(v)), "null".to_string())),
        (ConfHttpWant::Text(want), Some(v)) => {
            let wanted = parse(want)?;
            if *v == wanted || same(v, &wanted) {
                None
            } else {
                Some((format!("{name} is {}", said(v)), if shown { want } else { hidden }.to_string()))
            }
        }
    })
}

/// How the rows of `entity` differ from its lines of `want`: a line whose key the model knows is
/// that row, and any other line a row that no line names.
#[allow(clippy::type_complexity)]
fn conf_http_match<Row>(
    entity: &str,
    rows: &[Row],
    want: &[String],
    keys: &[usize],
    differs: fn(&Row, &[ConfHttpWant<'_>], bool) -> Result<Option<(String, String)>, String>,
) -> Result<Option<String>, String> {
    let mut rest: Vec<&Row> = rows.iter().collect();
    let mut new: Vec<Vec<ConfHttpWant<'_>>> = Vec::new();
    for line in want {
        let mut words = line.split_whitespace();
        if words.next() != Some(entity) {
            continue;
        }
        let texts: Vec<&str> = words.collect();
        let want: Vec<ConfHttpWant<'_>> = texts.iter().map(|t| conf_http_want(t)).collect();
        if keys.iter().any(|k| want.get(*k) == Some(&ConfHttpWant::Own)) {
            new.push(want);
            continue;
        }
        let mut at = None;
        for (i, row) in rest.iter().enumerate() {
            if differs(row, &want, true)?.is_none() {
                at = Some(i);
            }
        }
        let key: Vec<&str> = keys.iter().filter_map(|k| texts.get(*k).copied()).collect();
        let Some(at) = at else {
            return Ok(Some(format!("the store has no {entity} {}", key.join(","))));
        };
        if let Some((is, model)) = differs(rest.swap_remove(at), &want, false)? {
            return Ok(Some(format!("in {entity} {}, {is}, and the model has {model}", key.join(","))));
        }
    }
    for want in new {
        let mut why = None;
        let mut at = None;
        for (i, row) in rest.iter().enumerate() {
            match differs(row, &want, false)? {
                None => at = Some(i),
                Some(other) => why = Some(other),
            }
        }
        match (at, why) {
            (Some(at), _) => {
                rest.swap_remove(at);
            }
            (None, Some((is, model))) => return Ok(Some(format!("in the new {entity}, {is}, and the model has {model}"))),
            (None, None) => return Ok(Some(format!("the store has no new {entity}"))),
        }
    }
    Ok(if rest.is_empty() { None } else { Some(format!("the store has {} {entity} too many", rest.len())) })
}

"##;
