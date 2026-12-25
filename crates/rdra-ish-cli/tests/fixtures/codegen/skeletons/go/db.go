package svc

import (
	"context"
	"maps"
	"os"
	"slices"

	"example.com/shop/domain"
)

// fault is the bug to plant, by codegen_skeletons.rs.
var fault = os.Getenv("FAULT")

// Tx is the whole store: a transaction works on a copy.
type Tx struct {
	accounts  *table[domain.AccountId, domain.Account]
	orders    *table[domain.OrderId, domain.OrderRow]
	shipments *table[domain.ShipmentId, domain.ShipmentRow]
	runs      *runStore
}

func empty() Tx {
	return Tx{
		accounts:  newTable[domain.AccountId, domain.Account](),
		orders:    newTable[domain.OrderId, domain.OrderRow](),
		shipments: newTable[domain.ShipmentId, domain.ShipmentRow](),
		runs:      &runStore{},
	}
}

// table holds the rows of one entity, and the ids of its deleted ones.
type table[Id comparable, Row any] struct {
	rows map[Id]Row
	gone map[Id]bool
}

func newTable[Id comparable, Row any]() *table[Id, Row] {
	return &table[Id, Row]{map[Id]Row{}, map[Id]bool{}}
}

func (t *table[Id, Row]) copy() *table[Id, Row] {
	return &table[Id, Row]{maps.Clone(t.rows), maps.Clone(t.gone)}
}

func (t *table[Id, Row]) load(id Id) (*Row, error) {
	if row, ok := t.rows[id]; ok {
		return &row, nil
	}
	return nil, nil
}

func (t *table[Id, Row]) where(keep func(Row) bool) ([]Row, error) {
	var out []Row
	for _, row := range t.rows {
		if keep(row) {
			out = append(out, row)
		}
	}
	return out, nil
}

// next returns one more than the highest id, the deleted ones too: insert refuses them.
func next[Id ~int64, Row any](t *table[Id, Row]) (Id, error) {
	var last Id
	for id := range t.rows {
		last = max(last, id)
	}
	for id := range t.gone {
		last = max(last, id)
	}
	if fault == "taken-id" {
		return last, nil
	}
	return last + 1, nil
}

func (t *table[Id, Row]) insert(id Id, row Row) (bool, error) {
	if _, taken := t.rows[id]; taken || t.gone[id] {
		return false, nil
	}
	t.rows[id] = row
	return true, nil
}

func (t *table[Id, Row]) update(id Id, row Row, still func(Row) bool) (bool, error) {
	if at, ok := t.rows[id]; !ok || fault != "blind-write" && !still(at) {
		return false, nil
	}
	t.rows[id] = row
	return true, nil
}

func (t *table[Id, Row]) delete(id Id, still func(Row) bool) (bool, error) {
	if at, ok := t.rows[id]; !ok || !still(at) {
		return false, nil
	}
	delete(t.rows, id)
	t.gone[id] = true
	return true, nil
}

type txStores struct{ tx Tx }

func (s txStores) Account() domain.AccountStore   { return accountStore{s.tx.accounts} }
func (s txStores) Order() domain.OrderStore       { return orderStore{s.tx.orders} }
func (s txStores) Shipment() domain.ShipmentStore { return shipmentStore{s.tx.shipments} }
func (s txStores) Runs() domain.RunStore          { return s.tx.runs }

// Database is the store in memory.
type Database struct{ held *Tx }

// Open returns an empty one.
func Open() Database {
	tx := empty()
	return Database{&tx}
}

// Transaction implements domain.Db.
func (d Database) Transaction(ctx context.Context, body func(ctx context.Context, stores domain.Stores) error) error {
	runs := runStore{slices.Clone(d.held.runs.marks), slices.Clone(d.held.runs.events)}
	tx := Tx{d.held.accounts.copy(), d.held.orders.copy(), d.held.shipments.copy(), &runs}
	if err := body(ctx, txStores{tx}); err != nil {
		return err
	}
	*d.held = tx
	return nil
}

// TestDatabase is one the tests may empty.
type TestDatabase struct{ Database }

// Reset implements domain.TestDb.
func (d TestDatabase) Reset(context.Context) error {
	*d.held = empty()
	return nil
}

// Port is what check --code drives.
type Port struct{ domain.ServicePort }

// NewTestPort returns a port over an empty database.
func NewTestPort() Port {
	return Port{domain.ServicePort{Db: TestDatabase{Open()}}}
}
