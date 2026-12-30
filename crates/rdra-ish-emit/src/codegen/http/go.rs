//! The runner of the HTTP check in Go: a section of the harness.

use super::super::go::field_type;
use super::super::go_port::{compared, parse, print_decimal};
use super::super::ir::{DomainModel, Field, FieldType, PortDecl, PortEntity, Scalar};
use super::super::service::name;
use super::super::skeleton::{Skeleton, HEADER};
use super::super::{string_literal, type_ident, CodegenError};
use super::{
    refuse_taken, CASES_FORMAT, HTTP_FAULT, HTTP_NEVER_RAN, HTTP_OK, HTTP_UNWRITTEN, SENDER,
};

/// The names the section exports.
const NAMES: [&str; 5] = [
    "HttpPage",
    "HttpRequest",
    "HttpResponse",
    "ConformHttp",
    "ErrHttpEnd",
];

/// The packages that the section alone of the generated code imports.
pub(in crate::codegen) const OWN: [&str; 4] = ["encoding/json", "regexp", "sync/atomic", "time"];

/// Where the runner of every use case has the error of its body, and the same with what counts the
/// use cases that nobody has written: a handler answers 500 for the error, which so does not reach
/// the check.
const FAILED: &str = "\tif failed != nil {\n\t\treturn none, failed\n\t}\n";
const COUNTED: &str = "\tif failed != nil {\n\t\t// The HTTP check cannot see it behind the answer of a handler.\n\t\tif errors.Is(failed, ErrUnimplemented) {\n\t\t\tconfHttpUnwritten.Add(1)\n\t\t}\n\t\treturn none, failed\n\t}\n";

/// The file `http_test` names, which `codegen --code` writes once: a test file of the probe's
/// `package`. `module` and `dto` are the import paths of the generated code and of the DTOs.
pub fn sender(domain: &DomainModel, package: &str, module: &str, dto: &str) -> Skeleton {
    let db = name(domain, "TestDb");
    let mut imports = [("domain", module), ("dto", dto)];
    imports.sort_by_key(|(_, path)| *path);
    let imports: String = (imports.iter())
        .map(|(alias, path)| format!("\t{alias} {}\n", string_literal(path)))
        .collect();
    Skeleton {
        file: String::new(),
        subject: "Http".to_string(),
        about: SENDER.to_string(),
        text: format!(
            r#"// {HEADER}{SENDER}: yours to edit, and never written again.

package {package}

import (
	"context"

{imports})

// httpSetsClock says whether httpSend makes request.Now the current time of the service. Without
// it, no call is sent whose answer changes in the moment after.
const httpSetsClock = false

// httpSend gives a request of the model to the router of the service over db, in this process, and
// returns what it answers: ServeHTTP with an httptest.ResponseRecorder. db is the database that
// NewTestPort makes. Add what says who request.Caller is, such as a session or a token: request.Left
// has the ids that the service then finds by itself, for a list what .by names, and request.Rows all
// rows.
func httpSend(ctx context.Context, db domain.{db}, request domain.HttpRequest) (domain.HttpResponse, error) {{
	return domain.HttpResponse{{}}, domain.ErrUnimplemented
}}

// httpSendsPages says whether httpSend asks api for the page that request.Page names. The list of
// any other is checked on its first page alone, which has to hold all of up to 10 rows.
func httpSendsPages(api string) bool {{
	return false
}}

// httpStatus is the status the service answers a refusal with. The code of one by a condition is
// the id of the condition; a value that a DTO does not read has the code request and the status 400,
// and a request with no caller the code caller and the status 401, where 403 passes too.
func httpStatus(refusal dto.ApiRefusal) int {{
	return refusal.Status
}}
"#
        ),
        generated: false,
        values: false,
    }
}

/// Adds the section to `code`, or says which declaration of the model takes a name of it.
pub(in crate::codegen) fn add(
    domain: &DomainModel,
    port: &PortDecl,
    code: &mut String,
) -> Result<(), CodegenError> {
    refuse_taken(code, &NAMES, &["type", "func", "var", "const"], "")?;
    *code = code.replacen(FAILED, COUNTED, 1);
    import(code);
    while !code.ends_with("\n\n") {
        code.push('\n');
    }
    let mut section = table(domain, port);
    if !code.contains("func confDecimal(") {
        let mut decimal = String::new();
        print_decimal(&section, false, &mut decimal);
        section.insert_str(0, &decimal);
    }
    let runner = RUNNER
        .replace("{format}", &string_literal(CASES_FORMAT))
        .replace("{fault}", HTTP_FAULT)
        .replace("{ok}", HTTP_OK)
        .replace("{never}", HTTP_NEVER_RAN)
        .replace("{unwritten}", HTTP_UNWRITTEN)
        .replace("{port}", &name(domain, "ServicePort"))
        .replace("{db}", &name(domain, "TestDb"))
        .replace("{table}\n", &section);
    code.push_str(runner.trim_end());
    Ok(())
}

/// Adds what the section imports to the import block of `code`.
fn import(code: &mut String) {
    let Some((head, rest)) = code.split_once("\nimport (\n") else {
        return;
    };
    let Some((held, body)) = rest.split_once("\n)\n") else {
        return;
    };
    let packages = OWN.into_iter().chain(["unicode/utf8"]);
    let added: Vec<String> = packages.map(|path| format!("\t\"{path}\"")).collect();
    let mut lines: Vec<&str> = held
        .lines()
        .chain(added.iter().map(String::as_str))
        .collect();
    lines.sort_unstable();
    lines.dedup();
    *code = format!("{head}\nimport (\n{}\n)\n{body}", lines.join("\n"));
}

