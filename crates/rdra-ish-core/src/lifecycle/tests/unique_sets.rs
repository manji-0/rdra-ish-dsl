//! `@unique` column sets, composite `@pk`s and N:M junction pairs: `Unique_<E>_<cols>`, which
//! two present rows break by agreeing on every column of the set.

use super::*;
use crate::lifecycle::{Trace, UncheckedReason};

/// The trace of the `Unique_*` violation named `name`, if `check` at two slots finds one.
fn violation(src: &str, name: &str) -> Option<Trace> {
    let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    d.diags.into_iter().find_map(|x| match x.diag {
        StateDiag::ConstraintViolated { name: n, trace, .. } if n == name => Some(trace),
        _ => None,
    })
}

/// Every finding of `check` at one slot that names a `Unique_*` rule, its violation or its
/// `Vacuous_` warning.
fn unique_findings_at_one_slot(src: &str) -> Vec<String> {
    derive(&model_from(src))
        .diags
        .iter()
        .map(|x| x.diag.name(&[]))
        .filter(|n| n.contains("Unique_"))
        .collect()
}

const SINGLE: &str = r#"
entity Booking "予約" { id: Int @pk  slot: Enum(am, pm) @unique @default(pm) }
usecase BookAm "午前予約"
creates(BookAm, Booking)
sets(BookAm, Booking.slot == am)
"#;

const COMPOSITE: &str = r#"
entity Room "部屋" { id: Int @pk  open: Bool @default(true) }
entity Booking "予約" {
  id: Int @pk
  slot: Enum(am, pm) @default(pm)
  @unique(room_id, slot)
}
relate(Booking, Room, N:1)
usecase Book "予約"
creates(Book, Booking)
sets(Book, Booking.slot == am)
"#;

const JUNCTION: &str = r#"
entity Student "学生" { id: Int @pk  active: Bool @default(true) }
entity Course "科目" { id: Int @pk  open: Bool @default(true) }
entity Enrollment "履修" { id: Int @pk  status: Enum(on, off) @default(on) }
relate(Student, Course, N:M).via(Enrollment)
usecase Enroll "履修登録"
creates(Enroll, Enrollment)
"#;

#[test]
fn two_rows_at_one_unique_enum_value_break_the_column() {
    let trace = violation(SINGLE, "Unique_Booking_slot").expect("violated at two slots");
    assert_eq!(trace.steps.len(), 2, "two BookAm runs: {trace:?}");
}

#[test]
fn two_bookings_of_one_room_and_slot_break_the_composite_set() {
    let trace = violation(COMPOSITE, "Unique_Booking_room_id_slot").expect("double booking");
    assert_eq!(trace.steps.len(), 2, "{trace:?}");
}

#[test]
fn a_junction_holding_one_pair_twice_breaks_its_key() {
    let trace =
        violation(JUNCTION, "Unique_Enrollment_course_id_student_id").expect("same pair twice");
    assert_eq!(trace.steps.len(), 2, "{trace:?}");
}

/// The guard a user adds to fix each: the parent the use case binds has no row at the value.
#[test]
fn a_guard_that_keeps_the_pair_free_holds() {
    let composite = format!(
        "{COMPOSITE}condition AmFree \"午前が空いている部屋\"\n\
         holds(AmFree, Room.open == true).none(Booking.slot == am)\n\
         applies_to(AmFree, Book)\n"
    );
    assert!(violation(&composite, "Unique_Booking_room_id_slot").is_none());
    let junction = format!(
        "{JUNCTION}condition NotYet \"未履修\"\n\
         holds(NotYet, Student.active == true, Course.open == true).none(Enrollment)\n\
         applies_to(NotYet, Enroll)\n"
    );
    assert!(violation(&junction, "Unique_Enrollment_course_id_student_id").is_none());
}

/// At one slot per entity there are no two rows: the rule holds and, like the 1:1
/// `Unique_*`, has no premise there, so it draws no `Vacuous_` warning either.
#[test]
fn at_one_slot_the_rule_holds_without_a_vacuity_warning() {
    for src in [SINGLE, COMPOSITE, JUNCTION] {
        assert_eq!(
            unique_findings_at_one_slot(src),
            Vec::<String>::new(),
            "{src}"
        );
    }
}

