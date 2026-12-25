package svc

import (
	"context"

	"example.com/shop/domain"
)

type orderStore struct {
	*table[domain.OrderId, domain.OrderRow]
}

func (s orderStore) Load(_ context.Context, id domain.OrderId) (*domain.OrderRow, error) {
	return s.load(id)
}

func (s orderStore) All(context.Context) ([]domain.OrderRow, error) {
	return s.where(func(domain.OrderRow) bool { return true })
}

func (s orderStore) Insert(_ context.Context, row domain.OrderRow) (bool, error) {
	return s.insert(row.Id, row)
}

func (s orderStore) NextId(context.Context) (domain.OrderId, error) {
	return next(s.table)
}

func (s orderStore) Update(_ context.Context, row domain.OrderRow, from domain.OrderStatus) (bool, error) {
	return s.update(row.Id, row, func(at domain.OrderRow) bool { return at.Status == from })
}

func (s orderStore) Delete(_ context.Context, id domain.OrderId, from domain.OrderStatus) (bool, error) {
	return s.delete(id, func(at domain.OrderRow) bool { return at.Status == from })
}
