// Package app has the handlers of the ticket service over the memory stores. FAULT names a mistake
// to plant.
package app

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"strconv"
	"strings"
	"time"

	"example.com/ticket/domain"
	"example.com/ticket/dto"
)

func fault(name string) bool { return os.Getenv("FAULT") == name }

type handlers struct{ db domain.Db }

// Router answers the requests of the service. X-Caller is whose session it is, and X-Account the id
// in it.
func Router(db domain.Db) http.Handler {
	mux := http.NewServeMux()
	for _, route := range dto.ApiRoutes(handlers{db}) {
		mux.HandleFunc(route.Api.Method+" "+route.Api.Path, route.Handler)
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("X-Caller") == "" && r.URL.Path != "/members" && !fault("anyone") {
			http.Error(w, "who is it?", http.StatusUnauthorized)
			return
		}
		mux.ServeHTTP(w, r)
	})
}

func (h handlers) read(w http.ResponseWriter, r *http.Request, into any) bool {
	data, err := io.ReadAll(r.Body)
	if err == nil {
		err = json.Unmarshal(data, into)
	}
	return known(w, err)
}

// known answers a request that is not of its type.
func known(w http.ResponseWriter, err error) bool {
	if err != nil {
		http.Error(w, "request", http.StatusBadRequest)
	}
	return err == nil
}

func failed(w http.ResponseWriter, err error) {
	refusal := dto.ApiRefusalOf(err)
	status, body := refusal.Status, refusal.Code
	switch {
	case fault("every_error_400"):
		status = http.StatusBadRequest
	case fault("missing_row_500") && status == http.StatusNotFound:
		status = http.StatusInternalServerError
	case fault("two_lines"):
		status, body = http.StatusInternalServerError, "one line\nanother"
	}
	http.Error(w, body, status)
}

func answered(w http.ResponseWriter, status int, body any) {
	text, err := json.Marshal(body)
	members := map[string]any{}
	if err == nil {
		err = json.Unmarshal(text, &members)
	}
	if err != nil {
		panic(err)
	}
	if fault("price_left_out") {
		delete(members, "price")
	}
	if total, ok := members["total"].(string); ok && fault("total_as_number") {
		members["total"] = json.Number(total)
	}
	if _, ok := members["total"]; ok && fault("another_id") {
		members["id"] = 999
	}
	// The cases write a value of any kind so; in a body it is a text like another.
	if _, ok := members["note"]; ok && fault("note_marked") {
		members["note"] = "?"
	}
	w.WriteHeader(status)
	if err := json.NewEncoder(w).Encode(members); err != nil {
		panic(err)
	}
}

// show answers with the row as the call left it.
func (h handlers) show(w http.ResponseWriter, r *http.Request, status int, id domain.ShowId, err error) {
	var row *domain.ShowRow
	if err == nil {
		err = h.db.Transaction(r.Context(), func(ctx context.Context, stores domain.Stores) (err error) {
			row, err = stores.Show().Load(ctx, id)
			return err
		})
	}
	if err != nil {
		failed(w, err)
		return
	}
	answered(w, status, dto.ShowResponse{Id: row.Id, Title: row.Title, Price: row.Price, Stock: row.Stock, Status: domain.ShowResponseStatus(row.Status)})
}

// order answers with the row as the call left it.
func (h handlers) order(w http.ResponseWriter, r *http.Request, status int, id domain.OrderId, err error) {
	var row *domain.OrderRow
	if err == nil {
		err = h.db.Transaction(r.Context(), func(ctx context.Context, stores domain.Stores) (err error) {
			row, err = stores.Order().Load(ctx, id)
			return err
		})
	}
	if err != nil {
		failed(w, err)
		return
	}
	total := row.Total
	if fault("total_0") {
		total = "0"
	}
	answered(w, status, dto.OrderResponse{Id: row.Id, Status: domain.OrderResponseStatus(row.Status), Quantity: row.Quantity, Total: total, Note: row.Note})
}

func (h handlers) RegisterApi(w http.ResponseWriter, r *http.Request) {
	var request dto.RegisterRequest
	if !h.read(w, r, &request) {
		return
	}
	email := request.Email
	if fault("email_fixed") {
		email = domain.SensitiveOf("s@example.com")
	}
	out, err := domain.ExecuteRegister(r.Context(), h.db, domain.IssueMemberCapability(), func(context.Context, domain.RegisterContext, domain.Stores) (domain.RegisterValues, error) {
		return domain.NewRegisterValues(email), nil
	})
	if err != nil {
		failed(w, err)
		return
	}
	answered(w, http.StatusCreated, dto.AccountResponse{Id: out.Account.Id})
}