/// An unset optional column exempts the row, as SQL's NULLs are distinct: two rows with no
/// seat break nothing, two rows at seat 1 do.
#[test]
fn a_null_column_exempts_the_row() {
    let src = |sets: &str| {
        format!(
            "entity Ticket \"券\" {{ id: Int @pk  seat: Int @null @unique }}\n\
             usecase Issue \"発行\"\ncreates(Issue, Ticket)\n{sets}\n\
             forbidden(Ticket, seat > 3)\n"
        )
    };
    assert!(violation(&src(""), "Unique_Ticket_seat").is_none());
    assert!(violation(&src("sets(Issue, Ticket.seat == 1)"), "Unique_Ticket_seat").is_some());
}

/// A column whose value the lifecycle does not hold, such as a `String` (or a nullable one,
/// held as null or present), gives no rule: equal presence is no equal value.
#[test]
fn a_set_with_a_column_the_lifecycle_does_not_hold_is_not_checked() {
    let src = "entity Member \"会員\" { id: Int @pk  email: String @null @unique @default(uuid())  rank: Enum(a, b) @default(a)  @unique(email, rank) }\n\
               usecase Join \"入会\"\ncreates(Join, Member)\n";
    let ts = system_from(src, Bounds::VERIFY);
    let names: Vec<&str> = ts.invariants().iter().map(|i| i.name.as_str()).collect();
    assert!(!names.iter().any(|n| n.starts_with("Unique_")), "{names:?}");
}

/// A declared set on an entity with a `@soft_delete` column is a partial index over live rows:
/// two live rows break it, and a row marked as deleted, or deleted, frees its value.
#[test]
fn a_set_on_a_soft_deleted_entity_holds_among_live_rows() {
    let src = |marker: &str, retire: &str| {
        format!(
            "entity Booking \"予約\" {{ id: Int @pk  slot: Enum(am, pm) @unique  {marker} }}\n\
             usecase Book \"予約\"\ncreates(Book, Booking)\n\
             condition Free \"空き\"\nholds(Free, Booking.slot == am)\n{retire}"
        )
    };
    for (marker, mark) in [
        (
            "deleted_at: DateTime @null @soft_delete",
            "Booking.deleted_at == present",
        ),
        (
            "is_deleted: Bool @default(false) @soft_delete",
            "Booking.is_deleted == true",
        ),
    ] {
        let trace = violation(&src(marker, ""), "Unique_Booking_slot").expect("two live rows");
        assert_eq!(trace.steps.len(), 2, "{trace:?}");
        // Every row is created already marked: no two live rows ever exist.
        let marked = src(marker, &format!("sets(Book, {mark})\n"));
        assert_eq!(unique_rules(&marked), ["Unique_Booking_slot"]);
        assert!(
            violation(&marked, "Unique_Booking_slot").is_none(),
            "{mark}"
        );
    }
}

/// A variation column no rule names is held for the set, so two rows of one value break it. A
/// set that also has a `String` stays the database's.
#[test]
fn a_variation_column_only_the_set_names_is_checked() {
    let src = |set: &str| {
        format!(
            "variation Plan \"プラン\" {{ free paid }}\n\
             entity Slot \"枠\" {{ id: Int @pk  code: String  plan: Plan  {set} }}\n\
             usecase Open \"開設\"\ncreates(Open, Slot)\n"
        )
    };
    assert!(violation(&src("@unique(plan)"), "Unique_Slot_plan").is_some());
    assert_eq!(
        unique_rules(&src("@unique(plan, code)")),
        Vec::<String>::new()
    );
    let key = src("")
        .replace("id: Int @pk", "")
        .replace("plan: Plan", "plan: Plan @pk");
    assert!(violation(&key, "Unique_Slot_plan").is_some());
}

/// Rows no use case creates all start at the base values. Where no step writes the set, they
/// stay as the database holds them, and the set gives no rule; a step that writes it does.
#[test]
fn a_declared_set_no_step_writes_on_pre_existing_rows_is_not_checked() {
    let day = "entity Day \"曜日\" { id: Int @pk  day: Enum(mon, tue) @unique  open: Bool @default(true) }\n\
               usecase Close \"休業\"\nsets(Close, Day.open == false)\n";
    assert_eq!(unique_rules(day), Vec::<String>::new());
    let moved = format!("{day}sets(Close, Day.day == tue)\n");
    assert_eq!(unique_rules(&moved), ["Unique_Day_day"]);
}

