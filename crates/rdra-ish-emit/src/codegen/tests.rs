use super::*;
use rdra_ish_core::analysis::build_model;
use rdra_ish_core::lifecycle::Bounds;
use rdra_ish_syntax::parse;

fn model_from(src: &str) -> SemanticModel {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (model, diags) = build_model(&ast);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    model
}

const SRC: &str = r#"
variation PaymentMethod "Payment Method" {
  credit_card "Credit card"
  bank_transfer
}
entity Customer "Customer" {
  id: Int @pk
  email: String @unique
}
entity Order "Order" {
  id: Int @pk
  total: Money @check(total >= 0)
  status: Enum(pending "Pending", paid, cancelled) @default(pending)
  paid_at: DateTime @null
  method: PaymentMethod
  delivered_at: DateTime @null
  type: String @null
}
entity OrderLine "Order Line" {
  id: Int @pk
  qty: Int
}
usecase Place "Place"
usecase Pay "Pay"
usecase CancelOrder "Cancel"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
sets(Pay, Order.paid_at == present)
transitions(CancelOrder, Order.status, pending -> cancelled)
invariant(Order).when(status == paid).then(paid_at == present)
forbidden(Order, status == pending, paid_at == present)
relate(Order, Customer, N:1)
relate(OrderLine, Order, 1..*:1)
dto CreateOrderRequest "Create order request" {
  customer_id: Int
  note: String @null
}
"#;

fn generated(lang: Lang) -> String {
    generated_from(SRC, "order.rdra", lang)
}

fn generated_from(src: &str, path: &str, lang: Lang) -> String {
    let model = model_from(src);
    let mut options = options(path, lang);
    if let CheckStatus::Passed { run, reached, .. } = &mut options.check {
        *reached = Reached::of(&run.derive(&model));
    }
    generate(&model, &options, &|_| None).expect("generates")
}

fn options(path: &str, lang: Lang) -> Options {
    Options {
        lang,
        package: "domain".to_string(),
        model_path: path.to_string(),
        model_hash: None,
        slice: None,
        version: "x.y.z".to_string(),
        check: CheckStatus::Passed {
            bounds: "1 instance per entity, Int 0..5".to_string(),
            run: CheckRun::DEFAULT,
            reached: Default::default(),
        },
        conformance: None,
        seal: false,
        serde: false,
        asynchronous: false,
        skeletons: false,
        http: false,
        ceilings: Ceilings::default(),
    }
}

/// A use case named as a private function of the module gets another name, so the list has them all
/// but those named after an action or an entity: `load_<action>_in`, `load_<entity>_or`.
#[test]
fn the_private_functions_of_the_rust_module_are_listed() {
    let options = Options {
        skeletons: true,
        http: false,
        ..options("sample.rdra", Lang::Rust)
    };
    let out = generate(&model_from(SRC), &options, &|_| None).unwrap();
    let mut private = (out.lines())
        .filter_map(|l| l.strip_prefix("fn "))
        .filter_map(|l| l.split(['(', '<']).next())
        .filter(|name| !name.ends_with("_or"))
        .filter(|name| !name.ends_with("_in") || *name == "rdra_check_stores_in")
        .peekable();
    assert!(private.peek().is_some());
    for name in private {
        assert!(rust::HELPERS.contains(&name), "{name}");
    }
}

#[test]
fn typescript_snapshot() {
    insta::assert_snapshot!(generated(Lang::TypeScript));
}

#[test]
fn rust_snapshot() {
    insta::assert_snapshot!(generated(Lang::Rust));
}

#[test]
fn go_snapshot() {
    insta::assert_snapshot!(generated(Lang::Go));
}

/// Names that are keywords of a target: the CLI's `codegen_builds.rs` compiles this output.
const KEYWORDS_SRC: &str =
    include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/keywords.rdra");

#[test]
fn keywords_typescript_snapshot() {
    insta::assert_snapshot!(generated_from(
        KEYWORDS_SRC,
        "keywords.rdra",
        Lang::TypeScript
    ));
}

#[test]
fn keywords_rust_snapshot() {
    insta::assert_snapshot!(generated_from(KEYWORDS_SRC, "keywords.rdra", Lang::Rust));
}

#[test]
fn keywords_go_snapshot() {
    insta::assert_snapshot!(generated_from(KEYWORDS_SRC, "keywords.rdra", Lang::Go));
}

/// A model whose every action is an entry point (G15): no function, a use-case error per
/// entry. The CLI's `codegen_builds.rs` compiles this output.
const ENTRY_ONLY_SRC: &str =
    include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/entry_only.rdra");

#[test]
fn entry_only_typescript_snapshot() {
    insta::assert_snapshot!(generated_from(
        ENTRY_ONLY_SRC,
        "entry_only.rdra",
        Lang::TypeScript
    ));
}

#[test]
fn entry_only_rust_snapshot() {
    insta::assert_snapshot!(generated_from(
        ENTRY_ONLY_SRC,
        "entry_only.rdra",
        Lang::Rust
    ));
}

#[test]
fn entry_only_go_snapshot() {
    insta::assert_snapshot!(generated_from(ENTRY_ONLY_SRC, "entry_only.rdra", Lang::Go));
}

/// An addition is refused past its column's ceiling, a named constant at the top of the Int
/// range the model was checked at, and a subtraction below 0, in every language.
#[test]
fn an_addition_checks_a_named_ceiling_and_a_subtraction_the_floor() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/offsets.rdra");
    for (lang, constant, enter, earn, leave) in [
        (
            Lang::TypeScript,
            "export const CEILING_VISIT_COUNT = 5;",
            "visit.count < CEILING_VISIT_COUNT",
            "visit.points <= CEILING_VISIT_POINTS - 2",
            "visit.count >= 1",
        ),
        (
            Lang::Rust,
            "pub const CEILING_VISIT_COUNT: i64 = 5;",
            "visit.count < CEILING_VISIT_COUNT",
            "visit.points <= CEILING_VISIT_POINTS - 2",
            "visit.count >= 1",
        ),
        (
            Lang::Go,
            "const CeilingVisitCount = 5",
            "visit.Count() < CeilingVisitCount",
            "visit.Points() <= CeilingVisitPoints-2",
            "visit.Count() >= 1",
        ),
    ] {
        let code = generated_from(src, "offsets.rdra", lang);
        for text in [
            constant,
            enter,
            earn,
            leave,
            "Ceiling_Visit_count",
            "Floor_Visit_count",
        ] {
            assert!(code.contains(text), "{lang:?}: no {text:?}");
        }
    }
}

/// Every write to a column with a `@range` or a length is held to it, in every language: a value
/// the caller gives, a sum on the row's own value, and a copy. Such a column has no ceiling.
#[test]
fn a_write_outside_a_columns_range_or_length_is_refused() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/value_limits.rdra");
    for (lang, texts) in [
        (
            Lang::TypeScript,
            [
                "1 <= cartQty && cartQty <= 100",
                "$compareDecimals(cartPrice, \"0.01\") >= 0",
                "cartNote === null || (1 <= [...cartNote].length && [...cartNote].length <= 20)",
                "-1 <= cart.qty && cart.qty <= 98",
                "2 <= cart.qty && cart.qty <= 101",
                "1 <= parentCart.qty && parentCart.qty <= 4",
            ],
        ),
        (
            Lang::Rust,
            [
                "(1..=100).contains(&cart_qty)",
                "cart_price >= ",
                "cart_note.as_ref().is_none_or(|x| (1..=20).contains(&x.chars().count()))",
                "(-1..=98).contains(&cart.qty)",
                "(2..=101).contains(&cart.qty)",
                "(1..=4).contains(&parent_cart.qty)",
            ],
        ),
        (
            Lang::Go,
            [
                "1 <= cartQty && cartQty <= 100",
                "compareDecimals(string(cartPrice), \"0.01\") >= 0",
                "cartNote == nil || (1 <= utf8.RuneCountInString(*cartNote) && utf8.RuneCountInString(*cartNote) <= 20)",
                "-1 <= cart.Qty && cart.Qty <= 98",
                "2 <= cart.Qty && cart.Qty <= 101",
                "1 <= parentCart.Qty && parentCart.Qty <= 4",
            ],
        ),
    ] {
        let code = generated_from(src, "value_limits.rdra", lang);
        for text in texts
            .into_iter()
            .chain(["Range_Cart_qty", "Length_Cart_note", "Range_Label_copied"])
        {
            assert!(code.contains(text), "{lang:?}: no {text:?}");
        }
        assert!(!code.contains("Ceiling_"), "{lang:?}");
    }
}

/// A function refuses text without the `@format` of its column on its own condition, beside the
/// length's.
#[test]
fn a_write_without_a_columns_format_is_refused() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/value_formats.rdra");
    for (lang, texts) in [
        (
            Lang::TypeScript,
            [
                "if (!($isEmail(memberEmail))) {",
                "memberBackup === null || $isEmail(memberBackup.expose())",
                "$isEmail(parentMember.backup.expose())",
            ],
        ),
        (
            Lang::Rust,
            [
                "if !(self::rdra_is_email(member_email.get())) {",
                ".is_none_or(|x| self::rdra_is_email(x))",
                "parent_member.backup.as_ref()",
            ],
        ),
        (
            Lang::Go,
            [
                "if !(isEmailText(string(memberEmail))) {",
                "memberBackup == nil || isEmailText(memberBackup.Expose())",
                "isEmailText(parentMember.Backup.Expose())",
            ],
        ),
    ] {
        let code = generated_from(src, "value_formats.rdra", lang);
        for text in texts.into_iter().chain([
            "Length_Member_email",
            "Format_Member_email",
            "Format_Notice_sent_to",
            "Member.email is an email address",
        ]) {
            assert!(code.contains(text), "{lang:?}: no {text:?}");
        }
    }
}

/// Each value the traces have a service refuse for a column with a length and a `@format` breaks
/// one of the two alone, so a service that lost either check fails them.
#[test]
fn a_refused_text_breaks_the_length_or_the_format_alone() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/value_formats.rdra");
    let model = model_from(src);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let states = conformance::DEFAULT_STATES;
    let traces = conformance::traces(&model, &domain, &Bounds::STATES, states, &[]).unwrap();
    let refused: std::collections::BTreeSet<&str> = (traces.text.lines())
        .filter(|line| line.starts_with("X Rejected AddIs "))
        .filter_map(|line| line.split(' ').next_back())
        .collect();
    let found: Vec<(&str, bool, bool)> = (refused.into_iter())
        .map(|text| {
            let format = rdra_ish_core::model::TextFormat::Email.takes(text);
            (text, (5..=12).contains(&text.len()), format)
        })
        .collect();
    assert_eq!(
        found,
        [
            ("x@example.com", false, true),
            ("xx@b", false, true),
            ("xxxx@", true, false),
            ("xxxxx", true, false),
        ]
    );
}

/// A number the caller passes for a nullable Int is refused past the column's ceiling, and a
/// null satisfies no ordering and no `==`, in every language.
#[test]
fn a_nullable_int_takes_an_input_up_to_its_ceiling_and_orders_no_null() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/nullable_inputs.rdra");
    for (lang, input, order, equal, differs) in [
        (
            Lang::TypeScript,
            "0 <= accountCredit && accountCredit <= CEILING_ACCOUNT_CREDIT",
            "account.credit !== null && account.credit < 2",
            "account.credit === 0",
            "account.credit !== 1",
        ),
        (
            Lang::Rust,
            "(0..=CEILING_ACCOUNT_CREDIT).contains(&account_credit)",
            "account.credit.is_some_and(|n| n < 2)",
            "account.credit == ::core::option::Option::Some(0)",
            "account.credit != ::core::option::Option::Some(1)",
        ),
        (
            Lang::Go,
            "0 <= accountCredit && accountCredit <= CeilingAccountCredit",
            "account.Credit() != nil && *account.Credit() < 2",
            "account.Credit() != nil && *account.Credit() == 0",
            "account.Credit() == nil || *account.Credit() != 1",
        ),
    ] {
        let code = generated_from(src, "nullable_inputs.rdra", lang);
        for text in [input, order, equal, differs] {
            assert!(code.contains(text), "{lang:?}: no {text:?}");
        }
        assert!(!code.contains("Use cases with no function"), "{lang:?}");
    }
}

/// A mark the model writes to a DateTime column names no date: the function takes the date, and
/// does not print the number.
#[test]
fn a_mark_written_to_a_date_column_is_an_input() {
    let src = r#"
entity Bill "Bill" { id: Int @pk  due_at: DateTime  paid_on: Date @null }
usecase Make "Make"
usecase Pay "Pay"
creates(Make, Bill)
sets(Make, Bill.due_at == 3)
sets(Pay, Bill.paid_on == 1)
"#;
    let code = generated_from(src, "bill.rdra", Lang::TypeScript);
    for text in [
        "make({ billId, billDueAt }: Readonly<{ billId: BillId; billDueAt: DateTime }>)",
        "pay({ bill, billPaidOn }: Readonly<{ bill: Bill; billPaidOn: Date }>)",
    ] {
        assert!(code.contains(text), "no {text:?} in\n{code}");
    }
}

/// A function takes one current time, so one whose conditions compare it with a Date and with a
/// DateTime is not printed, and the file says why.
#[test]
fn a_use_case_that_compares_now_with_a_date_and_a_date_time_gets_no_function() {
    let src = r#"
entity Bill "Bill" {
  id: Int @pk
  status: Enum(open, paid) @default(open)
  due_at: DateTime
  from_on: Date
}
usecase Make "Make"
usecase Pay "Pay"
creates(Make, Bill)
transitions(Pay, Bill.status, open -> paid)
condition Due "Due"
holds(Due, Bill.due_at > now)
condition Started "Started"
holds(Started, Bill.from_on <= now)
applies_to(Due, Pay)
applies_to(Started, Pay)
"#;
    let code = generated_from(src, "bill.rdra", Lang::Go);
    let line = code.lines().find(|l| l.starts_with("// - Pay: "));
    assert!(
        line.is_some_and(|l| l.contains("compare `now` with a Date and with a DateTime")),
        "{line:?}"
    );
}

/// The contract's doc says why the model has the use case and where it is used.
#[test]
fn a_contract_says_what_its_use_case_is_for() {
    let src = r#"
actor Clerk "Clerk"
requirement ReqPay "Pay on time"
buc BucPay "Payment"
flow PayFlow "Payment flow"
step PayStep "Pay the bill"
screen PayScreen "Payment screen"
api PayApi "Payment API"
  method POST
  path "/pay"
timer Nightly "Every night"
entity Bill "Bill" { id: Int @pk  status: Enum(open, paid) @default(open) }
usecase Make "Make"
usecase Pay "Pay"
  description "Settles a bill */ once"
usecase Remind "Remind"
performs(Clerk, BucPay)
motivates(ReqPay, BucPay)
contains(BucPay, Pay)
contains(BucPay, Make)
contains(BucPay, PayFlow)
contains(PayFlow, PayStep)
covers(PayStep, Pay)
displays(Pay, PayScreen)
invokes(Pay, PayApi)
triggers(Nightly, Make)
creates(Make, Bill)
transitions(Pay, Bill.status, open -> paid)
"#;
    let facts = [
        "Performed by the actor Clerk \"Clerk\".",
        "Part of the BUC BucPay \"Payment\".",
        "Covered by the step PayStep \"Pay the bill\".",
        "Shown on the screen PayScreen \"Payment screen\".",
        "Calls the API PayApi \"Payment API\" (POST /pay).",
        "Its BUCs serve the requirement ReqPay \"Pay on time\".",
        "Started by the timer Nightly \"Every night\".",
    ];
    for (lang, comment, contract) in [
        (Lang::TypeScript, " * ", "export type PayUseCase = {"),
        (Lang::Rust, "/// ", "pub trait PayUseCase {"),
        (Lang::Go, "// ", "type PayUseCase interface {"),
    ] {
        let code = generated_from(src, "pay.rdra", lang);
        for fact in facts {
            assert!(
                code.contains(&format!("\n{comment}{fact}\n")),
                "{lang:?}: no {fact:?} in\n{code}"
            );
        }
        let (before, _) = code.split_once(contract).expect("the contract");
        let doc: String = before.lines().rev().take(9).collect::<Vec<_>>().join("\n");
        assert!(doc.contains("Purpose: Settles a bill "), "{lang:?}: {doc}");
    }
}

