//! `sets` that write a date: the clock, a column, and either moved by a length of time; and
//! `@default(now())`, which starts a created row at the clock.

use super::*;

/// How many rules fail on `model`, and every other
/// diagnostic of its checks, as printed.
fn outcome(model: &str) -> (usize, Vec<String>) {
    let d = derive_src(model);
    let views = d.views.iter().flat_map(|v| &v.diagnostics);
    let all: Vec<&StateDiag> = views.chain(d.diags.iter().map(|d| &d.diag)).collect();
    let (failed, others): (Vec<_>, Vec<_>) =
        (all.into_iter()).partition(|x| matches!(x, StateDiag::ConstraintViolated { .. }));
    (failed.len(), others.iter().map(|d| d.to_string()).collect())
}

/// Whether the one rule of `model` fails, on a model whose writes are all taken.
fn broken(model: &str) -> bool {
    let (failed, others) = outcome(model);
    let refused = ["ConflictingEffects", "binds no one row", "no value"];
    assert!(
        !others.iter().any(|o| refused.iter().any(|r| o.contains(r))),
        "{others:?}"
    );
    failed > 0
}

const TICKET: &str = r#"
entity Ticket "Ticket" {
  id: Int @pk
  urgent: Bool
  st: Enum(open, late) @default(open)
  opened_at: Date @default(now())
  due_at: Date
  seen_at: Date @null
}
usecase Open "Open"
usecase Move "Move"
creates(Open, Ticket)
chooses(Open, Ticket.urgent)
condition Urgent "urgent"
holds(Urgent, Ticket.urgent == true)
condition Normal "normal"
holds(Normal, Ticket.urgent == false)
condition Past "past its date"
holds(Past, Ticket.due_at <= now)
"#;

fn ticket(rest: &str) -> bool {
    broken(&format!("{TICKET}{rest}\n"))
}

/// The marks `column` takes, 0 to 5, in the rows of `rest` that match `row`.
fn marks(rest: &str, row: &str, column: &str) -> Vec<i64> {
    let taken = |n: &i64| ticket(&format!("{rest}forbidden(Ticket, {row}{column} == {n})"));
    (0..=5).filter(taken).collect()
}

#[test]
fn a_created_row_starts_at_the_clock_and_not_at_zero() {
    let now = "sets(Open, Ticket.due_at == now)\n";
    assert!(!ticket(&format!("{now}forbidden(Ticket, opened_at > now)")));
    assert!(!ticket(&format!(
        "{now}forbidden(Ticket, opened_at != due_at)"
    )));
    assert_eq!(marks(now, "", "opened_at"), [0, 1, 2, 3, 4, 5]);
    // A line of the step comes before the default.
    let given = "sets(Open, Ticket.opened_at == 2)\nsets(Open, Ticket.due_at == now)\n";
    assert_eq!(marks(given, "", "opened_at"), [2]);
}

#[test]
fn a_length_of_time_is_its_marks_after_the_clock() {
    // days(4) is 1 mark and days(8) is 2.
    let due = "sets(Open, Ticket.due_at == now + days(4)).when(Urgent)\n\
               sets(Open, Ticket.due_at == now + days(8)).when(Normal)\n";
    assert_eq!(
        marks(due, "urgent == true, opened_at == 1, ", "due_at"),
        [2]
    );
    assert_eq!(
        marks(due, "urgent == false, opened_at == 1, ", "due_at"),
        [3]
    );
    // No mark is left for a date past the end of the clock: no ticket is opened then.
    assert_eq!(marks(due, "urgent == false, ", "opened_at"), [0, 1, 2, 3]);
    // The clock passes it.
    assert!(ticket(&format!("{due}forbidden(Ticket, due_at < now)")));
}

