package svc

import (
	"context"

	"example.com/shop/domain"
)

type accountStore struct {
	*table[domain.AccountId, domain.Account]
}

func (s accountStore) Load(_ context.Context, id domain.AccountId) (*domain.Account, error) {
	return s.load(id)
}

func (s accountStore) All(context.Context) ([]domain.Account, error) {
	return s.where(func(domain.Account) bool { return true })
}

func (s accountStore) Insert(_ context.Context, row domain.Account) (bool, error) {
	return s.insert(row.Id, row)
}