/// The entities, with what reads each column and compares it.
fn table(domain: &DomainModel, port: &PortDecl) -> String {
    let mut out = String::from(
        "// confHttpEntities are the entities, in the order of the model.\nvar confHttpEntities = []confHttpEntity{\n",
    );
    for e in &port.entities {
        out.push_str(&entity(domain, e));
    }
    out.push_str("}\n\n");
    out
}

fn entity(domain: &DomainModel, e: &PortEntity) -> String {
    // In the order of the key, as the cases spell it.
    let place = |p: &Field| e.columns.iter().position(|c| c.wire == p.wire);
    let keys: Vec<String> = (e.key.parts.iter().filter_map(place))
        .map(|i| i.to_string())
        .collect();
    let columns: String = (e.columns.iter()).map(|c| column(domain, e, c)).collect();
    let cells: String = (e.columns.iter())
        .map(|c| format!("\t\t\t\t\t{},\n", cell(domain, c)))
        .collect();
    format!(
        "\t{{\n\t\tname: {},\n\t\tkeys: []int{{{}}},\n\t\tcolumns: []confHttpColumn{{\n{columns}\t\t}},\n\t\trows: func(store StoreSnapshot) []confHttpRow {{\n\t\t\trows := make([]confHttpRow, 0, len(store.{field}))\n\t\t\tfor _, row := range store.{field} {{\n\t\t\t\trows = append(rows, confHttpRow{{\n{cells}\t\t\t\t}})\n\t\t\t}}\n\t\t\treturn rows\n\t\t}},\n\t}},\n",
        string_literal(&e.entity),
        keys.join(", "),
        field = type_ident(&e.entity)
    )
}

/// The value of `c` in `row`, as the check compares it.
fn cell(domain: &DomainModel, c: &Field) -> String {
    let place = format!("row.{}", c.pascal);
    if c.nullable {
        return format!(
            "confHttpMaybe({place}, func(v {}) string {{ return {} }})",
            field_type(&c.ty),
            compared(domain, "v", &c.ty)
        );
    }
    format!("{{text: {}}}", compared(domain, &place, &c.ty))
}

fn column(domain: &DomainModel, e: &PortEntity, c: &Field) -> String {
    let time = match &c.ty {
        FieldType::Id(id) => domain.id_repr(id) == Scalar::DateTime,
        ty => *ty == FieldType::Scalar(Scalar::DateTime),
    };
    let number = match &c.ty {
        FieldType::Scalar(s) => matches!(s, Scalar::Int | Scalar::Bool),
        FieldType::Id(id) => matches!(domain.id_repr(id), Scalar::Int | Scalar::Bool),
        FieldType::Enum(_) => false,
    };
    let mut flags = String::new();
    for (name, set) in [
        ("shown", c.mark.is_none()),
        ("quoted", !number),
        ("time", time),
    ] {
        if set {
            flags.push_str(&format!(", {name}: true"));
        }
    }
    format!(
        "\t\t\t{{name: {}{flags}, read: func(confA *confArgs) string {{\n\t\t\t\tv := {}\n\t\t\t\treturn {}\n\t\t\t}}}},\n",
        string_literal(&format!("{}.{}", e.entity, c.wire)),
        parse(domain, &c.ty, false),
        compared(domain, "v", &c.ty)
    )
}

const RUNNER: &str = r##"// ── Conformance: the HTTP check, the calls of the model through the handlers of the service ──

// HttpRequest is a request that carries a call of the model. ConformHttp gives it to the function of
// the service that sends it to the router.
type HttpRequest struct {
	// Api is the id of the `api` in the model.
	Api string
	// Method is POST, or GET for a list.
	Method string
	// Path is percent-encoded: /orders/101/pay.
	Path string
	// Body is JSON; empty for an API with no request DTO.
	Body string
	// Caller is the actor that performs the use case: the service adds what says who that is, such
	// as a token or a session. It is empty where the model names no actor, and in a request that the
	// service has to refuse since nobody says who calls: Left is empty then.
	Caller string
	// Left is what the use case takes that the request has no place for, by name: the id of a row
	// that the service finds by itself, such as the account of a session. For a list, each column
	// that .by names and the path does not, by its own name: account_id.
	Left map[string]string
	// Page is the page of a list to ask for, where httpSendsPages says so of the API; nil for the
	// page that the service shows by itself.
	Page *HttpPage
	// Rows is what the store holds.
	Rows StoreSnapshot
	// Now is the time the times of the rows are told from, in UTC: 2026-11-07T00:00:00Z.
	Now string
}

// HttpPage is a page of a list. The function that sends a request puts it in the query as the
// service reads it.
type HttpPage struct {
	// Size is the most items it may hold: the limit.
	Size int
	// Skip is how many items the pages before it had: the offset.
	Skip int
	// Last is the body of the page before, which may say where this one begins; empty for the first.
	// Where it says that no page follows, return ErrHttpEnd.
	Last string
}

// HttpResponse is what the router answers.
type HttpResponse struct {
	Status int
	Body   string
}

