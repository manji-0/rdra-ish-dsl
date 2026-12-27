// Prepares each query of models.json over the schema of its model, and stops at the first whose
// parameters or columns have other types than the query says.
package main

import (
	"context"
	"encoding/json"
	"fmt"
	"os"

	"github.com/jackc/pgx/v5"
)

type value struct {
	Name, Kind, Table, Column string
	Nullable                  bool
}

type query struct {
	Name, SQL      string
	Params, Result []value
}

type model struct {
	Schema  string
	Own     []string
	Queries []query
}

func check(err error, at string) {
	if err != nil {
		panic(fmt.Sprintf("%s: %v", at, err))
	}
}

func main() {
	ctx := context.Background()
	db, err := pgx.Connect(ctx, os.Args[1])
	check(err, "connect")
	text := func(sql string, args ...any) (s string) {
		check(db.QueryRow(ctx, sql, args...).Scan(&s), sql)
		return s
	}
	// A VARCHAR compared with a parameter is compared as a text.
	name := func(oid uint32) string {
		return text(`SELECT replace($1::oid::regtype::text, 'character varying', 'text')`, oid)
	}
	declared := func(v value) string {
		table := pgx.Identifier{v.Table}.Sanitize()
		switch v.Kind {
		case "column":
			return text(`SELECT replace(atttypid::regtype::text, 'character varying', 'text')
				FROM pg_attribute WHERE attrelid = $1::text::regclass AND attname = $2`, table, v.Column)
		case "sum":
			return text(fmt.Sprintf("SELECT CASE pg_typeof(max(%[1]s))::text WHEN 'bigint' THEN 'bigint' ELSE pg_typeof(sum(%[1]s))::text END FROM %[2]s", pgx.Identifier{v.Column}.Sanitize(), table))
		}
		return v.Kind
	}
	same := func(at string, found uint32, v value) {
		if got, want := name(found), declared(v); got != want {
			panic(fmt.Sprintf("%s %s: PostgreSQL says %s, the query %s", at, v.Name, got, want))
		}
	}

	bytes, err := os.ReadFile("models.json")
	check(err, "models.json")
	var models []model
	check(json.Unmarshal(bytes, &models), "models.json")
	count := 0
	for i, m := range models {
		schema := fmt.Sprintf("rdra_typed_%d_%d", os.Getpid(), i)
		run := func(sql string) {
			_, err := db.Exec(ctx, sql)
			check(err, sql)
		}
		run("BEGIN")
		run("CREATE SCHEMA " + schema)
		run("SET LOCAL search_path = " + schema)
		run(m.Schema)
		for _, sql := range m.Own {
			run(sql)
		}
		for _, q := range m.Queries {
			prepared, err := db.Prepare(ctx, schema+q.Name, q.SQL)
			check(err, q.SQL)
			if len(prepared.ParamOIDs) != len(q.Params) || len(prepared.Fields) != len(q.Result) {
				panic(fmt.Sprintf("%s: %d parameters and %d columns", q.SQL, len(prepared.ParamOIDs), len(prepared.Fields)))
			}
			for i, p := range q.Params {
				same(q.SQL, prepared.ParamOIDs[i], p)
			}
			for i, c := range q.Result {
				field := prepared.Fields[i]
				same(q.SQL, field.DataTypeOID, c)
				if field.Name != c.Name {
					panic(fmt.Sprintf("%s: the column %s is named %s", q.SQL, c.Name, field.Name))
				}
				if c.Kind == "column" && field.TableOID != 0 {
					// The schema declares no NOT NULL on a column the database computes.
					nullable := text(`SELECT CASE WHEN attgenerated <> '' THEN 'computed' ELSE (NOT attnotnull)::text END FROM pg_attribute WHERE attrelid = $1 AND attnum = $2`,
						field.TableOID, field.TableAttributeNumber)
					if nullable != "computed" && nullable != fmt.Sprint(c.Nullable) {
						panic(fmt.Sprintf("%s %s: nullable is %s in PostgreSQL", q.SQL, c.Name, nullable))
					}
				}
			}
			count++
		}
		run("ROLLBACK")
	}
	fmt.Printf("%d queries\n", count)
}
