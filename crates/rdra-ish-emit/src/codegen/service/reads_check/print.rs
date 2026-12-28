//! The check of the reads as the probe of each language holds it: only tests run it, so it is in no
//! file of the service.

use super::super::super::ir::{DomainModel, Field, FieldType, Scalar};
use super::super::super::{string_literal, ts, Lang};
use super::super::skeleton::{called, Stores};
use super::super::{name, skeleton};
use super::{case, Answer, Call, Called, Case, Want};
use crate::sql::Dialect;

/// Where the probe finds what it calls.
pub(in super::super::super) struct Places<'a> {
    /// The generated code, as a prefix of its names: `domain.`, `shop::domain::`.
    pub domain: &'a str,
    /// The module of the reads, the same way.
    pub reads: &'a str,
    /// The expression that makes the test database.
    pub db: &'a str,
}

/// The check, as declarations of the probe, and what the run prints when it finds nothing wrong.
pub(in super::super::super) struct ReadsCheck {
    pub text: String,
    /// How many reads it calls, of how many the model declares.
    pub covers: String,
}

pub(in super::super::super) fn reads_check(
    lang: Lang,
    domain: &DomainModel,
    stores: &Stores,
    places: &Places<'_>,
) -> Option<ReadsCheck> {
    let (tables, declared, called) = called(domain, stores)?;
    let printer = Printer {
        domain,
        dialect: tables.dialect,
        places,
    };
    let all = declared.len();
    let cases: Vec<(&Called, Case, Option<String>)> = (declared.iter().zip(&called))
        .filter_map(|(read, called)| {
            let stored = (domain.port.iter())
                .flat_map(|p| &p.entities)
                .any(|e| e.entity == read.entity);
            // The tests have tables for the entities that have a store.
            let table = (!stored).then(|| skeleton::test_table(domain, tables, &read.entity));
            Some((called, case(domain, tables, read)?, table))
        })
        .collect();
    if cases.is_empty() {
        return None;
    }
    let covers = format!("{} of {all}", cases.len());
    let text = match lang {
        Lang::TypeScript => printer.ts(&cases),
        Lang::Rust => printer.rust(&cases),
        Lang::Go => printer.go(&cases),
    };
    Some(ReadsCheck { text, covers })
}

type Cases<'a> = [(&'a Called, Case, Option<String>)];

struct Printer<'a> {
    domain: &'a DomainModel,
    dialect: Dialect,
    places: &'a Places<'a>,
}

/// The call as a reader of the report repeats it.
fn about(called: &Called, call: &Call) -> String {
    let given = called.given.iter().zip(&call.given);
    let given: Vec<String> = given.map(|((m, _), v)| format!("{m}: {v}")).collect();
    let on = if call.on_none { " on no rows" } else { "" };
    format!("{}({}){on}", called.fun, given.join(", "))
}

/// The places of the answers a call wants, -1 for the end of a page.
fn wanted(call: &Call) -> String {
    let each = call.want.iter().map(|w| match w {
        Want::Answer(i) => i.to_string(),
        Want::EndOfPage => "-1".to_string(),
    });
    each.collect::<Vec<_>>().join(", ")
}

fn literals(texts: &[String]) -> String {
    let each: Vec<String> = texts.iter().map(|t| string_literal(t)).collect();
    each.join(", ")
}

/// Whether two texts may be one value of `ty`: `1` and `1.00`, or a time with `.5` and `.500`.
fn is_loose(domain: &DomainModel, ty: &FieldType) -> bool {
    matches!(
        domain.scalar(ty),
        Some(Scalar::Money | Scalar::Decimal | Scalar::DateTime)
    )
}