/// The names of the `Unique_*` rules of `src`.
fn unique_rules(src: &str) -> Vec<String> {
    let ts = system_from(src, Bounds::VERIFY);
    let names = ts.invariants().iter().map(|i| i.name.clone());
    names.filter(|n| n.starts_with("Unique_")).collect()
}

/// A link entity whose key is its two owners, with `extra` in its body.
fn link_entity(extra: &str) -> String {
    format!(
        "entity Student \"学生\" {{ id: Int @pk }}\nentity Course \"科目\" {{ id: Int @pk }}\n\
         entity Enrollment \"履修\" {{ student_id: Int  course_id: Int  {extra} }}\n\
         relate(Enrollment, Student, N:1).key(student_id)\n\
         relate(Enrollment, Course, N:1).key(course_id)\n\
         usecase Enroll \"履修登録\"\ncreates(Enroll, Enrollment)\n"
    )
}

#[test]
fn two_rows_at_one_composite_primary_key_break_it() {
    let src = link_entity("@pk(student_id, course_id)");
    let trace = violation(&src, "Unique_Enrollment_student_id_course_id").expect("violated");
    assert_eq!(trace.steps.len(), 2, "two Enroll runs: {trace:?}");
    assert_eq!(unique_findings_at_one_slot(&src), Vec::<String>::new());
}

/// A guard that keeps the key free holds the rule, as it does for a `@unique` set.
#[test]
fn a_guard_that_keeps_a_composite_primary_key_free_holds_it() {
    let src = COMPOSITE
        .replace("  id: Int @pk\n", "")
        .replace("@unique(room_id, slot)", "@pk(room_id, slot)");
    let name = "Unique_Booking_room_id_slot";
    assert!(violation(&src, name).is_some());
    let guarded = format!(
        "{src}condition AmFree \"空き\"\n\
         holds(AmFree, Room.open == true).none(Booking.slot == am)\napplies_to(AmFree, Book)\n"
    );
    assert_eq!(unique_rules(&guarded), [name]);
    assert!(violation(&guarded, name).is_none());
}

/// A primary key over the columns of another checked set gives no second rule, in any column
/// order: a declared set, a junction pair, and a 1:1 key keep the rule and the name they have.
#[test]
fn a_primary_key_over_an_already_checked_set_adds_no_rule() {
    let declared = link_entity("@unique(course_id, student_id)  @pk(student_id, course_id)");
    assert_eq!(
        unique_rules(&declared),
        ["Unique_Enrollment_course_id_student_id"]
    );
    let junction = format!(
        "{}relate(Student, Course, N:M).via(Enrollment)\n",
        link_entity("@pk(student_id, course_id)")
    );
    assert_eq!(
        unique_rules(&junction),
        ["Unique_Enrollment_course_id_student_id"]
    );
    let one_to_one = "entity Bin \"棚\" { site: Int  shelf: Int  @pk(site, shelf) }\n\
         entity Stock \"在庫\" { site: Int  shelf: Int  @pk(site, shelf) }\n\
         relate(Stock, Bin, 1:1).key(site, shelf)\n\
         usecase Put \"置く\"\ncreates(Put, Stock)\n";
    assert_eq!(unique_rules(one_to_one), ["Unique_Stock_Bin"]);
}

/// A primary key covers the soft-deleted rows too, so it is checked where a declared set,
/// a partial index over live rows, is not, also when both name the same columns.
#[test]
fn a_composite_primary_key_on_a_soft_deleted_entity_is_checked() {
    let set = "deleted_at: DateTime @null @soft_delete  @pk(student_id, course_id)";
    for src in [
        link_entity(set),
        link_entity(&format!("{set}  @unique(student_id, course_id)")),
    ] {
        assert!(violation(&src, "Unique_Enrollment_student_id_course_id").is_some());
    }
}

/// A one-column key that is an Enum or an N:1 foreign key is checked as a composite one is: two
/// lines of one order share `order_id`. A 1:1 key keeps its own rule.
#[test]
fn two_rows_at_one_single_column_primary_key_break_it() {
    let slot = SINGLE
        .replace("id: Int @pk  ", "")
        .replace("@unique", "@pk");
    assert!(violation(&slot, "Unique_Booking_slot").is_some());
    let line = |cardinality: &str| {
        format!(
            "entity Order \"注文\" {{ id: Int @pk }}\nentity Line \"明細\" {{ order_id: Int @pk }}\n\
             relate(Line, Order, {cardinality}).key(order_id)\n\
             usecase Add \"追加\"\ncreates(Add, Line)\n"
        )
    };
    assert!(violation(&line("N:1"), "Unique_Line_order_id").is_some());
    assert_eq!(unique_rules(&line("1:1")), ["Unique_Line_Order"]);
}