#[test]
fn a_date_moves_from_its_own_value_before_the_step() {
    let open = "sets(Open, Ticket.due_at == now + days(2))\nupdates(Move, Ticket)\n";
    let later = format!("{open}sets(Move, Ticket.due_at == Ticket.due_at + days(1))\n");
    let earlier = format!("{open}sets(Move, Ticket.due_at == Ticket.due_at - days(1))\n");
    assert_eq!(marks(&later, "opened_at == 0, ", "due_at"), [2, 3, 4, 5]);
    // There is no day before mark 0, so the step does not run there.
    assert_eq!(marks(&earlier, "opened_at == 0, ", "due_at"), [0, 1, 2]);
}

#[test]
fn a_null_date_stays_null_when_it_moves() {
    let open = "sets(Open, Ticket.due_at == now)\nupdates(Move, Ticket)\n\
                sets(Move, Ticket.seen_at == Ticket.seen_at + days(1))\n";
    assert!(marks(open, "", "seen_at").is_empty());
}

#[test]
fn a_date_that_no_rule_reads_is_only_present() {
    let open = "sets(Open, Ticket.due_at == now)\nupdates(Move, Ticket)\n\
                sets(Move, Ticket.seen_at == now).when(Past)\n";
    assert!(ticket(&format!(
        "{open}forbidden(Ticket, seen_at == present)"
    )));
    let never = "sets(Open, Ticket.due_at == now)\nupdates(Move, Ticket)\n\
                 sets(Move, Ticket.seen_at == now + days(1))\n";
    assert!(!ticket(&format!(
        "{never}after(Move).assert(Ticket.seen_at == present)"
    )));
}

#[test]
fn a_date_is_read_from_the_parent_row() {
    let model = |rule: &str| {
        broken(&format!(
            r#"
entity Sub "Sub" {{
  id: Int @pk
  ends_on: Date @null
}}
entity Bill "Bill" {{
  id: Int @pk
  due_on: Date @null
}}
relate(Bill, Sub, N:1)
usecase Start "Start"
usecase Send "Send"
usecase End "End"
creates(Start, Sub)
sets(Start, Sub.ends_on == now + days(28))
updates(End, Sub)
sets(End, Sub.ends_on == null)
creates(Send, Bill)
reads(Send, Sub)
sets(Send, Bill.due_on == Sub.ends_on - days(14))
{rule}
"#
        ))
    };
    // days(28) is 2 marks and days(14) is 1.
    assert!(!model("forbidden(Bill, due_on == 0)"));
    assert!(model("forbidden(Bill, due_on == 1)"));
    assert!(model("forbidden(Bill, due_on == null)"));
}

#[test]
fn a_length_past_the_clock_is_reported() {
    let d = |days: &str| {
        let (_, others) = outcome(&format!(
            "{TICKET}{days}\nforbidden(Ticket, due_at <= opened_at)\n"
        ));
        others.join("\n")
    };
    let four = d("sets(Open, Ticket.due_at == now + days(1)).when(Urgent)\n\
                  sets(Open, Ticket.due_at == now + days(4)).when(Normal)");
    assert!(!four.contains("marks of the clock"), "{four}");
    let lengths = "updates(Move, Ticket)\n\
                   sets(Move, Ticket.due_at == Ticket.due_at + days(30))\n\
                   sets(Open, Ticket.due_at == now + days(1))\n";
    let order = d(lengths);
    assert!(
        order.contains("Move moves the date Ticket.due_at, and the clock keeps only the order"),
        "{order}"
    );
}

#[test]
fn two_lines_without_a_condition_conflict() {
    let (_, others) = outcome(&format!(
        "{TICKET}sets(Open, Ticket.due_at == now)\n\
         sets(Open, Ticket.due_at == now + days(1)).when(Urgent)\n\
         forbidden(Ticket, due_at <= opened_at)\n"
    ));
    assert!(
        others
            .iter()
            .any(|o| o.contains("conflicting values to due_at")),
        "{others:?}"
    );
}