impl Printer<'_> {
    /// The type of a row, of the domain or of the reads.
    fn row_type(&self, ty: &str) -> String {
        match skeleton::unmarked(ty) {
            Some(name) => format!("{}{name}", self.places.domain),
            None => format!("{}{ty}", self.places.reads),
        }
    }

    /// The members of a query, with `after` where it is given.
    fn members(
        &self,
        called: &Called,
        call: &Call,
        value: &dyn Fn(&Field, &str) -> String,
    ) -> Vec<(String, String)> {
        (called.given.iter().zip(&call.given))
            .map(|((member, field), text)| {
                let value = field.as_ref().map_or(text.clone(), |f| value(f, text));
                (member.clone(), value)
            })
            .collect()
    }

    // ── TypeScript ──

    fn ts(&self, cases: &Cases<'_>) -> String {
        let (domain, reads) = (self.places.domain, self.places.reads);
        let run = match self.dialect {
            Dialect::Postgres => "await db.query(sql);",
            Dialect::Sqlite => "db.exec(sql);",
        };
        let value = |f: &Field, text: &str| self.ts_value(f, text);
        let mut body = String::new();
        for (called, case, table) in cases {
            let fun = format!("{reads}{}", called.fun);
            body.push_str("  {\n    await run(\"BEGIN\");\n");
            if let Some(table) = table {
                body.push_str(&format!("    await run({});\n", string_literal(table)));
            }
            body.push_str(&format!(
                "    const answers: readonly string[] = [{}];\n",
                literals(&case.answers)
            ));
            let shown = match &called.answer {
                Answer::Count => "globalThis.String".to_string(),
                Answer::Sum(f) => format!("(sum) => {}", self.ts_shown("sum", f)),
                Answer::Rows { members, .. } => {
                    let each: Vec<String> = (members.iter())
                        .map(|(m, f)| self.ts_shown(&format!("row{}", ts_member(m)), f))
                        .collect();
                    format!("(row) => [{}].join(\", \")", each.join(", "))
                }
            };
            let listed: Vec<String> = (case.calls.iter())
                .map(|call| {
                    let mut members = self.members(called, call, &value);
                    if let Some((after, _)) = &called.after {
                        members.push((after.clone(), "null".to_string()));
                    }
                    let members: Vec<String> =
                        members.iter().map(|(m, v)| format!("{m}: {v}")).collect();
                    let query =
                        (called.query.as_ref()).map(|_| format!("{{ {} }}, ", members.join(", ")));
                    format!(
                        "      [{}, {}[{}]],\n",
                        string_literal(&about(called, call)),
                        query.unwrap_or_default(),
                        wanted(call)
                    )
                })
                .collect();
            let (ty, query, given) = match &called.query {
                Some(ty) => (format!("{reads}{ty}, "), "query, ", ", query"),
                None => (String::new(), "", ""),
            };
            let got = match (&called.answer, &called.after) {
                (_, Some((after, cursor))) => {
                    let after = match after.as_str() {
                        "after" => "after".to_string(),
                        other => format!("{other}: after"),
                    };
                    format!(
                        "await $pages((after: {reads}{cursor} | null) => {fun}(db, {{ ...query, {after} }}), {shown})"
                    )
                }
                (Answer::Rows { .. }, None) => format!(
                    "$rows(await {fun}(db{given}), {shown}){}",
                    if case.ordered { "" } else { ".sort()" }
                ),
                _ => format!("$one(await {fun}(db{given}), {shown})"),
            };
            // The first call finds no rows.
            body.push_str(&format!(
                "    const calls: readonly (readonly [string, {ty}readonly number[]])[] = [\n{}    ];\n    for (const [i, [call, {query}want]] of calls.entries()) {{\n      if (i === 1) {{\n        await run({});\n      }}\n      compare(call, answers, {got}, want);\n    }}\n    await run(\"ROLLBACK\");\n  }}\n",
                listed.concat(),
                string_literal(&case.insert),
            ));
        }
        let check = TS_CHECK
            .replace("@OPEN", self.places.db)
            .replace("@RUN", run)
            .replace("@BODY", &body);
        with_helpers(check, &TS_HELPERS).replace("@Result", &format!("{domain}Result"))
    }

    fn ts_value(&self, f: &Field, text: &str) -> String {
        let bare = match self.domain.scalar(&f.ty) {
            Some(Scalar::Int | Scalar::Bool) => text.to_string(),
            _ => string_literal(text),
        };
        match &f.ty {
            FieldType::Enum(_) | FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String) => {
                bare
            }
            ty => format!(
                "$must({}{}.parse({bare}))",
                self.places.domain,
                ts::field_type(ty)
            ),
        }
    }

    fn ts_shown(&self, at: &str, f: &Field) -> String {
        if is_loose(self.domain, &f.ty) {
            format!("$exact(globalThis.String({at}))")
        } else {
            format!("globalThis.String({at})")
        }
    }

    // ── Rust ──

    fn rust(&self, cases: &Cases<'_>) -> String {
        let (domain, reads) = (self.places.domain, self.places.reads);
        let value = |f: &Field, text: &str| match self.domain.scalar(&f.ty) {
            _ if matches!(f.ty, FieldType::Scalar(Scalar::Int | Scalar::Bool)) => text.to_string(),
            _ => format!("given({})", string_literal(text)),
        };
        let shown = |at: &str, f: &Field| {
            let text = if f.nullable {
                format!("or_null(&{at})")
            } else {
                format!("{at}.to_string()")
            };
            if is_loose(self.domain, &f.ty) {
                format!("exact({text})")
            } else {
                text
            }
        };
        let mut body = String::new();
        for (called, case, table) in cases {
            let fun = format!("{reads}{}", called.fun);
            body.push_str(
                "    db.block_on(async {\n        let mut tx = db.begin().await.expect(\"a transaction\");\n",
            );
            let run = |sql: &str| {
                format!(
                    "        sqlx::raw_sql({}).execute(&mut *tx.0).await.expect(\"the rows of the check are stored\");\n",
                    string_literal(sql)
                )
            };
            if let Some(table) = table {
                body.push_str(&run(table));
            }
            body.push_str(&format!(
                "        let answers = &[{}];\n",
                literals(&case.answers)
            ));
            match &called.answer {
                Answer::Count => {
                    body.push_str("        let show = |count: &i64| count.to_string();\n");
                }
                Answer::Sum(f) => {
                    let ty = super::super::super::rust::field_type(&f.ty);
                    let ty = match &f.ty {
                        FieldType::Scalar(Scalar::Int | Scalar::Bool | Scalar::String) => ty,
                        _ => format!("{domain}{ty}"),
                    };
                    body.push_str(&format!(
                        "        let show = |sum: &Option<{ty}>| {};\n",
                        shown("*sum", f).replace("&*sum", "sum")
                    ));
                }
                Answer::Rows { ty, members } => {
                    let each: Vec<String> = (members.iter())
                        .map(|(m, f)| shown(&format!("row.{m}"), f))
                        .collect();
                    body.push_str(&format!(
                        "        let show = |row: &{}| [{}].join(\", \");\n",
                        self.row_type(ty),
                        each.join(", ")
                    ));
                }
            }
            let listed: Vec<String> = (case.calls.iter())
                .map(|call| {
                    let mut members = self.members(called, call, &value);
                    if let Some((after, _)) = &called.after {
                        members.push((after.clone(), "None".to_string()));
                    }
                    let members: Vec<String> =
                        members.iter().map(|(m, v)| format!("{m}: {v}")).collect();
                    let query = (called.query.as_ref())
                        .map(|ty| format!("{reads}{ty} {{ {} }}, ", members.join(", ")));
                    format!(
                        "                ({}, {}&[{}][..]),\n",
                        string_literal(&about(called, call)),
                        query.unwrap_or_default(),
                        wanted(call)
                    )
                })
                .collect();
            let (query, given) = match called.query {
                Some(_) => ("query, ", ", &query"),
                None => ("", ""),
            };
            let got = match (&called.answer, &called.after) {
                (_, Some((after, _))) => format!("pages!({fun}, tx, query, {after}, show)"),
                (Answer::Rows { .. }, None) => format!(
                    "{}({fun}(&mut *tx.0{given}).await.map(|rows| rows.iter().map(show).collect()))",
                    if case.ordered { "all" } else { "in_no_order" }
                ),
                _ => format!("all({fun}(&mut *tx.0{given}).await.map(|one| vec![show(&one)]))"),
            };
            // The first call finds no rows.
            body.push_str(&format!(
                "        let calls = [\n{}        ];\n        for (i, (call, {query}want)) in calls.into_iter().enumerate() {{\n            if i == 1 {{\n        {}            }}\n            let got = {got};\n            compare(&mut wrong, call, answers, got, want);\n        }}\n",
                listed.concat(),
                run(&case.insert),
            ).replace("\n                (", "\n            ("));
            body.push_str("    });\n");
        }
        let check = RS_CHECK
            .replace("@DOMAIN", domain)
            .replace("@Db", &name(self.domain, "Db"))
            .replace("@TestDb", &name(self.domain, "TestDb"))
            .replace("@OPEN", self.places.db)
            .replace("@BODY", &body);
        with_helpers(check, &RS_HELPERS)
    }

    // ── Go ──

    fn go(&self, cases: &Cases<'_>) -> String {
        let (domain, reads) = (self.places.domain, self.places.reads);
        let value = |f: &Field, text: &str| match self.domain.scalar(&f.ty) {
            Some(Scalar::Int | Scalar::Bool) => text.to_string(),
            _ => string_literal(text),
        };
        let shown = |at: &str, f: &Field| {
            let text = if f.nullable {
                format!("rdraOrNull({at})")
            } else {
                format!("fmt.Sprint({at})")
            };
            if is_loose(self.domain, &f.ty) {
                format!("rdraExact({text})")
            } else {
                text
            }
        };
        let (begin, exec, undo) = match self.dialect {
            Dialect::Postgres => (
                "db.Pool.Begin(ctx)",
                "tx.Exec(ctx, sql)",
                "tx.Rollback(ctx)",
            ),
            Dialect::Sqlite => (
                "db.DB.BeginTx(ctx, nil)",
                "tx.ExecContext(ctx, sql)",
                "tx.Rollback()",
            ),
        };
        let mut body = String::new();
        for (called, case, table) in cases {
            let fun = format!("{reads}{}", called.fun);
            body.push_str(&format!(
                "\tfunc() {{\n\t\ttx, err := {begin}\n\t\tif err != nil {{\n\t\t\tpanic(err)\n\t\t}}\n\t\tdefer {undo}\n\t\trun := func(sql string) {{\n\t\t\tif _, err := {exec}; err != nil {{\n\t\t\t\tpanic(err)\n\t\t\t}}\n\t\t}}\n"
            ));
            if let Some(table) = table {
                body.push_str(&format!("\t\trun({})\n", string_literal(table)));
            }
            body.push_str(&format!(
                "\t\tanswers := []string{{{}}}\n",
                literals(&case.answers)
            ));
            let row = match &called.answer {
                Answer::Count => {
                    body.push_str(
                        "\t\tshow := func(count int64) string { return fmt.Sprint(count) }\n",
                    );
                    String::new()
                }
                Answer::Sum(f) => {
                    let ty = super::super::super::go::field_type(&f.ty);
                    let ty = match ty.starts_with(char::is_uppercase) {
                        true => format!("{domain}{ty}"),
                        false => ty,
                    };
                    body.push_str(&format!(
                        "\t\tshow := func(sum *{ty}) string {{ return {} }}\n",
                        shown("sum", f)
                    ));
                    String::new()
                }
                Answer::Rows { ty, members } => {
                    let each: Vec<String> = (members.iter())
                        .map(|(m, f)| shown(&format!("row.{m}"), f))
                        .collect();
                    let ty = self.row_type(ty);
                    body.push_str(&format!(
                        "\t\tshow := func(row {ty}) string {{\n\t\t\treturn strings.Join([]string{{{}}}, \", \")\n\t\t}}\n",
                        each.join(", ")
                    ));
                    ty
                }
            };
            let ty = (called.query.as_ref()).map(|ty| format!("{reads}{ty}"));
            let listed: Vec<String> = (case.calls.iter())
                .map(|call| {
                    let members = self.members(called, call, &value);
                    let members: Vec<String> =
                        members.iter().map(|(m, v)| format!("{m}: {v}")).collect();
                    let ty = ty.as_deref().unwrap_or("struct{}");
                    format!(
                        "\t\t\t{{{}, {ty}{{{}}}, []int{{{}}}}},\n",
                        string_literal(&about(called, call)),
                        members.join(", "),
                        wanted(call)
                    )
                })
                .collect();
            let of = |query: &str| match &ty {
                Some(_) => format!("{fun}(ctx, tx, {query})"),
                None => format!("{fun}(ctx, tx)"),
            };
            let got = match (&called.answer, &called.after) {
                (_, Some((after, cursor))) => format!(
                    "rdraPages(func(after *{reads}{cursor}) ([]{row}, *{reads}{cursor}, error) {{\n\t\t\t\tquery := asks.query\n\t\t\t\tquery.{after} = after\n\t\t\t\tpage, err := {}\n\t\t\t\treturn page.Rows, page.Next, err\n\t\t\t}}, show)",
                    of("query")
                ),
                // The two results of a call are the only arguments Go takes them as.
                (Answer::Rows { .. }, None) => {
                    format!("rdraRows({}, show)({})", case.ordered, of("asks.query"))
                }
                _ => format!("rdraOne(show)({})", of("asks.query")),
            };
            // The first call finds no rows.
            body.push_str(&format!(
                "\t\tcalls := []rdraCall[{}]{{\n{}\t\t}}\n\t\tfor i, asks := range calls {{\n\t\t\tif i == 1 {{\n\t\t\t\trun({})\n\t\t\t}}\n\t\t\tcompare(asks.call, answers, {got}, asks.want)\n\t\t}}\n",
                ty.as_deref().unwrap_or("struct{}"),
                listed.concat(),
                string_literal(&case.insert),
            ));
            body.push_str("\t}()\n");
        }
        let check = GO_CHECK
            .replace("@READS", reads)
            .replace("@OPEN", self.places.db)
            .replace("@BODY", &body);
        with_helpers(check, &GO_HELPERS)
    }
}