func (h handlers) AddShowApi(w http.ResponseWriter, r *http.Request) {
	var request dto.AddShowRequest
	if !h.read(w, r, &request) {
		return
	}
	title, price, stock := request.Title, request.Price, request.Stock
	whole, _, _ := strings.Cut(string(price), ".")
	switch {
	case fault("title_fixed"):
		title = "s"
	case fault("cents_dropped"):
		price = domain.Money(whole)
	case fault("price_and_stock_swapped"):
		price = domain.Money(strconv.FormatInt(stock, 10))
		stock, _ = strconv.ParseInt(whole, 10, 64)
	}
	out, err := domain.ExecuteAddShow(r.Context(), h.db, domain.IssueOrganizerCapability(), func(context.Context, domain.AddShowContext, domain.Stores) (domain.AddShowValues, error) {
		return domain.NewAddShowValues(title, price, stock), nil
	})
	h.show(w, r, http.StatusCreated, out.Show.Id(), err)
}

func (h handlers) OpenSalesApi(w http.ResponseWriter, r *http.Request) {
	params, err := dto.ReadOpenSalesApiPathParams(r.PathValue)
	if !known(w, err) {
		return
	}
	_, err = domain.ExecuteOpenSales(r.Context(), h.db, domain.IssueOrganizerCapability(), params.ShowId)
	h.show(w, r, http.StatusOK, params.ShowId, err)
}

func (h handlers) CloseSalesApi(w http.ResponseWriter, r *http.Request) {
	if fault("close_opens") {
		h.OpenSalesApi(w, r)
		return
	}
	params, err := dto.ReadCloseSalesApiPathParams(r.PathValue)
	if !known(w, err) {
		return
	}
	_, err = domain.ExecuteCloseSales(r.Context(), h.db, domain.IssueOrganizerCapability(), params.ShowId)
	h.show(w, r, http.StatusOK, params.ShowId, err)
}

// later is the time some seconds from now.
func later(seconds int) domain.DateTime {
	return domain.DateTime(time.Now().Add(time.Duration(seconds) * time.Second).UTC().Format(time.RFC3339Nano))
}

func (h handlers) PlaceOrderApi(w http.ResponseWriter, r *http.Request) {
	var request dto.PlaceOrderRequest
	if !h.read(w, r, &request) {
		return
	}
	// The session has it: the model leaves it to the service.
	account, err := strconv.ParseInt(r.Header.Get("X-Account"), 10, 64)
	if err != nil {
		panic(err)
	}
	quantity, note, total := request.Quantity, request.Note, domain.Money("12.50")
	switch {
	case fault("quantity_1"):
		quantity = 1
	case fault("note_dropped"):
		note = nil
	case fault("total_negative"):
		// A total is the service's own: the model says nothing of it.
		total = "-1"
	}
	out, err := domain.ExecutePlaceOrder(r.Context(), h.db, domain.IssueMemberCapability(), request.ShowId, domain.AccountId(account), func(context.Context, domain.PlaceOrderContext, domain.Stores) (domain.PlaceOrderValues, error) {
		return domain.NewPlaceOrderValues(quantity, total, note, later(3600)), nil
	})
	var id domain.OrderId
	if err == nil {
		id = out.FromOnSale.Order.Id()
	}
	h.order(w, r, http.StatusCreated, id, err)
}

func (h handlers) PayApi(w http.ResponseWriter, r *http.Request) {
	switch {
	case fault("pay_cancels"):
		h.CancelApi(w, r)
		return
	case fault("pay_panics"):
		panic("no rows")
	case fault("pay_leaves_a_transaction"):
		begun := make(chan bool)
		go func() {
			err := h.db.Transaction(context.Background(), func(context.Context, domain.Stores) error {
				begun <- true
				select {}
			})
			panic(err)
		}()
		<-begun
		http.Error(w, "busy", http.StatusServiceUnavailable)
		return
	}
	params, err := dto.ReadPayApiPathParams(r.PathValue)
	if !known(w, err) {
		return
	}
	pay := func(db domain.Db) error {
		_, err := domain.ExecutePay(r.Context(), db, domain.IssueMemberCapability(), params.OrderId, func(context.Context, domain.PayContext, domain.Stores) (domain.PayValues, error) {
			if fault("pay_unwritten") {
				return domain.PayValues{}, domain.ErrUnimplemented
			}
			return domain.NewPayValues(later(0), later(0)), nil
		})
		return err
	}
	if fault("pay_in_a_transaction") {
		err = h.db.Transaction(r.Context(), func(context.Context, domain.Stores) error { return pay(h.db) })
	} else {
		err = pay(h.db)
	}
	if err != nil && fault("pay_error_200") {
		answered(w, http.StatusOK, map[string]string{"code": "failed"})
		return
	}
	h.order(w, r, http.StatusOK, params.OrderId, err)
}

func (h handlers) CancelApi(w http.ResponseWriter, r *http.Request) {
	params, err := dto.ReadCancelApiPathParams(r.PathValue)
	if !known(w, err) {
		return
	}
	var show domain.ShowId
	err = h.db.Transaction(r.Context(), func(ctx context.Context, stores domain.Stores) error {
		row, err := stores.Order().Load(ctx, params.OrderId)
		if row != nil {
			show = row.ShowId
		}
		return err
	})
	if err == nil {
		_, err = domain.ExecuteCancel(r.Context(), h.db, domain.IssueMemberCapability(), params.OrderId, show)
	}
	h.order(w, r, http.StatusOK, params.OrderId, err)
}
