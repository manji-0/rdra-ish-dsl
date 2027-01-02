// Calls of `updates(..).role(..)` on PostgreSQL beside others: transfers between the same two accounts,
// in opposite directions.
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
	switch {
	case err == nil:
		return "ok"
	case errors.As(err, &notEnabled):
		return "NotEnabled"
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
		`INSERT INTO "Account" ("id", "balance", "state", "version") VALUES (1, 3, 'open', 1), (2, 3, 'open', 1)`,
		`INSERT INTO "Transfer" ("id", "amount", "status", "debit_id", "credit_id") VALUES (1, 1, 'requested', 2, 1), (2, 2, 'requested', 1, 2), (3, 1, 'requested', 1, 2), (4, 1, 'requested', 1, 1)`,
	}
	for _, s := range append(statements, rows...) {
		must(raw.Exec(s))
	}
	db := must(svc.Open(url))
	settle := func(transfer domain.TransferId, loaded func()) string {
		_, err := domain.ExecuteSettleTransfer(ctx, db, transfer, func(context.Context, domain.SettleTransferContext, domain.Stores) (domain.SettleTransferValues, error) {
			loaded()
			return domain.NewSettleTransferValues("2027-01-02T00:00:00Z"), nil
		})
		return kind(err)
	}
	nothing := func() {}

	// A call that waits for account 1 does not hold account 2, though it takes from account 2.
	other := must(raw.Begin())
	must(other.Exec(`SELECT 1 FROM "Account" WHERE "id" = 1 FOR UPDATE`))
	settled := make(chan string, 1)
	go func() { settled <- settle(1, nothing) }()
	time.Sleep(500 * time.Millisecond)
	_, err := other.Exec(`SELECT 1 FROM "Account" WHERE "id" = 2 FOR UPDATE NOWAIT`)
	fmt.Println("account 2", kind(err))
	must(0, other.Commit())
	fmt.Println("settle", <-settled)

	race(func(loaded func()) string { return settle(2, loaded) }, func() string { return settle(3, nothing) })
	fmt.Println("self", settle(4, nothing))
	for _, account := range []int{1, 2} {
		var balance int
		must(0, raw.QueryRow(`SELECT "balance" FROM "Account" WHERE "id" = $1`, account).Scan(&balance))
		fmt.Println("balance", balance)
	}
}
