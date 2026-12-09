//! `sets(UC, E.col == E.col + k)` and `- k`: the step leaves the column at its own value
//! before the step plus `k`, and does not run where the sum leaves the Int range.

use super::*;
use crate::diagnostics::RdraError;
use crate::lifecycle::types::{Effect, GuardWhy, Value};

const COUNTER: &str = r#"
entity Counter "カウンタ" {
  id: Int @pk
  n: Int @default(0)
  label: String
}
usecase Open "開設"
usecase Visit "訪問"
usecase Leave "退出"
creates(Open, Counter)
updates(Visit, Counter)
updates(Leave, Counter)
sets(Visit, Counter.n == Counter.n + 2)
sets(Leave, Counter.n == Counter.n - 1)
"#;

fn model_errors(src: &str) -> Vec<RdraError> {
    let (ast, errors) = parse(src);
    assert!(errors.is_empty(), "parse errors: {errors:?}");
    let (_, diags) = build_model(&ast);
    (diags.into_iter())
        .filter(|d| !d.is_warning)
        .map(|d| d.error)
        .collect()
}

fn offset_reasons(src: &str) -> Vec<String> {
    (model_errors(src).into_iter())
        .filter_map(|e| match e {
            RdraError::SetsOffsetUnsupported { reason, .. } => Some(reason),
            _ => None,
        })
        .collect()
}

fn build_diags(src: &str) -> Vec<StateDiag> {
    let model = model_from(src);
    (TransitionSystem::build(&model, Bounds::STATES, &Scope::ALL)
        .diags
        .into_iter())
    .map(|d| d.diag)
    .collect()
}

/// The column no rule reads still becomes a number: the addition alone names it. Visit
/// moves it up two from every value but the top two, behind a guard that reads the bound;
/// Leave moves it down one from every value but 0.
#[test]
fn an_addition_is_a_transition_of_the_sum_behind_its_room() {
    let ts = system_from(COUNTER, Bounds::STATES);
    let action = |name: &str| ts.actions.iter().find(|a| a.name == name).unwrap();
    let arms = |name: &str| -> (Vec<(u8, u8)>, Option<i64>) {
        match &action(name).effects[..] {
            [Effect::Transition { arms, offset, .. }] => {
                (arms.iter().map(|x| (x.from.0, x.to.0)).collect(), *offset)
            }
            other => panic!("{name}: {other:?}"),
        }
    };
    assert_eq!(
        arms("Visit"),
        (vec![(0, 2), (1, 3), (2, 4), (3, 5)], Some(2))
    );
    assert_eq!(
        arms("Leave"),
        (vec![(1, 0), (2, 1), (3, 2), (4, 3), (5, 4)], Some(-1))
    );
    let whys =
        |name: &str| -> Vec<GuardWhy> { action(name).guards.iter().map(|g| g.why).collect() };
    assert!(
        whys("Visit").contains(&GuardWhy::Room),
        "{:?}",
        whys("Visit")
    );
    assert!(
        whys("Leave").contains(&GuardWhy::Floor),
        "{:?}",
        whys("Leave")
    );
}

