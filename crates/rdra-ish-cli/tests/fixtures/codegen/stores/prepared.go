package main

import (
	"database/sql"
	"os"
	"slices"

	"example.com/shop/src/go/svc"
)

// prepared returns the database of a program over the exported schema.
func prepared() svc.Database {
	driver, url, before := os.Args[1], os.Args[2], os.Args[3]
	raw := must(sql.Open(driver, url))
	schema := string(must(os.ReadFile("schema.sql")))
	for _, s := range slices.Concat([]string{before, schema}, svc.StoreTables) {
		must(raw.Exec(s))
	}
	raw.Close()
	return must(svc.Open(url))
}