/// What a liveness property and a timer ask of the service is an obligation, by a name of the
/// property or the timer. A property that names no `.fair` use case rests on some use case
/// running while one can; a safety property and a timer whose use case writes nothing ask
/// nothing.
#[test]
fn liveness_properties_and_timers_are_obligations() {
    let src = r#"
entity Bill "Bill" { id: Int @pk  status: Enum(open, paid, void) @default(open) }
usecase Make "Make"
usecase Pay "Pay"
usecase Expire "Expire"
usecase Report "Report"
timer Due "The end of the month"
timer Weekly "Every week"
creates(Make, Bill)
transitions(Pay, Bill.status, open -> paid)
transitions(Expire, Bill.status, open -> void)
reads(Report, Bill)
triggers(Due, Expire)
triggers(Weekly, Report)
property Settled "every bill ends"
  leads_to(Bill.status == open, Bill.status in (paid, void)).fair(Pay, Expire)
property Closed "a bill closes"
  eventually(Bill.status in (paid, void))
property Known "a bill has a state"
  always(Bill.status in (open, paid, void))
"#;
    let domain = functions_of(src);
    let kept: Vec<(&str, Vec<&str>)> = (domain.obligations.iter())
        .filter(|o| ["fairness", "timer"].contains(&o.subject.kind))
        .map(|o| {
            let usecases = o.subject.usecases.iter().map(String::as_str).collect();
            (o.name.as_str(), usecases)
        })
        .collect();
    assert_eq!(
        kept,
        [
            ("Fair_Settled", vec!["Pay", "Expire"]),
            ("Fair_Closed", vec![]),
            ("Timer_Due", vec!["Expire"]),
        ]
    );
}

/// An amount the caller gives for a Money column that a condition compares is from 0 to the
/// column's ceiling, as a number for an Int column is.
#[test]
fn a_compared_money_column_takes_an_input_up_to_its_ceiling() {
    let src = r#"
entity Bill "Bill" { id: Int @pk  total: Money @null }
usecase Make "Make"
usecase Price "Price"
creates(Make, Bill)
sets(Price, Bill.total == present)
condition Unpriced "Unpriced"
holds(Unpriced, Bill.total != 3)
applies_to(Unpriced, Price)
"#;
    let code = generated_from(src, "bill.rdra", Lang::Rust);
    assert!(!code.contains("// - Price: "), "{code}");
    assert!(code.contains("CEILING_BILL_TOTAL"), "{code}");
    assert!(code.contains("condition: \"Ceiling_Bill_total\""), "{code}");
}

/// The limit on an action's functions counts those it gets, not the states its conditions rule
/// out: 4 x 5 source states leave one function here.
#[test]
fn source_states_a_condition_rules_out_do_not_count() {
    let src = r#"
entity Student "Student" {
  id: Int @pk
  status: Enum(enrolled, leave, graduated, expelled) @default(enrolled)
}
entity Course "Course" {
  id: Int @pk
  status: Enum(open, planned, running, finished, cancelled) @default(open)
}
entity Seat "Seat" { id: Int @pk }
relate(Seat, Student, N:1)
relate(Seat, Course, N:1)
usecase Enrol "Enrol"
usecase Leave "Leave"
usecase Move "Move"
usecase Plan "Plan"
usecase Run "Run"
usecase End "End"
usecase RequestSeat "Request a seat"
creates(Enrol, Student)
transitions(Leave, Student.status, enrolled -> leave)
transitions(Leave, Student.status, leave -> graduated)
transitions(Leave, Student.status, graduated -> expelled)
creates(Plan, Course)
transitions(Run, Course.status, open -> planned)
transitions(Run, Course.status, planned -> running)
transitions(End, Course.status, running -> finished)
transitions(End, Course.status, finished -> cancelled)
creates(RequestSeat, Seat)
condition Studying "Studying"
holds(Studying, Student.status == enrolled)
condition Taking "Taking requests"
holds(Taking, Course.status == open)
applies_to(Studying, RequestSeat)
applies_to(Taking, RequestSeat)
"#;
    let code = generated_from(src, "course.rdra", Lang::Rust);
    assert!(code.contains("fn request_seat_from_enrolled_and_open("));
    assert!(!code.contains("- RequestSeat: "));
}

/// A name the Go printer derives from a model name steps aside, with a trailing `_`, for a
/// model type that has it already; the model's type keeps its name.
/// A column named as another one's number of another type keeps a number of its own, and a literal
/// TypeScript's numbers do not hold is calculated with as text.
#[test]
fn a_derived_number_is_the_one_its_column_asks_for() {
    let src = r#"
entity Calc "C" {
  id: Int @pk
  a: Int
  b: Money(10, 2)
  a_as_money: Money(10, 1) @derived(b + 1)
  bigger: Bool @derived(a > b)
  far: Int @derived(a + 9007199254740993)
}
usecase Calculate "C"
creates(Calculate, Calc)
"#;
    let ts = generated_from(src, "names.rdra", Lang::TypeScript);
    for line in [
        "a_as_money: $written(Money, writtenCalcAAsMoney),",
        "const writtenCalcAAsMoney2 = $calculate(globalThis.String(calcA), \"+\", \"0\", null, null);",
        "bigger: $compareDecimals(writtenCalcAAsMoney2, writtenCalcB) > 0,",
        "$calculate(globalThis.String(calcA), \"+\", \"9007199254740993\", null, 0)",
    ] {
        assert!(ts.contains(line), "{line}\n{ts}");
    }
}

/// A call on every matching row (`updates(..).each(..)`) is one function over the list. Where the
/// caller gives each row a value, or a handler runs on each row, the service writes it.
#[test]
fn a_call_on_every_matching_row_is_one_function_or_has_a_reason() {
    let src = |more: &str| {
        format!(
            r#"
entity Order "O" {{
  id: Int @pk
  status: Enum(open, cancelled) @default(open)
}}
entity OrderLine "L" {{
  id: Int @pk
  hold: Enum(held, released) @default(held) @end(held, released)
  note: String @null
  seen: Enum(no, yes) @default(no) @end(no, yes)
}}
entity Log "G" {{ id: Int @pk }}
relate(OrderLine, Order, N:1)
usecase Start "S"
usecase Add "A"
usecase Cancel "C"
usecase Tell "T"
event Gone "g"
creates(Start, Order)
creates(Add, OrderLine)
transitions(Cancel, Order.status, open -> cancelled)
transitions(Cancel, OrderLine.hold, held -> released)
updates(Cancel, OrderLine).each(Order)
{more}
"#
        )
    };
    let handled = "raises(Cancel, Gone)\ntriggers(Gone, Tell)\n";
    for (more, why) in [
        (String::new(), None),
        (format!("{handled}creates(Tell, Log)"), None),
        (
            format!("{handled}transitions(Tell, OrderLine.seen, no -> yes)"),
            Some("raises Gone once for each row of `.each`, which its handlers read"),
        ),
        (
            "sets(Cancel, OrderLine.note == present)".to_string(),
            Some("the caller gives OrderLine.note of each row of `.each`"),
        ),
    ] {
        for (lang, name) in [
            (Lang::TypeScript, "export function cancel("),
            (Lang::Rust, "pub fn cancel("),
            (Lang::Go, "func Cancel("),
        ] {
            let code = generated_from(&src(&more), "each.rdra", lang);
            assert_eq!(
                code.contains(name),
                why.is_none(),
                "{lang:?} {more}\n{code}"
            );
            if let Some(why) = why {
                assert!(
                    code.contains(&format!("// - Cancel: {why}")),
                    "{lang:?} {more}\n{code}"
                );
            }
        }
    }
}

/// A key has a type of its own, and of two sums that read each other neither can be made first: a
/// step that adds either gets no function, with the reason, in place of code that does not compile.
#[test]
fn a_sum_with_a_key_or_two_that_read_each_other_get_no_function() {
    let src = |sets: &str| {
        format!(
            r#"
entity Bill "B" {{
  id: Int @pk
  net: Int @default(1)
  tax: Int @default(1)
  total: Int
  grand: Int
}}
usecase Issue "I"
creates(Issue, Bill)
{sets}
"#
        )
    };
    for (sets, why) in [
        (
            "sets(Issue, Bill.id == Bill.net + Bill.tax)",
            "a sum in a column that is a key",
        ),
        (
            "sets(Issue, Bill.total == Bill.grand + Bill.tax)\nsets(Issue, Bill.grand == Bill.total + Bill.tax)",
            "calculated columns that read each other",
        ),
    ] {
        for lang in [Lang::TypeScript, Lang::Rust, Lang::Go] {
            let code = generated_from(&src(sets), "key.rdra", lang);
            assert!(code.contains(&format!("// - Issue: {why}")), "{lang:?} {sets}\n{code}");
        }
    }
}

#[test]
fn go_derived_names_step_aside_for_model_types() {
    let src = r#"
entity Order "O" {
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  qty: Int @default("1")
}
usecase Place "P"
usecase Pay "Pay"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
condition Big "big"
holds(Big, Order.qty >= 1)
applies_to(Big, Pay)
variation OrderVisitor "V" { a b }
variation MatchOrder "M" { a b }
variation OrderKindPaid "K" { a b }
variation PayErrorKind "E" { a b }
variation PayErrorRejected "R" { a b }
"#;
    let go = generated_from(src, "names.rdra", Lang::Go);
    for line in [
        "type OrderVisitor string",
        "type OrderVisitor_[R any] interface {",
        "type MatchOrder string",
        "func MatchOrder_[R any](state Order, v OrderVisitor_[R]) (R, error) {",
        "type OrderKindPaid string",
        "\treturn OrderKindPaid_\n",
        "type PayErrorKind string",
        "type PayErrorKind_ string",
        "type PayErrorRejected string",
        "\tPayErrorRejected_ PayErrorKind_ = \"Rejected\"",
        "\tPayErrorNotEnabled PayErrorKind_ = \"NotEnabled\"",
    ] {
        assert!(go.contains(line), "no {line:?} in:\n{go}");
    }
    // The other languages derive none of these names.
    let rust = generated_from(src, "names.rdra", Lang::Rust);
    assert!(!rust.contains("OrderVisitor_"), "{rust}");
}

/// A key column takes its parent's id type, and the obligations name the invariants the
/// verification checks.
#[test]
fn keys_and_obligations() {
    let model = model_from(SRC);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let order = domain.sums.iter().find(|r| r.name == "Order").unwrap();
    let key = order.variants[0]
        .fields
        .iter()
        .find(|f| f.wire.contains("customer"))
        .unwrap();
    assert_eq!(key.ty, FieldType::Id("CustomerId".to_string()));
    let names: Vec<_> = domain
        .obligations
        .iter()
        .filter(|o| o.checked)
        .map(|o| o.name.as_str())
        .collect();
    assert!(names.contains(&"Check_Order_total_0"), "{names:?}");
    assert!(names.contains(&"MinCard_OrderLine_Order"), "{names:?}");
}

#[test]
fn shared_primary_keys_alias_the_root_but_keep_their_own_store_names() {
    let src = r#"
entity Detail "D" { account_id: String @pk }
entity Account "A" { id: String @pk }
entity Org "O" { id: String @pk }
entity Note "N" { id: String @pk }
relate(Detail, Account, 1:1).key(account_id)
relate(Account, Org, 1:1).key(id)
relate(Note, Org, N:1)
usecase Open "Open"
creates(Open, Org)
usecase Register "Register"
creates(Register, Account)
usecase Describe "Describe"
creates(Describe, Detail)
"#;
    let domain = build(&model_from(src), Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    for id in &domain.ids {
        let shared = matches!(id.entity.as_str(), "Detail" | "Account");
        assert_eq!(id.alias.as_deref(), shared.then_some("OrgId"));
        let row = domain.records.iter().find(|r| r.id == id.entity).unwrap();
        assert_eq!(domain.row_key(&row.id, &row.fields).unwrap().ty, id.name);
    }
    for (lang, alias) in [
        (Lang::TypeScript, "export type DetailId = OrgId;"),
        (Lang::Rust, "pub use self::OrgId as DetailId;"),
        (Lang::Go, "type DetailId = OrgId"),
    ] {
        assert!(generated_from(src, "shared.rdra", lang).contains(alias));
    }
    let go = generated_from(src, "shared.rdra", Lang::Go);
    assert!(go.contains("func (OrgId) isStoredId()"));
    assert!(!go.contains("func (DetailId) isStoredId()"));
    let mut opts = options("shared.rdra", Lang::TypeScript);
    opts.slice = Some(JsonSlice {
        entities: vec!["Detail".into()],
        ..JsonSlice::default()
    });
    let json = generate_json(&model_from(src), &opts, &|_| None).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    let types = doc["types"].as_array().unwrap();
    assert!(types
        .iter()
        .any(|t| t["name"] == "DetailId" && t["alias"] == "OrgId"));
    assert!(types.iter().any(|t| t["name"] == "OrgId"));
}

/// A column `kind` of a state type is `kind_` in its states, since `kind` is the
/// discriminant, and keeps its name in the row; a record keeps `kind` as it is.
#[test]
fn a_kind_column_of_a_state_type_is_escaped_in_the_domain_only() {
    let model = model_from(&format!(
        "{KEYWORDS_SRC}\nentity Note \"N\" {{\n  id: Int @pk\n  kind: Kind\n}}\n"
    ));
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let matched = domain.sums.iter().find(|s| s.entity == "Match").unwrap();
    assert_eq!(matched.kind, "MatchKind");
    for v in &matched.variants {
        let kind = v.fields.iter().find(|f| f.wire == "kind").unwrap();
        assert_eq!(
            (kind.name.as_str(), kind.domain_pascal().as_str()),
            ("kind_", "Kind_")
        );
    }
    let row = matched
        .row_fields
        .iter()
        .find(|f| f.wire == "kind")
        .unwrap();
    assert_eq!(row.name, "kind");
    let note = domain.records.iter().find(|r| r.id == "Note").unwrap();
    assert!(note.fields.iter().any(|f| f.name == "kind"));
}

/// The JSON contract of `--format json`: types, states, use cases, functions, obligations.
#[test]
fn json_snapshot() {
    let model = model_from(SRC);
    let options = Options {
        lang: Lang::Rust,
        package: "domain".to_string(),
        model_path: "order.rdra".to_string(),
        model_hash: Some("0123456789abcdef".to_string()),
        slice: None,
        version: "x.y.z".to_string(),
        check: CheckStatus::Passed {
            bounds: "1 instance per entity, Int 0..5".to_string(),
            run: CheckRun::DEFAULT,
            reached: Default::default(),
        },
        conformance: None,
        seal: false,
        serde: false,
        asynchronous: false,
        skeletons: false,
        http: false,
        ceilings: Ceilings::default(),
    };
    insta::assert_snapshot!(generate_json(&model, &options, &|_| None).expect("generates"));
}

#[test]
fn an_event_only_use_case_is_unprinted_not_read_only() {
    let src = r#"
entity Flow "Flow" { id: Int @pk }
usecase Start "start"
creates(Start, Flow)
usecase Inspect "inspect"
reads(Inspect, Flow)
usecase Report "report"
reads(Report, Flow)
event Failed "failed"
raises(Report, Failed)
outbox(Failed)
"#;
    let domain = functions_of(src);
    let [skip] = domain.skipped.as_slice() else {
        panic!("{:?}", domain.skipped);
    };
    assert_eq!(skip.usecase, "Report");
    assert_eq!(skip.reason, "raises Failed without writing an entity");
    for lang in [Lang::TypeScript, Lang::Rust, Lang::Go] {
        let code = generated_from(src, "event.rdra", lang);
        assert!(code.contains("Use cases with no function"));
        assert!(code.contains("- Report: raises Failed without writing an entity"));
    }
    let opts = options("event.rdra", Lang::TypeScript);
    let json = generate_json(&model_from(src), &opts, &|_| None).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&json).unwrap();
    let cases = doc["usecases"].as_array().unwrap();
    let case = |id: &str| cases.iter().find(|u| u["id"] == id).unwrap();
    assert_eq!(case("Start")["kind"], "functions");
    assert_eq!(case("Inspect")["kind"], "read-only");
    assert_eq!(case("Report")["kind"], "unprinted");
    assert_eq!(case("Report")["actions"][0]["unprinted"], skip.reason);
}

/// Every obligation has a name of its own, built from model identifiers: a declaration added
/// to the model, ahead of the others and with keys and rules of its own, moves none of the
/// names the model had, nor what each names.
#[test]
fn obligation_names_do_not_move() {
    let names = |src: &str| -> Vec<(String, String)> {
        build(&model_from(src), Some(&CheckRun::DEFAULT), &|_| None)
            .unwrap()
            .obligations
            .into_iter()
            .map(|o| (o.name, o.text))
            .collect()
    };
    let before = names(SRC);
    let mut seen = std::collections::BTreeSet::new();
    for (name, _) in &before {
        assert!(seen.insert(name.clone()), "{name} twice: {before:?}");
    }
    assert!(
        before.iter().any(|(n, _)| n == "Ref_OrderLine_order_id"),
        "{before:?}"
    );
    let added = format!(
        r#"
entity Archive "Archive" {{
  id: Int @pk
  code: String @unique
  total: Int @check(total >= 0)
}}
relate(Archive, Customer, N:1)
relate(OrderLine, Archive, N:1)
{SRC}"#
    );
    let after = names(&added);
    for (name, text) in &before {
        assert!(
            after.iter().any(|(n, t)| n == name && t == text),
            "{name} moved or changed: {after:?}"
        );
    }
    assert!(after.len() > before.len(), "{after:?}");
}

