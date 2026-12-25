package svc

import (
	"context"

	"example.com/shop/domain"
)

type shipmentStore struct {
	*table[domain.ShipmentId, domain.ShipmentRow]
}

func (s shipmentStore) Load(_ context.Context, id domain.ShipmentId) (*domain.ShipmentRow, error) {
	return s.load(id)
}

func (s shipmentStore) ByOrderId(_ context.Context, value domain.OrderId) ([]domain.ShipmentRow, error) {
	return s.where(func(row domain.ShipmentRow) bool { return fault != "lost-lookup" && row.OrderId == value })
}

func (s shipmentStore) All(context.Context) ([]domain.ShipmentRow, error) {
	return s.where(func(domain.ShipmentRow) bool { return true })
}

func (s shipmentStore) Insert(_ context.Context, row domain.ShipmentRow) (bool, error) {
	return s.insert(row.Id, row)
}

func (s shipmentStore) NextId(context.Context) (domain.ShipmentId, error) {
	return next(s.table)
}

func (s shipmentStore) Update(_ context.Context, row domain.ShipmentRow, from domain.ShipmentStatus) (bool, error) {
	return s.update(row.Id, row, func(at domain.ShipmentRow) bool { return at.Status == from })
}
