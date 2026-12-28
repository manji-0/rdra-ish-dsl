//! `sqlx_checked = true`: the statements in the form the `query_file!` macros of `sqlx` check
//! against a database when the crate compiles. The name of a result column carries what the macros
//! are to take of it, `"total!"`; what a database says of its own column is left for them to check.

use crate::sql::{Dialect, ResultColumn, TypedQuery};

/// What the macros hear of a result column.
pub(super) struct Told {
    /// The field of the struct a row is read into.
    pub field: String,
    /// The Rust type of a value that is not null.
    pub held: &'static str,
    /// Whether the database does not say of the column that it is never null, though it is: one it
    /// computes.
    pub unsure: bool,
}

/// `q` with a name for each result column that the macros read its field, and where the database
/// does not know them its nullability and type, from.
pub(super) fn told(
    q: &TypedQuery,
    dialect: Dialect,
    of: impl Fn(&ResultColumn) -> Told,
) -> TypedQuery {
    if q.result.is_empty() {
        return q.clone();
    }
    let (from, to) = returned(&q.sql);
    let columns = split(&q.sql[from..to], ", ");
    assert_eq!(columns.len(), q.result.len(), "{}", q.sql);
    // A database says nothing of the nulls of a column that comes out of a `UNION`.
    let table = !q.sql[to..].starts_with(" FROM (");
    let columns = columns.iter().zip(&q.result).map(|(sql, result)| {
        let told = of(result);
        let expression = split(sql, " AS ")[0];
        let column = table && is_column(expression);
        let mut name = told.field.trim_start_matches("r#").to_string();
        if !column || told.unsure {
            name.push(if result.nullable { '?' } else { '!' });
        }
        // SQLite has no type for a value that is not of a column.
        if !column && dialect == Dialect::Sqlite {
            name.push_str(&format!(": {}", told.held));
        }
        if column && name == result.name {
            sql.to_string()
        } else {
            format!("{expression} AS \"{name}\"")
        }
    });
    let columns: Vec<String> = columns.collect();
    let sql = format!("{}{}{}", &q.sql[..from], columns.join(", "), &q.sql[to..]);
    TypedQuery { sql, ..q.clone() }
}

/// Where the columns that the statement returns are in it.
fn returned(sql: &str) -> (usize, usize) {
    let select = "SELECT ";
    if sql.starts_with(select) {
        (select.len(), split(sql, " FROM ")[0].len())
    } else {
        let returning = " RETURNING ";
        let before = split(sql, returning)[0].len();
        (before + returning.len(), sql.len())
    }
}

/// Whether the expression is the name of a column, `"total"` or `"Order"."total"`.
fn is_column(sql: &str) -> bool {
    split(sql, ".").iter().all(|name| {
        let quoted = name.strip_prefix('"').and_then(|n| n.strip_suffix('"'));
        let word = |c: char| c == '_' || c.is_ascii_alphanumeric();
        match quoted {
            Some(name) => !name.replace("\"\"", "").contains('"'),
            None => name.starts_with(|c: char| c.is_ascii_lowercase()) && name.chars().all(word),
        }
    })
}

/// The parts of `sql` between each `by` that is in no name, no text and no parentheses.
fn split<'s>(sql: &'s str, by: &str) -> Vec<&'s str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut from) = (0, None, 0);
    for (at, c) in sql.char_indices() {
        if depth == 0 && quote.is_none() && at >= from && sql[at..].starts_with(by) {
            parts.push(&sql[from..at]);
            from = at + by.len();
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            },
        }
    }
    parts.push(&sql[from..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Cardinality, ValueType};

    /// The statement with its result columns, `?` after the name of one that may be null and `~`
    /// after one the database computes.
    fn rewritten(sql: &str, columns: &[&str], dialect: Dialect) -> String {
        let name = |c: &str| c.trim_end_matches(['?', '~']).to_string();
        let q = TypedQuery {
            name: "q".to_string(),
            cardinality: Cardinality::Many,
            sql: sql.to_string(),
            params: Vec::new(),
            result: (columns.iter())
                .map(|c| ResultColumn {
                    name: name(c),
                    ty: ValueType::Text,
                    nullable: c.ends_with('?'),
                })
                .collect(),
        };
        let told = told(&q, dialect, |c| Told {
            field: crate::codegen::rust::ident(&c.name),
            held: "String",
            unsure: columns.contains(&format!("{}~", c.name).as_str()),
        });
        told.sql
    }

    #[test]
    fn a_column_keeps_its_name_and_an_expression_says_what_it_is() {
        let sql = r#"SELECT "id", "o, FROM ""x"""."type", "self", "sum", to_char("on", 'a, b FROM') AS "on", "no"::text AS "no" FROM "o" ORDER BY "o"."on""#;
        let columns = ["id", "type", "self", "sum~", "on", "no?"];
        assert_eq!(
            rewritten(sql, &columns, Dialect::Postgres),
            r#"SELECT "id", "o, FROM ""x"""."type", "self" AS "self_", "sum" AS "sum!", to_char("on", 'a, b FROM') AS "on!", "no"::text AS "no?" FROM "o" ORDER BY "o"."on""#
        );
        assert!(rewritten(sql, &columns, Dialect::Sqlite).contains(r#" AS "no?: String" FROM "#));
    }

    #[test]
    fn a_column_of_a_union_says_what_it_is() {
        let sql = r#"SELECT "id", "at" FROM ((SELECT 1) UNION ALL (SELECT 2)) AS "o""#;
        assert_eq!(
            rewritten(sql, &["id", "at?"], Dialect::Postgres),
            sql.replacen(r#""id", "at""#, r#""id" AS "id!", "at" AS "at?""#, 1)
        );
    }

    #[test]
    fn a_statement_that_writes_says_it_of_what_it_returns() {
        let sql = r#"INSERT INTO "o" ("id") SELECT $1 WHERE NOT EXISTS (SELECT 1 FROM d) RETURNING '1' AS found"#;
        assert_eq!(
            rewritten(sql, &["found"], Dialect::Postgres),
            sql.replace("found", "\"found!\"")
        );
        let delete = r#"DELETE FROM "o""#;
        assert_eq!(rewritten(delete, &[], Dialect::Postgres), delete);
        let alone = "SELECT nextval('s')::bigint AS \"id\"";
        assert_eq!(
            rewritten(alone, &["id"], Dialect::Postgres),
            alone.replace("\"id\"", "\"id!\"")
        );
    }
}