// ErrHttpEnd is returned in place of an answer, where the page before is the last one of the list. A
// list also ends with a page of no items.
var ErrHttpEnd = errors.New("the list has no further page")

// confHttpUnwritten counts the use cases that ended at a function nobody has written.
var confHttpUnwritten atomic.Int64

// confHttpCell is the value of a column: its text, or null.
type confHttpCell struct {
	text string
	null bool
}

func confHttpMaybe[T any](v *T, text func(T) string) confHttpCell {
	if v == nil {
		return confHttpCell{null: true}
	}
	return confHttpCell{text: text(*v)}
}

// confHttpRow is the values of a row, in the order of the columns.
type confHttpRow []confHttpCell

// confHttpColumn is a column: shown says whether a report may hold its values, and quoted that they
// are texts.
type confHttpColumn struct {
	name                string
	shown, quoted, time bool
	read                func(*confArgs) string
}

// confHttpEntity is an entity: keys are the places of the columns of its key.
type confHttpEntity struct {
	name    string
	keys    []int
	columns []confHttpColumn
	rows    func(StoreSnapshot) []confHttpRow
}

{table}
// confHttpCase is a request of the cases, and what the store holds before and after it.
type confHttpCase struct {
	api, method, path, caller, body string
	clock, hasBody, several         bool
	left                            [][2]string
	before, after, said, maybe      []string
	// For a list, how the body has it: the items are those of said.
	list string
}

// confHttpSeconds is how long a request may take.
const confHttpSeconds = 10

// ConformHttp sends the calls of cases (the file `codegen --code` writes) through send, each to a
// fresh port of newPort that holds the rows of its state, and compares the status and the rows
// stored with the model. setsClock says whether the service takes the time of a request for the
// current one. sendsPages says of which APIs it asks for the further pages of a list; nil where the
// file of the service has no such function. status gives the status of a refusal from the generated
// one, its code and its text.
// It returns a line that says what it called, or the first fault of each API, or what is wrong with
// cases. A request with no answer ends the check.
func ConformHttp(
	newPort func() {port},
	cases string,
	setsClock bool,
	sendsPages func(api string) bool,
	status func(status int, code, detail string) int,
	send func(ctx context.Context, db {db}, request HttpRequest) (HttpResponse, error),
) (string, []string) {
	lines := strings.Split(strings.ReplaceAll(cases, "\r\n", "\n"), "\n")
	if strings.TrimSpace(lines[0]) != {format} {
		return "", []string{"not a cases file of this version: generate the code and the cases again"}
	}
	var next confHttpCase
	faults := map[string]string{}
	own, unwritten, atClock := map[string]int{}, map[string]int{}, map[string]int{}
	called, ran := map[string]bool{}, map[string]bool{}
	// Of which a call that the model runs is refused for a value of the service's own.
	denied := map[string]bool{}
	// The lists with pages of which the first alone is asked for.
	firstPage := map[string]bool{}
	runs, lists, refused, callerless := 0, 0, 0, 0
	late := false
	for n, line := range lines {
		// The one connection of a test database may be held for good after a request with no answer.
		if late {
			break
		}
		kind, rest, _ := strings.Cut(line, " ")
		switch kind {
		case "H":
			words := append(strings.Split(rest, " "), "", "", "", "")
			next = confHttpCase{api: words[0], method: words[1], path: words[2], clock: words[4] == "clock"}
			if words[3] != "~" {
				next.caller = words[3]
			}
		case "L":
			name, value, _ := strings.Cut(rest, " ")
			next.left = append(next.left, [2]string{name, value})
		case "B":
			next.body, next.hasBody = rest, true
		case "R":
			next.before = append(next.before, rest)
		case "E":
			next.after = append(next.after, rest)
		case "N":
			next.several = true
		case "M":
			next.maybe = append(next.maybe, rest)
		case "A":
			next.said = append(next.said, rest)
		case "C", "X", "G":
			it := next
			if kind == "G" {
				it.list = rest
			}
			next = confHttpCase{}
			if _, ok := faults[it.api]; ok {
				continue
			}
			if it.clock && !setsClock {
				atClock[it.api]++
				continue
			}
			// Told apart: a handler may refuse every list of several items.
			of := it.api
			if it.several {
				of += " with several items"
			}
			_, pages, _ := strings.Cut(it.list, " ")
			hasPages := strings.HasPrefix(pages, "page ")
			paged := hasPages && sendsPages != nil && sendsPages(it.api)
			got, why := confHttpSend(newPort(), it, kind != "X", rest, paged, status, send)
			switch got {
			case confHttpNobody:
				unwritten[it.api]++
			case confHttpWrong, confHttpLate:
				late = got == confHttpLate
				said := it.path
				if it.hasBody {
					said += " with " + it.body
				}
				if it.list != "" && len(it.left) > 0 {
					by := make([]string, 0, len(it.left))
					for _, left := range it.left {
						by = append(by, left[0]+" "+left[1])
					}
					said += " for " + strings.Join(by, ", ") + " in `request.Left`"
					// An httpSend of before there were lists puts none of them in the request.
					if strings.Contains(why, " has 0 items") {
						why += ". Has `httpSend` put the value of `request.Left` in the request?"
					}
				}
				said = confHttpTimes(said, time.Now().Unix())
				fault := fmt.Sprintf("{fault}%s: %s %s %s (case at line %d)", it.api, it.method, said, why, n+1)
				// One line, whatever the service says.
				faults[it.api] = strings.Map(func(r rune) rune {
					if r < ' ' || r >= 0x7f && r < 0xa0 || r == 0x2028 || r == 0x2029 {
						return ' '
					}
					return r
				}, fault)
			case confHttpOwn:
				called[it.api] = true
				own[of]++
				if kind != "X" {
					denied[of] = true
				}
			case confHttpRight:
				called[it.api] = true
				switch {
				case kind == "C":
					ran[of] = true
					runs++
				case kind == "G":
					lists++
					if hasPages && !paged {
						firstPage[it.api] = true
					}
				case rest == "caller":
					callerless++
				default:
					refused++
				}
			}
		}
	}
	if len(faults) > 0 {
		all := make([]string, 0, len(faults))
		for _, fault := range faults {
			all = append(all, fault)
		}
		sort.Strings(all)
		return "", all
	}
	if len(called) == 0 && len(unwritten) == 0 {
		return "{unwritten}no API can be called", nil
	}
	if len(called) == 0 {
		return "{unwritten}no request reaches a written use case: finish `httpSend`, and the functions of the use cases", nil
	}
	each := func(calls map[string]int) string {
		all := make([]string, 0, len(calls))
		for api, n := range calls {
			all = append(all, api+" "+strconv.Itoa(n))
		}
		sort.Strings(all)
		return strings.Join(all, ", ")
	}
	asked := ""
	if lists > 0 {
		asked = fmt.Sprintf(", %d for a list", lists)
	}
	line := fmt.Sprintf("{ok}%d calls that run%s, %d refused and %d without a caller, through %d APIs", runs, asked, refused, callerless, len(called))
	if len(atClock) > 0 {
		line += "; not sent, since httpSetsClock is false: " + each(atClock)
	}
	if len(own) > 0 {
		line += "; refused for a value of the service's own, which the model cannot tell: " + each(own)
		never := []string{}
		for api := range denied {
			if !ran[api] {
				never = append(never, api)
			}
		}
		if len(never) > 0 {
			sort.Strings(never)
			line += "{never}" + strings.Join(never, ", ")
		}
	}
	if len(firstPage) > 0 {
		apis := make([]string, 0, len(firstPage))
		for api := range firstPage {
			apis = append(apis, api)
		}
		sort.Strings(apis)
		how := "`httpSendsPages` says false for it"
		if sendsPages == nil {
			how = "the file of `httpSend` has no `httpSendsPages`; add `func httpSendsPages(api string) bool` and run `codegen --code` again"
		}
		line += fmt.Sprintf("; checked on its first page alone: %s (%s)", strings.Join(apis, ", "), how)
	}
	if len(unwritten) > 0 {
		line += "; stopped at a function that is not written: " + each(unwritten)
	}
	return line, nil
}