/// Two declarations that generate one type name are an error naming both.
#[test]
fn a_name_collision_is_an_error() {
    let model = model_from(
        r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(open, closed)
}
entity OrderStatus "Order Status" {
  id: Int @pk
}
"#,
    );
    let err = build(&model, Some(&CheckRun::DEFAULT), &|_| None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("OrderStatus"), "{err}");
    assert!(err.contains("entity OrderStatus"), "{err}");
}

/// A name a printer derives takes `_` when a model type has it, and the printer reads which
/// from `domain.derived`.
#[test]
fn a_derived_name_falls_back_to_an_underscore() {
    let mut names = Names::default();
    names
        .claim(
            "OrderVisitor".to_string(),
            "entity OrderVisitor".to_string(),
        )
        .unwrap();
    let mut domain = DomainModel::default();
    let derived = |key: &str, name: &str| DerivedName {
        key: key.to_string(),
        name: name.to_string(),
        by: format!("the visitor {name}"),
    };
    claim_derived(
        &mut names,
        &mut domain,
        vec![
            derived("go:visitor:Order", "OrderVisitor"),
            derived("go:visitor:Line", "LineVisitor"),
        ],
    )
    .unwrap();
    assert_eq!(domain.derived("go:visitor:Order"), Some("OrderVisitor_"));
    assert_eq!(domain.derived("go:visitor:Line"), Some("LineVisitor"));
    names
        .claim("Taken_".to_string(), "entity Taken_".to_string())
        .unwrap();
    names
        .claim("Taken".to_string(), "entity Taken".to_string())
        .unwrap();
    let err = claim_derived(&mut names, &mut domain, vec![derived("k", "Taken")])
        .unwrap_err()
        .to_string();
    assert!(err.contains("Taken_"), "{err}");
}

/// A model the port cannot name the rows of gets no contracts, and the header says why in
/// every language.
#[test]
fn a_model_with_no_port_says_why_it_has_no_contracts() {
    let src = "entity Line \"Line\" {\n  a: Int\n  status: Enum(open, done) @default(open)\n}\nusecase Open \"Open\"\nusecase Close \"Close\"\ncreates(Open, Line)\ntransitions(Close, Line.status, open -> done)\n";
    for lang in [Lang::Rust, Lang::TypeScript, Lang::Go] {
        let out = generated_from(src, "k2.rdra", lang);
        assert!(
            out.contains(
                "No contracts: entity Line has no primary key to name its rows by (mark its key columns @pk)."
            ),
            "{lang:?}:\n{out}"
        );
        assert!(!out.contains("CloseUseCase"), "{lang:?}");
    }
    assert!(!generated(Lang::Rust).contains("No contracts:"));
}

/// Two numbers written to one key leave the traces no id to give the rows: the harness is refused,
/// and the code keeps its contracts.
#[test]
fn a_key_written_as_two_numbers_has_contracts_and_no_harness() {
    let src = "entity Plan \"Plan\" {\n  id: Int @pk\n  open: Bool @default(false)\n}\nusecase Free \"Free\"\nusecase Paid \"Paid\"\ncreates(Free, Plan)\nsets(Free, Plan.id == 1)\ncreates(Paid, Plan)\nsets(Paid, Plan.id == 2)\n";
    let out = generated_from(src, "plan.rdra", Lang::Rust);
    assert!(out.contains("trait FreeUseCase"), "{out}");
    let options = Options {
        conformance: Some(conformance::DEFAULT_STATES),
        ..options("plan.rdra", Lang::Rust)
    };
    let err = generate(&model_from(src), &options, &|_| None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("give Plan.id differently"), "{err}");
}

/// A column of a foreign key over several columns has the type the parent's column has: the id
/// of the entity the parent's own key names, through any number of such keys, or a plain value.
#[test]
fn a_column_of_a_key_over_several_columns_has_the_type_of_the_parents() {
    let src = r#"
entity Student "Student" { id: Int @pk }
entity Course "Course" { code: String @pk }
entity Enrollment "Enrollment" {
  student_id: Int
  course_id: String
  term: Int
  @pk(student_id, course_id, term)
}
entity Grade "Grade" {
  student: Int
  course: String
  term: Int
  no: Int
  @pk(student, course, term, no)
}
entity Appeal "Appeal" { id: Int @pk  s: Int  c: String  t: Int  n: Int }
relate(Enrollment, Student, N:1).key(student_id)
relate(Enrollment, Course, N:1).key(course_id)
relate(Grade, Enrollment, N:1).key(student, course, term)
relate(Appeal, Grade, N:1).key(s, c, t, n)
usecase Enter "Enter"
creates(Enter, Student)
"#;
    let ts = generated_from(src, "grades.rdra", Lang::TypeScript);
    let go = generated_from(src, "grades.rdra", Lang::Go);
    let row = |code: &str, from: &str, end: &str| {
        let at = code
            .find(from)
            .unwrap_or_else(|| panic!("no {from}\n{code}"));
        let lines = &code[at..at + code[at..].find(end).unwrap()];
        lines.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let grade = row(&ts, "export type Grade = ", "}>;");
    for field in [
        "student: StudentId;",
        "course: CourseId;",
        "term: number;",
        "no: number;",
    ] {
        assert!(grade.contains(field), "no {field} in {grade}");
    }
    let appeal = row(&ts, "export type Appeal = ", "}>;");
    for field in [
        "id: AppealId;",
        "s: StudentId;",
        "c: CourseId;",
        "t: number;",
        "n: number;",
    ] {
        assert!(appeal.contains(field), "no {field} in {appeal}");
    }
    let appeal = row(&go, "type Appeal struct", "\n}");
    for field in ["S StudentId", "C CourseId", "T int64", "N int64"] {
        assert!(appeal.contains(field), "no {field} in {appeal}");
    }
}

/// The id of a key over several columns is a type of them, taken by the contracts, unless the
/// model declares its name; a column of it that is its parent's key has the parent's id type.
#[test]
fn a_key_over_several_columns_is_an_id_of_them() {
    let src = "entity Order \"Order\" { id: Int @pk }\nentity Line \"Line\" {\n  order_id: Int\n  no: Int\n  status: Enum(open, done) @default(open)\n  @pk(order_id, no)\n}\nrelate(Line, Order, N:1).key(order_id)\nusecase Open \"Open\"\nusecase Close \"Close\"\ncreates(Open, Line)\ntransitions(Close, Line.status, open -> done)\n";
    let rust = generated_from(src, "line.rdra", Lang::Rust);
    assert!(
        rust.contains("pub struct LineId {\n    /// Primary key.\n    pub order_id: OrderId,"),
        "{rust}"
    );
    assert!(rust.contains("fn prepare_close(&mut self, line: LineId)"));
    let go = generated_from(src, "line.rdra", Lang::Go);
    assert!(
        go.contains("PrepareClose(ctx context.Context, line LineId)"),
        "{go}"
    );
    let ts = generated_from(src, "line.rdra", Lang::TypeScript);
    assert!(
        ts.contains(
            "key: (id: LineId): string => globalThis.JSON.stringify([id.order_id, id.no]),"
        ),
        "{ts}"
    );

    let taken = format!("{src}entity LineId \"L\" {{ id: Int @pk }}\n");
    let rust = generated_from(&taken, "line.rdra", Lang::Rust);
    assert!(
        rust.contains("fn prepare_close(&mut self, line: LineKey)"),
        "{rust}"
    );
}

/// A write names its row by the id it leaves, so a use case that moves a column of a key over
/// several has no contract to commit through, and the header names it.
#[test]
fn a_use_case_that_moves_a_key_over_several_columns_leaves_no_contracts() {
    let src = "entity Line \"Line\" {\n  no: Int\n  side: Enum(left, right) @default(left)\n  status: Enum(open, done) @default(open)\n  @pk(no, side)\n}\nusecase Open \"Open\"\nusecase Close \"Close\"\nusecase Turn \"Turn\"\ncreates(Open, Line)\ntransitions(Close, Line.status, open -> done)\nsets(Turn, Line.side == right)\n";
    let out = generated_from(src, "line.rdra", Lang::Rust);
    assert!(
        out.contains("No contracts: Turn writes Line.side, a column of its primary key."),
        "{out}"
    );
    let tag = src
        .replace("sets(Turn, Line.side == right)", "")
        .replace("@pk(no, side)", "@pk(no, status)");
    let out = generated_from(&tag, "line.rdra", Lang::Rust);
    assert!(
        out.contains("No contracts: entity Line has its state column in its primary key."),
        "{out}"
    );
}

/// The port and its contracts are built whenever `check` passed: one contract per use case,
/// named `<UseCase>UseCase`, in the order of the port's methods, and the Rust output prints the contracts without the harness.
#[test]
fn contracts_are_built_and_printed_without_the_harness() {
    let model = model_from(SRC);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), false, &|_| None).unwrap();
    assert!(domain.harness().is_none());
    let port = domain.port.as_ref().expect("a port");
    let contracts: Vec<(&str, &str, &str)> = port
        .contracts
        .iter()
        .map(|c| (c.name.as_str(), c.usecase.as_str(), c.error.as_str()))
        .collect();
    assert_eq!(
        contracts,
        [
            ("PayUseCase", "Pay", "PayError"),
            ("CancelOrderUseCase", "CancelOrder", "CancelOrderError"),
            ("PlaceUseCase", "Place", "PlaceError"),
        ]
    );
    for c in &port.contracts {
        assert!(c
            .methods
            .iter()
            .all(|&m| port.methods[m].usecase == c.usecase));
    }
    let rust = generated(Lang::Rust);
    assert!(rust.contains("pub trait PayUseCase {"));
    assert!(!rust.contains("trait ConformancePort"));
    let go = generated(Lang::Go);
    assert!(!go.contains("type ConformancePort"));
    // The unimplemented port comes with the contracts, without the harness's Seed and Snapshot.
    assert!(rust.contains("pub trait UnimplementedPayUseCase {}"));
    assert!(rust.contains("impl<T: UnimplementedPayUseCase> PayUseCase for T {"));
    assert!(go.contains("type UnimplementedConformancePort struct{}"));
    assert!(!go.contains("func (UnimplementedConformancePort) Seed("));
    let ts = generated(Lang::TypeScript);
    assert!(ts.contains("export class UnimplementedConformancePort {"));
    assert!(!ts.contains("  seed = "));
}

/// The declared refinements of the sample: `paid_at` present in `paid` by the invariant,
/// null in `pending` by the forbidden rule, and nullable in `cancelled`, where no rule says.
#[test]
fn rules_refine_the_states_they_name() {
    let model = model_from(SRC);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let order = domain.sums.iter().find(|s| s.name == "Order").unwrap();
    let variant = |name: &str| order.variants.iter().find(|v| v.name == name).unwrap();
    let paid_at = |v: &ir::VariantDecl| v.fields.iter().find(|f| f.wire == "paid_at").cloned();
    assert!(!paid_at(variant("OrderPaid")).unwrap().nullable);
    assert!(paid_at(variant("OrderPending")).is_none());
    assert!(variant("OrderPending")
        .always_null
        .iter()
        .any(|f| f.wire == "paid_at"));
    assert!(paid_at(variant("OrderCancelled")).unwrap().nullable);

    // A model `check` rejects refines nothing.
    let unrefined = build(&model, None, &|_| None).unwrap();
    let order = unrefined.sums.iter().find(|s| s.name == "Order").unwrap();
    assert!(order
        .variants
        .iter()
        .all(|v| v.always_null.is_empty()
            && v.fields.iter().all(|f| f.wire != "paid_at" || f.nullable)));
}

/// A rule with another atom, or with `.when(Cond)`, states a fact about a combination and
/// refines no state; two rules that refine one state both ways leave it nullable.
#[test]
fn only_single_state_rules_refine() {
    let model = model_from(
        r#"
entity Ticket "Ticket" {
  id: Int @pk
  status: Enum(open, closed) @default(open)
  urgent: Bool @default(false)
  closed_at: DateTime @null
  note: String @null
}
usecase Open "Open"
usecase Close "Close"
creates(Open, Ticket)
transitions(Close, Ticket.status, open -> closed)
sets(Close, Ticket.closed_at == present)
condition Urgent "Urgent"
holds(Urgent, Ticket.urgent == true)
forbidden(Ticket, status == open, urgent == true, closed_at == present)
invariant(Ticket).when(status == closed).then(closed_at == present).when(Urgent)
invariant(Ticket).when(status == open).then(note == present)
forbidden(Ticket, status == open, note == present)
"#,
    );
    let refinements = |m: &SemanticModel| {
        let (key, entity) = m.entities.iter().next().unwrap();
        states::refinements(m, key, entity, "status", &["open".into(), "closed".into()])
    };
    let found = refinements(&model);
    assert!(found.is_empty(), "{found:?}");
}

const FN_SRC: &str = r#"
entity Customer "C" { id: Int @pk }
entity Order "O" {
  id: Int @pk
  status: Enum(requested, pending, paid, cancelled) @default(requested)
  paid_at: DateTime @null
  qty: Int @default("1")
}
relate(Order, Customer, N:1)
usecase Place "Place"
usecase Pay "Pay"
usecase Cancel "Cancel"
creates(Place, Order)
transitions(Place, Order.status, requested -> pending)
transitions(Pay, Order.status, pending -> paid)
sets(Pay, Order.paid_at == present)
transitions(Cancel, Order.status, (pending, paid) -> cancelled)
condition Small "small"
holds(Small, Order.qty <= 2)
applies_to(Small, Cancel)
invariant(Order).when(status == paid).then(paid_at == present)
forbidden(Order, status == pending, paid_at == present)
"#;

fn functions_of(src: &str) -> DomainModel {
    let model = model_from(src);
    build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap()
}

#[test]
fn a_chosen_parent_key_is_one_input_shared_by_both_created_rows() {
    let domain = functions_of(
        r#"
entity Rec "Record" { id: String(36) @pk }
entity Item "Item" { id: String(36) @pk  code: String }
relate(Item, Rec, N:1)
usecase Open "Open"
creates(Open, Rec)
creates(Open, Item)
chooses(Open, Rec.id)
"#,
    );
    let open = domain.fns.iter().find(|f| f.action == "Open").unwrap();
    let chosen = open.inputs.iter().position(|i| i.name == "rec_id").unwrap();
    assert_eq!(open.inputs.len(), 3);
    assert_eq!(open.outputs.len(), 2);
    for out in &open.outputs {
        let ir::OutKind::Row { fields, .. } = &out.kind else {
            panic!("Open creates both rows");
        };
        assert!(fields.iter().any(|(field, value)| {
            field.ty == FieldType::Id("RecId".into())
                && matches!(value, ir::Assigned::Input { input, .. } if *input == chosen)
        }));
    }
}

/// A column that no line of the model gives a value holds the same in every row, and is named
/// with the use cases that create the rows: neither one a later use case writes nor one with a
/// declared value is.
#[test]
fn a_column_no_line_gives_a_value_is_named() {
    let src = r#"
entity Shop "Shop" { id: Int @pk }
entity Item "Item" {
  id: Int @pk
  gift: Bool
  hidden: Bool @default(false)
  sold: Bool
  note: String @null
  sold_at: DateTime @null
  size: Int
  color: String
}
relate(Item, Shop, N:1).optional()
usecase Make "Make"
usecase Import "Import"
usecase Sell "Sell"
creates(Make, Item)
creates(Import, Item)
sets(Sell, Item.sold == true)
sets(Sell, Item.sold_at == present)
"#;
    let unstated = |src: &str| -> Vec<String> {
        (functions_of(src).unstated.iter())
            .map(|c| {
                let by: Vec<&str> = c.usecases.iter().map(String::as_str).collect();
                format!("{}.{} {:?} {}", c.entity, c.column, c.value, by.join("+"))
            })
            .collect()
    };
    let note = "Item.note None Import+Make";
    assert_eq!(
        unstated(src),
        ["Item.gift Some(Bool(false)) Import+Make", note]
    );
    // One use case whose caller gives it is enough: the other's rows start without one.
    let given = format!("{src}chooses(Make, Item.gift)\n");
    assert_eq!(unstated(&given), [note]);
}

