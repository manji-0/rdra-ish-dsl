use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use rdra_ish_core::build_model;
use rdra_ish_core::model::{Api, Dto, DtoMapping, NodeRef, Query, RelKind};
use rdra_ish_syntax::parse;

use super::super::{generate_all, Ceilings, CheckRun, CheckStatus, Generated, Lang, Options};
use super::*;

/// The cases of `model`, from traces whose BFS stops at `states`.
fn cases_of(model: &SemanticModel, states: usize) -> Option<Cases> {
    let generated = generated(model, states, false)?;
    let traces = generated.traces?.text;
    Some(cases(model, &generated.domain, &traces, &[], Lang::Rust))
}

fn generated(model: &SemanticModel, states: usize, http: bool) -> Option<Generated> {
    let options = Options {
        lang: Lang::Rust,
        package: "domain".to_string(),
        model_path: String::new(),
        model_hash: None,
        slice: None,
        version: "x.y.z".to_string(),
        check: CheckStatus::Passed {
            bounds: String::new(),
            run: CheckRun::DEFAULT,
            reached: Default::default(),
        },
        conformance: Some(states),
        seal: false,
        serde: false,
        asynchronous: false,
        skeletons: false,
        http,
        ceilings: Ceilings::default(),
    };
    generate_all(model, &options, &|_| None).ok()
}

fn cases_from(src: &str) -> Cases {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "{diags:?}");
    cases_of(&model, 256).expect("the model has traces")
}

/// The first case of `text` that answers with a line that starts with `answer` and has `with` in
/// it.
fn case_with<'t>(text: &'t str, with: &str, answer: &str) -> &'t str {
    let found = text.split("\nH ").skip(1).find(|case| {
        case.contains(with) && case.trim_end().lines().last().unwrap().starts_with(answer)
    });
    found.unwrap_or_else(|| panic!("no case has {with} and {answer}: {text}"))
}

/// The rows to store before a request that leave a value open: no store takes one.
fn open_seeds(text: &str) -> Vec<&str> {
    let open = |line: &&str| line.split(' ').any(|word| word == SOME || word == ANY);
    let seeds = text.lines().filter(|line| line.starts_with("R "));
    seeds.filter(open).collect()
}

/// Every `samples.txt` root and codegen fixture.
fn every_model() -> Vec<PathBuf> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let samples = std::fs::read_to_string(repo.join("samples.txt")).unwrap();
    let mut roots: Vec<PathBuf> = (samples.lines().map(str::trim))
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| repo.join(l))
        .collect();
    let mut dirs = vec![repo.join("crates/rdra-ish-cli/tests/fixtures/codegen")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                roots.push(path);
            }
        }
    }
    roots
}

/// Every call of the traces is one that [`Machine`] explains, over every `samples.txt` root and
/// codegen fixture: what the check expects of a service is what the model says.
#[test]
fn the_functions_explain_every_call_of_the_traces() {
    let roots = every_model();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let explain = || {
        let mut explained = 0;
        while let Some(root) = roots.get(next.fetch_add(1, Ordering::Relaxed)) {
            let Ok(project) = rdra_ish_core::load_project(std::slice::from_ref(root), None) else {
                continue;
            };
            if let Some(cases) = cases_of(&project.model, 64) {
                assert_eq!(cases.lost, Vec::<String>::new(), "{}", root.display());
                assert_eq!(open_seeds(&cases.text), [""; 0], "{}", root.display());
                explained += 1;
            }
        }
        explained
    };
    let explained: usize = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(explain)).collect();
        threads.into_iter().map(|t| t.join().unwrap()).sum()
    });
    assert!(explained > 60, "only {explained} models have traces");
}

const BOOKING: &str = r#"
variation Kind "Kind" {
  day "Day"
  night "Night"
}
actor Guest "Guest"
actor Clerk "Clerk"
entity Room "Room" {
  code: String(1..20) @pk
  open: Bool @default(true)
}
entity Booking "Booking" {
  id: Int @pk @generated(identity)
  day: Date
  size: Int @range(1..8)
  kind: Kind
  memo: String(1..40) @null
  ref: String(1..40) @null
  status: Enum(asked, kept, dropped) @default(asked) @end(kept, dropped)
  until: DateTime
}
relate(Booking, Room, N:1)
usecase AddRoom "Add a room"
usecase Book "Book"
usecase Keep "Keep"
usecase Drop "Drop"
performs(Clerk, AddRoom)
performs(Guest, Book)
performs(Guest, Keep)
performs(Guest, Drop)
creates(AddRoom, Room)
chooses(AddRoom, Room.code)
creates(Book, Booking)
chooses(Book, Booking.day)
chooses(Book, Booking.size)
chooses(Book, Booking.kind)
chooses(Book, Booking.memo)
chooses(Book, Booking.ref)
chooses(Book, Booking.until)
transitions(Keep, Booking.status, asked -> kept)
condition InTime "There is time left"
holds(InTime, Booking.until > now)
applies_to(InTime, Keep)
transitions(Drop, Booking.status, asked -> dropped)
condition Late "The time is over"
holds(Late, Booking.until <= now)
applies_to(Late, Drop)
dto RoomRequest "Room" { code: String(1..20) }
dto BookRequest "Book" {
  room: String(1..20)
  day: Date
  size: Int
  kind: Kind
  memo: String(1..40) @null
  coupon: String(1..40) @null
}
api AddRoomApi "Add a room" method POST path "/rooms"
api BookApi "Book" method POST path "/bookings"
api KeepApi "Keep" method POST path "/bookings/{id}/keep"
api DropApi "Drop" method POST path "/bookings/{id}/drop"
request(AddRoomApi, RoomRequest)
request(BookApi, BookRequest)
maps_field(RoomRequest.code, Room.code)
maps_field(BookRequest.room, Room.code)
maps_field(BookRequest.day, Booking.day)
maps_field(BookRequest.size, Booking.size)
maps_field(BookRequest.kind, Booking.kind)
maps_field(BookRequest.memo, Booking.memo)
maps_field(KeepApi.id, Booking.id)
invokes(AddRoom, AddRoomApi)
invokes(Book, BookApi)
invokes(Keep, KeepApi)
invokes(Drop, DropApi)
"#;

