// Command lines places an order with 1, 2 and 20 lines over the test tables, a mark before each.
package main

import (
	"context"
	"fmt"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

func main() {
	ctx := context.Background()
	db := svc.NewTestPort().Db
	err := db.Transaction(ctx, func(ctx context.Context, s domain.Stores) error {
		for n := range 20 {
			if ok, err := s.Product().Insert(ctx, domain.Product{Id: domain.ProductId(n + 1), Stock: 100}); err != nil || !ok {
				return fmt.Errorf("no product: %w", err)
			}
		}
		return nil
	})
	if err != nil {
		panic(err)
	}
	for _, lines := range []int{1, 2, 20} {
		fmt.Println("--", lines)
		_, err := domain.ExecutePlace(ctx, db, 1, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
			v := domain.NewPlaceValues(1)
			for n := 2; n <= lines; n++ {
				v.MoreLineRows = append(v.MoreLineRows, domain.PlaceMoreLineRow{
					Product: domain.ProductId(n),
					Values:  domain.NewPlaceMoreLineValues(1),
				})
			}
			return v, nil
		})
		if err != nil {
			panic(err)
		}
	}
}