#[test]
fn the_length_of_a_date_that_no_rule_reads_is_no_mark() {
    let clock = |rule: &str| {
        let model = model_from(&format!(
            "{TICKET}sets(Open, Ticket.due_at == now + days(2))\nupdates(Move, Ticket)\n\
             sets(Move, Ticket.seen_at == now + days(400))\n{rule}\n"
        ));
        model.clock_marks().map(|marks| marks.text())
    };
    let due = "forbidden(Ticket, due_at <= opened_at)";
    assert_eq!(clock(due).as_deref(), Some("2 days = 1 mark"));
    assert_eq!(
        clock(&format!("{due}\nforbidden(Ticket, seen_at < due_at)")).as_deref(),
        Some("2 days = 1 mark, 400 days = 2 marks (the order of the lengths, not their ratio)")
    );
}

/// A loan with `@derived` dates before it and after.
fn loan(rest: &str) -> bool {
    broken(&format!(
        r#"
entity Loan "Loan" {{
  id: Int @pk
  lent_on: Date @default(now())
  due_on: Date @derived(lent_on + days(28))
  start_on: Date @derived(due_on - days(42))
  told_on: Date @null
  back_on: Date @null
  purge_on: Date @null @derived(back_on + days(14))
}}
usecase Lend "Lend"
usecase Tell "Tell"
usecase Return "Return"
creates(Lend, Loan)
updates(Tell, Loan)
updates(Return, Loan)
sets(Return, Loan.back_on == now)
{rest}
"#
    ))
}

#[test]
fn a_derived_date_is_the_date_it_moves_and_its_marks() {
    let holds = |row: &str| loan(&format!("forbidden(Loan, {row})"));
    // days(28) alone is 1 mark, and beside days(42) it is 2.
    assert!(holds("lent_on == 1, due_on == 2"));
    assert!(!holds("lent_on == 1, due_on == 3"));
    assert!(holds("lent_on == 1, due_on == 3, start_on == 0"));
    // Past the last mark of the clock, and before the first.
    assert!(holds("lent_on == 5, due_on > now"));
    assert!(holds("lent_on == 0, start_on < lent_on"));
    assert!(!holds("start_on >= lent_on"));
}

#[test]
fn a_derived_date_is_null_while_the_date_it_moves_is() {
    assert!(!loan(
        "forbidden(Loan, purge_on == present, back_on == null)"
    ));
    assert!(!loan(
        "forbidden(Loan, purge_on == null, back_on == present)"
    ));
    assert!(loan("forbidden(Loan, purge_on == null)"));
}

#[test]
fn a_copy_of_a_derived_date_is_a_date_of_the_clock() {
    let tell = |row: &str| {
        loan(&format!(
            "sets(Tell, Loan.told_on == Loan.due_on)\nforbidden(Loan, {row})"
        ))
    };
    assert!(tell("lent_on == 3, told_on == 4"));
    // A rule that names 5 gives the one after it to the date moved as to the date it moves.
    assert!(tell("lent_on == 5, told_on == present"));
    assert!(!tell("told_on != due_on, told_on == present"));
}

#[test]
fn a_length_of_a_derived_date_is_a_mark_where_something_reads_it() {
    let clock = |rule: &str| {
        let model = model_from(&format!(
            r#"
entity Loan "Loan" {{
  id: Int @pk
  lent_on: Date @default(now())
  due_on: Date @derived(lent_on + days(14))
  purge_on: Date @derived(due_on + days(400))
}}
usecase Lend "Lend"
creates(Lend, Loan)
{rule}
"#
        ));
        model.clock_marks().map(|marks| marks.text())
    };
    assert_eq!(clock("").as_deref(), None);
    assert_eq!(
        clock("forbidden(Loan, due_on < lent_on)").as_deref(),
        Some("14 days = 1 mark")
    );
    assert!(clock("forbidden(Loan, purge_on < lent_on)")
        .is_some_and(|marks| marks.contains("400 days = 2 marks")));
}
