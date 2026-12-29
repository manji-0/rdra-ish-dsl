//! The runner of the HTTP check in Rust: a section of the harness.

use super::super::ir::{DomainModel, Field, PortDecl, PortEntity};
use super::super::rust::ident;
use super::super::rust_port::{called, parse};
use super::super::skeleton::{unwritten_mark, Skeleton, HEADER};
use super::super::{snake, string_literal, CodegenError, Lang};
use super::{CASES_FORMAT, HTTP_FAULT, HTTP_OK, HTTP_UNWRITTEN};

/// The types the section declares.
const TYPES: [&str; 3] = ["HttpRequest", "HttpResponse", "ConfHttpCase"];

/// What the file of [`sender`] is about.
pub const SENDER: &str = "the HTTP check";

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
/// `request.left` has the ids that the service then finds by itself, and `request.rows` all rows.
pub {fun} send(db: {own}Database, request: HttpRequest) -> HttpResponse {{
    let _ = (db, request);
    {unwritten}
}}

/// The status the service answers a refusal with. The code of one by a condition is the id of
/// the condition; a value that a DTO does not read has the code `request` and the status 400.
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
    let taken = |name: &&&str| {
        ["struct", "enum", "type", "trait"].iter().any(|item| {
            let head = format!("pub {item} {name}");
            (code.lines().filter_map(|l| l.strip_prefix(&head)))
                .any(|rest| rest.starts_with([' ', '<', '(', ';', ':']))
        })
    };
    if let Some(name) = TYPES.iter().find(taken) {
        return Err(CodegenError::Http(format!(
            "a declaration of the model generates the type name `{name}`, which the HTTP check takes"
        )));
    }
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
        .replace("{unwritten}", HTTP_UNWRITTEN)
        .replace("{seed}", &called(port.asynchronous, "port", "seed(rows)"))
        .replace(
            "{snapshot}",
            &called(port.asynchronous, "port", "snapshot()"),
        );
    let (mut changed, mut rows) = (String::new(), String::new());
    for e in &port.entities {
        let (field, entity) = (ident(&e.field), string_literal(&e.entity));
        let keys: Vec<String> = (e.columns.iter().enumerate())
            .filter(|(_, c)| e.key.has(&c.wire))
            .map(|(i, _)| i.to_string())
            .collect();
        changed.push_str(&format!(
            "    if before.{field}.len() != after.{field}.len() || before.{field}.iter().any(|row| !after.{field}.contains(row)) {{\n        return Some({entity});\n    }}\n"
        ));
        rows.push_str(&format!(
            "    if let Some(why) = conf_http_match({entity}, &after.{field}, want, &[{}], {})? {{\n        return Ok(Some(why));\n    }}\n",
            keys.join(", "),
            differs(e)
        ));
    }
    out.push_str(&format!(
        "/// The first entity whose rows are not the ones before.\nfn conf_http_changed(before: &StoreSnapshot, after: &StoreSnapshot) -> Option<&'static str> {{\n    let _ = (before, after);\n{changed}    None\n}}\n\n/// How the rows of the store differ from `want`, one line per row.\nfn conf_http_rows(after: &StoreSnapshot, want: &[String]) -> Result<Option<String>, String> {{\n    let _ = (after, want);\n{rows}    Ok(None)\n}}\n\n"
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
        format!(
            "    if let Some(why) = conf_http_column({}, {}, {is}, want.get({i}), |t| {{\n        let mut conf_args = ::core::iter::once(t);\n        Ok({})\n    }})? {{\n        return Ok(Some(why));\n    }}\n",
            string_literal(&format!("{}.{}", e.entity, column.wire)),
            column.mark.is_none(),
            parse(domain, &column.ty, false)
        )
    };
    let (keys, others): (Vec<_>, Vec<_>) =
        (e.columns.iter().enumerate()).partition(|(_, c)| e.key.has(&c.wire));
    out.push_str(&format!(
        "/// How a {} row differs from the values `want`, or in its key alone.\n#[allow(unused_mut)]\nfn {}(row: &{}, want: &[&str], key: bool) -> Result<Option<String>, String> {{\n{}    if key {{\n        return Ok(None);\n    }}\n{}    Ok(None)\n}}\n\n",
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
    /// `POST`
    pub method: String,
    /// The path, percent-encoded: `/orders/101/pay`.
    pub path: String,
    /// The body as JSON; none for an API with no request DTO.
    pub body: Option<String>,
    /// The actor that performs the use case: the service adds what says who that is, such as a
    /// token or a session. None where the model names no actor.
    pub caller: Option<String>,
    /// What the use case takes that the request has no place for, by name: the id of a row that
    /// the service finds by itself, such as the account of a session.
    pub left: ::std::collections::BTreeMap<String, String>,
    /// What the store holds.
    pub rows: StoreSnapshot,
    /// The time the times of the rows are told from, in UTC: `2026-11-07T00:00:00Z`.
    pub now: String,
}

/// What the router answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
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
}

/// Sends the calls of `cases` (the file `codegen --code` writes) through `send`, each to a fresh
/// port that holds the rows of its state, and compares the status and the rows stored with the
/// model. `sets_clock` says whether the service takes the time of a request for the current one.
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
    let mut unwritten: ::std::collections::BTreeMap<String, usize> = ::std::collections::BTreeMap::new();
    let mut called: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let (mut runs, mut refused) = (0_usize, 0_usize);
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
            "C" | "X" => {
                let case = ::core::mem::take(&mut case);
                if faults.contains_key(&case.api) {
                    continue;
                }
                if case.clock && !sets_clock {
                    *at_clock.entry(case.api).or_insert(0) += 1;
                    continue;
                }
                let answer = if kind == "X" { Some(rest) } else { None };
                match conf_http_case(&mut new_port(), &case, answer, &status, &send) {
                    Err(why) if why == CONF_UNIMPLEMENTED => {
                        *unwritten.entry(case.api).or_insert(0) += 1;
                    }
                    Err(why) => {
                        let body = case.body.as_ref().map_or(String::new(), |b| format!(" with {b}"));
                        let fault = format!("{fault}{}: {} {}{body} {why} (case at line {})", case.api, case.method, case.path, n + 1);
                        // One line, whatever the service says.
                        let fault = fault.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                        faults.insert(case.api, fault);
                    }
                    Ok(()) => {
                        called.insert(case.api);
                        if answer.is_some() {
                            refused += 1;
                        } else {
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
    let mut line = format!("{ok}{runs} calls that run and {refused} refused, through {} APIs", called.len());
    if !at_clock.is_empty() {
        line.push_str(&format!("; not sent, since SETS_CLOCK is false: {}", each(&at_clock)));
    }
    if !unwritten.is_empty() {
        line.push_str(&format!("; stopped at a function that is not written: {}", each(&unwritten)));
    }
    Ok(line)
}

/// Sends one request: `answer` is what the model refuses it with, none for a call it runs.
fn conf_http_case<Port: ConformancePort>(
    port: &mut Port,
    case: &ConfHttpCase,
    answer: Option<&str>,
    status: &impl ::core::ops::Fn(u16, &str, &str) -> u16,
    send: &impl ::core::ops::Fn(&mut Port, HttpRequest) -> HttpResponse,
) -> Result<(), String> {
    // Whole seconds, which every database stores as they are.
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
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
        rows: rows.clone(),
        now: conf_http_time(now),
    };
    {seed};
    let before = {snapshot};
    let sent = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(|| conf_catch(|| send(port, request))));
    let response = match sent {
        Ok(response) => response?,
        Err(payload) => {
            let why = conf_message(&*payload).unwrap_or("no text");
            return Err(format!("panics: {why}"));
        }
    };
    let after = {snapshot};
    let is = response.status;
    let mut said: String = response.body.chars().take(300).collect();
    if !said.is_empty() {
        said = format!(" {said}");
    }
    let Some(answer) = answer else {
        if !(200..300).contains(&is) {
            return Err(format!("is answered {is}{said}, and the model runs the call"));
        }
        let want: Vec<String> = case.after.iter().map(|line| conf_http_times(line, now)).collect();
        return match conf_http_rows(&after, &want)? {
            Some(why) => Err(format!("is answered {is}, but {why}")),
            None => Ok(()),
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
        _ => {
            let want = status(given.parse().unwrap_or_default(), code, detail);
            (is == want, format!("the model refuses the call: {want}, {code} ({detail})"))
        }
    };
    if !fits {
        return Err(format!("is answered {is}{said}, and {wanted}"));
    }
    match conf_http_changed(&before, &after) {
        Some(entity) => Err(format!("is answered {is}, but changes the rows of {entity}")),
        None => Ok(()),
    }
}

/// `text` with its times: `{{d:3}}` is the date three days after `now`, `{{dt:3}}` the time then.
fn conf_http_times(text: &str, now: i64) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let (mark, after) = after.split_once("}}").unwrap_or((after, ""));
        let (kind, days) = mark.split_once(':').unwrap_or((mark, "0"));
        let time = conf_http_time(now + 86_400 * days.parse::<i64>().unwrap_or_default());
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

/// How a column differs from what the model says: `~` is null, `+` a value of the service's own,
/// and `?` either.
fn conf_http_column<Value: ::core::cmp::PartialEq + ::core::fmt::Debug>(
    name: &str,
    shown: bool,
    is: Option<&Value>,
    want: Option<&&str>,
    parse: impl ::core::ops::FnOnce(&str) -> Result<Value, String>,
) -> Result<Option<String>, String> {
    let want = *want.ok_or_else(|| "too few values".to_string())?;
    let said = |v: &Value| if shown { format!("{v:?}") } else { "another value".to_string() };
    let model = if shown { want } else { "a value it does not print" };
    Ok(match (want, is) {
        ("?", _) | ("+", Some(_)) | ("~", None) => None,
        ("+", None) => Some(format!("{name} is null, and the model has a value")),
        (_, None) => Some(format!("{name} is null, and the model has {model}")),
        ("~", Some(v)) => Some(format!("{name} is {}, and the model has null", said(v))),
        (_, Some(v)) => {
            let wanted = parse(want)?;
            if *v == wanted {
                None
            } else {
                Some(format!("{name} is {}, and the model has {model}", said(v)))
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
    differs: fn(&Row, &[&str], bool) -> Result<Option<String>, String>,
) -> Result<Option<String>, String> {
    let mut rest: Vec<&Row> = rows.iter().collect();
    let mut new: Vec<Vec<&str>> = Vec::new();
    for line in want {
        let mut words = line.split_whitespace();
        if words.next() != Some(entity) {
            continue;
        }
        let want: Vec<&str> = words.collect();
        if keys.iter().any(|k| want.get(*k) == Some(&"+")) {
            new.push(want);
            continue;
        }
        let mut at = None;
        for (i, row) in rest.iter().enumerate() {
            if differs(row, &want, true)?.is_none() {
                at = Some(i);
            }
        }
        let key: Vec<&str> = keys.iter().filter_map(|k| want.get(*k).copied()).collect();
        let Some(at) = at else {
            return Ok(Some(format!("the store has no {entity} {}", key.join(","))));
        };
        if let Some(why) = differs(rest.swap_remove(at), &want, false)? {
            return Ok(Some(format!("in {entity} {}, {why}", key.join(","))));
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
            (None, Some(why)) => return Ok(Some(format!("in the new {entity}, {why}"))),
            (None, None) => return Ok(Some(format!("the store has no new {entity}"))),
        }
    }
    Ok(if rest.is_empty() { None } else { Some(format!("the store has {} {entity} too many", rest.len())) })
}

"##;
