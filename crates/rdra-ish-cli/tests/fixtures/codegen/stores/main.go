// The shop over the exported schema, as main.ts.
package main

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"os"
	"slices"
	"strings"
	"sync"
	"time"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

// atOnce runs f n times side by side.
func atOnce(n int, f func() string) string {
	said := make([]string, n)
	var wg sync.WaitGroup
	for i := range said {
		wg.Add(1)
		go func() {
			defer wg.Done()
			said[i] = f()
		}()
	}
	wg.Wait()
	slices.SortFunc(said, func(a, b string) int {
		if len(a) != len(b) {
			return len(a) - len(b)
		}
		return strings.Compare(a, b)
	})
	return strings.Join(said, " ")
}

func kind(err error) string {
	var enabled *domain.NotEnabled
	var found *domain.NotFound
	switch {
	case err == nil:
		return "ok"
	case errors.As(err, &enabled):
		return "NotEnabled"
	case errors.As(err, &found):
		return "NotFound"
	}
	return err.Error()
}

func main() {
	ctx := context.Background()
	driver, url, before := os.Args[1], os.Args[2], os.Args[3]
	raw := must(sql.Open(driver, url))
	schema := string(must(os.ReadFile("schema.sql")))
	statements := slices.Concat([]string{before, schema}, svc.StoreTables, svc.StoreTables)
	for _, s := range append(statements, `INSERT INTO "Account" ("id") VALUES (7)`) {
		must(raw.Exec(s))
	}
	raw.Close()

	db := must(svc.Open(url))
	fmt.Println("placed", atOnce(12, func() string {
		out, err := svc.Place(ctx, db, 7)
		if err != nil {
			return err.Error()
		}
		return fmt.Sprint(out.Order.Id())
	}))
	fmt.Println("paid", atOnce(3, func() string {
		_, err := svc.Pay(ctx, db, 1, "2026-12-25T09:30:00.250+09:00")
		return kind(err)
	}))
	_, err := svc.Place(ctx, db, 99)
	fmt.Println(kind(err))
	err = db.Transaction(ctx, func(ctx context.Context, stores domain.Stores) error {
		row, err := stores.Order().Load(ctx, 1)
		if err == nil && row.Status == domain.OrderStatusPaid {
			at := must(time.Parse(time.RFC3339, string(*row.PaidAt)))
			fmt.Println("paid at", at.UTC().Format("2006-01-02T15:04:05.000Z"))
		}
		return err
	})
	if err != nil {
		panic(err)
	}
}
