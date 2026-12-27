package main

import (
	"context"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"
	// The programs prepare the schema by database/sql, which these stores do not use.
	_ "github.com/jackc/pgx/v5/stdlib"

	"example.com/shop/src/go/svc"
)

func handle(d svc.Database) *pgxpool.Pool { return d.Pool }

func begin(ctx context.Context, db *pgxpool.Pool) (pgx.Tx, func() error) {
	tx, err := db.Begin(ctx)
	if err != nil {
		panic(err)
	}
	return tx, func() error { return tx.Rollback(ctx) }
}
