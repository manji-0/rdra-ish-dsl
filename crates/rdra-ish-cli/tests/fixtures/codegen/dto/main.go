// Command shop reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or
// `refused <why>`, then what printing and logging the value show.
package main

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"os"
	"slices"
	"strconv"
	"strings"

	"example.com/shop/api"
	domain "example.com/shop/data"
)

func main() {
	file, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	lines := bufio.NewScanner(file)
	for lines.Scan() {
		if lines.Text() == "" {
			continue
		}
		var v api.CreateOrderRequest
		if err := json.Unmarshal(lines.Bytes(), &v); err != nil {
			fmt.Println("refused", strings.ReplaceAll(err.Error(), "\n", "; "))
			continue
		}
		text, err := json.Marshal(v.Wire())
		if err != nil {
			panic(err)
		}
		fmt.Println("ok", string(text))
		var log strings.Builder
		slog.New(slog.NewJSONHandler(&log, nil)).Info("read", "request", v, "wire", v.Wire(), "list", []any{v, map[string]any{"at": &v}})
		fmt.Printf("shown %v %+v %#v %v %s\n", v, &v, []any{v}, v.Wire(), strings.TrimSpace(log.String()))
	}

	rules, err := os.ReadFile(os.Args[2])
	if err != nil {
		panic(err)
	}
	for line := range strings.Lines(string(rules)) {
		var v any = &api.Rules{}
		if strings.HasPrefix(line, `{"qty"`) {
			v = &api.Ranges{}
		}
		if err := json.Unmarshal([]byte(line), v); err != nil {
			fmt.Println("rule refused", strings.ReplaceAll(err.Error(), "\n", "; "))
		} else {
			fmt.Println("rule ok")
		}
	}

	lists, err := os.ReadFile(os.Args[3])
	if err != nil {
		panic(err)
	}
	for line := range strings.Lines(string(lists)) {
		var v api.OrderLinesRequest
		if err := json.Unmarshal([]byte(line), &v); err != nil {
			fmt.Println("list refused", strings.ReplaceAll(err.Error(), "\n", "; "))
			continue
		}
		text, err := json.Marshal(v.Wire())
		if err != nil {
			panic(err)
		}
		fmt.Println("list ok", string(text))
		var log strings.Builder
		slog.New(slog.NewJSONHandler(&log, nil)).Info("read", "request", v, "wire", v.Wire())
		fmt.Printf("list shown %v %+v %v %s\n", v, &v, v.Wire(), strings.TrimSpace(log.String()))
	}
	var bag api.Bag
	if err := json.Unmarshal([]byte(`{"items":[`+strings.Repeat("null,", 999)+`null]}`), &bag); err == nil || strings.Count(err.Error(), "\n") != 9 {
		panic("the first ten items that are none are named")
	}
	if text, err := json.Marshal(bag.Wire()); err != nil || string(text) != `{"items":[]}` {
		panic("a list of no items is no null")
	}

	// A request does not decide how long its refusal is.
	long := strings.Repeat("é", 1_000_000)
	for text, says := range map[string]string{
		`{"items":[],"` + long + `":1}`:                  strings.Repeat("é", 100) + "…: not a field",
		`{"items":[{"` + long + `":1}]}`:                 "items[0]." + strings.Repeat("é", 100) + "…: not a field",
		`{"items":[],"` + long + `":1,"` + long + `":1}`: "",
		`{"items":[],"` + long[:200] + `":1}`:            long[:200] + ": not a field",
	} {
		if err := json.Unmarshal([]byte(text), &bag); err == nil || len(err.Error()) > 300 || !strings.Contains(err.Error(), says) {
			panic("a long name is cut")
		}
	}

	paid, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":1,"customer_id":2,"status":"paid"}`))
	if _, ok := paid.(api.OrderResponse); err != nil || !ok {
		panic("a response with every field is an OrderResponse")
	}
	accepted, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":1.0}`))
	if _, ok := accepted.(api.AcceptedResponse); err != nil || !ok {
		panic("one with an id alone is an AcceptedResponse")
	}
	if _, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":"1"}`)); err == nil {
		panic("one with a wrong id is neither")
	}
	for text, says := range map[string]string{
		`{"order_id":1,"customer_id":2,"status":"late"}`: "not one of AcceptedResponse, OrderResponse; closest to OrderResponse; status: not a value of",
		`{"order_id":"1"}`: "not one of AcceptedResponse, OrderResponse; closest to AcceptedResponse; order_id: not",
		`{"order_id":1,"customer_id":2,"status":"paid","note":1,"x":[2]}`: "not one of AcceptedResponse, OrderResponse; closest to OrderResponse; note: not a field; x: not a field",
		`[1]`: "not an object",
	} {
		if _, err := api.ParseCreateOrderResponseBody([]byte(text)); err == nil || !strings.HasPrefix(strings.ReplaceAll(err.Error(), "\n", "; "), says) {
			panic(fmt.Sprint(text, " is refused by the closest DTO: ", err))
		}
	}
	var many strings.Builder
	for i := range 20 {
		fmt.Fprintf(&many, `,"k%d":{"a":[%d]}`, i, i)
	}
	if err := json.Unmarshal([]byte(`{"x":1`+many.String()+`}`), &bag); err == nil || strings.Count(err.Error(), ": not a field") != 10 || !strings.HasPrefix(err.Error(), "x: not a field\nk0: ") || !strings.HasSuffix(err.Error(), "\nitems: missing") {
		panic(fmt.Sprint("the first ten fields that are none are named: ", err))
	}
	at, err := api.ReadCreateOrderPathParams(func(name string) string { return strconv.Itoa(len(name)) })
	if err != nil || at.TenantId != "9" || at.Id != 2 {
		panic("the path's parameters by their names")
	}
	for _, text := range []string{"a\x00", "a\xff"} {
		if _, err := api.ReadCreateOrderPathParams(func(string) string { return text }); err == nil {
			panic("a path's parameter is text")
		}
	}
	for text, answer := range map[string]string{
		"abc|paid|2026-11-07|3|1.50|1|x": "abc|paid|2026-11-07|3|1.50|1|x",
		"a|Paid|2026-13-07|4|1.5.0|0|x":  "code status day tier amount size",
		"abc|paid|2026-11-07|03|1|+1|x":  "tier size",
		"abc|paid|2026-11-07|3.0||1e0|x": "tier amount size",
		"abc|paid|2026-11-07||1| 1|":     "tier size",
		"a\x00b|paid|2026-11-07|1|1|1|x": "code",
	} {
		parts := strings.Split(text, "|")
		names := []string{"code", "status", "day", "tier", "amount", "size", "type"}
		path, err := api.ReadTypedPathParams(func(name string) string { return parts[slices.Index(names, name)] })
		said := fmt.Sprintf("%v|%v|%v|%v|%v|%v|%v", path.Code, path.Status, path.Day, path.Tier, path.Amount, path.Size, path.Type)
		if err != nil {
			said = ""
			for _, line := range strings.Split(err.Error(), "\n") {
				field, _, _ := strings.Cut(line, ":")
				said += " " + field
			}
			said = said[1:]
		}
		if said != answer {
			panic(text + ": " + said)
		}
	}
	var names api.Names
	if json.Unmarshal([]byte(`{"string":"\u0000","object":"b","value":"c","text":"abc","self_":true,"match":true,"func":true,"camelCase":1,"__proto__":2,"a_name_far_longer_than_the_forty_characters_gofmt_aligns":3}`), &names) == nil {
		panic("a NUL is in no text")
	}
	again[api.Names, api.NamesWire](`{"string":"a","object":"b","value":"c","error":null,"text":"abc","self_":true,"match":true,"func":true,"camelCase":1,"__proto__":2,"a_name_far_longer_than_the_forty_characters_gofmt_aligns":3,"last":4}`)
	again[api.Keys, api.KeysWire](`{"day":"2026-11-07","factor":"1.25","at":"2026-11-07T09:00:00Z","amount":"3.50","is_on":true,"was_on":false}`)
	if api.CreateOrderContract.Path != "/tenants/{tenant-id}/orders/{id}" || api.CancelOrderContract.Auth != "" {
		panic("the contract holds what the model says")
	}
	mux := http.NewServeMux()
	for _, route := range api.ApiRoutes(server{}) {
		if route.Api.ID == "CreateOrder" {
			continue // net/http takes no parameter named tenant-id
		}
		mux.HandleFunc(route.Api.Method+" "+route.Api.Path, route.Handler)
	}
	for path, name := range map[string]string{"/strings.json/open": "OpenOrders", "/strings.json/7": "CancelOrder 7"} {
		answer := httptest.NewRecorder()
		mux.ServeHTTP(answer, httptest.NewRequest("DELETE", path, nil))
		if answer.Body.String() != name {
			panic(path + " is served by " + answer.Body.String())
		}
	}
	rejected := domain.Rejected{Condition: "HasTotal", Label: "An order of no debt"}
	missing := &domain.NotFound{UseCase: "PayOrder", Entity: "Order", Id: "LEAK"}
	for _, c := range []struct {
		err  error
		says api.ApiRefusal
	}{
		{&domain.PayOrderError{Kind: domain.PayOrderErrorNotEnabled, Err: &domain.NotEnabled{UseCase: "PayOrder"}}, api.ApiRefusal{Status: 409, Code: "NotEnabled", Detail: "not possible in the current state"}},
		{&domain.NotEnabled{UseCase: "PayOrder", Conditions: []domain.Rejected{rejected, rejected}}, api.ApiRefusal{Status: 409, Code: "NotEnabled", Detail: "An order of no debt; An order of no debt"}},
		{fmt.Errorf("pay: %w", &domain.PayOrderError{Kind: domain.PayOrderErrorNotFound, Err: missing}), api.ApiRefusal{Status: 404, Code: "NotFound", Detail: "no Order has this id"}},
		{&domain.PayOrderError{Kind: domain.PayOrderErrorRejected, Err: &rejected}, api.ApiRefusal{Status: 422, Code: "HasTotal", Detail: "An order of no debt"}},
		{&domain.InvalidArgument{Reason: "LEAK"}, api.ApiRefusal{Status: 400, Code: "InvalidArgument", Detail: "the arguments do not fit together"}},
		{&domain.ReopenOrderError{Kind: domain.ReopenOrderErrorStoreFailed, Err: &domain.StoreFailed{UseCase: "ReopenOrder", Cause: missing}}, api.ApiRefusal{Status: 500, Code: "StoreFailed"}},
		{errors.New("LEAK"), api.ApiRefusal{Status: 500, Code: "StoreFailed"}},
	} {
		if answer := api.ApiRefusalOf(c.err); answer != c.says {
			panic(fmt.Sprint(c.err, " is answered ", answer))
		}
	}
	fmt.Println("contract holds")
}

// server writes the name of the API it serves.
type server struct{}

func (server) CreateOrder(w http.ResponseWriter, _ *http.Request) { fmt.Fprint(w, "CreateOrder") }

func (server) CancelOrder(w http.ResponseWriter, r *http.Request) {
	fmt.Fprint(w, "CancelOrder ", r.PathValue("id"))
}

func (server) OpenOrders(w http.ResponseWriter, _ *http.Request) { fmt.Fprint(w, "OpenOrders") }

func (server) Dto(w http.ResponseWriter, _ *http.Request) { fmt.Fprint(w, "Dto") }

func (server) Typed(w http.ResponseWriter, _ *http.Request) { fmt.Fprint(w, "Typed") }

// again panics unless a T reads text and writes the same.
func again[T interface{ Wire() W }, W any](text string) {
	var v T
	if err := json.Unmarshal([]byte(text), &v); err != nil {
		panic(err)
	}
	if written, err := json.Marshal(v.Wire()); err != nil || string(written) != text {
		panic(fmt.Sprint(string(written), err))
	}
}
