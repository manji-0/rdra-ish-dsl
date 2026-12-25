// Prints and logs values of personal_data.rdra in every usual way (codegen_marks.rs). Each value
// of a marked column holds the text LEAK, which must not reach the output.
package main

import (
	"encoding/json"
	"fmt"
	"log/slog"
	"os"

	"example.com/shop/domain"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func show(name string, v any) {
	fmt.Println(name, v)
	fmt.Printf("%v %+v %#v %s %q %d %x\n", v, v, v, v, v, v, v)
	fmt.Println([]any{v}, map[string]any{"v": v})
	slog.New(slog.NewTextHandler(os.Stdout, nil)).Info("text", "v", v)
	slog.New(slog.NewJSONHandler(os.Stdout, nil)).Info("json", "v", v)
}

func main() {
	phone, gold, until := "LEAK-phone", domain.MemberTierGold, domain.DateTime("2026-01-02T03:04:05Z")
	nick := "shown-nickname"
	row := domain.MemberRow{
		Id: domain.MemberId(1), Email: "LEAK-email", Status: domain.MemberStatusActive,
		Phone: &phone, Tier: &gold, Misses: 424242, CodeUntil: &until, Nickname: &nick,
	}
	reply := "LEAK-reply"
	memoRow := domain.MemoRow{Id: domain.MemoId(2), Body: "LEAK-body", Reply: &reply, WrittenAt: until, MemberId: 1}
	member := must(domain.MemberFromRow(row))
	memo := domain.MemoFromRow(memoRow)
	joined := must(domain.Join(domain.MemberId(3), domain.SensitiveOf("LEAK-joined")))

	show("row", row)
	show("row pointer", &row)
	show("state", member)
	show("record row", memoRow)
	show("dto", domain.MemberCard{Email: "LEAK-dto", Phone: &phone, Nickname: &nick})
	show("wrapper", memo.Body)
	show("wrapper pointer", memo.Reply)
	show("record", memo)
	show("result", joined)
	fmt.Println(string(must(json.Marshal(memo))))

	if domain.MemberToRow(member).Email != "LEAK-email" || memo.Body.Expose() != "LEAK-body" {
		panic("the values are not there")
	}
	if back := domain.MemoToRow(memo); *back.Reply != reply || back.Body != memoRow.Body {
		panic("the row of a record is not its row")
	}
	if text := string(must(json.Marshal(memoRow))); len(text) < 60 || !json.Valid([]byte(text)) {
		panic(text)
	}
	fmt.Println("done")
}
