// Pairs of calls on PostgreSQL, the second begun while the first holds its transaction open: each
// line says what the two returned, the second before the first where it ended while the first held
// its transaction, so it did not wait.
package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"slices"
	"strings"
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
	var rejected *domain.Rejected
	switch {
	case err == nil:
		return "ok"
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
	for _, s := range append(statements, `INSERT INTO "Room" ("id", "open") VALUES (1, true), (2, true)`) {
		must(raw.Exec(s))
	}

	db := must(svc.Open(url))
	book := func(room domain.RoomId, loaded func()) string {
		_, err := domain.ExecuteBook(ctx, db, room, func(context.Context, domain.BookContext, domain.Stores) (domain.BookValues, error) {
			loaded()
			return domain.NewBookValues(), nil
		})
		return kind(err)
	}
	// The second changes a row the first only reads.
	race(func(loaded func()) string { return book(1, loaded) }, func() string {
		_, err := domain.ExecuteShut(ctx, db, 1)
		return kind(err)
	})
	// The second adds a row the first found absent.
	race(func(loaded func()) string { return book(2, loaded) }, func() string {
		return book(2, func() {})
	})
	// The second takes the id of a row the first deletes.
	race(func(loaded func()) string {
		return kind(db.Transaction(ctx, func(ctx context.Context, stores domain.Stores) error {
			must(stores.Booking().Delete(ctx, 1, domain.BookingStatusHeld))
			loaded()
			return nil
		}))
	}, func() string {
		inserted := false
		err := db.Transaction(ctx, func(ctx context.Context, stores domain.Stores) (err error) {
			inserted, err = stores.Booking().Insert(ctx, domain.BookingRow{Id: 1, RoomId: 2, Status: domain.BookingStatusHeld})
			return err
		})
		return strings.TrimSpace(fmt.Sprint(kind(err), " inserted ", inserted))
	})
}