// confHttpGot is how a request went.
type confHttpGot int

const (
	// As the model says.
	confHttpRight confHttpGot = iota
	// With a refusal that a value of the service's own may cause.
	confHttpOwn
	// To a function nobody has written.
	confHttpNobody
	confHttpWrong
	// With no answer.
	confHttpLate
)

// confHttpWithin is what run returns, or false when it takes longer than a request may.
func confHttpWithin[T any](run func() T) (got T, ok bool) {
	done := make(chan T, 1)
	go func() { done <- run() }()
	timer := time.NewTimer(confHttpSeconds * time.Second)
	defer timer.Stop()
	select {
	case got = <-done:
		return got, true
	case <-timer.C:
		return got, false
	}
}

// confHttpAnswer calls send, and gives what it panics with as an error.
func confHttpAnswer(send func() (HttpResponse, error)) (response HttpResponse, err error) {
	defer func() {
		switch p := recover().(type) {
		case nil:
		case error:
			err = fmt.Errorf("panics: %w", p)
		default:
			err = fmt.Errorf("panics: %v", p)
		}
	}()
	response, err = send()
	if err != nil {
		err = fmt.Errorf("fails: %w", err)
	}
	return response, err
}

// confHttpAsk is what send answers; or how that went, other than confHttpRight, and what is wrong,
// with the error of send.
func confHttpAsk(send func() (HttpResponse, error)) (HttpResponse, confHttpGot, string, error) {
	made := confHttpUnwritten.Load()
	type sent struct {
		response HttpResponse
		err      error
	}
	got, ok := confHttpWithin(func() sent {
		response, err := confHttpAnswer(send)
		return sent{response, err}
	})
	switch {
	case !ok:
		return got.response, confHttpLate, fmt.Sprintf("is not answered within %d seconds: a handler may wait for a second transaction inside its first", confHttpSeconds), nil
	case confHttpUnwritten.Load() > made || errors.Is(got.err, ErrUnimplemented):
		return got.response, confHttpNobody, "", got.err
	case got.err != nil:
		return got.response, confHttpWrong, got.err.Error(), got.err
	}
	return got.response, confHttpRight, "", nil
}

// confHttpCut is the beginning of a text that a report shows.
func confHttpCut(text string) string {
	if utf8.RuneCountInString(text) > 300 {
		return string([]rune(text)[:300])
	}
	return text
}