/// A logical `@derived` column is computed from what the function writes: folded from a
/// literal, read from the argument row it copies the operand from, and left an input, with
/// the reason in the doc, where the function cannot compute it.
#[test]
fn derived_columns_are_computed_or_left_an_input_with_the_reason() {
    let domain = functions_of(
        r#"
entity Item "Item" {
  id: Int @pk
  status: Enum(open, done) @default(open)
  qty: Int @default(0)
  bulk: Bool @derived(qty >= 3)
  closed: Bool @derived(status == done)
  total: Int @derived(qty * 2)
  first: Bool @derived(id <= 5)
}
usecase Make "Make"
usecase Finish "Finish"
usecase Grow "Grow"
creates(Make, Item)
transitions(Finish, Item.status, open -> done)
sets(Grow, Item.qty == 4)
"#,
    );
    let field = |f: &str, wire: &str| {
        let fd = domain.fns.iter().find(|x| x.name == f).unwrap();
        let ir::OutKind::Row { fields, .. } = &fd.outputs[0].kind else {
            panic!("{f} writes a row");
        };
        (
            fd,
            fields
                .iter()
                .find(|(t, _)| t.wire == wire)
                .unwrap()
                .1
                .clone(),
        )
    };
    let lit = |b: bool| move |a: &ir::Assigned| matches!(a, ir::Assigned::Lit { lit: ir::Lit::Bool(x), .. } if *x == b);
    // Make writes qty 0 and status open: both fold.
    let (make, bulk) = field("Make", "bulk");
    assert!(lit(false)(&bulk), "{bulk:?}");
    assert!(lit(false)(&field("Make", "closed").1));
    assert!(
        !make.inputs.iter().any(|i| i.name == "item_bulk"),
        "{:?}",
        make.inputs
    );
    // Finish copies qty from the row it reads, and moves status to done.
    let (_, bulk) = field("Finish", "bulk");
    assert!(
        matches!(
            &bulk,
            ir::Assigned::Derived {
                expr: ir::Expr::IntCmp {
                    op: ir::CmpOp::Ge,
                    value: 3,
                    ..
                },
                ..
            }
        ),
        "{bulk:?}"
    );
    assert!(lit(true)(&field("Finish", "closed").1));
    // Grow writes qty 4.
    let (_, bulk) = field("GrowFromOpen", "bulk");
    assert!(lit(true)(&bulk), "{bulk:?}");
    // A number is calculated before the result.
    let (grow, total) = field("GrowFromOpen", "total");
    assert!(matches!(total, ir::Assigned::Local { .. }), "{total:?}");
    assert_eq!(grow.locals.len(), 1);
    assert!(matches!(
        field("Make", "total").1,
        ir::Assigned::Local { .. }
    ));
    // The generated code compares no key with a number, and the doc says so.
    let (_, first) = field("GrowFromOpen", "first");
    assert!(matches!(first, ir::Assigned::Input { .. }), "{first:?}");
    let why = "does not compare id with such a value (id <= 5)";
    assert!(
        (grow.doc.iter()).any(|l| l.contains("`item_first` is an input") && l.contains(why)),
        "{:?}",
        grow.doc
    );
}

/// A created row that a transition of the same use case moves ends where the arm from its
/// start state goes, and takes its key from the parent it is created under.
#[test]
fn a_created_row_takes_the_arm_from_its_start_state() {
    let domain = functions_of(FN_SRC);
    let place = domain.fns.iter().find(|f| f.name == "Place").unwrap();
    let ir::OutKind::Row {
        ty, tag, fields, ..
    } = &place.outputs[0].kind
    else {
        panic!("Place writes a row");
    };
    assert_eq!(ty, "OrderPending");
    assert_eq!(tag.as_ref().unwrap().1.wire, "pending");
    let key = fields
        .iter()
        .find(|(f, _)| f.wire == "customer_id")
        .unwrap();
    assert!(matches!(key.1, ir::Assigned::ParentId { .. }), "{key:?}");
    let qty = fields.iter().find(|(f, _)| f.wire == "qty").unwrap();
    assert!(
        matches!(
            &qty.1,
            ir::Assigned::Lit {
                lit: ir::Lit::Int(1),
                ..
            }
        ),
        "{qty:?}"
    );
}

/// One function per source state, a condition as a `Rejected` guard, and a value the model
/// leaves open as an input.
#[test]
fn one_function_per_source_state() {
    let domain = functions_of(FN_SRC);
    let names: Vec<&str> = domain.fns.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"CancelFromPending"), "{names:?}");
    assert!(names.contains(&"CancelFromPaid"), "{names:?}");
    let from_paid = domain
        .fns
        .iter()
        .find(|f| f.name == "CancelFromPaid")
        .unwrap();
    assert_eq!(from_paid.rows[0].ty, "OrderPaid");
    assert_eq!(from_paid.conditions.len(), 1);
    assert_eq!(from_paid.conditions[0].id, "Small");
    // paid keeps paid_at present; cancelled leaves it nullable, so it is wrapped.
    let ir::OutKind::Row { fields, .. } = &from_paid.outputs[0].kind else {
        panic!("Cancel writes a row");
    };
    let paid_at = fields.iter().find(|(f, _)| f.wire == "paid_at").unwrap();
    assert!(
        matches!(
            &paid_at.1,
            ir::Assigned::From {
                adapt: ir::Adapt::Wrap,
                ..
            }
        ),
        "{paid_at:?}"
    );
    let pay = domain.fns.iter().find(|f| f.name == "Pay").unwrap();
    assert_eq!(pay.inputs.len(), 1, "paid_at is the caller's value");
    assert!(domain.skipped.is_empty(), "{:?}", domain.skipped);
}

/// A combination the verified rules rule out gets no function: Cancel from a paid row would
/// leave a cancelled row with a payment time, which a rule forbids.
#[test]
fn a_combination_a_rule_rules_out_gets_no_function() {
    let src = FN_SRC.replace(
        "forbidden(Order, status == pending, paid_at == present)",
        "forbidden(Order, status == pending, paid_at == present)\nforbidden(Order, status == cancelled, paid_at == present)",
    );
    let domain = functions_of(&src);
    let names: Vec<&str> = domain.fns.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"CancelFromPending"), "{names:?}");
    assert!(!names.contains(&"CancelFromPaid"), "{names:?}");
}

/// A refinement every reachable row agrees with and no rule states is a candidate rule; a
/// column no use case writes is reported as one, not once per state.
#[test]
fn reachable_refinements_no_rule_states_are_candidates() {
    let src = r#"
entity Order "O" {
  id: Int @pk
  status: Enum(pending, paid) @default(pending)
  paid_at: DateTime @null
  note: String @null
}
usecase Place "Place"
usecase Pay "Pay"
creates(Place, Order)
transitions(Pay, Order.status, pending -> paid)
sets(Pay, Order.paid_at == present)
"#;
    let model = model_from(src);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let c = &domain.candidates;
    assert!(
        c.contains(&"invariant(Order).when(status == paid).then(paid_at == present)".to_string()),
        "{c:?}"
    );
    assert!(
        c.contains(&"forbidden(Order, status == pending, paid_at == present)".to_string()),
        "{c:?}"
    );
    assert!(
        c.iter()
            .any(|x| x.starts_with("Order.note is null in every reachable state")),
        "{c:?}"
    );
    assert!(!c.iter().any(|x| x.contains("note ==")), "{c:?}");
}

/// A raise carries the id of the row it marks; the use case the event triggers takes the
/// event and checks that its row is the event's row.
#[test]
fn an_event_carries_its_row_and_its_handler_takes_it() {
    let src = r#"
entity Order "O" {
  id: Int @pk
  status: Enum(open, shipped) @default(open)
}
entity Shipment "S" { id: Int @pk }
relate(Shipment, Order, N:1)
usecase Place "Place"
usecase Ship "Ship"
usecase Dispatch "Dispatch"
event EvShipped "shipped"
creates(Place, Order)
transitions(Ship, Order.status, open -> shipped)
raises(Ship, EvShipped)
triggers(EvShipped, Dispatch)
creates(Dispatch, Shipment)
"#;
    let model = model_from(src);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let event = domain
        .events
        .iter()
        .find(|e| e.name == "EvShipped")
        .unwrap();
    assert_eq!(event.fields.len(), 1, "{:?}", event.fields);
    assert_eq!(event.fields[0].name, "order_id");
    let ship = domain.fns.iter().find(|f| f.action == "Ship").unwrap();
    assert!(matches!(
        ship.raises[0].ids[0].1,
        ir::MarkSource::Row { .. }
    ));
    let dispatch: Vec<_> = domain
        .fns
        .iter()
        .filter(|f| f.action == "Dispatch")
        .collect();
    assert!(!dispatch.is_empty(), "{:?}", domain.skipped);
    for f in dispatch {
        assert_eq!(f.event_in.as_ref().unwrap().ty, "EvShipped");
        assert!(f.checks.iter().any(
            |c| matches!(c, ir::ArgCheck::EventRow { event_field, .. } if event_field == "order_id")
        ));
    }
}

/// A counted event (`triggers(..).counted(k)`, #220) is a runtime queue, not a fact the
/// generator prints: its raiser and its handler are skipped with that reason, and no event
/// type is half printed for it.
#[test]
fn a_counted_event_skips_its_raiser_and_handler() {
    let src = r#"
entity Order "O" {
  id: Int @pk
  status: Enum(open, shipped) @default(open)
}
usecase Place "Place"
usecase Ship "Ship"
usecase Reopen "Reopen"
event EvShipped "shipped"
creates(Place, Order)
transitions(Ship, Order.status, open -> shipped)
raises(Ship, EvShipped)
triggers(EvShipped, Reopen).counted(2)
transitions(Reopen, Order.status, shipped -> open)
"#;
    let domain = functions_of(src);
    for action in ["Ship", "Reopen"] {
        assert!(
            !domain.fns.iter().any(|f| f.action == action),
            "{action} gets no function"
        );
        let skipped = domain
            .skipped
            .iter()
            .find(|s| s.action == action)
            .unwrap_or_else(|| panic!("{action} is skipped: {:?}", domain.skipped));
        assert!(skipped.reason.contains("counted"), "{}", skipped.reason);
    }
    assert!(
        domain
            .events
            .iter()
            .all(|e| !e.fields.is_empty() || e.name != "EvShipped"),
        "no empty EvShipped type"
    );
    assert!(domain.fns.iter().any(|f| f.action == "Place"));
}

/// A choice among arms from one state is one function per target, each guarded by its
/// arm's `.when`; a second lifecycle column is a branch on its value.
#[test]
fn choices_whens_and_second_columns() {
    let src = r#"
entity Case "C" {
  id: Int @pk
  status: Enum(open, granted, refused) @default(open)
  publication: Enum(hidden, shown) @default(hidden)
  urgent: Bool @default(false)
}
usecase Open "Open"
usecase Decide "Decide"
usecase Publish "Publish"
creates(Open, Case)
condition Urgent "urgent"
holds(Urgent, Case.urgent == true)
transitions(Decide, Case.status, open -> granted).when(Urgent)
transitions(Decide, Case.status, open -> refused)
transitions(Publish, Case.publication, hidden -> shown)
"#;
    let model = model_from(src);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let names: Vec<&str> = domain.fns.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"DecideToGranted"), "{names:?}");
    assert!(names.contains(&"DecideToRefused"), "{names:?}");
    let granted = domain
        .fns
        .iter()
        .find(|f| f.name == "DecideToGranted")
        .unwrap();
    assert_eq!(granted.conditions.len(), 1);
    assert_eq!(granted.conditions[0].id, "Urgent");
    let refused = domain
        .fns
        .iter()
        .find(|f| f.name == "DecideToRefused")
        .unwrap();
    assert!(refused.conditions.is_empty());
    let run = domain
        .dispatchers
        .iter()
        .find(|d| d.name == "RunDecide")
        .unwrap();
    assert_eq!(run.choices.len(), 1, "the dispatcher takes the target");

    let publish: Vec<_> = domain
        .fns
        .iter()
        .filter(|f| f.action == "Publish")
        .collect();
    assert!(!publish.is_empty(), "{:?}", domain.skipped);
    for f in publish {
        let ir::OutKind::Row { fields, .. } = &f.outputs[0].kind else {
            panic!("Publish writes a row");
        };
        let column = fields
            .iter()
            .find(|(t, _)| t.wire == "publication")
            .unwrap();
        assert!(
            matches!(column.1, ir::Assigned::Switch { .. }),
            "{column:?}"
        );
        assert!(f.conditions.iter().any(|c| c.id == "TransitionFrom"));
    }
}

#[test]
fn two_parent_roles_compare_their_keys_for_equality_and_inequality() {
    let src = r#"
entity Node "node" { id: String @pk }
entity ParentEdge "edge" { id: String @pk  child_id: String  parent_id: String }
relate(ParentEdge, Node, N:1).role(child).key(child_id)
relate(ParentEdge, Node, N:1).role(parent).key(parent_id)
usecase Open "open"
creates(Open, Node)
usecase Attach "attach"
creates(Attach, ParentEdge)
condition NotSelf "not self"
holds(NotSelf, ParentEdge.child_id != ParentEdge.parent_id)
applies_to(NotSelf, Attach)
"#;
    for op in ["!=", "=="] {
        let domain = functions_of(&src.replace("!=", op));
        let attach = domain
            .fns
            .iter()
            .find(|f| f.action == "Attach")
            .unwrap_or_else(|| panic!("{:?}", domain.skipped));
        let expr = &attach.conditions[0].expr;
        let same = match expr {
            ir::Expr::Not(inner) if op == "!=" => inner.as_ref(),
            _ if op == "==" => expr,
            _ => panic!("expected negated equality: {expr:?}"),
        };
        assert!(matches!(same, ir::Expr::KeyEq { child, parent, .. } if child != parent));
    }
}

/// A `.none` condition ranges over a list of the related entity's rows, an input, and keeps
/// those the key links.
#[test]
fn a_none_condition_ranges_over_a_list_of_related_rows() {
    let src = r#"
entity Cert "Cert" {
  id: Int @pk
  status: Enum(active, revoked) @default(active)
}
entity Assignment "A" {
  id: Int @pk
  status: Enum(active, ended) @default(active)
}
relate(Assignment, Cert, N:1)
usecase Issue "Issue"
usecase Assign "Assign"
usecase End "End"
usecase Revoke "Revoke"
creates(Issue, Cert)
creates(Assign, Assignment)
transitions(End, Assignment.status, active -> ended)
transitions(Revoke, Cert.status, active -> revoked)
condition NoActive "no active assignment"
holds(NoActive, Cert.status == active).none(Assignment.status == active)
applies_to(NoActive, Revoke)
"#;
    let model = model_from(src);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).unwrap();
    let revoke = domain.fns.iter().find(|f| f.action == "Revoke").unwrap();
    let list = revoke
        .inputs
        .iter()
        .position(|i| i.ty == ir::InputType::Rows("AssignmentRow".to_string()))
        .expect("the related rows are an input");
    assert_eq!(revoke.elems.len(), 1);
    let ir::Expr::Forall { input, body, .. } = &revoke.conditions[0].expr else {
        panic!("`.none` is a Forall: {:?}", revoke.conditions[0].expr);
    };
    assert_eq!(*input, list);
    let text = format!("{body:?}");
    assert!(text.contains("KeyEq"), "{text}");
}

/// A delete the key's children reject keeps its function, with the guard as the condition
/// `Restrict_<Child>_<role>` over the child rows; a line the step deletes with the Order is
/// told apart by its primary key (#199).
#[test]
fn a_restricted_delete_rejects_while_a_child_names_the_row() {
    let src = |extra: &str| {
        format!(
            r#"
entity Order "Order" {{ id: Int @pk }}
entity OrderLine "Line" {{ id: Int @pk }}
relate(OrderLine, Order, N:1)
usecase Open "Open"
usecase AddLine "Add line"
usecase Cancel "Cancel"
creates(Open, Order)
creates(AddLine, OrderLine)
deletes(Cancel, Order)
{extra}
"#
        )
    };
    for (extra, same_row) in [("", false), ("deletes(Cancel, OrderLine)", true)] {
        let domain = functions_of(&src(extra));
        let cancel = domain
            .fns
            .iter()
            .find(|f| f.action == "Cancel")
            .unwrap_or_else(|| panic!("{extra}: Cancel has a function: {:?}", domain.skipped));
        let [cond] = cancel.conditions.as_slice() else {
            panic!("{extra}: one condition: {:?}", cancel.conditions);
        };
        assert_eq!(cond.id, "Restrict_OrderLine_Order");
        let ir::Expr::Forall { body, .. } = &cond.expr else {
            panic!("{extra}: a Forall over the lines: {:?}", cond.expr);
        };
        let keys = format!("{body:?}").matches("KeyEq").count();
        assert_eq!(keys, if same_row { 2 } else { 1 }, "{extra}: {body:?}");
    }
}