/// A key with a `String` or a number is the database's, also where a rule compares the number:
/// every created row starts at its base value, which says nothing about the key it will get.
#[test]
fn a_primary_key_with_a_string_or_a_number_is_not_checked() {
    for src in [
        link_entity("room: String  @pk(student_id, room)"),
        link_entity("no: Int  @pk(student_id, no)") + "forbidden(Enrollment, no > 3)\n",
        link_entity("id: Int @pk") + "forbidden(Enrollment, id > 3)\n",
    ] {
        assert_eq!(unique_rules(&src), Vec::<String>::new(), "{src}");
    }
}

/// A number every creating use case sets to a literal is the key the row gets, so two runs share
/// it. A line number is told apart by its new parent. One creator that does not set it, or sets
/// it under a condition, leaves the key unknown.
#[test]
fn a_primary_key_every_creator_sets_to_a_literal_is_checked() {
    let ledger = "entity Ledger \"台帳\" { id: Int @pk  open: Bool @default(true) }\n\
                  usecase Open \"開設\"\ncreates(Open, Ledger)\nsets(Open, Ledger.id == 1)\n";
    let trace = violation(ledger, "Unique_Ledger_id").expect("violated");
    assert_eq!(trace.steps.len(), 2, "two Open runs: {trace:?}");
    // `@generated` says how a key is made where the model does not: a literal still counts.
    let marked = ledger.replace("@pk", "@pk @generated(identity)");
    assert!(violation(&marked, "Unique_Ledger_id").is_some());

    let line = "entity Slip \"伝票\" { id: Int @pk }\n\
                entity Line \"明細\" { slip_id: Int @pk(slip_id, no)  no: Int }\n\
                relate(Line, Slip, N:1).key(slip_id)\nusecase File \"起票\"\n\
                creates(File, Slip)\ncreates(File, Line)\nsets(File, Line.no == 1)\n";
    assert_eq!(unique_rules(line), ["Unique_Line_slip_id_no"]);
    assert!(violation(line, "Unique_Line_slip_id_no").is_none());
    let more = format!("{line}usecase Add \"追加\"\ncreates(Add, Line)\nsets(Add, Line.no == 1)\n");
    assert!(violation(&more, "Unique_Line_slip_id_no").is_some());

    let import = "usecase Import \"取込\"\ncreates(Import, Ledger)\n";
    assert_eq!(
        unique_rules(&format!("{ledger}{import}")),
        Vec::<String>::new()
    );
}

/// A `@unique` number that a rule compares and no creating use case sets reads as 0 in every new
/// row, which is no clash. A `@default`, or a value from each creator, is one.
#[test]
fn a_unique_number_no_creator_sets_is_not_checked() {
    let ticket = |column: &str, more: &str| {
        format!(
            "entity Ticket \"券\" {{ id: Int @pk  code: Int {column} }}\n\
             usecase Draw \"発券\"\ncreates(Draw, Ticket)\nforbidden(Ticket, code > 4)\n{more}"
        )
    };
    assert_eq!(unique_rules(&ticket("@unique", "")), Vec::<String>::new());
    let set = "sets(Draw, Ticket.code == 2)\n";
    for src in [ticket("@unique @default(1)", ""), ticket("@unique", set)] {
        assert!(violation(&src, "Unique_Ticket_code").is_some(), "{src}");
    }
    let second = format!("{set}usecase Import \"取込\"\ncreates(Import, Ticket)\n");
    assert_eq!(
        unique_rules(&ticket("@unique", &second)),
        Vec::<String>::new()
    );
    // Under a filter, a step that sets the number counts too: the row may enter the filter there.
    let filtered = "unique(Ticket, code).where(open == true)\n";
    let column = "open: Bool @default(true)";
    assert_eq!(
        unique_rules(&ticket(column, filtered)),
        Vec::<String>::new()
    );
    let number = format!("{filtered}usecase Number \"採番\"\nsets(Number, Ticket.code == 2)\n");
    assert_eq!(unique_rules(&ticket(column, &number)).len(), 1);
    // A number issued to each row is told apart whatever else the column says.
    let issued = "@generated(identity) @default(1) @unique";
    assert_eq!(unique_rules(&ticket(issued, "")), Vec::<String>::new());
}

