// Command each posts batches of 1, 2 and 20 entries, each of an account of its own, over the test
// tables, a mark before each.
package main

import (
	"context"
	"fmt"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

func must(ok bool, err error) {
	if err != nil || !ok {
		panic(fmt.Sprint("no row: ", err))
	}
}

func batch(count int) domain.BatchId {
	return domain.BatchId(fmt.Sprintf("00000000-0000-4000-8000-%012d", count))
}

func main() {
	ctx := context.Background()
	db := svc.NewTestPort().Db
	for _, count := range []int{1, 2, 20} {
		err := db.Transaction(ctx, func(ctx context.Context, s domain.Stores) error {
			must(s.Batch().Insert(ctx, domain.BatchRow{Id: batch(count), Status: domain.BatchStatusDraft}))
			for n := count * 100; n < count*101; n++ {
				account := domain.AccountId(n)
				must(s.Account().Insert(ctx, domain.Account{Id: account}))
				must(s.Entry().Insert(ctx, domain.EntryRow{Id: domain.EntryId(n), Amount: 1, State: domain.EntryStateOpen, Rev: 1, BatchId: batch(count), AccountId: account}))
			}
			return nil
		})
		if err != nil {
			panic(err)
		}
	}
	for _, count := range []int{1, 2, 20} {
		fmt.Println("--", count)
		_, err := domain.ExecutePost(ctx, db, batch(count), func(context.Context, domain.PostContext, domain.Stores) (domain.PostValues, error) {
			return domain.NewPostValues(domain.DateTime("2027-01-02T00:00:00Z")), nil
		})
		if err != nil {
			panic(err)
		}
	}
}
