package svc

import (
	"context"
	"errors"

	"example.com/shop/domain"
)

// ErrClosed is an error of the service's own.
var ErrClosed = errors.New("the shop is closed")

// Place places the order id, unless the shop is closed.
func Place(ctx context.Context, db domain.Db, account domain.AccountId, id domain.OrderId, open bool) (domain.PlaceResult, error) {
	return domain.ExecutePlace(ctx, db, account, func(context.Context, domain.PlaceContext, domain.Stores) (domain.PlaceValues, error) {
		if !open {
			return domain.PlaceValues{}, ErrClosed
		}
		return domain.NewPlaceValues(id), nil
	})
}
