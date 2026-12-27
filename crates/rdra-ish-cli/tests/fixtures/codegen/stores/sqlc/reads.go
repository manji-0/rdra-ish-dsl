// The declared reads over the exported schema: the pages of each sort put together are the one
// page that holds every row, whatever its nulls are. postgres.go
// and sqlite.go give the database of each.
package main

import (
	"context"
	"database/sql"
	"fmt"
	"os"
	"reflect"
	"slices"
	"strconv"
	"strings"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
	"example.com/shop/src/go/svc/sqlcgen"
)

func must[T any](v T, err error) T {
	if err != nil {
		panic(err)
	}
	return v
}

func check(ok bool, format string, args ...any) {
	if !ok {
		panic(fmt.Sprintf(format, args...))
	}
}

// paged reads the pages of read, a few rows at a time, and gives all rows in order. ask is the
// query of a page, and page what read returned.
func paged[Query, Cursor, Page, Row any](
	db sqlcgen.DBTX,
	read func(context.Context, sqlcgen.DBTX, Query) (Page, error),
	ask func(limit uint32, after *Cursor) Query,
	page func(Page) ([]Row, *Cursor),
) []Row {
	ctx := context.Background()
	all, next := page(must(read(ctx, db, ask(1000, nil))))
	check(next == nil, "the page of every row has a next")
	for _, size := range []uint32{1, 3, 7} {
		var rows []Row
		var after *Cursor
		for pages := 0; ; pages++ {
			check(pages < 1000, "the pages of %T never end", all)
			some, next := page(must(read(ctx, db, ask(size, after))))
			rows = append(rows, some...)
			if next == nil {
				break
			}
			after = next
		}
		check(reflect.DeepEqual(rows, all), "%T by %d", all, size)
	}
	none, next := page(must(read(ctx, db, ask(0, nil))))
	check(len(none) == 0 && next == nil, "a page of no rows has some, or a next")
	return all
}

func cents[T ~string](v T) int {
	return must(strconv.Atoi(strings.ReplaceAll(string(v), ".", "")))
}