// confHttpPages asks for a list by pages of one item, and of three, so that a page begins after each
// of them: together they have to hold the items of said.
func confHttpPages(rows StoreSnapshot, said [][]string, how string, ask func(HttpPage) (HttpResponse, error)) (confHttpGot, string) {
	for _, size := range []int{1, 3} {
		skip, last, first := 0, "", true
		for {
			at := fmt.Sprintf("by pages of %d, after %d items,", size, skip)
			response, got, why, err := confHttpAsk(func() (HttpResponse, error) { return ask(HttpPage{Size: size, Skip: skip, Last: last}) })
			if !first && errors.Is(err, ErrHttpEnd) {
				break
			}
			if got != confHttpRight {
				return got, at + " " + why
			}
			is := response.Status
			if is < 200 || is > 299 {
				return confHttpWrong, fmt.Sprintf("%s is answered %d %s, and the model lists %d more rows: 200", at, is, confHttpCut(response.Body), len(said)-skip)
			}
			items, why := confHttpList(rows, said[skip:], how, response.Body, true)
			if why != "" {
				return confHttpWrong, fmt.Sprintf("%s is answered %d, but %s", at, is, why)
			}
			if items > size {
				return confHttpWrong, fmt.Sprintf("%s is answered %d, but its list has %d items", at, is, items)
			}
			if items == 0 {
				break
			}
			skip += items
			last, first = response.Body, false
		}
		if skip < len(said) {
			return confHttpWrong, fmt.Sprintf("by pages of %d ends after %d items, and the model has %d: %s is missing", size, skip, len(said), confHttpName(said[skip]))
		}
	}
	return confHttpRight, ""
}

// confHttpSend sends one request, which the model runs, or refuses with answer; it asks for a list
// that is paged page by page too. It returns how that went, and what is wrong.
func confHttpSend(
	port {port},
	it confHttpCase,
	runs bool,
	answer string,
	paged bool,
	status func(status int, code, detail string) int,
	send func(ctx context.Context, db {db}, request HttpRequest) (HttpResponse, error),
) (confHttpGot, string) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	// Whole seconds, which every database stores as they are.
	now := time.Now().Unix()
	request := HttpRequest{Api: it.api, Method: it.method, Path: confHttpTimes(it.path, now), Body: confHttpTimes(it.body, now), Caller: it.caller, Left: map[string]string{}, Now: confHttpTime(now)}
	for _, left := range it.left {
		request.Left[left[0]] = confHttpTimes(left[1], now)
	}
	for _, line := range it.before {
		if err := confSeedRow(&request.Rows, strings.Split(confHttpTimes(line, now), " ")); err != nil {
			return confHttpWrong, err.Error()
		}
	}
	if err := port.Seed(ctx, request.Rows); err != nil {
		return confHttpWrong, "is not sent, since Seed fails: " + err.Error()
	}
	before, err := port.Snapshot(ctx)
	if err != nil {
		return confHttpWrong, "is not sent, since Snapshot fails: " + err.Error()
	}
	response, got, why, _ := confHttpAsk(func() (HttpResponse, error) { return send(ctx, port.Db, request) })
	if got != confHttpRight {
		return got, why
	}
	is := response.Status
	items := confHttpAll(it.said, now)
	if it.list != "" && paged && is >= 200 && is <= 299 {
		// A fault that the page of the service itself has is told of that one, below.
		if held, why := confHttpList(before, items, it.list, response.Body, true); why == "" && (held > 0 || len(items) == 0) {
			got, why := confHttpPages(before, items, it.list, func(page HttpPage) (HttpResponse, error) {
				asked := request
				asked.Page = &page
				return send(ctx, port.Db, asked)
			})
			if got != confHttpRight {
				return got, why
			}
		}
	}
	type held struct {
		rows StoreSnapshot
		err  error
	}
	stored, ok := confHttpWithin(func() held {
		rows, err := port.Snapshot(ctx)
		return held{rows, err}
	})
	if !ok {
		return confHttpLate, fmt.Sprintf("is answered %d, but then the database does not answer within %d seconds: a handler may leave a transaction or its rows open", is, confHttpSeconds)
	}
	if stored.err != nil {
		return confHttpWrong, fmt.Sprintf("is answered %d, but then Snapshot fails: %s", is, stored.err)
	}
	after := stored.rows
	said := confHttpCut(response.Body)
	if said != "" {
		said = " " + said
	}
	unchanged := func(kind confHttpGot) (confHttpGot, string) {
		for _, e := range confHttpEntities {
			if confHttpChanged(e.rows(before), e.rows(after)) {
				return confHttpWrong, fmt.Sprintf("is answered %d, but changes the rows of %s", is, e.name)
			}
		}
		return kind, ""
	}
	refusal := func(words string) (int, string, string) {
		parts := append(strings.SplitN(words, " ", 3), "", "")
		given, _ := strconv.Atoi(parts[0])
		return status(given, parts[1], parts[2]), parts[1], parts[2]
	}
	own := false
	for _, line := range it.maybe {
		want, _, _ := refusal(line)
		own = own || is == want
	}
	if runs {
		if own {
			return unchanged(confHttpOwn)
		}
		if is < 200 || is > 299 {
			does := "runs the call"
			if it.list != "" {
				does = fmt.Sprintf("lists %d rows: 200", len(items))
			}
			return confHttpWrong, fmt.Sprintf("is answered %d%s, and the model %s", is, said, does)
		}
		if it.list != "" {
			if kind, why := unchanged(confHttpRight); kind != confHttpRight {
				return kind, why
			}
			held, why := confHttpList(before, items, it.list, response.Body, paged)
			if why == "" && paged && held == 0 && len(items) > 0 {
				why = fmt.Sprintf("its list has 0 items, and the model has %d", len(items))
			}
			if why != "" {
				return confHttpWrong, fmt.Sprintf("is answered %d, but %s", is, why)
			}
			return confHttpRight, ""
		}
		why := confHttpRows(after, confHttpAll(it.after, now))
		if why == "" {
			why = confHttpBody(before, after, items, response.Body)
		}
		if why != "" {
			return confHttpWrong, fmt.Sprintf("is answered %d, but %s", is, why)
		}
		return confHttpRight, ""
	}
	fits, wanted := false, ""
	kind, words, _ := strings.Cut(answer, " ")
	switch kind {
	case "-":
		fits, wanted = is >= 400 && is <= 499, "the model refuses the call: 400 to 499"
	case "request":
		want := status(400, "request", "a value of the request is not of its type")
		fits, wanted = is == want, fmt.Sprintf("the DTO refuses a value: %d", want)
	case "caller":
		// A service that answers another status says so for 401.
		want := status(401, "caller", "nobody says who calls")
		fits, wanted = is == want, fmt.Sprintf("the request has no caller: %d", want)
		if want == 401 {
			fits, wanted = fits || is == 403, wanted+" or 403"
		}
	default:
		want, code, detail := refusal(words)
		fits, wanted = is == want, fmt.Sprintf("the model refuses the call: %d, %s (%s)", want, code, detail)
	}
	if fits {
		return unchanged(confHttpRight)
	}
	if own {
		return unchanged(confHttpOwn)
	}
	return confHttpWrong, fmt.Sprintf("is answered %d%s, and %s", is, said, wanted)
}

