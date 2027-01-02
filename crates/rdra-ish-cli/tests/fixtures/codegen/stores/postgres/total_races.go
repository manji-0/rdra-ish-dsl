// Calls whose condition reads a total, on PostgreSQL beside one that adds a row to it: two for the last
// seat of a course, and a receipt attached while its claim is filed.
package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"slices"
	"time"

	"database/sql"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func kind(err error) string {
	var notEnabled *domain.NotEnabled
	var rejected *domain.Rejected
	switch {
	case err == nil:
		return "ok"
	case errors.As(err, &notEnabled):
		return "NotEnabled"
	case errors.As(err, &rejected):
		return "Rejected"
	}
	return err.Error()
}

// race runs first, which calls its argument once it has loaded its rows, and then second beside
// it. The first goes on when the second has ended, or waits for a lock.
func race(first func(loaded func()) string, second func() string) {
	ended := make(chan string, 1)
	overtaken := false
	said := "first " + first(func() {
		done := make(chan struct{})
		go func() {
			ended <- "second " + second()
			close(done)
		}()
		select {
		case <-done:
			overtaken = true
		case <-time.After(500 * time.Millisecond):
		}
	})
	if overtaken {
		fmt.Printf("%s, %s\n", <-ended, said)
	} else {
		fmt.Printf("%s, %s\n", said, <-ended)
	}
}

func main() {
	ctx := context.Background()
	driver, url, before := os.Args[1], os.Args[2], os.Args[3]
	raw := must(sql.Open(driver, url))
	schema := string(must(os.ReadFile("schema.sql")))
	statements := slices.Concat([]string{before, schema}, svc.StoreTables)
	rows := []string{
		`INSERT INTO "Course" ("id", "capacity") VALUES (1, 1)`,
		`INSERT INTO "Claim" ("id", "total", "status") VALUES (1, 2, 'draft')`,
		`INSERT INTO "Receipt" ("id", "amount", "refused", "claim_id") VALUES (1, 2, false, 1)`,
	}
	for _, s := range append(statements, rows...) {
		must(raw.Exec(s))
	}
	db := must(svc.Open(url))
	enrol := func(loaded func()) string {
		_, err := domain.ExecuteEnrol(ctx, db, 1, func(context.Context, domain.EnrolContext, domain.Stores) (domain.EnrolValues, error) {
			loaded()
			return domain.NewEnrolValues(), nil
		})
		return kind(err)
	}
	file := func(loaded func()) string {
		_, err := domain.ExecuteFileClaim(ctx, db, 1, func(context.Context, domain.FileClaimContext, domain.Stores) error {
			loaded()
			return nil
		})
		return kind(err)
	}
	attach := func() string {
		_, err := domain.ExecuteAttachReceipt(ctx, db, 1, func(context.Context, domain.AttachReceiptContext, domain.Stores) (domain.AttachReceiptValues, error) {
			return domain.NewAttachReceiptValues("1.00"), nil
		})
		return kind(err)
	}
	race(enrol, func() string { return enrol(func() {}) })
	race(file, attach)
	for _, count := range []struct{ name, query string }{
		{"active", `SELECT count(*) FROM "Enrolment" WHERE "status" = 'active'`},
		{"receipts", `SELECT count(*) FROM "Receipt"`},
	} {
		var n int
		must(0, raw.QueryRow(count.query).Scan(&n))
		fmt.Println(count.name, n)
	}
}