/// The access to a property that [`ts::property`] spelled.
fn ts_member(property: &str) -> String {
    if property.starts_with('"') {
        format!("[{property}]")
    } else {
        format!(".{property}")
    }
}

/// `text` after those of `helpers` that it calls. A helper calls only ones after it.
fn with_helpers(text: String, helpers: &[(&str, &str)]) -> String {
    let mut out = text;
    for (helper, declared) in helpers {
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        let called = ["(", "!("].iter().any(|open| {
            let call = format!("{helper}{open}");
            out.match_indices(&call)
                .any(|(at, _)| !out[..at].ends_with(word))
        });
        if called {
            out = format!("{declared}\n{out}");
        }
    }
    out.replace("@END", END_OF_PAGE)
}

/// The line of an answer where a page ends.
const END_OF_PAGE: &str = "the end of a page";

const TS_HELPERS: [(&str, &str); 5] = [
    (
        "$pages",
        r#"/** The lines of every page, up to one with none after it. */
const $pages = async <Row, After>(
  page: (after: After | null) => Promise<@Result<Readonly<{ rows: readonly Row[]; next: After | null }>, unknown>>,
  show: (row: Row) => string,
): Promise<string[]> => {
  const got: string[] = [];
  let after: After | null = null;
  do {
    const r: @Result<Readonly<{ rows: readonly Row[]; next: After | null }>, unknown> = await page(after);
    if (!r.ok) {
      return [...got, `the error ${globalThis.String(r.error)}`];
    }
    got.push(...r.value.rows.map(show), "@END");
    after = r.value.next;
  } while (after !== null && got.length < 1000);
  return got;
};
"#,
    ),
    (
        "$rows",
        r#"const $rows = <Row>(r: @Result<readonly Row[], unknown>, show: (row: Row) => string): string[] =>
  r.ok ? r.value.map(show) : [`the error ${globalThis.String(r.error)}`];
"#,
    ),
    (
        "$one",
        r#"const $one = <T>(r: @Result<T, unknown>, show: (value: T) => string): string[] =>
  [r.ok ? show(r.value) : `the error ${globalThis.String(r.error)}`];
"#,
    ),
    (
        "$exact",
        r#"/** An amount or a time without the zeros at the end of its fraction. */
const $exact = (text: string): string => (text.includes(".") ? text.replace(/\.?0*(Z?)$/, "$1") : text);
"#,
    ),
    (
        "$must",
        r#"const $must = <T>(r: @Result<T, unknown>): T => {
  if (!r.ok) {
    throw new globalThis.Error("a value of the check is none of the model");
  }
  return r.value;
};
"#,
    ),
];

