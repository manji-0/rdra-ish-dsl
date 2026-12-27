// Command shop reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or
// `refused <why>`, then what printing and logging the value show.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"log/slog"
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
		text, err := json.Marshal(v)
		if err != nil {
			panic(err)
		}
		fmt.Println("ok", string(text))
		var log strings.Builder
		slog.New(slog.NewJSONHandler(&log, nil)).Info("read", "request", v)
		fmt.Printf("shown %v %+v %s\n", v, &v, strings.TrimSpace(log.String()))
	}

	paid, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":1,"customer_id":2,"status":"paid"}`))
	if _, ok := paid.(api.OrderResponse); err != nil || !ok {
		panic("a response with every field is an OrderResponse")
	}
	accepted, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":1}`))
	if _, ok := accepted.(api.AcceptedResponse); err != nil || !ok {
		panic("one with an id alone is an AcceptedResponse")
	}
	if _, err := api.ParseCreateOrderResponseBody([]byte(`{"order_id":"1"}`)); err == nil {
		panic("one with a wrong id is neither")
	}
	at := api.ReadCreateOrderPathParams(func(name string) string { return "<" + name + ">" })
	if at.TenantId != "<tenant-id>" || at.Id != "<id>" {
		panic("the path's parameters by their names")
	}
	var names api.Names
	if err := json.Unmarshal([]byte(`{"string":"a","object":"b","value":"c","text":"abc","self_":true,"match":true,"func":true,"camelCase":1}`), &names); err != nil {
		panic(err)
	}
	if api.CreateOrderContract.Path != "/tenants/{tenant-id}/orders/{id}" || api.CancelOrderContract.Auth != "" {
		panic("the contract holds what the model says")
	}
	fmt.Println("contract holds")
}
