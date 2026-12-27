// Prepares each query of models.json over the schema of its model, and runs the ones that only
// read: SQLite gives a parameter no type, so what is compared is the columns.
package main

import (
	"database/sql"
	"encoding/json"
	"fmt"
	"os"
	"strings"

	_ "modernc.org/sqlite"
)

type column struct{ Name, Kind string }

type query struct {
	Name, SQL      string
	Params, Result []column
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
	bytes, err := os.ReadFile("models.json")
	check(err, "models.json")
	var models []model
	check(json.Unmarshal(bytes, &models), "models.json")
	count := 0
	for _, m := range models {
		db, err := sql.Open("sqlite", ":memory:")
		check(err, "open")
		// Each connection has a memory of its own.
		db.SetMaxOpenConns(1)
		for _, sql := range append([]string{m.Schema}, m.Own...) {
			_, err := db.Exec(sql)
			check(err, sql)
		}
		for _, q := range m.Queries {
			prepared, err := db.Prepare(q.SQL)
			check(err, q.SQL)
			check(prepared.Close(), q.SQL)
			count++
			if !strings.HasPrefix(q.SQL, "SELECT") {
				continue
			}
			zeros := make([]any, len(q.Params))
			for i := range zeros {
				zeros[i] = 0
			}
			rows, err := db.Query(q.SQL, zeros...)
			check(err, q.SQL)
			names, err := rows.Columns()
			check(err, q.SQL)
			if len(names) != len(q.Result) {
				panic(fmt.Sprintf("%s: %d columns", q.SQL, len(names)))
			}
			for i, c := range q.Result {
				if c.Kind == "column" && names[i] != c.Name {
					panic(fmt.Sprintf("%s: the column %s is named %s", q.SQL, c.Name, names[i]))
				}
			}
			check(rows.Close(), q.SQL)
		}
		check(db.Close(), "close")
	}
	fmt.Printf("%d queries\n", count)
}