func main() {
	ctx := context.Background()
	driver, url, before := os.Args[1], os.Args[2], os.Args[3]
	raw := must(sql.Open(driver, url))
	schema := string(must(os.ReadFile("schema.sql")))
	rows := `INSERT INTO "Team" ("id", "name") VALUES (1, 'a'), (2, 'b');`
	n := 0
	for _, rank := range []string{"NULL", "'low'", "'mid'", "'top'"} {
		for _, score := range []string{"NULL", "1", "9007199254740991"} {
			for _, paid := range []string{"NULL", "9.50", "10.25"} {
				for _, team := range []int{1, 1, 2} {
					n++
					rows += fmt.Sprintf(`INSERT INTO "members" ("team_id", "email", "rank", "type", "limit", "after", "score", "paidIn", "joined_on")
						VALUES (%d, 'm%03d@example.com', %s, %d, %d, %t, %s, %s, '2026-12-%02d');`,
						team, n, rank, n%2, n%5, n%3 == 0, score, paid, 1+n%4)
				}
			}
		}
	}
	for i, at := range []string{"09:00:00Z", "09:00:00.25Z", "09:00:00.250001Z", "10:00:00Z"} {
		for j, cost := range []string{"9.5", "10", "10.01"} {
			for _, gone := range []string{"NULL", "'2026-12-26T00:00:00Z'"} {
				rows += fmt.Sprintf(`INSERT INTO "Visit" ("id", "member_id", "at", "cost", "gone_at") VALUES ('%d%d%d', 1, '2026-12-25T%s', %s, %s);`,
					i, j, len(gone), at, cost, gone)
			}
		}
	}
	for number := 1; number <= 9; number++ {
		rows += fmt.Sprintf(`INSERT INTO "Slot" ("room", "number") VALUES ('x', %d);`, number)
	}
	for _, s := range slices.Concat([]string{before, schema, rows}, svc.StoreTables) {
		must(raw.Exec(s))
	}
	raw.Close()
	database := must(svc.Open(url))
	db := handle(database)

	// The page of a read by a use case, and one by an API that maps other names.
	byRank := paged(db, svc.MembersMember,
		func(limit uint32, after *svc.MembersMemberCursor) svc.MembersMemberQuery {
			return svc.MembersMemberQuery{TeamId: 1, Limit: limit, After: after}
		},
		func(p svc.MembersMemberPage) ([]domain.MemberRow, *svc.MembersMemberCursor) { return p.Rows, p.Next })
	ranks := paged(db, svc.MembersMember2,
		func(limit uint32, after *svc.MembersMember2Cursor) svc.MembersMember2Query {
			return svc.MembersMember2Query{TeamId: 1, Limit: limit, After: after}
		},
		func(p svc.MembersMember2Page) ([]domain.MemberRow, *svc.MembersMember2Cursor) { return p.Rows, p.Next })
	limits := paged(db, svc.MemberApiMember2,
		func(limit uint32, after *svc.MemberApiMember2Cursor) svc.MemberApiMember2Query {
			return svc.MemberApiMember2Query{TeamId: 1, Limit: limit, After: after}
		},
		func(p svc.MemberApiMember2Page) ([]svc.MemberApiMember2Item, *svc.MemberApiMember2Cursor) {
			return p.Rows, p.Next
		})
	fmt.Println("pages of", len(byRank), len(ranks), len(limits))

	// A column may be called `limit` or `after`.
	named := paged(db, svc.MembersMember3,
		func(limit uint32, after *svc.MembersMember3Cursor) svc.MembersMember3Query {
			return svc.MembersMember3Query{TeamId: 1, Type: 1, Limit: 2, Limit2: limit, After_: after}
		},
		func(p svc.MembersMember3Page) ([]domain.MemberRow, *svc.MembersMember3Cursor) { return p.Rows, p.Next })
	check(len(named) > 0, "no member of the type")
	for _, m := range named {
		check(m.Type == 1 && m.Limit == 2 && !m.After && m.TeamId == 1, "%v", m)
	}

	// The instants differ by less than the seconds, and a deleted visit is on no page.
	visits := paged(db, svc.MembersVisit,
		func(limit uint32, after *svc.MembersVisitCursor) svc.MembersVisitQuery {
			return svc.MembersVisitQuery{MemberId: 1, Limit: limit, After: after}
		},
		func(p svc.MembersVisitPage) ([]domain.Visit, *svc.MembersVisitCursor) { return p.Rows, p.Next })
	fmt.Println(len(visits), "visits,", visits[0].Cost, visits[1].Cost, visits[2].Cost)
	check(visits[0].At == "2026-12-25T10:00:00Z", "%s", visits[0].At)

	slots := paged(db, svc.MembersSlot,
		func(limit uint32, after *svc.MembersSlotCursor) svc.MembersSlotQuery {
			return svc.MembersSlotQuery{Room: "x", Limit: limit, After: after}
		},
		func(p svc.MembersSlotPage) ([]domain.SlotRow, *svc.MembersSlotCursor) { return p.Rows, p.Next })
	fmt.Print("slots")
	for _, s := range slots {
		fmt.Print(" ", s.Number)
	}
	fmt.Println()

	// A page by its place, over a transaction as well as the pool.
	tx, rollback := begin(ctx, db)
	offset := svc.MembersMember4Query{TeamId: 1, Limit: 50}
	all := must(svc.MembersMember4(ctx, tx, offset))
	offset.Limit, offset.Offset = 5, 10
	check(reflect.DeepEqual(must(svc.MembersMember4(ctx, tx, offset)), all[10:15]), "the page after 10 rows")
	check(rollback() == nil, "rollback")

	// The end of a range is not in it, and no row has no sum.
	of := svc.MembersMember5Query{TeamId: 1, JoinedOnFrom: "2026-12-01", JoinedOnTo: "2026-12-03"}
	expected := 0
	for _, m := range byRank {
		if m.JoinedOn < of.JoinedOnTo && m.PaidIn != nil {
			expected += cents(*m.PaidIn)
		}
	}
	check(cents(*must(svc.MembersMember5(ctx, db, of))) == expected, "the sum of a range")
	of.JoinedOnTo = of.JoinedOnFrom
	check(must(svc.MembersMember5(ctx, db, of)) == nil, "a sum of no row")
	fmt.Println("no rank:", must(svc.MembersMember6(ctx, db, svc.MembersMember6Query{TeamId: 1})))

	// The marked column is there and does not print, in the rows of sqlc neither.
	mail := svc.MemberApiMemberQuery{TeamId: 1, Email: "m001@example.com"}
	found := must(svc.MemberApiMember(ctx, db, mail))
	check(found[0].Mail == mail.Email, "another member")
	fmt.Printf("%v\n%v\n", mail, found[0])
	fmt.Printf("%+v\n", sqlcgen.MemberApiMemberParams{TeamID: 1, Email: mail.Email})
	mail.TeamId = 2
	check(len(must(svc.MemberApiMember(ctx, db, mail))) == 0, "a member of the other team")
	parcels(ctx, database)
}