var confHttpTimed = regexp.MustCompile(`\{\{(dt?|m):(-?[0-9]+)\}\}`)

// confHttpTimes is text with its times: {{d:3}} is the date three days after now, {{dt:3}} the time
// then, {{m:3}} the time three minutes after now.
func confHttpTimes(text string, now int64) string {
	return confHttpTimed.ReplaceAllStringFunc(text, func(at string) string {
		parts := confHttpTimed.FindStringSubmatch(at)
		count, _ := strconv.ParseInt(parts[2], 10, 64)
		if parts[1] == "m" {
			return confHttpTime(now + 60*count)
		}
		then := confHttpTime(now + 86400*count)
		if parts[1] == "d" {
			return then[:len("2026-11-07")]
		}
		return then
	})
}

// confHttpAll is the words of each line, with its times.
func confHttpAll(lines []string, now int64) [][]string {
	all := make([][]string, 0, len(lines))
	for _, line := range lines {
		all = append(all, strings.Split(confHttpTimes(line, now), " "))
	}
	return all
}

// confHttpTime is the time seconds after 1970 in UTC.
func confHttpTime(seconds int64) string {
	return time.Unix(seconds, 0).UTC().Format("2006-01-02T15:04:05Z")
}

// confHttpSecond reports whether two times are of one second: a database may keep fewer digits than
// the service has.
func confHttpSecond(a, b string) bool {
	x, errX := time.Parse(time.RFC3339, a)
	y, errY := time.Parse(time.RFC3339, b)
	return errX == nil && errY == nil && x.Unix() == y.Unix()
}

// confHttpChanged reports whether after holds other rows than before.
func confHttpChanged(before, after []confHttpRow) bool {
	if len(before) != len(after) {
		return true
	}
	for _, a := range before {
		held := false
		for _, b := range after {
			same := true
			for i := range a {
				same = same && a[i] == b[i]
			}
			held = held || same
		}
		if !held {
			return true
		}
	}
	return false
}

// confHttpDiff is how a value differs from the one it has to be: what it is, and what the other has.
type confHttpDiff struct{ is, other string }

// confHttpDiffers is how the value of column differs from want, a text that the column reads: nil
// where it does not.
func confHttpDiffers(column confHttpColumn, is, want confHttpCell) (*confHttpDiff, error) {
	if is.null && want.null {
		return nil, nil
	}
	said, other := "null", "null"
	if !is.null {
		said = is.text
		if column.quoted {
			said = strconv.Quote(said)
		}
		if !column.shown {
			said = "another value"
		}
	}
	if !want.null {
		other = want.text
		if !column.shown {
			other = "a value that is not printed here"
		}
	}
	differs := &confHttpDiff{column.name + " is " + said, other}
	if is.null || want.null {
		return differs, nil
	}
	confA := &confArgs{toks: []string{want.text}}
	wanted := column.read(confA)
	if confA.err != nil {
		return nil, confA.err
	}
	if is.text == wanted || column.time && confHttpSecond(is.text, wanted) {
		return nil, nil
	}
	return differs, nil
}