/// A TypeScript name the printer derives (`parse<Row>`) that a model name already takes gets a
/// trailing `_`: here the function of the use case `ParseOrderRow` keeps `parseOrderRow`.
#[test]
fn a_derived_typescript_name_yields_to_a_model_name() {
    let src = r#"
entity Order "Order" {
  id: Int @pk
  status: Enum(open, done) @default(open)
}
usecase Open "Open"
usecase ParseOrderRow "Parse"
creates(Open, Order)
transitions(ParseOrderRow, Order.status, open -> done)
"#;
    let ts = generated_from(src, "derived.rdra", Lang::TypeScript);
    assert!(
        ts.contains("export function parseOrderRow_(value: unknown): Result<OrderRow, InvalidRow>"),
        "{ts}"
    );
    assert!(
        ts.contains("export function parseOrderRow({ order }: Readonly<{ order: OrderOpen }>)"),
        "{ts}"
    );
}

#[test]
fn a_copy_from_a_created_row_takes_the_value_the_step_writes_there() {
    let ts = generated_from(
        r#"
entity Parent "Parent" { id: Int @pk  version: Int @default(1) }
entity ChangeLog "Log" { id: Int @pk  version: Int }
relate(ChangeLog, Parent, N:1)
usecase Make "Make"
creates(Make, Parent)
usecase Change "Change"
updates(Change, Parent)
creates(Change, ChangeLog)
chooses(Change, ChangeLog.version)
sets(Change, Parent.version == ChangeLog.version)
"#,
        "copy.rdra",
        Lang::TypeScript,
    );
    // One input, which both rows hold.
    assert_eq!(ts.matches("version: changeLogVersion,").count(), 2, "{ts}");
    let reason = |domain: &DomainModel, action: &str| {
        domain
            .skipped
            .iter()
            .find(|s| s.action == action)
            .unwrap_or_else(|| panic!("{action}: {:?}", domain.skipped))
            .reason
            .clone()
    };
    let nullable =
        functions_of(&VOCAB_SRC.replace("flag: Bool @default(false)", "flag: Bool @null"));
    assert_eq!(
        reason(&nullable, "Annotate"),
        "a copy between a column that holds null and one that does not"
    );
}

/// `chooses(UC, E.column, value)` lines hold the caller to their values, on a column a rule reads
/// and on one none does; the only one listed is written, with no input.
#[test]
fn listed_choices_refuse_every_other_value() {
    for rule in [
        "",
        "forbidden(Order, Order.why == other, Order.mark == other)",
    ] {
        let ts = generated_from(
            &format!(
                r#"
variation Why "Why" {{ other "Other"  late "Late"  broken "Broken" }}
entity Order "Order" {{ id: Int @pk  why: Why @null  mark: Why @null }}
usecase Make "Make"
usecase Refuse "Refuse"
creates(Make, Order)
sets(Make, Order.why == null)
sets(Make, Order.mark == null)
chooses(Refuse, Order.why, late)
chooses(Refuse, Order.why, broken)
chooses(Refuse, Order.mark, late)
{rule}
"#
            ),
            "listed.rdra",
            Lang::TypeScript,
        );
        assert!(
            ts.contains(r#"if (!((orderWhy === "late") || (orderWhy === "broken"))) {"#),
            "{ts}"
        );
        assert!(ts.contains(r#"condition: "Choice_Order_why""#), "{ts}");
        assert!(ts.contains(r#"mark: "late","#), "{ts}");
        assert!(!ts.contains("orderMark"), "{ts}");
    }
}

/// The use case vocabulary #335 prints: a created row's optional key left null, a `.when`
/// on a chosen value read from the input, a `links` as the condition `Links_<Child>_<role>`,
/// a copy from the parent row, and a condition on the key of the created row, which folds
/// to the parent the step links it to.
const VOCAB_SRC: &str = r#"
variation Scope "Scope" {
  free
  limited
}
entity Owner "Owner" {
  id: Int @pk
  status: Enum(active, closed) @default(active)
}
entity Case "Case" {
  id: Int @pk
  status: Enum(open, drafted) @default(open)
  first: Bool @default(true)
  scope: Scope @default(limited)
}
entity Note "Note" {
  id: Int @pk
  flag: Bool @default(false)
}
relate(Case, Owner, N:1).optional()
relate(Note, Case, N:1)
usecase AddOwner "Add owner"
usecase Open "Open"
usecase Draft "Draft"
usecase Claim "Claim"
usecase Annotate "Annotate"
creates(AddOwner, Owner)
creates(Open, Case)
transitions(Draft, Case.status, open -> drafted)
condition FirstOnly "first notice"
holds(FirstOnly, Case.first == true)
chooses(Draft, Case.scope, free).when(FirstOnly)
chooses(Draft, Case.scope, limited)
updates(Claim, Case)
links(Claim, Case, Owner)
creates(Annotate, Note)
sets(Annotate, Note.flag == Case.first)
condition OpenCase "open case"
holds(OpenCase, Case.status == open).along(Note, Case)
applies_to(OpenCase, Annotate)
"#;

/// A rule that says a key is null in a state takes the key's field out of the state's type. The
/// `links` from that state is printed all the same, and has no key left to test.
#[test]
fn a_link_of_a_key_a_rule_keeps_null_is_printed() {
    let src = r#"
entity Staff "Staff" { id: Int @pk }
entity Loan "Loan" { id: Int @pk  status: Enum(applied, approved) @default(applied)  approver_id: Int @null }
relate(Loan, Staff, N:1).optional().role(approver).key(approver_id)
usecase Hire "Hire"
usecase Apply "Apply"
usecase Approve "Approve"
creates(Hire, Staff)
creates(Apply, Loan)
transitions(Approve, Loan.status, applied -> approved)
links(Approve, Loan, Staff).role(approver)
forbidden(Loan, status == applied, approver_id == present)
"#;
    let domain = functions_of(src);
    assert!(domain.skipped.is_empty(), "{:?}", domain.skipped);
    let approve = domain.fns.iter().find(|f| f.name == "Approve").unwrap();
    let ir::OutKind::Row { fields, .. } = &approve.outputs[0].kind else {
        panic!("Approve writes a row");
    };
    let key = fields
        .iter()
        .find(|(t, _)| t.wire == "approver_id")
        .unwrap();
    assert!(!matches!(key.1, ir::Assigned::Null), "{key:?}");
}

#[test]
fn the_rest_of_the_use_case_vocabulary_is_printed() {
    let domain = functions_of(VOCAB_SRC);
    assert!(domain.skipped.is_empty(), "{:?}", domain.skipped);
    let f = |name: &str| {
        domain
            .fns
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("{name}: {:?}", domain.fns.iter().map(|f| &f.name)))
    };
    let field = |f: &ir::FnDecl, wire: &str| {
        let ir::OutKind::Row { fields, .. } = &f.outputs[0].kind else {
            panic!("{} writes a row", f.name);
        };
        fields
            .iter()
            .find(|(t, _)| t.wire == wire)
            .unwrap()
            .1
            .clone()
    };
    // Open leaves the optional key null.
    assert!(matches!(field(f("Open"), "owner_id"), ir::Assigned::Null));
    // Draft reads the chosen scope from its input.
    let draft = f("Draft");
    assert_eq!(draft.conditions[0].id, "FirstOnly");
    let text = format!("{:?}", draft.conditions[0].expr);
    assert!(text.contains("InputEnumEq"), "{text}");
    // Claim links the case: the key must be null, and becomes the owner's.
    let claim = f("ClaimFromOpen");
    assert_eq!(claim.conditions[0].id, "Links_Case_Owner");
    assert!(
        matches!(&claim.conditions[0].expr, ir::Expr::IsNull { .. }),
        "{:?}",
        claim.conditions[0].expr
    );
    assert!(matches!(
        field(claim, "owner_id"),
        ir::Assigned::ParentId { .. }
    ));
    // Annotate copies the parent's flag, and runs only under an open case: the condition on
    // the created note's case folds to the parent row's state.
    let names: Vec<&str> = domain
        .fns
        .iter()
        .filter(|f| f.action == "Annotate")
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["AnnotateFromOpen"]);
    let annotate = f("AnnotateFromOpen");
    assert!(annotate.conditions.is_empty(), "{:?}", annotate.conditions);
    assert!(
        matches!(field(annotate, "flag"), ir::Assigned::From { ref field, .. } if field.wire == "first"),
        "{:?}",
        field(annotate, "flag")
    );

    let ts = generated_from(VOCAB_SRC, "vocab.rdra", Lang::TypeScript);
    for line in [
        r#"if (!(((caseScope === "free") && (case_.first === true)) || (caseScope === "limited"))) {"#,
        "if (!(case_.owner_id === null)) {",
        "owner_id: parentOwner.id,",
        "flag: parentCase.first,",
        "owner_id: null,",
    ] {
        assert!(ts.contains(line), "{line}\n{ts}");
    }
    let rust = generated_from(VOCAB_SRC, "vocab.rdra", Lang::Rust);
    for line in [
        "if !(((case_scope == Scope::Free) && (case.first)) || (case_scope == Scope::Limited)) {",
        "if !(case.owner_id.is_none()) {",
        "flag: parent_case.first,",
    ] {
        assert!(rust.contains(line), "{line}\n{rust}");
    }
    let go = generated_from(VOCAB_SRC, "vocab.rdra", Lang::Go);
    for line in [
        "if !(((caseScope == ScopeFree) && (case_.First())) || (caseScope == ScopeLimited)) {",
        "if !(case_.OwnerId() == nil) {",
        "ownerId: ptrTo(parentOwner.Id)",
    ] {
        assert!(go.contains(line), "{line}\n{go}");
    }
}

/// The two use cases #335 left to a choice: a later step of a split use case takes the rows
/// an earlier step wrote as they are now, beside their marks, and checks the key between them
/// (Visit); a choice among arms of a second lifecycle column is one function per target, and
/// the dispatcher takes the target (Judge).
const EARLIER_ROWS_SRC: &str = r#"
entity Desk "Desk" {
  id: Int @pk
  status: Enum(idle, busy) @default(idle)
}
entity Counter "Counter" {
  id: Int @pk
}
entity Ticket "Ticket" {
  id: Int @pk
  status: Enum(waiting, called) @default(waiting)
  verdict: Enum(pending, granted, refused) @default(pending)
}
entity Stamp "Stamp" {
  id: Int @pk
}
relate(Ticket, Desk, N:1)
relate(Counter, Desk, N:1)
relate(Stamp, Counter, N:1)
usecase AddDesk "Add desk"
usecase AddCounter "Add counter"
usecase AddTicket "Add ticket"
usecase Visit "Visit"
usecase Judge "Judge"
api VisitApi "Visit API"
api StampApi "Stamp API"
creates(AddDesk, Desk)
creates(AddCounter, Counter)
creates(AddTicket, Ticket)
invokes(Visit, VisitApi)
invokes(Visit, StampApi)
updates(VisitApi, Ticket)
updates(VisitApi, Desk)
creates(StampApi, Stamp)
reads(StampApi, Counter)
transitions(Visit, Ticket.status, waiting -> called)
transitions(Visit, Desk.status, idle -> busy)
transitions(Judge, Ticket.verdict, pending -> granted)
transitions(Judge, Ticket.verdict, pending -> refused)
"#;

#[test]
fn earlier_rows_and_a_second_column_choice_are_printed() {
    let domain = functions_of(EARLIER_ROWS_SRC);
    assert!(domain.skipped.is_empty(), "{:?}", domain.skipped);
    let f = |name: &str| {
        domain
            .fns
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("{name}: {:?}", domain.fns.iter().map(|f| &f.name)))
    };
    // Visit_2 takes the desk and the ticket beside their marks, checks each is the row its
    // mark names, and rejects a ticket no longer on the desk.
    let visit = f("Visit2");
    let rows: Vec<&str> = visit.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(rows, ["desk", "ticket", "parent_counter"]);
    assert_eq!(visit.marks_in.len(), 2);
    let marked = visit
        .checks
        .iter()
        .filter(|c| matches!(c, ir::ArgCheck::MarkRow { .. }))
        .count();
    assert_eq!(marked, 2, "{:?}", visit.checks);
    let ids: Vec<&str> = visit.conditions.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["Key_Ticket_Desk"]);
    // Judge: one function per source state and target of `verdict`.
    let names: Vec<&str> = domain
        .fns
        .iter()
        .filter(|f| f.action == "Judge")
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "JudgeFromWaitingToGranted",
            "JudgeFromWaitingToRefused",
            "JudgeFromCalledToGranted",
            "JudgeFromCalledToRefused"
        ]
    );
    let judge = f("JudgeFromCalledToRefused");
    assert_eq!(judge.chosen.len(), 1);
    assert_eq!(judge.chosen[0].column.as_deref(), Some("verdict"));
    assert_eq!(judge.chosen[0].value.wire, "refused");
    let run = domain
        .dispatchers
        .iter()
        .find(|d| d.name == "RunJudge")
        .unwrap();
    assert_eq!(
        run.choices,
        [("ticket_verdict_to".to_string(), "TicketVerdict".to_string())]
    );

    let ts = generated_from(EARLIER_ROWS_SRC, "desk.rdra", Lang::TypeScript);
    for line in [
        "export function visit2({ desk, ticket, parentCounter, deskMark, ticketMark, stampId }: Readonly<{ desk: DeskRow; ticket: TicketRow; parentCounter: Counter; deskMark: VisitDeskMark1; ticketMark: VisitTicketMark1; stampId: StampId }>)",
        "if (ticket.id !== ticketMark.id) {",
        "if (!(ticket.desk_id === desk.id)) {",
        r#"verdict: ("refused"),"#,
        r#"if (ticket.kind === "Called" && ticketVerdictTo === "refused") {"#,
    ] {
        assert!(ts.contains(line), "{line}\n{ts}");
    }
    let rust = generated_from(EARLIER_ROWS_SRC, "desk.rdra", Lang::Rust);
    for line in [
        "if ticket.id != ticket_mark.id {",
        "if !(ticket.desk_id == desk.id) {",
        "(Ticket::Called(ticket),) if ticket_verdict_to == TicketVerdict::Refused => judge_from_called_to_refused(ticket)",
    ] {
        assert!(rust.contains(line), "{line}\n{rust}");
    }
    let go = generated_from(EARLIER_ROWS_SRC, "desk.rdra", Lang::Go);
    for line in [
        "if ticket.Id != ticketMark.Id {",
        "if !(ticket.DeskId == desk.Id) {",
        "if ticketVerdictTo == TicketVerdictRefused {",
    ] {
        assert!(go.contains(line), "{line}\n{go}");
    }
}

