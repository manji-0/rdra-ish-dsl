// Calls of `updates(..).each(..)` on PostgreSQL beside others. Each line of a pair says what the two
// returned, the second begun while the first holds its transaction open.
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
		`INSERT INTO "Order" ("id", "status") VALUES (1, 'open')`,
		`INSERT INTO "OrderLine" ("id", "hold", "order_id") VALUES (1, 'held', 1), (2, 'held', 1)`,
		`INSERT INTO "Account" ("id", "balance") VALUES (1, 0), (2, 0)`,
		`INSERT INTO "Batch" ("id", "status", "total") VALUES ('00000000-0000-4000-8000-000000000001', 'draft', 0)`,
		`INSERT INTO "Entry" ("id", "amount", "state", "rev", "batch_id", "account_id") VALUES (1, 1, 'open', 1, '00000000-0000-4000-8000-000000000001', 2), (2, 2, 'open', 1, '00000000-0000-4000-8000-000000000001', 1)`,
	}
	for _, s := range append(statements, rows...) {
		must(raw.Exec(s))
	}

	db := must(svc.Open(url))
	// The second changes a line that the first releases.
	race(func(loaded func()) string {
		_, err := domain.ExecuteCancelOrder(ctx, db, 1, func(context.Context, domain.CancelOrderContext, domain.Stores) error {
			loaded()
			return nil
		})
		return kind(err)
	}, func() string {
		_, err := domain.ExecuteShipLine(ctx, db, 1)
		return kind(err)
	})

	// A call that waits for the first account holds no later one, whatever the order of its entries.
	other := must(raw.Begin())
	must(other.Exec(`SELECT 1 FROM "Account" WHERE "id" = 1 FOR UPDATE`))
	posted := make(chan error, 1)
	go func() {
		_, err := domain.ExecutePost(ctx, db, "00000000-0000-4000-8000-000000000001", func(context.Context, domain.PostContext, domain.Stores) (domain.PostValues, error) {
			return domain.NewPostValues("2027-01-02T00:00:00Z"), nil
		})
		posted <- err
	}()
	time.Sleep(500 * time.Millisecond)
	_, err := other.Exec(`SELECT 1 FROM "Account" WHERE "id" = 2 FOR UPDATE NOWAIT`)
	fmt.Println("account 2", kind(err))
	must(0, other.Commit())
	fmt.Println("post", kind(<-posted))
	for _, account := range []int{1, 2} {
		var balance int
		must(0, raw.QueryRow(`SELECT "balance" FROM "Account" WHERE "id" = $1`, account).Scan(&balance))
		fmt.Println("balance", balance)
	}
}
