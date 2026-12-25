package svc

import (
	"context"

	"example.com/shop/domain"
)

// Pay pays an order at the time at.
func Pay(ctx context.Context, db domain.Db, order domain.OrderId, at domain.DateTime) (domain.PayOutcome, error) {
	return domain.ExecutePay(ctx, db, order, func(context.Context, domain.PayContext, domain.Stores) (domain.PayValues, error) {
		return domain.NewPayValues(at), nil
	})
}