/// A nullable Enum or Bool column compared with a value (#359): null satisfies no
/// comparison, so `==` takes a present value and `!=` admits null.
#[test]
fn a_comparison_on_a_nullable_enum_or_bool_column_is_printed() {
    let src = r#"
entity Item "Item" {
  id: Int @pk
  k: Enum(red, blue) @null
  f: Bool @null
}
usecase Make "Make"
usecase Paint "Paint"
usecase Clear "Clear"
creates(Make, Item)
sets(Paint, Item.k == red)
sets(Clear, Item.k == null)
condition IsRed "red"
holds(IsRed, Item.k == red)
applies_to(IsRed, Clear)
condition NotOff "not off"
holds(NotOff, Item.f != false)
applies_to(NotOff, Clear)
"#;
    let domain = functions_of(src);
    assert!(domain.skipped.is_empty(), "{:?}", domain.skipped);
    let ts = generated_from(src, "item.rdra", Lang::TypeScript);
    assert!(ts.contains(r#"if (!(item.k === "red")) {"#), "{ts}");
    assert!(ts.contains("if (!(!(item.f === false))) {"), "{ts}");
    let rust = generated_from(src, "item.rdra", Lang::Rust);
    assert!(
        rust.contains("if !(item.k == ::core::option::Option::Some(ItemK::Red)) {"),
        "{rust}"
    );
    assert!(
        rust.contains("if item.f == ::core::option::Option::Some(false) {"),
        "{rust}"
    );
    let go = generated_from(src, "item.rdra", Lang::Go);
    assert!(
        go.contains("if !(item.K != nil && *item.K == ItemKRed) {"),
        "{go}"
    );
    assert!(go.contains("if item.F != nil && !*item.F {"), "{go}");
}

/// G5 (round-2 audit): every target a function is named for (`To<Target>`) is in its
/// `chosen`, and no two cases of a dispatcher take the same states and choices, over every
/// `samples.txt` root and codegen fixture. A target whose lookup failed would be dropped from
/// `chosen` silently, and the dispatcher could not tell the function from its sibling.
#[test]
fn every_choice_a_function_is_named_for_is_chosen() {
    use std::path::{Path, PathBuf};
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut roots: Vec<PathBuf> = std::fs::read_to_string(repo.join("samples.txt"))
        .expect("samples.txt")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| repo.join(l))
        .collect();
    let mut dirs = vec![repo.join("crates/rdra-ish-cli/tests/fixtures/codegen")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("fixture dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rdra") {
                roots.push(path);
            }
        }
    }
    let (mut named, mut cases) = (0, 0);
    for root in &roots {
        let Ok(project) = rdra_ish_core::load_project(std::slice::from_ref(root), None) else {
            continue;
        };
        let Ok(domain) = build(&project.model, Some(&CheckRun::DEFAULT), &|_| None) else {
            continue;
        };
        for f in domain.fns.iter().filter(|f| !f.chosen.is_empty()) {
            named += 1;
            let targets: Vec<String> = f.chosen.iter().map(|c| type_ident(&c.value.wire)).collect();
            let suffix = format!("To{}", targets.join("And"));
            assert!(
                f.name.ends_with(&suffix),
                "{}: {} is named for a target its chosen {targets:?} lacks",
                root.display(),
                f.name
            );
        }
        let key = |c: &ir::DispatchCase| {
            (
                c.states
                    .iter()
                    .map(|s| s.as_ref().map(|(_, _, v)| v.wire.clone()))
                    .collect::<Vec<_>>(),
                c.choice
                    .iter()
                    .map(|(i, v)| (*i, v.wire.clone()))
                    .collect::<Vec<_>>(),
            )
        };
        for d in &domain.dispatchers {
            for (i, a) in d.cases.iter().enumerate() {
                cases += 1;
                for b in &d.cases[i + 1..] {
                    assert_ne!(
                        key(a),
                        key(b),
                        "{}: {} cannot tell {} from {}",
                        root.display(),
                        d.name,
                        a.function,
                        b.function
                    );
                }
            }
        }
    }
    assert!(named > 0 && cases > 0, "no function chose a target");
}

/// The Go output passes staticcheck's default checks on what the printer chooses: a Bool test
/// is `x` or `!x`, never a comparison with a constant (S1002) or `!(!x)` (SA4013), and a
/// generic helper is printed only where something calls it (U1000).
#[test]
fn go_bool_tests_and_helpers_pass_staticcheck() {
    let nullable = r#"
entity Item "Item" {
  id: Int @pk
  f: Bool @null
  g: Bool
}
usecase Make "Make"
usecase Clear "Clear"
creates(Make, Item)
condition NotOff "not off"
holds(NotOff, Item.f != false)
applies_to(NotOff, Clear)
condition GOff "g off"
holds(GOff, Item.g == false)
applies_to(GOff, Clear)
sets(Clear, Item.g == true)
"#;
    for (src, path) in [
        (SRC, "order.rdra"),
        (VOCAB_SRC, "vocab.rdra"),
        (nullable, "item.rdra"),
    ] {
        let go = generated_from(src, path, Lang::Go);
        for bad in ["== true", "== false", "!= true", "!= false", "!(!"] {
            assert!(!go.contains(bad), "{path}: {bad}\n{go}");
        }
        for helper in ["ptrTo", "copyOf", "anyOf", "allOf", "countOf"] {
            if go.contains(&format!("func {helper}[")) {
                assert!(
                    go.matches(&format!("{helper}(")).count() > 0,
                    "{path}: {helper} is printed and not called"
                );
            }
        }
    }
    assert!(generated_from(nullable, "item.rdra", Lang::Go).contains("if item.G {"));
}

/// Both Go probes list their last import group as `gofmt` sorts it, by path, whichever of the
/// service's and the domain's import paths sorts first.
#[test]
fn go_probe_imports_are_sorted_by_path() {
    let model = model_from(SRC);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).unwrap();
    let group = |text: &str| -> Vec<String> {
        let block = text
            .split_once("import (\n")
            .and_then(|(_, rest)| rest.split_once("\n)\n"))
            .expect("an import block")
            .0;
        let last = block.rsplit("\n\n").next().unwrap();
        last.lines()
            .map(|l| l.rsplit('"').nth(1).expect("a quoted path").to_string())
            .collect()
    };
    for service in [
        "example.com/clinic/clinic.Service",
        "example.com/clinic/svc.Service",
    ] {
        let binding = ProbeBinding {
            service: service.to_string(),
            module: "example.com/clinic/domain".to_string(),
            conformance: Some(("svc.New()".to_string(), "traces.txt".to_string())),
            package: None,
            stores: None,
            reads: None,
            http: None,
        };
        let contract = go_port::probe(&domain, &binding).expect("a contract probe");
        let adapter = adapter::probe(Lang::Go, &domain, &binding).expect("an adapter probe");
        for text in [&contract.text, &adapter.text] {
            let paths = group(text);
            assert_eq!(paths.len(), 2, "{text}");
            let mut sorted = paths.clone();
            sorted.sort();
            assert_eq!(paths, sorted, "{text}");
        }
    }
}

/// The unimplemented port stands in only for what the harness drives: an entry point's
/// `Run<Action>` / `run_<action>` / `run<Action>` is the service's to write, so the build still
/// demands it. Rust gives a contract with an entry point no marker.
#[test]
fn the_unimplemented_port_stands_in_for_no_entry_point() {
    let go = generated_from(ENTRY_ONLY_SRC, "entry_only.rdra", Lang::Go);
    assert!(
        go.contains("type UnimplementedConformancePort struct{}"),
        "{go}"
    );
    assert!(
        !go.contains("func (UnimplementedConformancePort) Run"),
        "{go}"
    );
    let ts = generated_from(ENTRY_ONLY_SRC, "entry_only.rdra", Lang::TypeScript);
    let class = ts
        .split_once("export class UnimplementedConformancePort {")
        .and_then(|(_, rest)| rest.split_once("\n}\n"))
        .expect("the class")
        .0;
    assert!(!class.contains("  run"), "{class}");
    let rust = generated_from(ENTRY_ONLY_SRC, "entry_only.rdra", Lang::Rust);
    let model = model_from(ENTRY_ONLY_SRC);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), false, &|_| None).unwrap();
    let port = domain.port.as_ref().expect("a port");
    for c in &port.contracts {
        let marker = format!("pub trait Unimplemented{} {{}}", c.name);
        assert_eq!(rust.contains(&marker), c.entries.is_empty(), "{}", c.name);
    }
    assert!(port.contracts.iter().any(|c| !c.entries.is_empty()));
}

/// A row that step 1 wrote is at step 2 when step 3 runs: the mark step 3 takes says so.
#[test]
fn a_later_step_takes_each_mark_at_the_step_before() {
    let src = r#"
entity Cart "C" {
  id: Int @pk
  st: Enum(open, paid) @default(open)
}
entity Pay "P" { id: Int @pk }
entity Log "L" { id: Int @pk }
relate(Pay, Cart, 1:1)
relate(Log, Pay, N:1)
api CartApi "c"
api PayApi "p"
api LogApi "l"
usecase Mk "m"
creates(Mk, Cart)
usecase Checkout "c"
invokes(Checkout, CartApi)
updates(CartApi, Cart)
transitions(Checkout, Cart.st, open -> paid)
invokes(Checkout, PayApi)
creates(PayApi, Pay)
invokes(Checkout, LogApi)
creates(LogApi, Log)
"#;
    let model = model_from(src);
    let domain = build(&model, Some(&CheckRun::DEFAULT), &|_| None).expect("builds");
    let taken = |name: &str| -> Vec<&str> {
        let f = (domain.fns.iter()).find(|f| f.name == name);
        let f = f.expect("the step has a function");
        f.marks_in.iter().map(|m| m.ty.as_str()).collect()
    };
    assert_eq!(taken("Checkout2"), ["CheckoutCartMark1"]);
    assert_eq!(
        taken("Checkout3"),
        ["CheckoutCartMark2", "CheckoutPayMark2"]
    );
}

/// A step after the first that creates a row starts the run's mark on it: only a row an earlier
/// step wrote has one to advance.
#[test]
fn a_mark_put_names_the_step_the_row_is_at() {
    let text = generated_from(SPLIT_SRC, "split.rdra", Lang::TypeScript);
    let step2 = text
        .split("export const Checkout2Result")
        .nth(1)
        .and_then(|t| t.split("\n};\n").next())
        .expect("the writes of step 2");
    for mark in [
        "entity: \"Cart\", id: r.cart_mark.id, step: 2 }, from: 1 }",
        "entity: \"Pay\", id: r.pay_mark.id, step: 2 }, from: null }",
    ] {
        assert!(step2.contains(mark), "{mark}\n{step2}");
    }
}

/// Three transactions: the cart is written, the payment created, the log created.
const SPLIT_SRC: &str = r#"
entity Cart "cart" {
  id: Int @pk
  st: Enum(open, paid) @default(open) @end(paid)
}
entity Pay "payment" {
  id: Int @pk
  st: Enum(new, ok) @default(new) @end(ok)
}
entity Log "log" { id: Int @pk }
relate(Pay, Cart, N:1)
relate(Log, Pay, N:1)
api CartApi "cart"
api PayApi "payment"
api LogApi "log"
usecase Open "open"
creates(Open, Cart)
usecase Checkout "check out"
invokes(Checkout, CartApi)
updates(CartApi, Cart)
transitions(Checkout, Cart.st, open -> paid)
invokes(Checkout, PayApi)
creates(PayApi, Pay)
invokes(Checkout, LogApi)
creates(LogApi, Log)
"#;

/// An entity with a key to itself has two rows in the traces, so that a row's parent can be
/// another; and one row again when the cap stops the BFS over two.
#[test]
fn the_traces_link_a_row_to_another_of_its_entity() {
    let src = r#"
entity Task "T" { id: Int @pk }
relate(Task, Task, N:1).optional()
usecase Add "a"
creates(Add, Task)
usecase Nest "n"
links(Nest, Task, Task)
"#;
    let model = model_from(src);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let two = conformance::traces(
        &model,
        &domain,
        &Bounds::STATES,
        conformance::DEFAULT_STATES,
        &[],
    )
    .unwrap();
    assert!(two.complete);
    assert_eq!(two.more_rows, " (Task=2)");
    assert!(two.text.contains(" Nest 1 2\n"), "{}", two.text);
    let one = conformance::traces(&model, &domain, &Bounds::STATES, two.explored - 1, &[]).unwrap();
    assert!(one.complete);
    assert_eq!(one.more_rows, "");
    assert!(one.text.contains(" Nest 1 1\n"), "{}", one.text);
}

/// A row the traces seed holds in a `@derived` column no state tracks what its expression gives of
/// the row's other columns, also where those vary from trace to trace: a database computes the
/// column and takes no other value.
#[test]
fn seeded_rows_hold_their_derived_values() {
    let src = r#"
entity Attempt "A" {
  id: Int @pk @generated(identity)
  score: Int @range(0..100)
  bonus: Int @range(0..100)
  passed: Bool @derived(score >= 3)
  total: Int @derived(score + bonus)
  status: Enum(open, used) @default(open)
}
usecase Take "t"
creates(Take, Attempt)
chooses(Take, Attempt.score)
usecase Use "u"
transitions(Use, Attempt.status, open -> used)
condition Passed "p"
holds(Passed, Attempt.passed == true)
applies_to(Passed, Use)
"#;
    let model = model_from(src);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let traces = conformance::traces(
        &model,
        &domain,
        &Bounds::STATES,
        conformance::DEFAULT_STATES,
        &[],
    )
    .unwrap();
    let mut bonuses = std::collections::BTreeSet::new();
    let rows = traces.text.lines().filter(|l| l.starts_with("R Attempt "));
    for row in rows {
        let words: Vec<&str> = row.split(' ').collect();
        let [_, _, _, score, bonus, passed, total, _] = words[..] else {
            panic!("{row}")
        };
        let number = |text: &str| text.parse::<i64>().expect(row);
        assert_eq!(passed, (number(score) >= 3).to_string(), "{row}");
        assert_eq!(number(total), number(score) + number(bonus), "{row}");
        bonuses.insert(bonus);
    }
    assert!(bonuses.len() > 1, "{}", traces.text);
}

const PARENT_SRC: &str = r#"
entity Account "Account" {
  id: Int @pk
  status: Enum(open, frozen) @default(open)
}
entity Note "Note" { id: Int @pk }
relate(Note, Account, N:1)
usecase AddNote "Add a note"
usecase Freeze "Freeze"
creates(AddNote, Note)
transitions(Freeze, Account.status, open -> frozen)
"#;

/// A parent whose state changes nothing but the parameter's type is taken in any state; one a
/// condition reads keeps a function per state.
#[test]
fn a_parent_in_any_state_is_one_function() {
    let domain = functions_of(PARENT_SRC);
    let add: Vec<_> = (domain.fns.iter())
        .filter(|f| f.usecase == "AddNote")
        .collect();
    assert_eq!(add.len(), 1, "{add:?}");
    assert_eq!(add[0].name, "AddNote");
    let account = add[0].rows.iter().find(|r| r.entity == "Account").unwrap();
    assert_eq!((account.ty.as_str(), account.any_state), ("Account", true));
    assert!(domain.dispatchers.iter().all(|d| d.usecase != "AddNote"));

    let guarded = functions_of(&format!(
        "{PARENT_SRC}condition Open \"Open\"\nholds(Open, Account.status == open)\napplies_to(Open, AddNote)\n"
    ));
    let add: Vec<_> = (guarded.fns.iter())
        .filter(|f| f.usecase == "AddNote")
        .collect();
    let types: Vec<_> = add[0].rows.iter().map(|r| r.ty.as_str()).collect();
    assert_eq!(types, ["AccountOpen"]);
}

/// Where the shorter name is a type's, the functions per state keep theirs.
#[test]
fn a_function_per_state_stays_where_the_short_name_is_taken() {
    let domain = functions_of(&PARENT_SRC.replace("AddNote", "Note_"));
    let names: Vec<&str> = domain.fns.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"NoteFromOpen"), "{names:?}");
    assert!(names.contains(&"NoteFromFrozen"), "{names:?}");
}

/// The store numbers a new row whose id the service leaves out, and makes up none for a use case
/// whose caller gives the key.
#[test]
fn a_store_numbers_no_key_the_caller_gives() {
    let src =
        "entity Product \"P\" { sku: String @pk  status: Enum(open, closed) @default(open) }\n\
               usecase Register \"R\"\ncreates(Register, Product)\n\
               usecase Import \"I\"\ncreates(Import, Product)\n\
               usecase Close \"C\"\ntransitions(Close, Product.status, open -> closed)\n";
    let numbering = |src: &str| -> Vec<String> {
        let domain = build_with(&model_from(src), Some(&CheckRun::DEFAULT), true, &|_| None)
            .expect("builds");
        let service = super::service::service(&domain).expect("a service");
        let numbers = service.actions.iter().filter(|a| !a.numbered.is_empty());
        numbers.map(|a| a.method.usecase.clone()).collect()
    };
    assert_eq!(numbering(src), ["Import", "Register"]);
    let given = format!("{src}chooses(Register, Product.sku)\n");
    assert_eq!(numbering(&given), ["Import"]);
}