const TS_CHECK: &str = r#"/**
 * Calls each declared read on rows made for it, and compares what it returns with the answer the
 * model gives. Returns what is wrong, one line each.
 */
const checkReads = async (): Promise<readonly string[]> => {
  const wrong: string[] = [];
  const test = @OPEN;
  await test.reset();
  const db = test.reader;
  const run = async (sql: string): Promise<void> => {
    @RUN
  };
  /** `want`: the places in `answers` of the lines the call returns, -1 for the end of a page. */
  const compare = (call: string, answers: readonly string[], got: readonly string[], want: readonly number[]): void => {
    const lines = want.map((i) => answers[i] ?? "@END");
    for (let i = 0; i < lines.length || i < got.length; i++) {
      if (lines[i] !== got[i]) {
        wrong.push(`${call}: line ${i + 1} of the answer: want ${lines[i] ?? "no more"}, got ${got[i] ?? "no more"}`);
        return;
      }
    }
  };
@BODY  return wrong;
};
"#;

const RS_HELPERS: [(&str, &str); 6] = [
    (
        "pages",
        r#"/// The lines of every page, up to one with none after it.
macro_rules! pages {
    ($read:path, $tx:ident, $query:expr, $after:ident, $show:ident) => {{
        let mut query = $query;
        let mut got: Vec<String> = Vec::new();
        loop {
            match $read(&mut *$tx.0, &query).await {
                Ok(page) => {
                    got.extend(page.rows.iter().map($show));
                    got.push("@END".to_string());
                    match page.next {
                        Some(next) if got.len() < 1000 => query.$after = Some(next),
                        _ => break,
                    }
                }
                Err(why) => {
                    got.push(format!("the error {why}"));
                    break;
                }
            }
        }
        got
    }};
}
"#,
    ),
    (
        "in_no_order",
        r#"fn in_no_order(got: Result<Vec<String>, impl std::fmt::Display>) -> Vec<String> {
    let mut lines = all(got);
    lines.sort();
    lines
}
"#,
    ),
    (
        "all",
        r#"fn all(got: Result<Vec<String>, impl std::fmt::Display>) -> Vec<String> {
    got.unwrap_or_else(|why| vec![format!("the error {why}")])
}
"#,
    ),
    (
        "exact",
        r#"/// An amount or a time without the zeros at the end of its fraction.
fn exact(text: String) -> String {
    let (number, zone) = text.strip_suffix('Z').map_or((text.as_str(), ""), |number| (number, "Z"));
    if number.contains('.') {
        format!("{}{zone}", number.trim_end_matches('0').trim_end_matches('.'))
    } else {
        text
    }
}
"#,
    ),
    (
        "or_null",
        r#"fn or_null(value: &Option<impl std::fmt::Display>) -> String {
    value.as_ref().map_or("null".to_string(), ToString::to_string)
}
"#,
    ),
    (
        "given",
        r#"fn given<T: std::str::FromStr>(text: &str) -> T {
    text.parse().ok().expect("a value of the model")
}
"#,
    ),
];

