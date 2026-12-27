// The program of rounding.ts in Go.
package main

import (
	"context"
	"fmt"

	"example.com/shop/src/go/domain"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func main() {
	ctx := context.Background()
	db := prepared()
	inOne := func(body func(domain.Stores)) {
		err := db.Transaction(ctx, func(_ context.Context, stores domain.Stores) error {
			body(stores)
			return nil
		})
		if err != nil {
			panic(err)
		}
	}

	for i, texts := range [][3]string{
		{"1.0005", "2.5", "2026-11-07T09:00:00.1234567Z"},
		{"-1.0005", "-2.5", "2026-12-31T23:59:59.9999996Z"},
		{"1673.93549999", "99.49", "2027-01-01T05:29:59.9999999+05:30"},
		{"-0.0004", "-0.4", "2028-02-28T23:59:59.99999951-00:30"},
		{"", "99.5", "2026-11-07T09:00:00.00000049999Z"},
	} {
		inOne(func(stores domain.Stores) {
			row := domain.Charge{
				Id:    domain.ChargeId(i + 1),
				Units: must(domain.ParseDecimal(texts[1])),
				At:    must(domain.ParseDateTime(texts[2])),
			}
			if texts[0] != "" {
				amount := must(domain.ParseMoney(texts[0]))
				row.Amount = &amount
			}
			must(stores.Charge().Insert(ctx, row))
			held := must(stores.Charge().Load(ctx, row.Id))
			amount := "null"
			if held.Amount != nil {
				amount = string(*held.Amount)
			}
			fmt.Println(amount, held.Units, held.At)
		})
	}
	inOne(func(stores domain.Stores) {
		open := func(pct domain.RateId) domain.RateRow {
			return domain.RateRow{Pct: pct, Status: domain.RateStatusOpen}
		}
		long, held, next := must(domain.ParseRateId("2.675")), must(domain.ParseRateId("2.68")), must(domain.ParseRateId("2.6800"))
		first, second := must(stores.Rate().Insert(ctx, open(long))), must(stores.Rate().Insert(ctx, open(held)))
		row := must(stores.Rate().Load(ctx, next))
		if err := stores.Runs().RecordEvent(ctx, domain.PaidRate{RateId: long}); err != nil {
			panic(err)
		}
		fmt.Println(first, second, row.Pct, must(stores.Runs().HasEvent(ctx, domain.PaidRate{RateId: held})))
	})
	inOne(func(stores domain.Stores) {
		open := func(at domain.SlotId) domain.SlotRow {
			return domain.SlotRow{At: at, Status: domain.SlotStatusOpen}
		}
		long, held := must(domain.ParseSlotId("2026-11-07T18:00:00.1234567+09:00")), must(domain.ParseSlotId("2026-11-07T09:00:00.123457Z"))
		first, second := must(stores.Slot().Insert(ctx, open(long))), must(stores.Slot().Insert(ctx, open(held)))
		row := must(stores.Slot().Load(ctx, long))
		if err := stores.Runs().RecordEvent(ctx, domain.PaidSlot{SlotId: held}); err != nil {
			panic(err)
		}
		fmt.Println(first, second, row.At, must(stores.Runs().HasEvent(ctx, domain.PaidSlot{SlotId: long})))
	})
}