/// A value the caller of each creating use case gives is refused where a row has it, so the set
/// gives no rule and `verify` says why. Where another use case brings rows to one value, or back
/// among those the set holds for, nothing the caller gives can prevent it: the set stays with the
/// database.
#[test]
fn a_value_the_caller_gives_is_refused_when_taken() {
    let product = |columns: &str, more: &str| {
        format!(
            "entity Product \"商品\" {{ sku: String @pk  code: Int  size: Enum(s, m)  \
             gone: Bool @default(false) @soft_delete {columns} }}\n\
             usecase Register \"登録\"\ncreates(Register, Product)\n\
             forbidden(Product, code > 4)\n{more}"
        )
    };
    let reasons = |src: &str| -> Vec<UncheckedReason> {
        assert_eq!(unique_rules(src), Vec::<String>::new(), "{src}");
        let built = built_from(src, Bounds::VERIFY);
        built.unchecked.iter().map(|s| s.reason).collect()
    };
    let (given, string, number) = (
        UncheckedReason::Given,
        UncheckedReason::StringColumn,
        UncheckedReason::UnreadNumber,
    );
    let sku = "chooses(Register, Product.sku)\n";
    assert_eq!(reasons(&product("", "")), [string]);
    assert_eq!(reasons(&product("", sku)), [given]);
    // Another creator that does not take the value leaves it unknown.
    let import = format!("{sku}usecase Import \"取込\"\ncreates(Import, Product)\n");
    assert_eq!(reasons(&product("", &import)), [string]);

    let both = format!("{sku}chooses(Register, Product.code)\n");
    let set = "@unique(code, size)";
    assert_eq!(reasons(&product(set, &both)), [given, given]);
    let with = |more: &str| {
        reasons(&product(
            set,
            &format!("{both}usecase Fix \"変更\"\n{more}"),
        ))
    };
    assert_eq!(with("chooses(Fix, Product.code)\n"), [given, given]);
    assert_eq!(
        with("chooses(Fix, Product.code)\nsets(Fix, Product.size == m)\n"),
        [given, given]
    );
    assert_eq!(with("sets(Fix, Product.size == m)\n"), [number, given]);
    assert_eq!(
        with("transitions(Fix, Product.size, s -> m)\n"),
        [number, given]
    );
    // Deleting a row takes it out of the set, and restoring it may bring back a taken value.
    assert_eq!(with("sets(Fix, Product.gone == true)\n"), [given, given]);
    assert_eq!(with("sets(Fix, Product.gone == false)\n"), [number, given]);

    let filtered = format!("{both}unique(Product, code).where(size == s)\n");
    assert_eq!(reasons(&product("", &filtered)), [given, given]);
    let moved = format!("{filtered}usecase Fix \"変更\"\ntransitions(Fix, Product.size, m -> s)\n");
    assert_eq!(reasons(&product("", &moved)), [number, given]);
}

/// Pre-existing rows all start at the base values, so a key over them would break with no
/// step taken. The database holds them already, so they give no rule.
#[test]
fn a_primary_key_of_pre_existing_rows_is_not_checked() {
    let day = "entity Day \"曜日\" { day: Enum(mon, tue) @pk  open: Bool @default(true) }\n\
               usecase Close \"休業\"\nsets(Close, Day.open == false)\n";
    assert_eq!(unique_rules(day), Vec::<String>::new());
    let link = link_entity("open: Bool @default(true)  @pk(student_id, course_id)").replace(
        "creates(Enroll, Enrollment)",
        "sets(Enroll, Enrollment.open == false)",
    );
    assert_eq!(unique_rules(&link), Vec::<String>::new());
}