/// A row is loaded for writing where the call writes or marks it, and every action loads the
/// rows in the same order.
#[test]
fn an_action_tells_the_rows_it_writes_from_those_it_reads() {
    let src = "entity Shelf \"S\" { id: Int @pk  open: Bool @default(true) }\n\
               entity Box \"B\" { id: Int @pk  status: Enum(empty, full) @default(empty) }\n\
               entity Label \"L\" { id: Int @pk }\n\
               relate(Box, Shelf, N:1)\nrelate(Label, Box, N:1)\n\
               usecase Put \"P\"\ncreates(Put, Box)\n\
               usecase Fill \"F\"\ntransitions(Fill, Box.status, empty -> full)\n\
               usecase Tag \"T\"\ncreates(Tag, Label)\n\
               usecase Shut \"X\"\nsets(Shut, Shelf.open == false)\ndeletes(Shut, Box)\n";
    let domain =
        build_with(&model_from(src), Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let service = super::service::service(&domain).expect("a service");
    let written = |usecase: &str| -> Vec<&str> {
        let mut actions = service.actions.iter();
        let action = actions.find(|a| a.method.usecase == usecase).unwrap();
        (service.entities.iter())
            .filter(|e| action.writes(&service, e))
            .map(|e| e.port.entity.as_str())
            .collect()
    };
    assert!(written("Put").is_empty());
    assert!(written("Tag").is_empty());
    assert_eq!(written("Fill"), ["Box"]);
    assert_eq!(written("Shut"), ["Box", "Shelf"]);
    let read = service.entities.iter().filter(|e| e.read);
    let read: Vec<&str> = read.map(|e| e.port.entity.as_str()).collect();
    assert_eq!(read, ["Box", "Shelf"]);
    for a in &service.actions {
        let of = |r: usize| a.fns[0].rows[r].entity.as_str();
        let loaded: Vec<&str> = a.load_order(&service).into_iter().map(of).collect();
        let place = |of: &str| ["Shelf", "Box", "Label"].iter().position(|e| *e == of);
        assert!(loaded.is_sorted_by_key(|e| place(e)), "{loaded:?}");
    }
}

/// The rows whose children a condition needs to stay as many as they were: the parent of a list
/// that may hold no such row, up to the row the action loads, and none for a list that has to hold
/// one.
#[test]
fn an_action_holds_the_parents_of_rows_a_condition_finds_absent() {
    let src = |condition: &str| {
        format!(
            "entity Room \"R\" {{ id: Int @pk  open: Bool @default(true) }}\n\
             entity Booking \"B\" {{ id: Int @pk  status: Enum(held, dropped) @default(held) }}\n\
             relate(Booking, Room, N:1)\n\
             usecase Book \"B\"\ncreates(Book, Booking)\n\
             usecase Drop \"D\"\ntransitions(Drop, Booking.status, held -> dropped)\n\
             usecase Shut \"S\"\nsets(Shut, Room.open == false)\n\
             condition Free \"F\"\nholds(Free, Room.open == true).{condition}\n\
             applies_to(Free, Book)\n"
        )
    };
    let held = |src: &str| -> Vec<String> {
        let domain = build_with(&model_from(src), Some(&CheckRun::DEFAULT), true, &|_| None)
            .expect("builds");
        let service = super::service::service(&domain).expect("a service");
        let held = service.entities.iter().filter(|e| e.hold);
        held.map(|e| e.port.entity.clone()).collect()
    };
    assert_eq!(held(&src("none(Booking.status == held)")), ["Room"]);
    assert!(held(&src("has(Booking.status == held)")).is_empty());
    // The client is not among the rows of the call: its key is a column of one.
    let along = "entity Client \"C\" { id: Int @pk }\n\
                 entity Ask \"A\" { id: Int @pk  status: Enum(new, refused) @default(new) }\n\
                 entity Grant \"G\" { id: Int @pk  status: Enum(given, ended) @default(given) }\n\
                 relate(Ask, Client, N:1)\nrelate(Grant, Client, N:1)\n\
                 usecase Start \"S\"\ncreates(Start, Ask)\n\
                 usecase Give \"G\"\ncreates(Give, Grant)\n\
                 usecase End \"E\"\ntransitions(End, Grant.status, given -> ended)\n\
                 usecase Refuse \"R\"\ntransitions(Refuse, Ask.status, new -> refused)\n\
                 condition Ungranted \"U\"\n\
                 holds(Ungranted, Ask.status == new).along(Ask, Client, Grant).none(Grant.status == given)\n\
                 applies_to(Ungranted, Refuse)\n";
    assert_eq!(held(along), ["Client"]);
}

/// The call that takes the key of a row reaches the commit: the values it gives pass the
/// conditions of the use case, which the function checks first.
#[test]
fn a_call_with_a_taken_key_passes_the_conditions_on_its_values() {
    let taken = |conditions: &[&str]| -> Vec<String> {
        let mut src = r#"
entity Lease "Lease" {
  id: Int @pk
  from: DateTime
  until: DateTime
  seats: Int
  spare: Int @null
}
usecase Issue "Issue"
creates(Issue, Lease)
chooses(Issue, Lease.id)
chooses(Issue, Lease.from)
chooses(Issue, Lease.until)
chooses(Issue, Lease.seats)
chooses(Issue, Lease.spare)
"#
        .to_string();
        for (i, holds) in conditions.iter().enumerate() {
            src.push_str(&format!(
                "condition C{i} \"C{i}\"\nholds(C{i}, {holds})\napplies_to(C{i}, Issue)\n"
            ));
        }
        let model = model_from(&src);
        let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
        let traces = conformance::traces(
            &model,
            &domain,
            &Bounds::STATES,
            conformance::DEFAULT_STATES,
            &[],
        );
        (traces.unwrap().text.lines())
            .filter_map(|l| l.strip_prefix("X NotEnabled Issue "))
            .map(str::to_string)
            .collect()
    };
    let (day1, day2) = ("2026-01-01T00:00:00Z", "2026-01-02T00:00:00Z");
    // The defaults pass, so the call gives them.
    assert_eq!(
        taken(&["Lease.from <= Lease.until"]),
        [format!("1 {day1} {day1} 0 ~")]
    );
    assert_eq!(
        taken(&["Lease.from < Lease.until"]),
        [format!("1 {day1} {day2} 0 ~")]
    );
    assert_eq!(
        taken(&[
            "Lease.from < Lease.until",
            "Lease.seats > 2",
            "Lease.spare < Lease.seats"
        ]),
        [format!("1 {day1} {day2} 3 0")]
    );
    // No value passes, so no call reaches the commit.
    assert!(taken(&["Lease.from < Lease.until", "Lease.until < Lease.from"]).is_empty());
}

/// A model with `DateTime` and no `Date` still emits `$isDate`, which `$isDateTime` calls.
#[test]
fn typescript_emits_is_date_for_date_time_without_date() {
    let ts = generated_from(
        r#"
entity Lease "Lease" {
  id: Int @pk
  until: DateTime
}
usecase Issue "Issue"
creates(Issue, Lease)
chooses(Issue, Lease.until)
"#,
        "lease.rdra",
        Lang::TypeScript,
    );
    assert!(ts.contains("function $isDateTime("), "{ts}");
    assert!(ts.contains("function $isDate("), "{ts}");
}

/// Non-`as const` TypeScript type assertions must not appear in generated domain, store, db, or
/// PBT modules.
#[test]
fn typescript_codegen_avoids_type_assertions() {
    fn non_const_assertions(code: &str) -> Vec<(usize, String)> {
        fn strip_strings(line: &str) -> String {
            let mut out = String::with_capacity(line.len());
            let mut chars = line.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '"' || c == '`' {
                    let quote = c;
                    while let Some(n) = chars.next() {
                        if n == '\\' {
                            let _ = chars.next();
                        } else if n == quote {
                            break;
                        }
                    }
                    out.push(' ');
                } else {
                    out.push(c);
                }
            }
            out
        }
        let mut hits = Vec::new();
        for (idx, line) in code.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//")
                || trimmed.starts_with('*')
                || trimmed.starts_with("/*")
                || trimmed.starts_with("import ")
            {
                continue;
            }
            let stripped = strip_strings(trimmed);
            let code_part = stripped.split("//").next().unwrap_or("");
            let mut rest = code_part;
            while let Some(pos) = rest.find(" as ") {
                let after = &rest[pos + 4..];
                if !after.starts_with("const")
                    || after
                        .as_bytes()
                        .get(5)
                        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    hits.push((idx + 1, trimmed.to_string()));
                    break;
                }
                rest = after;
            }
        }
        hits
    }

    let src = r#"
entity Account "Account" {
  id: Int @pk
  active: Bool @default(true)
}
entity Order "Order" {
  id: Int @pk
  status: Enum(pending, paid, shipped, cancelled) @default(pending)
  total: Money @check(total >= 0)
  paid_at: DateTime @null
  note: String @null
}
entity Shipment "Shipment" {
  id: Int @pk
  status: Enum(packed, sent) @default(packed)
}
entity Tag "Tag" {
  scope: String
  label: String
  @pk(scope, label)
}
relate(Order, Account, N:1)
relate(Shipment, Order, 1:1)
usecase Place "Place"
usecase Pay "Pay"
usecase Ship "Ship"
usecase Send "Send"
usecase Cancel "Cancel"
usecase Purge "Purge"
usecase AttachTag "AttachTag"
api OrderApi "order API"
api ShipmentApi "shipment API"
event EvShipped "shipped"
creates(Place, Order)
chooses(Place, Order.total)
transitions(Pay, Order.status, pending -> paid)
sets(Pay, Order.paid_at == present)
invokes(Ship, OrderApi)
updates(OrderApi, Order)
transitions(Ship, Order.status, paid -> shipped)
invokes(Ship, ShipmentApi)
creates(ShipmentApi, Shipment)
raises(Ship, EvShipped)
triggers(EvShipped, Send)
transitions(Send, Shipment.status, packed -> sent)
transitions(Cancel, Order.status, (pending, paid) -> cancelled)
deletes(Purge, Order)
condition Cancelled "cancelled"
holds(Cancelled, Order.status == cancelled)
applies_to(Cancelled, Purge)
creates(AttachTag, Tag)
chooses(AttachTag, Tag.scope)
chooses(AttachTag, Tag.label)
"#;

    let model = model_from(src);
    let options = Options {
        lang: Lang::TypeScript,
        package: String::new(),
        model_path: "model.rdra".to_string(),
        model_hash: None,
        slice: None,
        version: "0.0.0".to_string(),
        check: CheckStatus::Passed {
            bounds: "test".to_string(),
            run: CheckRun::DEFAULT,
            reached: Default::default(),
        },
        conformance: Some(conformance::DEFAULT_STATES),
        seal: true,
        serde: false,
        asynchronous: false,
        skeletons: true,
        http: false,
        ceilings: Ceilings::default(),
    };
    let generated = generate_all(&model, &options, &|_| None).expect("generates");
    let domain = generated.domain;

    let domain_hits = non_const_assertions(&generated.code);
    assert!(
        domain_hits.is_empty(),
        "domain.ts assertions: {domain_hits:?}"
    );

    let pbt = ts_pbt::generate(&domain, "./domain.ts", "rdra-ish codegen --replay -")
        .expect("pbt generates");
    let pbt_full = format!(
        "{}\n{}",
        pbt.text,
        ts_pbt::runner("./svc.ts", "new service.Service()", "./traces.txt")
    );
    assert!(
        non_const_assertions(&pbt_full).is_empty(),
        "pbt.ts assertions: {:?}",
        non_const_assertions(&pbt_full)
    );

    for (label, stores) in [
        ("memory", skeleton::Stores::Memory),
        (
            "sqlite",
            skeleton::Stores::Database(
                crate::sql::StoreTables::new(&model, crate::sql::Dialect::Sqlite).unwrap(),
            ),
        ),
        (
            "postgres",
            skeleton::Stores::Database(
                crate::sql::StoreTables::new(&model, crate::sql::Dialect::Postgres).unwrap(),
            ),
        ),
    ] {
        let binding = skeleton::SkeletonBinding {
            module: "../domain.ts".to_string(),
            harness: "../domain.ts".to_string(),
            stores,
            ..Default::default()
        };
        for file in skeleton::skeletons(Lang::TypeScript, &domain, &binding) {
            let hits = non_const_assertions(&file.text);
            assert!(
                hits.is_empty(),
                "{label} {} assertions: {hits:?}",
                file.file
            );
        }
    }
}

/// Generated TypeScript avoids redundant user-defined type guards (`$isObject`, `$written`
/// predicate, duplicate predicates on `1:1` ID aliases) and marks generated port/harness/PBT
/// surfaces `readonly`.
#[test]
fn typescript_minimizes_type_guards_and_keeps_generated_surfaces_readonly() {
    let src = r#"
entity Organization "Organization" {
  id: String @pk
}
entity OrgAccount "OrgAccount" {
  id: String @pk
  balance: Money @default(0)
}
relate(OrgAccount, Organization, 1:1).key(id)
usecase SyncOrg "SyncOrg"
creates(SyncOrg, Organization)
usecase CreateAccount "CreateAccount"
creates(CreateAccount, OrgAccount)
sets(CreateAccount, OrgAccount.balance == 0)
"#;
    let model = model_from(src);
    let mut opts = options("readonly_guards.rdra", Lang::TypeScript);
    opts.conformance = Some(conformance::DEFAULT_STATES);
    let ts = generate_all(&model, &opts, &|_| None)
        .expect("generates")
        .code;
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");

    assert!(!ts.contains("$isObject"), "{ts}");
    assert!(
        ts.contains("if (typeof value !== \"object\" || value === null)"),
        "{ts}"
    );
    assert!(
        ts.contains("\"id\" in value ? value[\"id\"] : undefined"),
        "{ts}"
    );
    assert!(
        ts.contains("function $written<T>(type: Readonly<{ parse: (value: unknown) => Result<T, InvalidValue> }>, value: unknown): T"),
        "{ts}"
    );
    assert!(ts.contains("  is: OrganizationId.is,"), "{ts}");
    assert!(!ts.contains("value is OrgAccountId"), "{ts}");
    assert!(ts.contains("  readonly prepareSyncOrg = "), "{ts}");
    assert!(ts.contains("  readonly seed = "), "{ts}");
    assert!(!ts.contains("type $ConfStore"), "{ts}");
    assert!(ts.contains("function $confEmpty(): StoreSnapshot"), "{ts}");
    assert!(
        ts.contains("function $confSeedRow(seed: StoreSnapshot, toks: readonly string[]): Result<StoreSnapshot, string>"),
        "{ts}"
    );

    let pbt = ts_pbt::generate(&domain, "./domain.js", "rdra-ish")
        .expect("pbt")
        .text;
    assert!(
        pbt.contains("export type PbtCoverage = Readonly<{"),
        "{pbt}"
    );
    assert!(pbt.contains("  ran: readonly string[];"), "{pbt}");
    assert!(pbt.contains("  readonly seed = async"), "{pbt}");
    assert!(pbt.contains("  readonly snapshot = async"), "{pbt}");
}

/// Creating a 1:1 shared-PK entity together with a child that points to it reuses the existing
/// ancestor's id for both rows instead of asking the caller for a separate id input.
#[test]
fn shared_pk_child_created_with_grandchild_reuses_ancestor_id() {
    let src = r#"
entity Organization "Organization" {
  id: String @pk
}
entity OrgAccount "OrgAccount" {
  id: String @pk
}
entity OrgStructure "OrgStructure" {
  id: String @pk
}
entity OrgUnit "OrgUnit" {
  id: String @pk
  structure_id: String
}
relate(OrgAccount, Organization, 1:1).key(id)
relate(OrgStructure, OrgAccount, 1:1).key(id)
relate(OrgStructure, OrgUnit, 1:N).key(structure_id)

usecase SyncOrg "SyncOrg"
creates(SyncOrg, Organization)
usecase CreateAccount "CreateAccount"
creates(CreateAccount, OrgAccount)
usecase CreateStructure "CreateStructure"
creates(CreateStructure, OrgStructure)
creates(CreateStructure, OrgUnit)
"#;
    let ts = generated_from(src, "shared_pk.rdra", Lang::TypeScript);
    assert!(!ts.contains("orgStructureId"), "{ts}");
    assert!(ts.contains("structure_id: parentOrgAccount.id"), "{ts}");

    let rs = generated_from(src, "shared_pk.rdra", Lang::Rust);
    assert!(!rs.contains("org_structure_id"), "{rs}");
    assert!(rs.contains("structure_id: parent_org_account.id"), "{rs}");

    let go = generated_from(src, "shared_pk.rdra", Lang::Go);
    assert!(!go.contains("orgStructureId"), "{go}");
    assert!(go.contains("StructureId: parentOrgAccount.Id"), "{go}");
}

/// Raising an event on a newly created 1:1 shared-PK row populates the event's id from the
/// parent row instead of failing for lack of a caller id input.
#[test]
fn shared_pk_created_row_can_raise_event() {
    let src = r#"
entity Organization "Organization" {
  id: String @pk
}
entity OrgAccount "OrgAccount" {
  id: String @pk
}
relate(OrgAccount, Organization, 1:1).key(id)
event AccountCreated "AccountCreated"
usecase SyncOrg "SyncOrg"
creates(SyncOrg, Organization)
usecase CreateAccount "CreateAccount"
creates(CreateAccount, OrgAccount)
raises(CreateAccount, AccountCreated)
usecase Notify "Notify"
triggers(AccountCreated, Notify)
updates(Notify, OrgAccount)
"#;
    let model = model_from(src);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    assert!(
        domain.skipped.is_empty(),
        "unexpected skipped use cases: {:?}",
        domain.skipped
    );
    let ts = generated_from(src, "shared_pk_event.rdra", Lang::TypeScript);
    assert!(ts.contains("function createAccount("), "{ts}");
}

