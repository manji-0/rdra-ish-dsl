// Faults of tests/codegen_pbt_go.rs and docs/design/pbt-conformance.md that `check --code=run`
// passes (the traces and their mutant self-check): each needs two orders, or a run longer than
// any trace. They are the Go copies of ts_service/pbt_faults.ts. PBT_FAULT picks one; the
// service's own FAULT still works. A test file of package svc, so that the property test, in
// package svc_test, reaches the store through NewFaulty.
//
//	cancel-by-customer      Cancel writes every order of the customer, not just the one named
//	one-order-per-customer  Place refuses a second order of a customer
//	idempotency-by-time     a Pay at another order's payment time is a retry: ok, nothing written
//	long-history            every commit after the fifth fails
package svc

import (
	"context"
	"errors"
	"os"

	"example.com/shop/domain"
)

type faulty struct {
	*Service
	pbtFault string
	commits  int
}

// NewFaulty returns the service with the fault FAULT names and the one PBT_FAULT names, if any.
func NewFaulty() domain.ConformancePort {
	return &faulty{Service: New(), pbtFault: os.Getenv("PBT_FAULT")}
}

// count fails every commit after the fifth under long-history, after it wrote.
func (f *faulty) count(err error) error {
	if err == nil && f.pbtFault == "long-history" {
		f.commits++
		if f.commits > 5 {
			return &domain.StoreFailed{UseCase: "any", Cause: errors.New("audit log full")}
		}
	}
	return err
}

// CommitCancel writes every order of the customer, not just the one named (WHERE customer_id = ?).
func (f *faulty) CommitCancel(ctx context.Context, out domain.CancelOutcome) error {
	err := f.Service.CommitCancel(ctx, out)
	if err != nil || f.pbtFault != "cancel-by-customer" {
		return err
	}
	var customer domain.CustomerId
	switch {
	case out.FromPending != nil:
		customer = out.FromPending.Order.CustomerId()
	case out.FromPaid != nil:
		customer = out.FromPaid.Order.CustomerId()
	}
	for id, o := range f.orders {
		if o.CustomerId == customer {
			o.Status = domain.OrderStatusCancelled
			f.orders[id] = o
		}
	}
	return nil
}

// PreparePlace lets a customer hold one order: a uniqueness the model does not have.
func (f *faulty) PreparePlace(ctx context.Context, parent domain.CustomerId, id domain.OrderId, method domain.Method, note string) (domain.PlaceResult, error) {
	if f.pbtFault == "one-order-per-customer" {
		for _, o := range f.orders {
			if o.CustomerId == parent {
				return domain.PlaceResult{}, notEnabled("Place")
			}
		}
	}
	return f.Service.PreparePlace(ctx, parent, id, method, note)
}

// CommitPay takes a payment whose time another order's payment has as a retry: ok, nothing written.
func (f *faulty) CommitPay(ctx context.Context, out domain.PayOutcome) error {
	if f.pbtFault == "idempotency-by-time" && out.Ran != nil {
		paid := domain.OrderToRow(out.Ran.Order)
		for _, o := range f.orders {
			if o.Id != paid.Id && o.PaidAt != nil && paid.PaidAt != nil && *o.PaidAt == *paid.PaidAt {
				return nil
			}
		}
	}
	return f.count(f.Service.CommitPay(ctx, out))
}

func (f *faulty) CommitShip(ctx context.Context, out domain.ShipOutcome) error {
	return f.count(f.Service.CommitShip(ctx, out))
}

func (f *faulty) CommitPlace(ctx context.Context, r domain.PlaceResult) error {
	return f.count(f.Service.CommitPlace(ctx, r))
}

func (f *faulty) CommitSend(ctx context.Context, out domain.SendOutcome) error {
	return f.count(f.Service.CommitSend(ctx, out))
}
