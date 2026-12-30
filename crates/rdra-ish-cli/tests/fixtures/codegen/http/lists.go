// Package app has the lists of a ticket service over the memory stores. FAULT names a mistake to
// plant.
package app

import (
	"context"
	"encoding/json"
	"net/http"
	"os"
	"slices"
	"strconv"
	"strings"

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
		if r.Header.Get("X-Caller") == "" && r.URL.Path != "/shows" && !fault("anyone") {
			http.Error(w, "who is it?", http.StatusUnauthorized)
			return
		}
		mux.ServeHTTP(w, r)
	})
}

// every loads the row of every key there may be: the stores have no function for all rows.
func every[Row any](ctx context.Context, db domain.Db, load func(context.Context, domain.Stores, int64) (*Row, error)) []Row {
	rows := []Row{}
	err := db.Transaction(ctx, func(ctx context.Context, stores domain.Stores) error {
		for id := range int64(200) {
			row, err := load(ctx, stores, id)
			if err != nil {
				return err
			}
			if row != nil {
				rows = append(rows, *row)
			}
		}
		return nil
	})
	if err != nil {
		panic(err)
	}
	return rows
}

func (h handlers) shows(ctx context.Context) []domain.ShowRow {
	return every(ctx, h.db, func(ctx context.Context, stores domain.Stores, id int64) (*domain.ShowRow, error) {
		return stores.Show().Load(ctx, domain.ShowId(id))
	})
}

func (h handlers) orders(ctx context.Context) []domain.OrderRow {
	rows := every(ctx, h.db, func(ctx context.Context, stores domain.Stores, id int64) (*domain.OrderRow, error) {
		return stores.Order().Load(ctx, domain.OrderId(id))
	})
	// Correct too: it reads each row into a state of the domain, which refuses some.
	if fault("strict") {
		for _, row := range rows {
			if _, err := domain.OrderFromRow(row); err != nil {
				panic(err)
			}
		}
	}
	return rows
}

func order(row domain.OrderRow) map[string]any {
	item := map[string]any{"id": row.Id, "total": row.Total, "note": row.Note, "status": row.Status, "paid_at": row.PaidAt}
	if fault("note_dropped") {
		item["note"] = nil
	}
	if fault("total_left_out") {
		delete(item, "total")
	}
	return item
}

func said(w http.ResponseWriter, body any) {
	if err := json.NewEncoder(w).Encode(body); err != nil {
		panic(err)
	}
}

// asked is the number that the query has as name.
func asked(r *http.Request, name string, otherwise int) int {
	if n, err := strconv.Atoi(r.URL.Query().Get(name)); err == nil {
		return n
	}
	return otherwise
}

// from is at most limit of rows, from the one at on.
func from[Row any](rows []Row, at, limit int) []Row {
	at = min(at, len(rows))
	return rows[at:min(at+limit, len(rows))]
}

func (h handlers) ListShowsApi(w http.ResponseWriter, r *http.Request) {
	rows := slices.DeleteFunc(h.shows(r.Context()), func(row domain.ShowRow) bool {
		return row.Status != domain.ShowStatusOnSale && !fault("any_status")
	})
	// The rows are by their keys already.
	if !fault("by_id") {
		slices.SortStableFunc(rows, func(a, b domain.ShowRow) int { return strings.Compare(string(a.StartsAt), string(b.StartsAt)) })
	}
	if fault("reversed") {
		slices.Reverse(rows)
	}
	if fault("last_left_out") && len(rows) > 0 {
		rows = rows[:len(rows)-1]
	}
	// The pages by a number of rows to pass over.
	offset, limit := asked(r, "offset", 0), 100
	if fault("offset_ignored") {
		offset = 0
	}
	if fault("offset_by_one") && offset > 1 {
		offset++
	}
	if fault("page_of_5") {
		limit = 5
	}
	rows = from(rows, offset, asked(r, "limit", limit))
	if fault("empty_404") && len(rows) == 0 {
		http.Error(w, "no shows", http.StatusNotFound)
		return
	}
	items := []dto.ShowView{}
	if fault("nil_list") {
		items = nil
	}
	for _, row := range rows {
		items = append(items, dto.ShowView{Id: row.Id, Title: row.Title, StartsAt: row.StartsAt})
	}
	switch {
	case fault("two_lists"):
		said(w, map[string]any{"items": items, "others": []int{}})
	case fault("no_list"):
		said(w, map[string]any{"count": len(items)})
	default:
		// A list may be the body itself.
		said(w, items)
	}
}

func (h handlers) ListOrdersApi(w http.ResponseWriter, r *http.Request) {
	rows := slices.DeleteFunc(h.orders(r.Context()), func(row domain.OrderRow) bool {
		return strconv.FormatInt(int64(row.AccountId), 10) != r.Header.Get("X-Account") && !fault("any_account")
	})
	slices.SortStableFunc(rows, func(a, b domain.OrderRow) int { return strings.Compare(string(a.PlacedAt), string(b.PlacedAt)) })
	if !fault("oldest_first") {
		slices.Reverse(rows)
	}
	// The pages by the key of the row before.
	at := 0
	if after := asked(r, "after", -1); after >= 0 && !fault("after_ignored") {
		switch {
		case fault("page_500"):
			http.Error(w, "", http.StatusInternalServerError)
			return
		case fault("page_panics"):
			panic("no such cursor")
		case fault("page_never_answers"):
			select {}
		}
		last := slices.IndexFunc(rows, func(row domain.OrderRow) bool { return row.Id == domain.OrderId(after) })
		at = last + 1
		for fault("ties_left_out") && at < len(rows) && rows[at].PlacedAt == rows[last].PlacedAt {
			at++
		}
	}
	limit := asked(r, "limit", 20)
	if fault("one_too_many") && limit < 20 {
		limit++
	}
	page := from(rows, at, limit)
	var next *string
	if len(rows) > at+limit && !fault("no_next") {
		row := page[len(page)-1]
		if fault("next_is_first") {
			row = page[0]
		}
		text := strconv.FormatInt(int64(row.Id), 10)
		next = &text
	}
	items := []map[string]any{}
	if fault("nil_list") {
		items = nil
	}
	for _, row := range page {
		items = append(items, order(row))
	}
	said(w, map[string]any{"note": `a "[text]", {`, "next": next, "items": items})
}

func (h handlers) ListSalesApi(w http.ResponseWriter, r *http.Request) {
	params, err := dto.ReadListSalesApiPathParams(r.PathValue)
	if err != nil {
		http.Error(w, "request", http.StatusBadRequest)
		return
	}
	show := params.ShowId
	// Correct too: a show that is not there has no list.
	if !slices.ContainsFunc(h.shows(r.Context()), func(row domain.ShowRow) bool { return row.Id == show }) {
		http.Error(w, "no such show", http.StatusNotFound)
		return
	}
	if fault("one_show") {
		show = 9
	}
	items := []map[string]any{}
	for _, row := range h.orders(r.Context()) {
		if row.ShowId == show {
			items = append(items, order(row))
		}
	}
	if fault("twice") && len(items) > 0 {
		items = append(items, items[0])
	}
	said(w, map[string]any{"warnings": []int{}, "orders": items})
}