/// Conformance traces and replay resolve chained 1:1 shared primary keys (and FKs pointing to
/// them) to the root parent's key rather than synthetic per-entity slot ids.
#[test]
fn shared_pk_conformance_traces_and_replay_use_parent_key() {
    let src = r#"
entity Organization "Organization" {
  id: String @pk
}
entity OrgAccount "OrgAccount" {
  id: String @pk
  status: Enum(active, suspended) @default(active)
}
entity OrgStructure "OrgStructure" {
  id: String @pk
  layout: Enum(flat, grouped) @default(flat)
}
entity OrgUnit "OrgUnit" {
  id: String @pk
  structure_id: String
}
relate(OrgAccount, Organization, 1:1).key(id)
relate(OrgStructure, OrgAccount, 1:1).key(id)
relate(OrgStructure, OrgUnit, 1:N).key(structure_id)

usecase SyncOrg "SyncOrg"
creates(SyncOrg, Organization)
usecase CreateAccount "CreateAccount"
creates(CreateAccount, OrgAccount)
usecase SuspendAccount "SuspendAccount"
transitions(SuspendAccount, OrgAccount.status, active -> suspended)
usecase CreateStructure "CreateStructure"
creates(CreateStructure, OrgStructure)
creates(CreateStructure, OrgUnit)
usecase DeleteStructure "DeleteStructure"
deletes(DeleteStructure, OrgUnit)
deletes(DeleteStructure, OrgStructure)
"#;
    let model = model_from(src);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let traces = conformance::traces(
        &model,
        &domain,
        &Bounds::STATES,
        conformance::DEFAULT_STATES,
        &[],
    )
    .expect("traces");
    let org_id = traces
        .text
        .lines()
        .find_map(|l| l.strip_prefix("A Organization "))
        .and_then(|rest| rest.split_whitespace().next())
        .expect("Organization row in traces");
    let acc_ids: Vec<&str> = traces
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("A OrgAccount "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert!(!acc_ids.is_empty(), "{}", traces.text);
    assert!(
        acc_ids.iter().all(|id| *id == org_id),
        "OrgAccount ids {acc_ids:?} did not match Organization id {org_id}\n{}",
        traces.text
    );
    let struct_ids: Vec<&str> = traces
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("A OrgStructure "))
        .filter_map(|rest| rest.split_whitespace().next())
        .collect();
    assert!(!struct_ids.is_empty(), "{}", traces.text);
    assert!(
        struct_ids.iter().all(|id| *id == org_id),
        "OrgStructure ids {struct_ids:?} did not match Organization id {org_id}\n{}",
        traces.text
    );
    let unit_structure_ids: Vec<&str> = traces
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("A OrgUnit "))
        .filter_map(|rest| {
            rest.split_whitespace()
                .find_map(|tok| tok.strip_prefix("structure_id="))
        })
        .collect();
    assert!(!unit_structure_ids.is_empty(), "{}", traces.text);
    assert!(
        unit_structure_ids.iter().all(|id| *id == org_id),
        "OrgUnit.structure_id values {unit_structure_ids:?} did not match Organization id {org_id}\n{}",
        traces.text
    );

    let replayed = conformance::replay::replay(&model, &domain, &traces.text).expect("replay");
    assert_eq!(
        replayed.verdict,
        conformance::replay::Verdict::Service,
        "{}",
        replayed.lines.join("\n")
    );
}

/// Generated Go keeps enum `Valid()` pure (a `switch` over constants, independent of the
/// exported mutable `<Enum>Values` slice) and defensively copies nullable pointers passed into
/// transition functions as inputs or read from flat entity records so sealed states and results
/// never alias caller-owned pointers.
#[test]
fn go_transitions_copy_nullable_pointers_and_enum_valid_uses_switch() {
    let src = r#"
variation Method "Method" {
  card "Card"
  bank "Bank"
}

entity Customer "Customer" {
  id: Int @pk
  memo: String @null
}

entity Order "Order" {
  id: Int @pk
  customer_id: Int
  status: Enum(pending, paid)
  method: Method
  note: String @null
  memo: String @null
}

relate(Customer, Order, 1:N).key(customer_id)

usecase CreateCustomer "CreateCustomer"
creates(CreateCustomer, Customer)
chooses(CreateCustomer, Customer.memo)

usecase PlaceOrder "PlaceOrder"
creates(PlaceOrder, Order)
sets(PlaceOrder, Order.status == pending)
sets(PlaceOrder, Order.memo == Customer.memo)
chooses(PlaceOrder, Order.method)
chooses(PlaceOrder, Order.note)

usecase PayOrder "PayOrder"
transitions(PayOrder, Order.status, pending -> paid)
"#;
    let go = generated_from(src, "go_purity.rdra", Lang::Go);

    assert!(
        go.contains("func (v Method) Valid() bool {\n\tswitch v {\n\tcase MethodCard, MethodBank:\n\t\treturn true\n\t}\n\treturn false\n}"),
        "{go}"
    );
    assert!(
        go.contains("func (v OrderStatus) Valid() bool {\n\tswitch v {\n\tcase OrderStatusPending, OrderStatusPaid:\n\t\treturn true\n\t}\n\treturn false\n}"),
        "{go}"
    );
    assert!(!go.contains("range MethodValues"), "{go}");
    assert!(!go.contains("range OrderStatusValues"), "{go}");

    assert!(
        go.contains("copyOf(customerMemo)"),
        "nullable input into flat entity must be copied:\n{go}"
    );
    assert!(
        go.contains("note: copyOf(orderNote)"),
        "nullable input into sealed state must be copied:\n{go}"
    );
    assert!(
        go.contains("memo: copyOf(parentCustomer.Memo)"),
        "nullable field copied from flat entity into sealed state must be copied:\n{go}"
    );
    assert!(
        !go.contains("copyOf(order.Note())") && !go.contains("copyOf(order.Memo())"),
        "sealed state getters already copy nullable pointers and must not be double-wrapped:\n{go}"
    );
}

#[test]
fn rust_codegen_checked_arithmetic_and_pure_harness() {
    let src = r#"
entity Product "Product" {
  id: Int @pk
  stock: Int @default(0)
  status: Enum(open, closed) @default(open)
}
entity Line "Line" {
  id: Int @pk
  qty: Int
}
entity Delivery "Delivery" {
  id: Int @pk
  qty: Int
}
relate(Line, Product, N:1)
relate(Delivery, Product, N:1)
usecase AddProduct "Add product"
usecase Place "Place"
usecase Receive "Receive"
usecase Bump "Bump"
creates(AddProduct, Product)
chooses(AddProduct, Product.stock)
creates(Place, Line)
chooses(Place, Line.qty)
updates(Place, Product)
sets(Place, Product.stock == Product.stock - Line.qty)
creates(Receive, Delivery)
chooses(Receive, Delivery.qty)
updates(Receive, Product)
sets(Receive, Product.stock == Product.stock + Delivery.qty)
updates(Bump, Product)
sets(Bump, Product.stock == Product.stock + 1)
"#;
    let model = model_from(src);
    let mut opts = options("shop.rdra", Lang::Rust);
    opts.conformance = Some(conformance::DEFAULT_STATES);
    let rs = generate_all(&model, &opts, &|_| None)
        .expect("generates")
        .code;
    assert!(
        rs.contains("i64::checked_sub("),
        "expected checked_sub in amount guard:\n{rs}"
    );
    assert!(
        rs.contains("i64::checked_add("),
        "expected checked_add in amount guard:\n{rs}"
    );
    assert!(
        rs.contains("i64::saturating_sub("),
        "expected saturating_sub in amount update:\n{rs}"
    );
    assert!(
        rs.contains("i64::saturating_add("),
        "expected saturating_add in amount update:\n{rs}"
    );
    assert!(
        rs.contains(
            "fn conf_seed_row(seed: &StoreSnapshot, toks: &[&str]) -> ::core::result::Result<StoreSnapshot, ::std::string::String>"
        ),
        "expected pure conf_seed_row signature:\n{rs}"
    );
    assert!(
        rs.contains("static CATCHING: ::core::cell::Cell<bool>"),
        "expected thread-local CATCHING guard in conf_catch:\n{rs}"
    );

    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let pbt = rust_pbt::generate(&domain, "domain", "rdra-ish")
        .expect("pbt")
        .text;
    assert!(
        !pbt.contains("pub gone:"),
        "ModelPort::gone should be private:\n{pbt}"
    );
    assert!(
        !pbt.contains(".lock().unwrap()"),
        "generated Rust PBT harness should recover poisoned mutexes:\n{pbt}"
    );
    assert!(
        !pbt.contains("as_nanos() as u64"),
        "generated Rust PBT default seed should not use lossy `as u64` cast:\n{pbt}"
    );
}

/// The rows' ids are values of their key's type, in its range, that fit its column.
#[test]
fn row_ids_fit_the_type_and_the_range_of_the_key() {
    let first = |key: &str| {
        let model = model_from(&format!(
            "entity E \"E\" {{\n  k: {key} @pk\n  s: Enum(a, b) @default(a)\n}}\nusecase Add \"Add\"\ncreates(Add, E)\n"
        ));
        let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
        let ids = domain.port.expect("a port").entities[0].ids;
        assert_eq!(ids.slot(&ids.at(1), 2), Some(1), "{key}");
        ids.at(0)
    };
    for (key, id) in [
        ("Int", "1"),
        ("Int @range(20..90)", "20"),
        ("Decimal(3, 2)", "0.01"),
        ("Decimal(3, 2) @range(1..9)", "1.00"),
        ("Decimal(3, 2) @range(5..9)", "5.00"),
        ("Decimal(10, 2) @range(5..90)", "5"),
        ("Date", "2100-01-11"),
        ("DateTime", "2100-01-11T00:00:00Z"),
        ("String(4..9)", "0001"),
        (
            "String @format(uuid)",
            "00000001-0000-4000-8000-000000000000",
        ),
        ("String @format(ulid)", "00000000000000000000000001"),
        ("String(5..9) @format(base64)", "00000001"),
    ] {
        assert_eq!(first(key), id, "{key}");
    }
}

/// A commit writes a row before those whose keys name it and deletes it after them, whatever
/// their names. One that a cascade would delete comes after the delete, unless it moves away.
#[test]
fn a_commit_writes_rows_in_the_order_of_their_foreign_keys() {
    let commit = |keys: &str, usecase: &str| -> Vec<String> {
        let domain = functions_of(&format!(
            r#"
entity Order "Order" {{ id: Int @pk  item_id: Int @null }}
entity Item "Item" {{ id: Int @pk  order_id: Int }}
entity Batch "Batch" {{ id: Int @pk  item_id: Int }}
relate(Item, Order, N:1).key(order_id)
relate(Batch, Item, N:1).key(item_id)
{keys}
{usecase}
"#
        ));
        let model = writes::model(&domain);
        let items = writes::items(&domain, &model, &domain.fns[0]);
        items
            .iter()
            .map(|i| match i {
                writes::Item::Put { stored, .. } | writes::Item::Delete { stored, .. } => {
                    model.stored[*stored].entity.to_string()
                }
                _ => panic!("rows alone"),
            })
            .collect()
    };
    let all = |verb: &str| {
        let lines = ["Order", "Item", "Batch"].map(|e| format!("{verb}(U, {e})\n"));
        format!("usecase U \"U\"\n{}", lines.concat())
    };
    assert_eq!(commit("", &all("creates")), ["Order", "Item", "Batch"]);
    assert_eq!(commit("", &all("deletes")), ["Batch", "Item", "Order"]);
    let two = "usecase U \"U\"\ncreates(U, Order)\ncreates(U, Item)";
    let circle = "relate(Order, Item, N:1).key(item_id).optional()";
    assert_eq!(commit(circle, two), ["Item", "Order"]);
    let cascade = r#"
entity Cart "Cart" { id: Int @pk }
entity Bag "Bag" { id: Int @pk  cart_id: Int @null  n: Int }
relate(Bag, Cart, N:1).key(cart_id).optional().on_delete(cascade)"#;
    let sell = "usecase U \"U\"\ndeletes(U, Cart)\nsets(U, Bag.n == 1)";
    assert_eq!(commit(cascade, sell), ["Cart", "Bag"]);
    let leave = "usecase U \"U\"\ndeletes(U, Cart)\nunlinks(U, Bag, Cart)";
    assert_eq!(commit(cascade, leave), ["Bag", "Cart"]);
}

/// Each update adds 1 to a `@version` column that starts at 1, with no input for it and no
/// ceiling. The lifecycle holds the column only where a rule reads it.
#[test]
fn each_update_adds_one_to_the_version() {
    use super::ir::{Assigned, Lit, OutKind};
    let model = r#"
entity Doc "D" { id: Int @pk  title: String  version: Int @version }
usecase Write "w"
usecase Rename "r"
creates(Write, Doc)
updates(Rename, Doc)
chooses(Rename, Doc.title)
"#;
    let version = |domain: &DomainModel, usecase: &str| {
        let f = domain.fns.iter().find(|f| f.usecase == usecase).unwrap();
        assert!(f.inputs.iter().all(|i| !i.name.contains("version")));
        let OutKind::Row { fields, .. } = &f.outputs[0].kind else {
            panic!("a row is written");
        };
        let of = fields.iter().find(|(f, _)| f.wire == "version").unwrap();
        (of.1.clone(), f.conditions.len())
    };
    let domain = functions_of(model);
    let (start, _) = version(&domain, "Write");
    assert!(
        matches!(
            start,
            Assigned::Lit {
                lit: Lit::Int(1),
                ..
            }
        ),
        "{start:?}"
    );
    let (next, conditions) = version(&domain, "Rename");
    assert!(matches!(next, Assigned::Sum { k: 1, .. }), "{next:?}");
    assert_eq!(conditions, 0);
    let read = format!("{model}property P \"p\" unchanged(Doc.version)\n");
    let (next, conditions) = version(&functions_of(&read), "Rename");
    assert!(matches!(next, Assigned::Sum { k: 1, .. }), "{next:?}");
    assert_eq!(
        conditions, 1,
        "a number the lifecycle holds stays within what it explored"
    );
}

/// The traces call a use case with the version its row holds, which counts its updates, and once
/// with another version, which is refused by the condition that compares them.
#[test]
fn the_traces_try_an_older_version_of_a_row() {
    let model = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/seen_version.rdra");
    let model = model_from(model);
    let domain = build_with(&model, Some(&CheckRun::DEFAULT), true, &|_| None).expect("builds");
    let states = conformance::DEFAULT_STATES;
    let traces = conformance::traces(&model, &domain, &Bounds::STATES, states, &[]).unwrap();
    let lines = |start: &str| traces.text.lines().filter(|l| l.starts_with(start)).count();
    assert!(lines("X Rejected Rename") > 0, "{}", traces.text);
    assert!(lines("X Rejected Drop") > 0, "{}", traces.text);
}

/// The version of the row the use case loads is at hand where the service gives its values, and
/// always fits. So the version is an argument of the call, and the comment says which to pass.
#[test]
fn a_seen_version_is_an_argument_of_the_call() {
    let src = include_str!("../../../rdra-ish-cli/tests/fixtures/codegen/seen_version.rdra");
    for (lang, rename, values) in [
        (
            Lang::TypeScript,
            "args: Readonly<{ doc: DocId; docVersion: number }>, values:",
            "export type RenameValues = Readonly<{\n  /** Written to doc.title. Checked by Length_Doc_title (Doc.title has from 1 to 50 characters). */\n  docTitle: string;\n}>;",
        ),
        (
            Lang::Rust,
            "doc: DocId, doc_version: i64, values:",
            "pub struct RenameValues {\n    /// Written to doc.title. Checked by Length_Doc_title (Doc.title has from 1 to 50 characters).\n    pub doc_title: ::std::string::String,\n}",
        ),
        (
            Lang::Go,
            "doc DocId, docVersion int64, values func",
            "type RenameValues struct {\n\tdocTitle string\n}",
        ),
    ] {
        let options = Options {
            skeletons: true,
            ..options("seen_version.rdra", lang)
        };
        let code = generate(&model_from(src), &options, &|_| None).expect("generates");
        assert!(code.contains(rename), "{lang:?}: {code}");
        assert!(code.contains(values), "{lang:?}: {code}");
        // Nothing else is open in Drop.
        assert!(!code.contains("DropValues"), "{lang:?}");
        let says = "is the version of Doc that the caller was shown: take it from the request.";
        assert!(code.contains(says), "{lang:?}");
    }
}