/// Every declared set that gives no rule is listed with its reason, and none that gives one.
#[test]
fn the_sets_and_keys_that_give_no_rule_are_listed_with_why() {
    let src = "variation Plan \"プラン\" { free paid }\n\
        entity Site \"棚\" { a: Int  b: Int  @pk(a, b) }\n\
        entity Day \"曜日\" { day: Enum(mon, tue) @pk  tag: Enum(x, y) @unique  open: Bool }\n\
        entity Member \"会員\" { id: Int @pk  email: String @null @unique  plan: Plan @unique(plan, email)  no: Int @unique  rank: Enum(p, q) @unique }\n\
        entity Stock \"在庫\" { code: String @pk  kind: Enum(m, n) @unique(site_a, kind) }\n\
        entity Bill \"請求\" { no: Int @generated(identity)  part: String @pk(no, part) }\n\
        entity Tag \"札\" { site_id: Enum(s, t) @pk }\n\
        relate(Stock, Site, N:1)\n\
        usecase Join \"入会\"\ncreates(Join, Member)\ncreates(Join, Stock)\ncreates(Join, Tag)\n\
        usecase Close \"休業\"\nsets(Close, Day.open == true)\n";
    let built = built_from(src, Bounds::VERIFY);
    let listed: Vec<String> = (built.unchecked.iter())
        .map(|s| {
            let columns = s.columns.join(", ");
            format!(
                "{:?} {}({columns}) {}",
                s.reason,
                s.kind.annotation(),
                s.entity
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            "StringColumn @unique(email) Member",
            "StringColumn @unique(plan, email) Member",
            "StringColumn @pk(code) Stock",
            "KeyNumber @pk(a, b) Site",
            "KeyNumber @pk(id) Member",
            "UnreadNumber @unique(no) Member",
            "PartOfKey @unique(site_a, kind) Stock",
            "RowsNotCreated @unique(tag) Day",
            "RowsNotCreated @pk(day) Day",
            "Issued @pk(no, part) Bill",
        ]
    );
    assert_eq!(
        unique_rules(src),
        ["Unique_Member_rank", "Unique_Tag_site_id"]
    );
}

/// `unique(...).where(...)` is broken by two rows its condition holds for, and by no row it does
/// not. On a soft-deleted entity the deleted rows are outside too.
#[test]
fn a_filtered_set_holds_among_the_rows_of_its_condition() {
    let src = |rest: &str| {
        format!(
            "entity Booking \"予約\" {{ id: Int @pk  slot: Enum(am, pm)  status: Enum(open, held) @default(open)  gone: Bool @default(false) @soft_delete }}\n\
             usecase Book \"予約\"\ncreates(Book, Booking)\n\
             unique(Booking, slot).where(status == held)\n{rest}"
        )
    };
    let name = "Unique_Booking_slot_where_status";
    assert_eq!(unique_rules(&src("")), [name]);
    assert!(violation(&src(""), name).is_none(), "every row is open");
    let held = "usecase Hold \"確保\"\nsets(Hold, Booking.status == held)\n";
    let trace = violation(&src(held), name).expect("two held rows");
    assert_eq!(trace.steps.len(), 4, "{trace:?}");
    let gone = format!("{held}sets(Book, Booking.gone == true)\n");
    assert!(
        violation(&src(&gone), name).is_none(),
        "every row is deleted"
    );
}

/// A filtered set with a `String` is the database's, and its filter names no column for the
/// lifecycle.
#[test]
fn a_filtered_set_over_a_string_is_left_to_the_database() {
    let src = "entity Member \"会員\" { id: Int @pk  email: String  rank: Int @default(0) }\n\
               usecase Join \"入会\"\ncreates(Join, Member)\n\
               unique(Member, email).where(rank > 0)\n";
    let ts = system_from(src, Bounds::VERIFY);
    let plain = system_from(&src.replace("unique(", "// unique("), Bounds::VERIFY);
    assert_eq!(ts.vars().len(), plain.vars().len());
    assert!(unique_rules(src).is_empty());
}

/// `verify` lists a `no_overlap(...)` as the database's, with no rule for it.
#[test]
fn ranges_that_stay_apart_are_left_to_the_database() {
    let src = "entity Slot \"枠\" { id: Int @pk  first: Int  last: Int  open: Bool }\n\
               usecase Open \"開く\"\ncreates(Open, Slot)\n\
               no_overlap(Slot, first, last).where(open == true)\n";
    let built = TransitionSystem::build(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    let left: Vec<_> = (built.unchecked.iter())
        .filter(|u| u.reason == crate::lifecycle::UncheckedReason::RangeOverlap)
        .map(|u| (u.columns.join(", "), u.filter.clone()))
        .collect();
    assert_eq!(left, [("first, last".into(), Some("open == true".into()))]);
}
