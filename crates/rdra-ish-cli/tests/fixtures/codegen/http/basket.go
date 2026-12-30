// Package app has the handler of the order of several lines. FAULT names a mistake to plant.
package app

import (
	"cmp"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"os"
	"slices"

	"example.com/ticket/domain"
	"example.com/ticket/dto"
)

func fault(name string) bool { return os.Getenv("FAULT") == name }

// Router answers the requests of the service. X-Caller is whose session it is.
func Router(db domain.Db) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc(dto.PlaceOrderApiContract.Method+" "+dto.PlaceOrderApiContract.Path, func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("X-Caller") == "" {
			http.Error(w, "who is it?", http.StatusUnauthorized)
			return
		}
		var request dto.OrderRequest
		data, err := io.ReadAll(r.Body)
		if err == nil {
			err = json.Unmarshal(data, &request)
		}
		if err != nil {
			http.Error(w, "request", http.StatusBadRequest)
			return
		}
		if fault("several_refused") && len(request.Lines) > 1 {
			http.Error(w, "Range_Order_total", http.StatusUnprocessableEntity)
			return
		}
		out, err := place(r.Context(), db, request.Note, request.Lines)
		if err != nil {
			refusal := dto.ApiRefusalOf(err)
			http.Error(w, refusal.Code, refusal.Status)
			return
		}
		w.WriteHeader(http.StatusCreated)
		if err := json.NewEncoder(w).Encode(dto.OrderResponse{Id: out.Order.Id(), Note: request.Note}); err != nil {
			panic(err)
		}
	})
	return mux
}

// taken is the lines as the planted mistake reads them.
func taken(lines []dto.LineRequest) []dto.LineRequest {
	if fault("first_alone") {
		return lines[:1]
	}
	if fault("equal_lines_once") {
		return slices.Compact(slices.Clone(lines))
	}
	all := slices.Clone(lines)
	for i := range all {
		if fault("qty_one") {
			all[i].Qty = 1
		}
	}
	for i := range all[1:] {
		line := &all[i+1]
		switch {
		case fault("first_product"):
			line.Product = lines[0].Product
		case fault("first_qty"):
			line.Qty = lines[0].Qty
		case fault("first_text"):
			line.Text = lines[0].Text
		case fault("further_swapped"):
			line.Text, line.Mark = line.Mark, line.Text
		}
	}
	return all
}

func place(ctx context.Context, db domain.Db, note *string, asked []dto.LineRequest) (domain.PlaceOrderResult, error) {
	lines := taken(asked)
	// As the generated comment asks: two calls lock the products in one order.
	slices.SortStableFunc(lines, func(a, b dto.LineRequest) int { return cmp.Compare(a.Product, b.Product) })
	out, err := domain.ExecutePlaceOrder(ctx, db, domain.IssueCustomerCapability(), lines[0].Product, func(context.Context, domain.PlaceOrderContext, domain.Stores) (domain.PlaceOrderValues, error) {
		// A total is the service's own: the model says nothing of it.
		values := domain.NewPlaceOrderValues(note, 1, lines[0].Qty, lines[0].Text, lines[0].Mark)
		for _, line := range lines[1:] {
			values.MoreOrderLineRows = append(values.MoreOrderLineRows, domain.PlaceOrderMoreOrderLineRow{
				Product: line.Product,
				Values:  domain.NewPlaceOrderMoreOrderLineValues(line.Qty, line.Text, line.Mark),
			})
		}
		return values, nil
	})
	var missing *domain.NotFound
	dropped := fault("refused_line_dropped") || fault("missing_product_dropped") && errors.As(err, &missing)
	if err != nil && len(lines) > 1 && dropped {
		// Sells what it can, and says nothing.
		return place(ctx, db, note, lines[:len(lines)-1])
	}
	return out, err
}