// confHttpCompare is how row differs from the texts of a line of the cases at places: ~ is null, + a
// value of the service's own, and ? either.
func confHttpCompare(entity confHttpEntity, row confHttpRow, want []string, places []int) (*confHttpDiff, error) {
	for _, i := range places {
		if i >= len(want) {
			return nil, errors.New("too few values")
		}
		switch text := want[i]; {
		case text == "?" || text == "+" && !row[i].null:
		case text == "+":
			return &confHttpDiff{entity.columns[i].name + " is null", "a value"}, nil
		default:
			if differs, err := confHttpDiffers(entity.columns[i], row[i], confHttpCell{text, text == "~"}); differs != nil || err != nil {
				return differs, err
			}
		}
	}
	return nil, nil
}

// confHttpRows is how the rows of the store differ from want, the words of one line per row: empty
// where they do not.
func confHttpRows(after StoreSnapshot, want [][]string) string {
	for _, entity := range confHttpEntities {
		lines := [][]string{}
		for _, words := range want {
			if words[0] == entity.name {
				lines = append(lines, words[1:])
			}
		}
		if why := confHttpMatch(entity, entity.rows(after), lines); why != "" {
			return why
		}
	}
	return ""
}

// confHttpMatch is how the rows of entity differ from its lines of want: a line whose key the model
// knows is that row, and any other line a row that no line names.
func confHttpMatch(entity confHttpEntity, rows []confHttpRow, want [][]string) string {
	places := append([]int{}, entity.keys...)
	for i := range entity.columns {
		key := false
		for _, k := range entity.keys {
			key = key || k == i
		}
		if !key {
			places = append(places, i)
		}
	}
	rest := append([]confHttpRow{}, rows...)
	fresh := [][]string{}
	for _, texts := range want {
		key, isNew := []string{}, false
		for _, k := range entity.keys {
			if k >= len(texts) {
				return "a line of the cases is cut"
			}
			key = append(key, texts[k])
			isNew = isNew || texts[k] == "+"
		}
		if isNew {
			fresh = append(fresh, texts)
			continue
		}
		at := -1
		for i, row := range rest {
			if differs, err := confHttpCompare(entity, row, texts, entity.keys); at < 0 && differs == nil && err == nil {
				at = i
			}
		}
		if at < 0 {
			return "the store has no " + entity.name + " " + strings.Join(key, ",")
		}
		differs, err := confHttpCompare(entity, rest[at], texts, places)
		if err != nil {
			return err.Error()
		}
		if differs != nil {
			return fmt.Sprintf("in %s %s, %s, and the model has %s", entity.name, strings.Join(key, ","), differs.is, differs.other)
		}
		rest = append(rest[:at], rest[at+1:]...)
	}
	for _, texts := range fresh {
		why := "the store has no new " + entity.name
		at := -1
		for i, row := range rest {
			differs, err := confHttpCompare(entity, row, texts, places)
			if err != nil {
				return err.Error()
			}
			if differs == nil {
				at = i
			} else {
				why = fmt.Sprintf("in the new %s, %s, and the model has %s", entity.name, differs.is, differs.other)
			}
		}
		if at < 0 {
			return why
		}
		rest = append(rest[:at], rest[at+1:]...)
	}
	if len(rest) > 0 {
		return fmt.Sprintf("the store has %d %s too many", len(rest), entity.name)
	}
	return ""
}

// confHttpName is the entity and the key that a line of the cases begins with.
func confHttpName(words []string) string {
	return strings.Join(words[:min(2, len(words))], " ")
}

// confHttpArray is the items of the array that raw is, or false where it is another value.
func confHttpArray(raw json.RawMessage) ([]json.RawMessage, bool) {
	var items []json.RawMessage
	// null reads as a slice too.
	ok := json.Unmarshal(raw, &items) == nil && items != nil
	return items, ok
}

// confHttpItems is the items of the list that body is, or that is its member named member: with *,
// its one array. The text says what is wrong, empty where nothing is.
func confHttpItems(body, member string) ([]json.RawMessage, string) {
	if !json.Valid([]byte(body)) {
		return nil, "the body is no JSON"
	}
	if items, ok := confHttpArray(json.RawMessage(body)); ok && member == "*" {
		return items, ""
	}
	var members map[string]json.RawMessage
	if json.Unmarshal([]byte(body), &members) != nil {
		return nil, "the body has no list: it is no JSON object"
	}
	if members == nil {
		return nil, "the body has no list: it is null, as a nil slice is in JSON"
	}
	var list []json.RawMessage
	nulls := []string{}
	for name, raw := range members {
		if member != "*" && member != name {
			continue
		}
		if items, ok := confHttpArray(raw); ok {
			if list != nil {
				return nil, "the body has several lists: name the one with a List(..) of the item in the response DTO"
			}
			list = items
		} else if string(raw) == "null" {
			nulls = append(nulls, "`"+name+"`")
		}
	}
	null := ""
	if len(nulls) > 0 {
		sort.Strings(nulls)
		null = fmt.Sprintf(": %s is null, as a nil slice is in JSON", strings.Join(nulls, ", "))
	}
	switch {
	case list != nil:
		return list, ""
	case member == "*":
		return nil, "the body has no list" + null
	}
	return nil, fmt.Sprintf("the body has no list `%s`%s", member, null)
}