#[test]
fn a_call_becomes_a_request() {
    let cases = cases_from(BOOKING);
    let text = &cases.text;
    // The value of the service's own, `ref`, may be null; the time a booking ends is not.
    let booked = case_with(text, r#""kind": "day""#, "C");
    assert!(
        booked.contains(r#""kind": "day", "memo": null}"#),
        "{booked}"
    );
    assert!(!booked.contains("coupon"), "{booked}");
    let (_, new) = booked.rsplit_once("E Booking ").unwrap();
    assert!(new.starts_with("+ "), "{booked}");
    assert!(new.contains(" ? asked + "), "{booked}");
    // Times are told from the time of the request.
    assert!(booked.contains(r#""day": "{{d:"#), "{booked}");
    let kept = case_with(text, "KeepApi POST /bookings/", "C");
    assert!(kept.contains("/keep Guest\n"), "{kept}");
    assert!(kept.contains(" {{dt:1}} "), "{kept}");
    let late = case_with(text, "KeepApi", "X Rejected");
    assert!(
        late.contains("X Rejected 422 InTime There is time left"),
        "{late}"
    );
    case_with(text, "KeepApi", "X NotEnabled 409 NotEnabled");
    case_with(
        text,
        "KeepApi",
        "X NotFound 404 NotFound no Booking has this id",
    );
    // A size out of the range of its column is not read, whatever the rows are.
    case_with(text, r#""size": 9"#, "X request");
    let each: Vec<&str> = text.split("\nH ").skip(1).map(str::trim_end).collect();
    let apart: BTreeSet<&&str> = each.iter().collect();
    assert_eq!(apart.len(), each.len(), "a request is sent twice: {text}");
    assert_eq!(cases.called, 3);
    assert_eq!(
        cases.uncalled,
        [(
            "DropApi".to_string(),
            "add maps_field(DropApi.id, Booking.id)".to_string()
        )]
    );
    assert!(
        cases
            .coverage
            .iter()
            .any(|l| l.ends_with(": BookRequest.coupon")),
        "{:?}",
        cases.coverage
    );
}

/// A handler that acts on any row, or on all, is seen by the row beside the one it was to take.
#[test]
fn another_row_is_beside_the_one_a_call_names() {
    let cases = cases_from(BOOKING);
    let kept = case_with(&cases.text, "KeepApi", "C");
    let of = |mark: &str| {
        let rows = kept.lines().filter_map(|l| l.strip_prefix(mark));
        rows.map(str::to_string).collect::<Vec<_>>()
    };
    let (before, after) = (of("R Booking "), of("E Booking "));
    assert_eq!((before.len(), after.len()), (2, 2), "{kept}");
    let same = after.iter().filter(|row| before.contains(row)).count();
    assert_eq!(same, 1, "{kept}");
    assert!(
        !cases.coverage.iter().any(|l| l.starts_with("one row in")),
        "{:?}",
        cases.coverage
    );
}

#[test]
fn a_raise_ends_no_calls_of_other_use_cases() {
    let raised = format!(
        "{BOOKING}{}",
        r#"
event Booked "Booked"
usecase Mail "Mail"
raises(Book, Booked)
triggers(Booked, Mail)
entity Letter "Letter" { id: Int @pk @generated(identity) }
relate(Letter, Booking, N:1)
creates(Mail, Letter)
"#
    );
    case_with(&cases_from(&raised).text, "KeepApi", "C");
}

/// What a request does not decide has two right answers, or is no case.
#[test]
fn a_call_that_hangs_on_what_no_request_says_is_not_held_to_one_answer() {
    // The fee is the service's own, and the room has what it is compared with.
    let capped = BOOKING
        .replace(
            "  size: Int @range(1..8)\n",
            "  size: Int @range(1..8)\n  fee: Int @range(0..5)\n",
        )
        .replace(
            "  open: Bool",
            "  cap: Int @range(0..5) @default(3)\n  open: Bool",
        )
        + r#"
chooses(Book, Booking.fee)
condition InCap "The fee is within the cap"
holds(InCap, Booking.fee <= Room.cap)
applies_to(InCap, Book)
"#;
    let cases = cases_from(&capped);
    assert!(
        !cases.text.contains("X Rejected 422 InCap"),
        "{}",
        cases.text
    );
    let booked = case_with(&cases.text, "BookApi", "C");
    assert!(
        booked.contains("\nM 422 InCap The fee is within the cap\n"),
        "{booked}"
    );

    // The key of a deleted row is taken in the model, and no row says so.
    let deleted =
        format!("{BOOKING}usecase Close \"Close\"\nperforms(Clerk, Close)\ndeletes(Close, Room)\n");
    let cases = cases_from(&deleted);
    assert!(!cases.text.contains("X -"), "{}", cases.text);
    let covers = cases.coverage.join("\n");
    assert!(
        covers.contains("such as the id of a deleted one"),
        "{covers}"
    );
}

#[test]
fn an_update_renews_the_columns_the_database_writes() {
    let touched = BOOKING.replace(
        "  until: DateTime\n",
        "  until: DateTime\n  touched: DateTime @default(now()) @on_update(now())\n",
    );
    let cases = cases_from(&touched);
    let kept = case_with(&cases.text, "KeepApi", "C");
    let renewed = (kept.lines()).filter(|l| l.starts_with("E Booking ") && l.contains(" ?"));
    assert_eq!(renewed.count(), 1, "{kept}");
}

/// A call after one that writes `now` starts from the time the traces give that one, and may be
/// decided by it.
#[test]
fn a_call_starts_from_the_time_an_earlier_one_wrote() {
    let timed = BOOKING.replace(
        "  until: DateTime\n",
        "  until: DateTime\n  kept_at: DateTime @null\n  asked_at: DateTime\n",
    ) + r#"
sets(Book, Booking.asked_at == now)
sets(Keep, Booking.kept_at == now)
usecase Leave "Leave"
performs(Guest, Leave)
entity Exit "Exit" { id: Int @pk @generated(identity) }
relate(Exit, Booking, N:1)
creates(Leave, Exit)
condition Stayed "The stay has begun"
holds(Stayed, Booking.kept_at < now)
applies_to(Stayed, Leave)
api LeaveApi "Leave" method POST path "/bookings/{id}/leave"
maps_field(LeaveApi.id, Booking.id)
invokes(Leave, LeaveApi)
"#;
    let cases = cases_from(&timed);
    assert_eq!(open_seeds(&cases.text), [""; 0]);
    let left = case_with(&cases.text, "LeaveApi", "C");
    assert!(left.contains(" kept {{"), "{left}");
    case_with(&cases.text, "LeaveApi", "X Rejected 422 Stayed");
    // What the service writes itself stays open.
    let kept = case_with(&cases.text, "KeepApi", "C");
    assert!(
        kept.lines()
            .any(|l| l.starts_with("E Booking ") && l.split(' ').any(|w| w == SOME)),
        "{kept}"
    );
}

/// Where a rule of the database lets one of two rows alone, the calls give each its own value.
#[test]
fn no_two_rows_share_a_unique_value() {
    let file = "../../samples/patterns/document_versions.rdra";
    let cases = cases_from(&format!(
        "{}{}",
        std::fs::read_to_string(file).unwrap(),
        r#"
dto DraftRequest "Draft" { no: Int body: String }
api DraftApi "Draft" method POST path "/documents/{id}/revisions"
request(DraftApi, DraftRequest)
maps_field(DraftApi.id, Document.id)
maps_field(DraftRequest.no, Revision.no)
maps_field(DraftRequest.body, Revision.body)
invokes(NewDraft, DraftApi)
"#
    ));
    let mut two = 0;
    for case in cases.text.split("\nH ").skip(1) {
        let numbers: Vec<&str> = (case.lines().filter_map(|l| l.strip_prefix("E Revision ")))
            .map(|row| row.split(' ').nth(1).unwrap())
            .collect();
        let apart: BTreeSet<&&str> = numbers.iter().collect();
        assert_eq!(apart.len(), numbers.len(), "{case}");
        two += usize::from(numbers.len() > 1);
    }
    assert!(two > 0, "{}", cases.text);
}

#[test]
fn a_row_is_told_from_the_day_of_its_call() {
    assert_eq!(day("2026-01-01T00:00:00Z"), Some(0));
    assert_eq!(day("2025-12-31"), Some(-1));
    assert_eq!(day("2028-03-01"), Some(365 + 365 + 31 + 29));
    assert_eq!(day("s"), None);
    assert_eq!(encoded("a/b c%é"), "a%2Fb%20c%25%C3%A9");
}

#[test]
fn a_response_is_compared_with_the_row_it_is_about() {
    let answered = BOOKING.replace(
        "invokes(AddRoom, AddRoomApi)",
        r#"dto BookResponse "Booked" { id: Int kind: Kind memo: String(1..40) @null hint: String }
dto KeepResponse "Kept" { id: Int size: Int room: String }
response(BookApi, BookResponse)
response(KeepApi, KeepResponse)
maps_field(BookResponse.id, Booking.id)
maps_field(BookResponse.kind, Booking.kind)
maps_field(BookResponse.memo, Booking.memo)
maps_field(KeepResponse.id, Booking.id)
maps_field(KeepResponse.size, Booking.size)
maps_field(KeepResponse.room, Room.code)
invokes(AddRoom, AddRoomApi)"#,
    );
    let answered = answered.replace(
        "path \"/bookings/{id}/keep\"",
        "path \"/bookings/{id}/keep\" auth bearer",
    );
    let cases = cases_from(&answered);
    let booked = case_with(&cases.text, "BookApi", "C");
    assert!(
        booked.contains("\nA Booking + id=0n kind=3s memo=4s?\nC"),
        "{booked}"
    );
    let kept = case_with(&cases.text, "KeepApi POST", "C");
    let id = kept.split(['/', ' ']).nth(4).unwrap();
    assert!(
        kept.contains(&format!("\nA Booking {id} id=0n size=2n\nC")),
        "{kept}"
    );
    // The room is not a row of the call, and nothing says what the hint is.
    let covers = cases.coverage.join("\n");
    assert!(
        covers.contains(": BookResponse.hint, KeepResponse.room"),
        "{covers}"
    );
    let nobody = case_with(&cases.text, "KeepApi", "X caller");
    assert!(nobody.contains("/keep ~\n"), "{nobody}");
    assert_eq!(cases.callerless, 1);
    assert!(
        covers.contains("no actor for it, or each call needs the clock: AddRoomApi, BookApi"),
        "{covers}"
    );
}

/// A key over several columns names its row by them in the order of the key, whatever the order
/// of the columns is.
#[test]
fn a_row_with_a_key_over_two_columns_is_found_by_it() {
    let seats = format!(
        "{BOOKING}{}",
        r#"
entity Seat "Seat" { no: Int @pk(code, no) code: Int taken: Bool @default(false) }
usecase AddSeat "Add a seat"
usecase Take "Take"
performs(Clerk, AddSeat)
performs(Guest, Take)
creates(AddSeat, Seat)
chooses(AddSeat, Seat.no)
chooses(AddSeat, Seat.code)
updates(Take, Seat)
sets(Take, Seat.taken == true)
dto SeatResponse "Seat" { code: Int no: Int taken: Bool }
api TakeApi "Take" method POST path "/seats/{code}/{no}/take"
maps_field(TakeApi.code, Seat.code)
maps_field(TakeApi.no, Seat.no)
maps_field(SeatResponse.code, Seat.code)
maps_field(SeatResponse.no, Seat.no)
maps_field(SeatResponse.taken, Seat.taken)
response(TakeApi, SeatResponse)
invokes(Take, TakeApi)
"#
    );
    let taken = cases_from(&seats).text;
    let taken = case_with(&taken, "TakeApi", "C");
    // The seat the call names, and the one beside it, whose code differs.
    assert!(taken.contains("/seats/201/201/take"), "{taken}");
    assert!(taken.contains("\nR Seat 201 206 false\n"), "{taken}");
    assert!(
        taken.contains("\nA Seat 201,201 code=1n no=0n taken=2n\n"),
        "{taken}"
    );
    let (ast, _) = parse(&seats);
    let harness = generated(&build_model(&ast).0, 64, true).unwrap();
    let line = (harness.code.lines()).find(|l| l.contains("(&before.seat, &after.seat"));
    assert!(
        line.is_some_and(|l| l.contains(", 3, &[1, 0], ")),
        "{line:?}"
    );
}

/// Two fields of a type hold values of their own in one call at least, and so do the two rows of
/// one entity that a call names.
#[test]
fn a_call_has_values_unlike_each_other() {
    let cases = cases_from(BOOKING);
    let covers = cases.coverage.join("\n");
    assert!(!covers.contains("so a handler that"), "{covers}");
    let moves = format!(
        "{BOOKING}{}",
        r#"
variation Size "Size" { small "S" big "B" }
entity Move "Move" { id: Int @pk @generated(identity) low: Int @range(1..1) high: Int @range(1..1) first: Money(8, 2) last: Money(8, 2) wide: Size tall: Size }
relate(Move, Room, N:1).role(from)
relate(Move, Room, N:1).role(to)
usecase MoveOver "Move over"
performs(Guest, MoveOver)
creates(MoveOver, Move)
chooses(MoveOver, Move.low)
chooses(MoveOver, Move.high)
dto MoveRequest "Move" { from: String to: String low: Int high: Int first: Money(8, 2) last: Money(8, 2) @check(last >= first) wide: Size tall: Size }
api MoveApi "Move" method POST path "/moves"
request(MoveApi, MoveRequest)
maps_field(MoveRequest.from, Move.from_code)
maps_field(MoveRequest.to, Move.to_code)
maps_field(MoveRequest.low, Move.low)
maps_field(MoveRequest.high, Move.high)
maps_field(MoveRequest.first, Move.first)
maps_field(MoveRequest.last, Move.last)
maps_field(MoveRequest.wide, Move.wide)
maps_field(MoveRequest.tall, Move.tall)
invokes(MoveOver, MoveApi)
"#
    );
    let cases = cases_from(&moves);
    let sent: Vec<serde_json::Value> = (cases.text.split("\nH MoveApi").skip(1))
        .filter(|case| case.contains("\nC"))
        .map(|case| case.lines().find_map(|l| l.strip_prefix("B ")).unwrap())
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    for (a, b) in [("from", "to"), ("first", "last"), ("wide", "tall")] {
        assert!(sent.iter().any(|s| s[a] != s[b]), "{a}: {}", cases.text);
    }
    // These two have one value each. The rest take several, the lower end of a pair too.
    let covers = cases.coverage.join("\n");
    assert!(
        covers.contains("ignores it passes: MoveRequest.low, MoveRequest.high\n"),
        "{covers}"
    );
    assert!(!covers.contains("swaps them"), "{covers}");
}

const ORDERS: &str = r#"
actor Buyer "Buyer"
actor Clerk "Clerk"
business Shop "Shop"
buc Sell "Sell"
belongs(Sell, Shop)
entity Customer "Customer" { id: Int @pk @generated(identity) credit: Int @default(0) }
entity Order "Order" {
  id: Int @pk @generated(identity)
  total: Int @default(0)
  version: Int @version
}
entity Line "Line" { no: Int @pk(order_id, no) amount: Int note: String(1..9) @null }
relate(Order, Customer, N:1)
relate(Line, Order, N:1)
usecase Join "Join"
usecase Place "Place"
performs(Clerk, Join)
performs(Buyer, Place)
contains(Sell, Join)
contains(Sell, Place)
creates(Join, Customer)
chooses(Join, Customer.credit)
creates(Place, Order)
creates(Place, Line).many()
chooses(Place, Line.no)
chooses(Place, Line.amount)
sets(Place, Order.total == Order.total + Line.amount)
condition WithinCredit "The total is within the credit"
holds(WithinCredit, Order.total <= Customer.credit)
applies_to(WithinCredit, Place)
dto LineIn "Line" { no: Int amount: Int note: String(1..9) @null }
dto OrderIn "Order" { lines: List(LineIn, 1..3) }
dto OrderOut "Order" { id: Int total: Int amount: Int }
maps_field(LineIn.no, Line.no)
maps_field(LineIn.amount, Line.amount)
maps_field(LineIn.note, Line.note)
maps_field(OrderOut.id, Order.id)
maps_field(OrderOut.total, Order.total)
maps_field(OrderOut.amount, Line.amount)
api PlaceApi "Place" method POST path "/orders" auth bearer
request(PlaceApi, OrderIn)
response(PlaceApi, OrderOut)
invokes(Place, PlaceApi)
"#;

/// A list of the request becomes the call and a step for each further item, with the answer after
/// the last one: the rows of all of them, or the refusal of one.
#[test]
fn a_request_holds_several_rows() {
    let cases = cases_from(ORDERS);
    let bodies = |answer: &str| -> Vec<(String, Vec<serde_json::Value>)> {
        (cases.text.split("\nH ").skip(1))
            .filter(|case| case.trim_end().lines().last().unwrap().starts_with(answer))
            .map(|case| {
                let body = case.lines().find_map(|l| l.strip_prefix("B ")).unwrap();
                let body: serde_json::Value = serde_json::from_str(body).unwrap();
                (case.to_string(), body["lines"].as_array().unwrap().clone())
            })
            .collect()
    };
    let runs = bodies("C");
    assert!(runs.iter().any(|(_, l)| l.len() == 3), "{}", cases.text);
    for (case, lines) in &runs {
        let rows = case.lines().filter(|l| l.starts_with("E Line "));
        assert_eq!(rows.count(), lines.len(), "{case}");
        let total: i64 = lines.iter().map(|l| l["amount"].as_i64().unwrap()).sum();
        let order = case.lines().find(|l| l.starts_with("E Order + ")).unwrap();
        assert!(order.starts_with(&format!("E Order + {total} ")), "{case}");
    }
    let over = bodies("X Rejected 422 WithinCredit");
    assert!(over.iter().any(|(_, l)| l.len() > 1), "{}", cases.text);
    let covers = cases.coverage.join("\n");
    assert!(!covers.contains("so a handler that"), "{covers}");
    // A line of the response holds one of several values.
    assert!(covers.contains("OrderOut.amount"), "{covers}");
    assert!(!covers.contains("OrderOut.total"), "{covers}");

    // An item that repeats a key and passes the credit is refused for the one that its place in the
    // order reaches first, and a service may sort the items: none is sent.
    for (case, lines) in bodies("X ") {
        let credit = case.lines().find(|l| l.starts_with("R Customer 1 "));
        let credit: i64 = credit.unwrap().split(' ').nth(3).unwrap().parse().unwrap();
        let mut answers = BTreeSet::new();
        for turn in 0..lines.len() {
            for back in [false, true] {
                let mut order = lines.clone();
                order.rotate_left(turn);
                if back {
                    order.reverse();
                }
                let (mut total, mut held) = (0, BTreeSet::new());
                answers.insert(order.iter().find_map(|l| {
                    total += l["amount"].as_i64().unwrap();
                    let is_over = (total > credit).then_some("422");
                    is_over.or((!held.insert(l["no"].as_i64())).then_some("409"))
                }));
            }
        }
        assert_eq!(answers.len(), 1, "{case}");
    }

    // A longer list is as long as it has to be, with the refused item too.
    let long = cases_from(&ORDERS.replace("List(LineIn, 1..3)", "List(LineIn, 5..9)"));
    let five = |answer: &str| {
        let mut cases = long.text.split("\nH ").skip(1);
        cases.any(|c| c.contains("\nN 5\n") && c.contains(&format!("\n{answer}")))
    };
    assert!(five("C") && five("X NotEnabled"), "{}", long.text);

    let longer = cases_from(&ORDERS.replace("List(LineIn, 1..3)", "List(LineIn, 21..99)"));
    let covers = longer.coverage.join("\n");
    assert!(
        covers.contains("no call of PlaceApi: its list lines takes no fewer than 21 items, and the check sends 20 at most"),
        "{covers}"
    );

    let one = cases_from(&ORDERS.replace("List(LineIn, 1..3)", "List(LineIn, 1..1)"));
    let covers = one.coverage.join("\n");
    assert!(
        covers.contains("so a handler that takes the first alone passes: PlaceApi"),
        "{covers}"
    );
    // The fields of one row beside each other, and no list.
    let none = ORDERS
        .replace("request(PlaceApi, OrderIn)", "request(PlaceApi, LineIn)")
        .replace("dto OrderIn \"Order\" { lines: List(LineIn, 1..3) }", "");
    let covers = cases_from(&none).coverage.join("\n");
    assert!(
        covers.contains("since the request has no list for them: PlaceApi"),
        "{covers}"
    );
}

/// Where the traces take small numbers alone, the stock they leave is no more than one line needs.
/// The calls before it are then made with a larger one, so that the lines have numbers of their own.
#[test]
fn a_store_has_room_for_unlike_numbers() {
    let fixture = "../rdra-ish-cli/tests/fixtures/codegen/http/basket.rdra";
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture)).unwrap();
    let (model, diags) = build_model(&parse(&src).0);
    assert!(diags.is_empty(), "{diags:?}");
    let states = 64;
    let traces = generated(&model, states, false).unwrap().traces.unwrap();
    assert!(
        traces.text.contains("\n# traces: Int 0..1,"),
        "{}",
        traces.text
    );
    let cases = cases_of(&model, states).unwrap();
    let covers = cases.coverage.join("\n");
    assert!(!covers.contains("LineRequest.qty"), "{covers}");
    assert!(!covers.contains("so a handler that"), "{covers}");
    let orders: Vec<Vec<i64>> = (cases.text.split("\nH PlaceOrderApi").skip(1))
        .filter(|case| case.contains("\nC"))
        .map(|case| case.lines().find_map(|l| l.strip_prefix("B ")).unwrap())
        .map(|body| serde_json::from_str::<serde_json::Value>(body).unwrap())
        .map(|body| {
            let lines = body["lines"].as_array().unwrap().iter();
            lines.map(|l| l["qty"].as_i64().unwrap()).collect()
        })
        .collect();
    let unlike = |q: &Vec<i64>| q.len() > 1 && q[0] > 1 && q[1..].iter().all(|n| *n != q[0]);
    assert!(orders.iter().any(unlike), "{orders:?}");
}

const LISTS: &str = r#"
actor Member "Member"
entity Account "Account" {
  id: String @pk
  email: String(254) @unique @format(email)
}
entity Shop "Shop" {
  id: Int @pk
  owner_id: String
  state: Enum(open, shut) @default(open)
}
entity Order "Order" {
  id: Int @pk
  account_id: String
  shop_id: Int
  status: Enum(pending, paid, dropped) @default(pending)
  total: Int @range(0..1000)
  placed: DateTime
  paid_at: DateTime @null
}
relate(Shop, Account, N:1).key(owner_id)
relate(Order, Account, N:1).key(account_id)
relate(Order, Shop, N:1).key(shop_id)
invariant(Order).when(status == paid).then(paid_at == present)
invariant(Order).when(status in (pending, dropped)).then(paid_at == null)
usecase Register "Register"
usecase Open "Open"
usecase Place "Place"
usecase View "View"
performs(Member, Register)
performs(Member, Open)
performs(Member, Place)
performs(Member, View)
creates(Register, Account)
creates(Open, Shop)
creates(Place, Order)
dto OrderView "Order" { id: Int  status: Enum(pending, paid, dropped)  total: Int  paid_at: DateTime @null  shop: String }
maps_field(OrderView.id, Order.id)
maps_field(OrderView.status, Order.status)
maps_field(OrderView.total, Order.total)
maps_field(OrderView.paid_at, Order.paid_at)
api PlaceApi "Place" method POST path "/orders"
invokes(Place, PlaceApi)
api ViewApi "View" method GET path "/shops/{shop_id}/orders" auth bearer
maps_field(ViewApi.shop_id, Shop.id)
response(ViewApi, OrderView)
invokes(View, ViewApi)
"#;

/// The rows of a case, its items, and how it ends.
fn listed(text: &str) -> Vec<(Vec<&str>, Vec<&str>, &str)> {
    let cases = text
        .split("\nH ")
        .skip(1)
        .filter(|c| c.starts_with("ViewApi "));
    cases
        .map(|case| {
            let with = |mark: &str| case.lines().filter_map(|l| l.strip_prefix(mark)).collect();
            (
                with("R "),
                with("A "),
                case.trim_end().lines().last().unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_declared_read_is_asked_of_the_handler() {
    let read = "reads(View, Order).by(account_id, shop_id).where(status != dropped).order(placed.desc).page(cursor)\n";
    let cases = cases_from(&format!("{LISTS}{read}"));
    assert_eq!(cases.lost, Vec::<String>::new());
    let text = &cases.text;
    let lists = listed(text);
    // On no rows, by the values that find most, without a caller, and by another of each value.
    let ends: Vec<&str> = lists.iter().map(|(_, _, end)| *end).collect();
    let list = "G ordered page *";
    assert_eq!(ends, [list, list, "X caller", list, list], "{text}");
    assert_eq!((cases.lists, cases.callerless), (4, 1));
    assert!(lists[0].1.is_empty(), "{text}");
    let (rows, items, _) = &lists[1];
    assert!((5..=10).contains(&items.len()), "{text}");
    for item in items {
        assert!(
            item.ends_with(" id=0n status=3s total=4n paid_at=6s?"),
            "{item}"
        );
    }
    let orders: Vec<Vec<&str>> = (rows.iter())
        .filter_map(|r| r.strip_prefix("Order ").map(|r| r.split(' ').collect()))
        .collect();
    let ids = |entity: &str| -> Vec<&str> {
        (rows.iter().filter_map(|r| r.strip_prefix(entity)))
            .map(|r| r.split(' ').next().unwrap())
            .collect()
    };
    let [accounts, shops] = ["Account ", "Shop "].map(ids);
    for order in &orders {
        // No handler refuses a row for a rule, or for a parent that is not there.
        assert_eq!(order[3] == "paid", order[6] != "~", "{order:?}");
        assert!(
            accounts.contains(&order[1]) && shops.contains(&order[2]),
            "{order:?}"
        );
    }
    assert!(orders.iter().any(|o| o[3] == "dropped"), "{orders:?}");
    // A rule changes the time paid, and leaves the states apart.
    for status in ["pending", "paid"] {
        assert!(orders.iter().any(|o| o[3] == status), "{orders:?}");
    }
    // By the time from the last on, and those of one time by the key from the last on.
    let sorts: Vec<(&str, i64)> = (items.iter())
        .map(|item| {
            let id = item.split(' ').nth(1).unwrap();
            let row = orders.iter().find(|o| o[0] == id).unwrap();
            (row[5], id.parse().unwrap())
        })
        .collect();
    assert!(sorts.windows(2).all(|w| w[0] > w[1]), "{sorts:?}");
    assert!(sorts.windows(2).any(|w| w[0].0 == w[1].0), "{sorts:?}");
    // The shop is in the path, and the account goes to the service beside it.
    let case = text.split("\nH ViewApi").nth(2).unwrap();
    let head: Vec<&str> = case.lines().take(2).collect();
    assert!(
        head[0].starts_with(" GET /shops/") && head[0].ends_with("/orders Member"),
        "{head:?}"
    );
    assert!(head[1].starts_with("L account_id "), "{head:?}");
    assert!(!case.contains("L shop_id"), "{case}");
    let covers = cases.coverage.join("\n");
    assert!(covers.contains("OrderView.shop"), "{covers}");
    assert!(!covers.contains("not told by the rows"), "{covers}");
}

#[test]
fn what_no_row_of_a_list_tells_is_named() {
    // The enum sorts in another order in other databases, and no two items hang on the last key.
    let cases = cases_from(&format!(
        "{LISTS}reads(View, Order).by(shop_id).order(status, total)\n"
    ));
    let covers = cases.coverage.join("\n");
    assert!(covers.contains("ViewApi (the sort by status"), "{covers}");
    assert_eq!(listed(&cases.text)[1].2, "G ordered all *");
    let cases = cases_from(&format!(
        "{LISTS}reads(View, Order).by(shop_id).where(total > 5)\n"
    ));
    assert_eq!(listed(&cases.text)[1].2, "G any all *");
}

#[test]
fn a_list_that_cannot_be_asked_for_says_why() {
    let why = |from: &str, to: &str, read: &str| {
        assert!(from.is_empty() || LISTS.contains(from), "{from}");
        let cases = cases_from(&format!(
            "{}{read}\n",
            if from.is_empty() {
                LISTS.to_string()
            } else {
                LISTS.replace(from, to)
            }
        ));
        let of = cases.uncalled.iter().find(|(api, _)| api == "ViewApi");
        of.unwrap_or_else(|| panic!("{read} is asked: {}", cases.text))
            .1
            .clone()
    };
    let by = "reads(View, Order).by(shop_id)";
    let unmapped = why("maps_field(ViewApi.shop_id, Shop.id)\n", "", by);
    assert_eq!(unmapped, "add maps_field(ViewApi.shop_id, Order.shop_id)");
    assert!(why("", "", "reads(View, Order)").contains("no reads line says which rows"));
    assert!(why("", "", "reads(View, Order).by(id)").contains("one Order by its key"));
    assert!(why("", "", &format!("{by}.count()")).contains(".count()"));
    assert!(why("", "", &format!("{by}.range(placed)")).contains(".range"));
    assert!(why("", "", "reads(View, Order).by(account_id)").contains("no .by of the column"));
    assert_eq!(
        why("response(ViewApi, OrderView)\n", "", by),
        "the model has no response for it"
    );
    let none = why(
        "",
        "",
        &format!("{by}.where(status == pending, paid_at == present)"),
    );
    assert!(none.contains("no row of Order was found"), "{none}");
}

/// No actor of the model performs the use case: the service still has to know whose list it is.
#[test]
fn a_list_no_actor_asks_for_has_its_values() {
    let model = LISTS.replace("performs(Member, View)\n", "");
    let cases = cases_from(&format!(
        "{model}reads(View, Order).by(account_id, shop_id)\n"
    ));
    let case = (cases.text.split("\nH ViewApi").nth(2)).expect("the list is asked for");
    assert!(case.lines().next().unwrap().ends_with(" ~"), "{case}");
    assert!(case.contains("\nL account_id "), "{case}");
    assert_eq!(cases.callerless, 0);
}

#[test]
fn a_list_of_the_response_names_its_member() {
    let list = LISTS.replace(
        "response(ViewApi, OrderView)",
        "dto OrderPage \"Page\" { orders: List(OrderView)  notes: List(Note) }\ndto Note \"Note\" { text: String }\nresponse(ViewApi, OrderPage)",
    );
    let cases = cases_from(&format!("{list}reads(ViewApi, Order).by(shop_id)\n"));
    assert_eq!(
        listed(&cases.text)[1].2,
        "G any all orders",
        "{:?}",
        cases.uncalled
    );
}

/// Gives an API to each declared read of rows, whose response has every column of the entity.
fn list_every_read(model: &mut SemanticModel) -> usize {
    let reads: Vec<Query> = (model.queries.iter())
        .filter(|q| q.range.is_none() && q.aggregate.is_none())
        .filter(|q| !(q.filter.is_empty() && q.fixed.is_empty() && q.order.is_empty()))
        .cloned()
        .collect();
    for (n, read) in reads.iter().enumerate() {
        let api = model.apis.insert(Api {
            id: format!("ZzList{n}"),
            label: String::new(),
            description: None,
            method: Some("GET".to_string()),
            path: Some(format!("/zz/{n}")),
            idempotency: None,
            mode: None,
            auth_scheme: None,
        });
        let fields = model.entities[read.entity].columns.clone();
        let names: Vec<String> = fields.iter().map(|c| c.name.clone()).collect();
        let dto = model.dtos.insert(Dto {
            id: format!("ZzItem{n}"),
            label: String::new(),
            description: None,
            fields,
            lists: Vec::new(),
        });
        model
            .dto_mappings
            .extend(names.into_iter().map(|name| DtoMapping {
                dto,
                field: name.clone(),
                entity: read.entity,
                column: name,
                site: None,
            }));
        let mut relation = model.relations[0].clone();
        relation.kind = RelKind::Response;
        relation.from = NodeRef::Api(api);
        relation.to = NodeRef::Dto(dto);
        model.relations.push(relation);
        model.queries.push(Query {
            source: NodeRef::Api(api),
            ..read.clone()
        });
    }
    reads.len()
}

/// The rows of a list can be made for the reads that models declare, or it says why not.
#[test]
fn every_declared_read_is_asked_or_says_why() {
    let (mut all, mut left) = (0, Vec::new());
    for root in every_model() {
        let Ok(project) = rdra_ish_core::load_project(std::slice::from_ref(&root), None) else {
            continue;
        };
        let mut model = project.model;
        let reads = list_every_read(&mut model);
        if reads == 0 {
            continue;
        }
        let Some(cases) = cases_of(&model, 8) else {
            continue;
        };
        all += reads;
        let of = cases
            .uncalled
            .iter()
            .filter(|(api, _)| api.starts_with("ZzList"));
        left.extend(of.map(|(api, why)| format!("{} {api}: {why}", root.display())));
    }
    assert!(all > 40 && left.len() * 6 < all, "{all}: {left:#?}");
}