const RS_CHECK: &str = r#"/// Calls each declared read on rows made for it, and compares what it returns with the answer the
/// model gives. Returns what is wrong, one line each.
fn check_reads() -> Vec<String> {
    use @DOMAIN{@Db as _, @TestDb as _};
    /// `want`: the places in `answers` of the lines the call returns, -1 for the end of a page.
    fn compare(wrong: &mut Vec<String>, call: &str, answers: &[&str], got: Vec<String>, want: &[i32]) {
        let line = |i: &i32| usize::try_from(*i).map_or("@END", |i| answers[i]);
        for i in 0..want.len().max(got.len()) {
            let (want, got) = (want.get(i).map(line), got.get(i).map(String::as_str));
            if want != got {
                let [want, got] = [want, got].map(|line| line.unwrap_or("no more"));
                wrong.push(format!("{call}: line {} of the answer: want {want}, got {got}", i + 1));
                return;
            }
        }
    }
    let db = @OPEN;
    let mut wrong = Vec::new();
@BODY    wrong
}
"#;

const GO_HELPERS: [(&str, &str); 5] = [
    (
        "rdraPages",
        r#"// rdraPages returns the lines of every page, up to one with none after it.
func rdraPages[Row, After any](page func(after *After) ([]Row, *After, error), show func(Row) string) []string {
	var got []string
	var after *After
	for {
		rows, next, err := page(after)
		if err != nil {
			return append(got, "the error "+err.Error())
		}
		for _, row := range rows {
			got = append(got, show(row))
		}
		got = append(got, "@END")
		if next == nil || len(got) > 1000 {
			return got
		}
		after = next
	}
}
"#,
    ),
    (
        "rdraRows",
        r#"// rdraRows takes what a read of rows returns and gives its lines, sorted where the read has no order.
func rdraRows[Row any](ordered bool, show func(Row) string) func([]Row, error) []string {
	return func(rows []Row, err error) []string {
		if err != nil {
			return []string{"the error " + err.Error()}
		}
		var got []string
		for _, row := range rows {
			got = append(got, show(row))
		}
		if !ordered {
			sort.Strings(got)
		}
		return got
	}
}
"#,
    ),
    (
        "rdraOne",
        r#"// rdraOne takes what a read of one number returns and gives its line.
func rdraOne[T any](show func(T) string) func(T, error) []string {
	return func(value T, err error) []string {
		if err != nil {
			return []string{"the error " + err.Error()}
		}
		return []string{show(value)}
	}
}
"#,
    ),
    (
        "rdraExact",
        r#"// rdraExact returns an amount or a time without the zeros at the end of its fraction.
func rdraExact(text string) string {
	number, zoned := strings.CutSuffix(text, "Z")
	if strings.Contains(number, ".") {
		number = strings.TrimSuffix(strings.TrimRight(number, "0"), ".")
	}
	if zoned {
		return number + "Z"
	}
	return number
}
"#,
    ),
    (
        "rdraOrNull",
        r#"func rdraOrNull[T any](value *T) string {
	if value == nil {
		return "null"
	}
	return fmt.Sprint(*value)
}
"#,
    ),
];

const GO_CHECK: &str = r#"// rdraCall is one call of a read. want has the places in the answers of the lines it returns, -1 for
// the end of a page.
type rdraCall[Query any] struct {
	call  string
	query Query
	want  []int
}

// rdraCheckReads calls each declared read on rows made for it, and compares what it returns with the
// answer the model gives. It returns what is wrong, one line each.
func rdraCheckReads(ctx context.Context) []string {
	db, ok := @OPEN.(@READSTestDatabase)
	if !ok {
		return []string{"the test database is no TestDatabase"}
	}
	var wrong []string
	compare := func(call string, answers, got []string, want []int) {
		for i := range max(len(got), len(want)) {
			line, found := "no more", "no more"
			if i < len(want) {
				line = "@END"
				if want[i] >= 0 {
					line = answers[want[i]]
				}
			}
			if i < len(got) {
				found = got[i]
			}
			if line != found {
				wrong = append(wrong, fmt.Sprintf("%s: line %d of the answer: want %s, got %s", call, i+1, line, found))
				return
			}
		}
	}
@BODY	return wrong
}
"#;