// parcels tries times in several offsets and amounts finer than their scale or very small, which
// the stores write and the reads sort and bound by what they are worth.
func parcels(ctx context.Context, database svc.Database) {
	times := []domain.DateTime{
		"2026-12-31T23:30:00-01:00",
		"2027-01-01T00:29:59.999999Z",
		"2027-01-01T09:30:00.5+09:00",
		"2027-01-01T00:30:00.25Z",
		"2027-01-01T00:30Z",
		"2028-03-01T00:10:00+00:20",
	}
	fees := []domain.Money{"10.005", "10.001", "10.01", "9.999", "10", "-0.004"}
	weights := []domain.Decimal{"0.00001", "0.0000123456789", "0.1", "12345678901234567", "-0.00002", "0"}
	sent := map[domain.ParcelId]domain.Parcel{}
	err := database.Transaction(ctx, func(ctx context.Context, stores domain.Stores) error {
		for i := range 36 {
			a, b := i%6, i/6
			row := domain.Parcel{
				Id:     domain.ParcelId(fmt.Sprintf("00000000-0000-4000-8000-0000000000%02d", i)),
				SentAt: times[a],
				Fee:    fees[a],
				Weight: weights[(a+b)%6],
			}
			if b != 0 {
				row.BackAt = &times[b]
			}
			if b != 1 {
				row.Tax = &fees[b]
			}
			check(must(stores.Parcel().Insert(ctx, row)), "%v is there", row.Id)
			check(!must(stores.Parcel().Insert(ctx, row)), "%v is there twice", row.Id)
			sent[row.Id] = row
		}
		return nil
	})
	check(err == nil, "%v", err)

	db := handle(database)
	byTime := paged(db, svc.MembersParcel,
		func(limit uint32, after *svc.MembersParcelCursor) svc.MembersParcelQuery {
			return svc.MembersParcelQuery{Limit: limit, After: after}
		},
		func(p svc.MembersParcelPage) ([]domain.Parcel, *svc.MembersParcelCursor) { return p.Rows, p.Next })
	check(len(byTime) == len(sent), "%d parcels", len(byTime))
	check(slices.IsSortedFunc(byTime, func(a, b domain.Parcel) int { return a.SentAt.Compare(b.SentAt) }), "by time")
	for _, p := range byTime {
		row := sent[p.Id]
		check(p.SentAt.Compare(row.SentAt) == 0 && p.Weight.Compare(row.Weight) == 0, "%v, not %v", p, row)
		check((p.BackAt == nil) == (row.BackAt == nil), "%v, not %v", p, row)
		check(p.BackAt == nil || p.BackAt.Compare(*row.BackAt) == 0, "%v, not %v", p, row)
	}
	back := paged(db, svc.MembersParcel2,
		func(limit uint32, after *svc.MembersParcel2Cursor) svc.MembersParcel2Query {
			return svc.MembersParcel2Query{Limit: limit, After: after}
		},
		func(p svc.MembersParcel2Page) ([]domain.Parcel, *svc.MembersParcel2Cursor) { return p.Rows, p.Next })
	back = slices.DeleteFunc(back, func(p domain.Parcel) bool { return p.BackAt == nil })
	check(slices.IsSortedFunc(back, func(a, b domain.Parcel) int { return b.BackAt.Compare(*a.BackAt) }), "by return")
	byFee := paged(db, svc.MembersParcel3,
		func(limit uint32, after *svc.MembersParcel3Cursor) svc.MembersParcel3Query {
			return svc.MembersParcel3Query{Limit: limit, After: after}
		},
		func(p svc.MembersParcel3Page) ([]domain.Parcel, *svc.MembersParcel3Cursor) { return p.Rows, p.Next })
	check(slices.IsSortedFunc(byFee, func(a, b domain.Parcel) int { return a.Fee.Compare(b.Fee) }), "by fee")
	byWeight := paged(db, svc.MembersParcel4,
		func(limit uint32, after *svc.MembersParcel4Cursor) svc.MembersParcel4Query {
			return svc.MembersParcel4Query{Limit: limit, After: after}
		},
		func(p svc.MembersParcel4Page) ([]domain.Parcel, *svc.MembersParcel4Cursor) { return p.Rows, p.Next })
	check(slices.IsSortedFunc(byWeight, func(a, b domain.Parcel) int { return b.Weight.Compare(a.Weight) }), "by weight")

	// The sum is of the amounts as the rows show them, and the bounds are instants.
	of := svc.MembersParcel5Query{SentAtFrom: "2027-01-01T09:30:00+09:00", SentAtTo: "2026-12-31T19:30:00.500-05:00"}
	rows, expected := 0, 0
	for _, p := range byTime {
		if p.SentAt.Compare(of.SentAtFrom) >= 0 && p.SentAt.Compare(of.SentAtTo) < 0 {
			rows, expected = rows+1, expected+cents(p.Fee)
		}
	}
	sum := must(svc.MembersParcel5(ctx, db, of))
	check(cents(*sum) == expected, "%s, not %d", *sum, expected)
	fmt.Println(rows, "parcels,", *sum)
}
