// Command shop reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or
// `refused <why>`, then what printing and logging the value show.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"

	"example.com/shop/api"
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
	at, err := api.ReadCreateOrderPathParams(func(name string) string { return "<" + name + ">" })
	if err != nil || at.TenantId != "<tenant-id>" || at.Id != "<id>" {
		panic("the path's parameters by their names")
	}
	for _, text := range []string{"a\x00", "a\xff"} {
		if _, err := api.ReadCreateOrderPathParams(func(string) string { return text }); err == nil {
			panic("a path's parameter is text")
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