/// Two Visits from 0 reach 4, and the third does not run: the sum, 6, is past the top.
#[test]
fn the_step_does_not_run_where_the_sum_leaves_the_range() {
    let d = derive_src(&format!(
        "{COUNTER}\nforbidden(Counter, n == 4)\nforbidden(Counter, n > 5)\nforbidden(Counter, n == 5)\n"
    ));
    let mut violated: Vec<&str> = (d.diags.iter())
        .filter_map(|x| match &x.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    violated.sort();
    // n == 5: 4, then down one to 3, up two to 5.
    assert_eq!(
        violated,
        ["Forbidden_Counter_0", "Forbidden_Counter_2"],
        "{:?}",
        d.diags
    );
    let rows = d.rows("Counter");
    assert!(rows.iter().all(|r| !r.contains("n=6")), "{rows:?}");
}

/// A larger range moves the top: the same model at `--int-range-max 9` reaches 8.
#[test]
fn the_range_is_the_run_bound() {
    let bounds = Bounds::uniform(std::num::NonZeroU8::MIN, 9);
    let ts = system_from(COUNTER, bounds);
    let visit = ts.actions.iter().find(|a| a.name == "Visit").unwrap();
    let Effect::Transition { arms, .. } = &visit.effects[0] else {
        panic!("{:?}", visit.effects);
    };
    assert_eq!(
        arms.last().map(|x| (x.from, x.to)),
        Some((Value(7), Value(9)))
    );
}

/// A row the use case creates has no value to add to.
#[test]
fn an_addition_on_a_created_row_is_refused() {
    let diags = build_diags(&format!(
        "{COUNTER}\nsets(Open, Counter.n == Counter.n + 1)\n"
    ));
    assert!(
        diags.iter().any(|d| matches!(d,
            StateDiag::OffsetOnCreatedRow { usecase, column, .. }
                if usecase == "Open" && column == "Counter.n")),
        "{diags:?}"
    );
}

/// An addition beside a literal, a copy or another addition of the column in one step is a
/// second write of it.
#[test]
fn an_addition_beside_another_write_of_the_column_conflicts() {
    for extra in [
        "sets(Visit, Counter.n == 3)",
        "sets(Visit, Counter.n == Counter.n + 1)",
        "entity Base \"基準\" {\n  id: Int @pk\n  n: Int @default(0)\n}\nrelate(Counter, Base, N:1)\nsets(Visit, Counter.n == Base.n)",
    ] {
        let diags = build_diags(&format!("{COUNTER}\n{extra}\n"));
        assert!(
            diags.iter().any(|d| matches!(d,
                StateDiag::ConflictingEffects { usecase, .. } if usecase == "Visit")),
            "{extra}: {diags:?}"
        );
    }
}

/// Every form but the column's own value plus or minus a literal is refused by name.
#[test]
fn an_unsupported_addition_names_the_supported_form() {
    let cases = [
        (
            "entity Other \"他\" {\n  id: Int @pk\n  k: Int\n}\nsets(Visit, Counter.n == Other.k + 1)",
            "adding to another column or another row is not supported",
        ),
        (
            "entity Counter2 \"他\" {\n  id: Int @pk\n}\nsets(Visit, Counter.n == Counter.id + 1)",
            "adding to another column or another row is not supported",
        ),
        ("sets(Visit, Counter.n != Counter.n + 1)", "the operator is `==`"),
        ("sets(Visit, Counter.label == Counter.label + 1)", "not an `Int`, `Money` or `Decimal`"),
        (
            "condition Low \"少\"\nholds(Low, Counter.n < 3)\nsets(Visit, Counter.n == Counter.n + 1).when(Low)",
            "`.when` guards a literal value",
        ),
    ];
    for (extra, reason) in cases {
        let reasons = offset_reasons(&format!("{COUNTER}\n{extra}\n"));
        assert!(
            reasons.iter().any(|r| r.contains(reason)),
            "{extra}: {reasons:?}"
        );
    }
    let nullable = COUNTER.replace("n: Int @default(0)", "n: Int @null");
    let reasons = offset_reasons(&nullable);
    assert!(
        reasons.iter().any(|r| r.contains("is `@null`")),
        "{reasons:?}"
    );
    let dated = COUNTER.replace("n: Int @default(0)", "n: Date @default(\"0\")");
    let reasons = offset_reasons(&dated);
    assert!(reasons.iter().any(|r| r.contains("Date")), "{reasons:?}");
    let errors = model_errors(&nullable);
    let text = errors
        .iter()
        .find(|e| matches!(e, RdraError::SetsOffsetUnsupported { .. }))
        .unwrap()
        .to_string();
    assert!(
        text.starts_with("`sets(Visit, Counter.n == Counter.n + 2)` cannot add to the column"),
        "{text}"
    );
}

/// `Money` and `Decimal` columns are numbers too.
#[test]
fn money_and_decimal_columns_take_an_addition() {
    for ty in ["Money", "Decimal"] {
        let src = COUNTER.replace("n: Int @default(0)", &format!("n: {ty} @default(0)"));
        let ts = system_from(&src, Bounds::STATES);
        let visit = ts.actions.iter().find(|a| a.name == "Visit").unwrap();
        assert!(
            matches!(
                &visit.effects[..],
                [Effect::Transition {
                    offset: Some(2),
                    ..
                }]
            ),
            "{ty}: {:?}",
            visit.effects
        );
    }
}
