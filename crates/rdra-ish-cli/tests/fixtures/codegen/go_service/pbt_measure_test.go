// The Go measurement of docs/design/pbt-conformance.md: in a module whose domain/ holds the output
// of `codegen conformance.rdra --lang go --conformance svc/traces.txt -o domain/domain.go --pbt
// svc/rdra_pbt_test.go`, with service.go and pbt_faults_test.go beside it in svc/ and rapid in the
// module, run `go test -run TestPbtMeasure ./svc` with MEASURE=1. For each planted fault: does the
// exhaustive traces file catch it (and at which trace length), and over SEEDS rapid seeds of RUNS
// cases each (traces skipped), how often does the property find it, after how many cases, and how
// long is the shrunk counterexample.
package svc_test

import (
	"encoding/json"
	"fmt"
	"os"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"

	"example.com/shop/domain"
	"example.com/shop/svc"
)

func TestPbtMeasure(t *testing.T) {
	if os.Getenv("MEASURE") != "1" {
		t.Skip("MEASURE=1 runs the measurement")
	}
	raw, err := os.ReadFile("traces.txt")
	if err != nil {
		t.Fatal(err)
	}
	traces := string(raw)
	lines := strings.Split(traces, "\n")
	seeds, runs := envInt("SEEDS", 50), envInt("RUNS", 300)
	faults := [][2]string{
		{"", ""},
		{"skip-core", ""}, {"drop-row", ""}, {"accept-disabled", ""}, {"unconditional", ""},
		{"missing-not-enabled", ""}, {"store-fails", ""}, {"constant-observe", ""},
		{"ignore-id", ""}, {"", "cancel-by-customer"}, {"", "one-order-per-customer"}, {"", "idempotency-by-time"}, {"", "long-history"}, {"", "ascii-note"}, {"", "lost-update"},
	}
	at := regexp.MustCompile(`^traces line (\d+):`)
	for _, f := range faults {
		t.Setenv("FAULT", f[0])
		t.Setenv("PBT_FAULT", f[1])
		start := time.Now()
		_, terr := domain.Conform(svc.NewFaulty, traces)
		traceMs := float64(time.Since(start).Microseconds()) / 1000
		result := "pass"
		if terr != nil {
			result = "fail"
			if m := at.FindStringSubmatch(terr.Error()); m != nil {
				n, _ := strconv.Atoi(m[1])
				calls := 0
				for i := n - 1; i >= 0; i-- {
					if strings.HasPrefix(lines[i], "T ") {
						break
					}
					if len(lines[i]) > 1 && strings.Contains("CXI", lines[i][:1]) && lines[i][1] == ' ' {
						calls++
					}
				}
				result = fmt.Sprintf("fail@%d", calls)
			}
		}
		var found, shrunk []int
		var ms []float64
		for s := 1; s <= seeds; s++ {
			t0 := time.Now()
			r, err := PbtRun(svc.NewFaulty, traces, PbtOptions{Checks: runs, Seed: uint64(s), SkipTraces: true})
			ms = append(ms, float64(time.Since(t0).Microseconds())/1000)
			if err != nil {
				t.Fatal(err)
			}
			if r.Failure != "" {
				found = append(found, r.Runs)
				n := 0
				for _, l := range strings.Split(r.Counterexample, "\n") {
					if strings.HasPrefix(l, "C ") || strings.HasPrefix(l, "X ") || strings.HasPrefix(l, "I ") {
						n++
					}
				}
				shrunk = append(shrunk, n)
			}
		}
		name := f[0] + f[1]
		if name == "" {
			name = "(none)"
		}
		line, _ := json.Marshal(map[string]any{
			"fault":       name,
			"traces":      result,
			"traceMs":     traceMs,
			"found":       fmt.Sprintf("%d/%d", len(found), seeds),
			"casesToFind": []int{pct(found, 0.5), pct(found, 0.9), pct(found, 1)},
			"shrunk":      []int{pct(shrunk, 0.5), pct(shrunk, 1)},
			"msPerSeed":   pctF(ms, 0.5),
		})
		fmt.Println(string(line))
	}
}

func envInt(name string, def int) int {
	if n, err := strconv.Atoi(os.Getenv(name)); err == nil {
		return n
	}
	return def
}

func pct(xs []int, p float64) int {
	if len(xs) == 0 {
		return -1
	}
	s := append([]int(nil), xs...)
	sort.Ints(s)
	return s[min(len(s)-1, int(float64(len(s))*p))]
}

func pctF(xs []float64, p float64) float64 {
	s := append([]float64(nil), xs...)
	sort.Float64s(s)
	return s[min(len(s)-1, int(float64(len(s))*p))]
}
