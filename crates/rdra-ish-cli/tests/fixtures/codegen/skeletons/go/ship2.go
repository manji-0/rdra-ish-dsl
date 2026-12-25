package svc

import (
	"context"

	"example.com/shop/domain"
)

// Ship2 creates the shipment of a shipped order.
func Ship2(ctx context.Context, db domain.Db, order domain.OrderId, shipment domain.ShipmentId) (domain.Ship2Result, error) {
	return domain.ExecuteShip2(ctx, db, order, func(context.Context, domain.Ship2Context, domain.Stores) (domain.Ship2Values, error) {
		values := domain.NewShip2Values()
		values.ShipmentId = &shipment
		return values, nil
	})
}
