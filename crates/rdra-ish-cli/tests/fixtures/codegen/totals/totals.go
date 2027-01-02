package domain_test

// Totals that no number of the language holds exactly.

import (
	"math"
	"testing"

	"example.com/shop/domain"
)

func files(t *testing.T, receipts []string, total domain.Money) bool {
	claim, err := domain.ClaimFromRow(domain.ClaimRow{Id: 1, Total: total, Status: domain.ClaimStatusDraft})
	if err != nil {
		t.Fatal(err)
	}
	// Neither counts: one is refused, and one is of another claim.
	rows := []domain.Receipt{{Id: 1, Amount: "0.01", Refused: true, ClaimId: 1}, {Id: 1, Amount: "0.01", ClaimId: 2}}
	for _, r := range receipts {
		rows = append(rows, domain.Receipt{Id: 1, Amount: domain.Money(r), ClaimId: 1})
	}
	_, err = domain.FileClaim(claim.(domain.ClaimDraft), rows)
	return err == nil
}

func TestMoneyIsAddedToTheCent(t *testing.T) {
	for _, c := range []struct {
		receipts []string
		total    domain.Money
		ok       bool
	}{
		{[]string{"0.10", "0.20"}, "0.3", true},
		{[]string{"0.1", "0.2"}, "0.30", true},
		{[]string{"-1.5", "4", "0.5"}, "3.00", true},
		{[]string{"99999999999999999999999999999999999999.99", "-99999999999999999999999999999999999998.99"}, "1", true},
		{[]string{"-0.25", "-0.75", "1.01"}, "0.01", true},
		{[]string{"0.5", "-0.5"}, "0", true},
		{[]string{}, "0", true},
		{[]string{}, "1", false},
		{[]string{"-0.5"}, "0.5", false},
		{[]string{"2.99"}, "3", false},
		{[]string{"10", "-7"}, "3", true},
		{[]string{"99999999999999999999999999999999999999.99", "0.01"}, "0", false},
	} {
		if got := files(t, c.receipts, c.total); got != c.ok {
			t.Errorf("%v %s is %v", c.receipts, c.total, got)
		}
	}
}

func posts(t *testing.T, debits, credits []int64) bool {
	entry, err := domain.EntryFromRow(domain.EntryRow{Id: 1, Status: domain.EntryStatusDraft})
	if err != nil {
		t.Fatal(err)
	}
	var rows []domain.EntryLine
	for side, amounts := range map[domain.Side][]int64{domain.SideDebit: debits, domain.SideCredit: credits} {
		for _, n := range amounts {
			rows = append(rows, domain.EntryLine{Id: 1, Side: side, Amount: n, EntryId: 1})
		}
	}
	_, err = domain.PostEntry(entry.(domain.EntryDraft), rows)
	return err == nil
}

func TestASumDoesNotWrap(t *testing.T) {
	if !posts(t, []int64{math.MaxInt64, 2}, []int64{math.MaxInt64, 1, 1}) {
		t.Error("the same")
	}
	if posts(t, []int64{math.MaxInt64, 1}, []int64{math.MaxInt64}) || posts(t, []int64{math.MaxInt64, 1}, []int64{math.MinInt64}) {
		t.Error("one more")
	}
}