// confHttpList compares the list that body holds with the items that the model says, the words of a
// line of said for each. how has whether they come in an order, whether the list has pages, and the
// member of the body that holds it: `ordered page items`, with * for its one array. With part the
// body may hold the first of them alone. It returns how many it holds, and what is wrong.
func confHttpList(rows StoreSnapshot, said [][]string, how, body string, part bool) (int, string) {
	words := append(strings.SplitN(how, " ", 3), "", "")
	items, why := confHttpItems(body, words[2])
	if why != "" {
		return 0, why
	}
	differs := func(words []string, item json.RawMessage) string {
		var members map[string]json.RawMessage
		if json.Unmarshal(item, &members) != nil || members == nil {
			return "it is no JSON object"
		}
		return confHttpSaid(rows, rows, words, members)
	}
	size := len(items)
	counts := fmt.Sprintf("its list has %d items, and the model has %d", size, len(said))
	if part {
		counts += " from there on"
	}
	short := ""
	if words[1] == "page" {
		short = ". The first page has to hold up to 10 rows: where it is smaller, let `httpSend` ask for more, or for the pages that `request.Page` names"
	}
	rest := append([]json.RawMessage{}, items...)
	for i, line := range said {
		if words[0] == "ordered" {
			if len(rest) == 0 {
				if part {
					break
				}
				return 0, fmt.Sprintf("%s: %s is missing%s", counts, confHttpName(line), short)
			}
			if why := differs(line, rest[0]); why != "" {
				if !part && size != len(said) {
					why += "; " + counts
				}
				return 0, fmt.Sprintf("item %d of its list is not %s: %s", i+1, confHttpName(line), why)
			}
			rest = rest[1:]
			continue
		}
		at := -1
		for j, item := range rest {
			if at < 0 && differs(line, item) == "" {
				at = j
			}
		}
		if at < 0 {
			return 0, fmt.Sprintf("no item of its list is %s; %s%s", confHttpName(line), counts, short)
		}
		rest = append(rest[:at], rest[at+1:]...)
	}
	if len(rest) > 0 {
		return 0, fmt.Sprintf("%s: %s is too many", counts, confHttpCut(string(rest[0])))
	}
	return size, ""
}

// confHttpBody compares what the body says of the rows, the words of a line of said for each, with
// the store.
func confHttpBody(before, after StoreSnapshot, said [][]string, body string) string {
	if len(said) == 0 {
		return ""
	}
	var members map[string]json.RawMessage
	if err := json.Unmarshal([]byte(body), &members); err != nil || members == nil {
		return "the body is no JSON object"
	}
	for _, words := range said {
		if why := confHttpSaid(before, after, words, members); why != "" {
			return why
		}
	}
	return ""
}

// confHttpSaid compares the members that one line ties to the columns of a row: `Order 101 total=2s
// note=3s?` is the entity, the key of the row or + for the one that is new, and per member the place
// of its column, whether it is a number (or a Bool) or a text, and whether it may be null.
func confHttpSaid(before, after StoreSnapshot, words []string, members map[string]json.RawMessage) string {
	var entity confHttpEntity
	for _, e := range confHttpEntities {
		if e.name == words[0] {
			entity = e
		}
	}
	if entity.rows == nil || len(words) < 2 {
		return "a line of the cases is cut"
	}
	old, stored := entity.rows(before), entity.rows(after)
	var row confHttpRow
	if words[1] == "+" {
		for _, a := range stored {
			held := false
			for _, b := range old {
				same := true
				for _, k := range entity.keys {
					same = same && a[k] == b[k]
				}
				held = held || same
			}
			if row == nil && !held {
				row = a
			}
		}
	} else {
		want := make([]string, len(entity.columns))
		for i, part := range strings.Split(words[1], ",") {
			if i < len(entity.keys) {
				want[entity.keys[i]] = part
			}
		}
		// The one a call deletes is among the rows before it.
		for _, each := range append(stored, old...) {
			if differs, err := confHttpCompare(entity, each, want, entity.keys); row == nil && differs == nil && err == nil {
				row = each
			}
		}
	}
	if row == nil {
		return fmt.Sprintf("the store has no %s %s to compare the body with", entity.name, words[1])
	}
	for _, field := range words[2:] {
		member, how, _ := strings.Cut(field, "=")
		how, nullable := strings.CutSuffix(how, "?")
		how, text := strings.CutSuffix(how, "s")
		at, err := strconv.Atoi(strings.TrimSuffix(how, "n"))
		if err != nil || at >= len(row) {
			return "a line of the cases is cut"
		}
		raw, has := members[member]
		is := confHttpCell{null: !has || string(raw) == "null"}
		switch {
		case is.null && nullable:
		case !has:
			return fmt.Sprintf("the body has no `%s`", member)
		case is.null:
			return fmt.Sprintf("the body has null as `%s`", member)
		case text:
			if json.Unmarshal(raw, &is.text) != nil {
				return fmt.Sprintf("`%s` of the body is no text", member)
			}
		case strings.ContainsAny(string(raw[:1]), "\"{["):
			return fmt.Sprintf("`%s` of the body is no number or Bool", member)
		default:
			is.text = string(raw)
			// 1.0 is a whole number in JSON too.
			if whole, zeros, ok := strings.Cut(is.text, "."); ok && strings.Trim(zeros, "0") == "" {
				is.text = whole
			}
		}
		differs, err := confHttpDiffers(entity.columns[at], row[at], is)
		if err != nil {
			return fmt.Sprintf("`%s` of the body is of another type: %s", member, err)
		}
		if differs != nil {
			return fmt.Sprintf("%s, and `%s` of the body is %s", differs.is, member, differs.other)
		}
	}
	return ""
}

"##;
