// The program of stores/keys.ts in Go: each step of the use cases of key_spellings.rdra on a row,
// with another text of the row's key.
package main

import (
	"context"
	"errors"
	"fmt"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

var ctx = context.Background()

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

// said prints how each call ended.
func said(key string, calls ...func() error) {
	line := key + ":"
	for _, call := range calls {
		end, err := "ok", call()
		var refused *domain.NotEnabled
		if errors.As(err, &refused) {
			end = "NotEnabled"
		} else if err != nil {
			end = err.Error()
		}
		line += " " + end
	}
	fmt.Println(line)
}

func main() {
	db := svc.NewTestPort().Db

	for _, texts := range [][3]string{{"1", "1.00", "01.0"}, {"-0.5", "-0.50", "-00.5"}} {
		var ids [3]domain.RateId
		for i, text := range texts {
			ids[i] = must(domain.ParseRateId(text))
		}
		add := func(id domain.RateId) func() error {
			return func() error {
				_, err := domain.ExecuteAddRate(ctx, db, func(context.Context, domain.AddRateContext, domain.Stores) (domain.AddRateValues, error) {
					return domain.NewAddRateValues(id), nil
				})
				return err
			}
		}
		log := func(id domain.RateId) func() error {
			return func() error {
				_, err := domain.ExecutePayRate2(ctx, db, id, func(context.Context, domain.PayRate2Context, domain.Stores) (domain.PayRate2Values, error) {
					return domain.NewPayRate2Values(), nil
				})
				return err
			}
		}
		said(texts[0], add(ids[0]), add(ids[1]), func() error {
			_, err := domain.ExecutePayRate1(ctx, db, ids[1])
			return err
		}, log(ids[2]), log(ids[0]), func() error {
			_, err := domain.ExecuteSendRate(ctx, db, ids[0], domain.PaidRate{RateId: ids[0]})
			return err
		})
	}
	for _, texts := range [][3]string{
		{"2026-11-07T09:00Z", "2026-11-07T18:00:00+09:00", "2026-11-07T09:00:00.000Z"},
		{"2026-11-07T09:00:00.25Z", "2026-11-07T09:00:00.250000Z", "2026-11-07T04:30:00.2500-04:30"},
	} {
		var ids [3]domain.SlotId
		for i, text := range texts {
			ids[i] = must(domain.ParseSlotId(text))
		}
		add := func(id domain.SlotId) func() error {
			return func() error {
				_, err := domain.ExecuteAddSlot(ctx, db, func(context.Context, domain.AddSlotContext, domain.Stores) (domain.AddSlotValues, error) {
					return domain.NewAddSlotValues(id), nil
				})
				return err
			}
		}
		log := func(id domain.SlotId) func() error {
			return func() error {
				_, err := domain.ExecutePaySlot2(ctx, db, id, func(context.Context, domain.PaySlot2Context, domain.Stores) (domain.PaySlot2Values, error) {
					return domain.NewPaySlot2Values(), nil
				})
				return err
			}
		}
		said(texts[0], add(ids[0]), add(ids[1]), func() error {
			_, err := domain.ExecutePaySlot1(ctx, db, ids[1])
			return err
		}, log(ids[2]), log(ids[0]), func() error {
			_, err := domain.ExecuteSendSlot(ctx, db, ids[0], domain.PaidSlot{SlotId: ids[0]})
			return err
		})
	}
	// Two texts of a String are two rows, and one need not be a number.
	for _, text := range []string{"1", "1.00", "tokyo"} {
		id := must(domain.ParseNameId(text))
		said(text, func() error {
			_, err := domain.ExecuteAddName(ctx, db, func(context.Context, domain.AddNameContext, domain.Stores) (domain.AddNameValues, error) {
				return domain.AddNameValues{NameCode: &id}, nil
			})
			return err
		}, func() error {
			_, err := domain.ExecutePayName1(ctx, db, id)
			return err
		}, func() error {
			_, err := domain.ExecutePayName2(ctx, db, id, func(context.Context, domain.PayName2Context, domain.Stores) (domain.PayName2Values, error) {
				return domain.NewPayName2Values(), nil
			})
			return err
		}, func() error {
			_, err := domain.ExecuteSendName(ctx, db, id, domain.PaidName{NameId: id})
			return err
		})
	}
}
