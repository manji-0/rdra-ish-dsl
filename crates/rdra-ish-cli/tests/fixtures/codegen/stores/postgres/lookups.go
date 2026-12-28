// Command lookups lets members with 1, 2 and 20 sessions leave, each session with a grant and each
// grant with a token, over the test tables, a mark before each.
package main

import (
	"context"
	"fmt"

	"example.com/shop/src/go/domain"
	"example.com/shop/src/go/svc"
)

func must(ok bool, err error) {
	if err != nil || !ok {
		panic(fmt.Sprint("no row: ", err))
	}
}

func main() {
	ctx := context.Background()
	db := svc.NewTestPort().Db
	for _, count := range []int{1, 2, 20} {
		member := domain.MemberId(count)
		err := db.Transaction(ctx, func(ctx context.Context, s domain.Stores) error {
			must(s.Member().Insert(ctx, domain.MemberRow{Id: member, Status: domain.MemberStatusOpen}))
			for n := count * 100; n < count*101; n++ {
				session, grant := domain.SessionId(n), domain.GrantId(fmt.Sprintf("g%d", n))
				must(s.Session().Insert(ctx, domain.Session{Id: session, MemberId: member}))
				must(s.Grant().Insert(ctx, domain.GrantRow{Id: grant, Status: domain.GrantStatusGone, SessionId: session}))
				must(s.Token().Insert(ctx, domain.TokenRow{Id: domain.TokenId(n), Status: domain.TokenStatusGone, GrantId: &grant}))
			}
			must(s.Token().Insert(ctx, domain.TokenRow{Id: domain.TokenId(10000 + count), Status: domain.TokenStatusLive}))
			return nil
		})
		if err != nil {
			panic(err)
		}
	}
	for _, count := range []int{1, 2, 20} {
		fmt.Println("--", count)
		if _, err := domain.ExecuteLeave(ctx, db, domain.MemberId(count)); err != nil {
			panic(err)
		}
	}
}
