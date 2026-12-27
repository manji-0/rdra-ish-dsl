package main

import (
	"context"
	"database/sql"

	"example.com/shop/src/go/svc"
)

func handle(d svc.Database) *sql.DB { return d.DB }

func begin(ctx context.Context, db *sql.DB) (*sql.Tx, func() error) {
	tx, err := db.BeginTx(ctx, nil)
	if err != nil {
		panic(err)
	}
	return tx, tx.Rollback
}
