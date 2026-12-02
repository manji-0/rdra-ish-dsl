//! `holds(..).along(A, B, {C, D})` (#688): a path that ends in a brace follows the entities
//! before the brace once, then joins each braced sibling from that row.

use super::*;
use crate::model::CrossConstraintScope;

/// A grant has access tokens and at most one refresh token. An access token expires only once
/// its grant's refresh token is revoked, so no grant ever holds an expired access token beside
/// an active refresh token. `Raise` records an alarm while `{GUARD}`; the rule says no alarm is
/// ever raised.
pub(super) const GRANTS: &str = r#"
entity Grant "権限" { id: Int @pk  status: Enum(open) @default(open) }
entity Access "アクセストークン" { id: Int @pk  status: Enum(valid, expired) @default(valid) }
entity Refresh "リフレッシュトークン" { id: Int @pk  status: Enum(active, revoked) @default(active) }
entity Alarm "警報" { id: Int @pk  status: Enum(raised) @default(raised) }
relate(Access, Grant, N:1)
relate(Refresh, Grant, N:1)
usecase Open "発行"
usecase IssueAccess "アクセス発行"
usecase IssueRefresh "リフレッシュ発行"
usecase Revoke "失効"
usecase Expire "期限切れ"
usecase Raise "警報"
creates(Open, Grant)
creates(IssueAccess, Access)
creates(IssueRefresh, Refresh)
condition Bare "リフレッシュなし"
holds(Bare, Grant.status == open).none(Refresh)
applies_to(Bare, IssueRefresh)
transitions(Revoke, Refresh.status, active -> revoked)
transitions(Expire, Access.status, valid -> expired)
condition Revoked "失効済み"
holds(Revoked, Refresh.status == revoked).along(Access, Grant, Refresh)
applies_to(Revoked, Expire)
creates(Raise, Alarm)
{GUARD}
forbidden(Alarm, Alarm.status == raised)
"#;

pub(super) const BRANCH: &str = "condition Stale \"古い\"\n\
    holds(Stale, Access.status == expired, Refresh.status == active).along(Grant, {Access, Refresh})\n\
    applies_to(Stale, Raise)";

/// The same comparisons split into two conditions, one path each: each finds its own grant.
pub(super) const SPLIT: &str = "condition StaleAccess \"期限切れ\"\n\
    holds(StaleAccess, Access.status == expired).along(Grant, Access)\n\
    condition LiveRefresh \"有効\"\n\
    holds(LiveRefresh, Refresh.status == active).along(Grant, Refresh)\n\
    applies_to(StaleAccess, Raise)\n\
    applies_to(LiveRefresh, Raise)";

fn raised(guard: &str) -> bool {
    let model = model_from(&GRANTS.replace("{GUARD}", guard));
    let violated: Vec<String> = derive_scoped(&model, Bounds::VERIFY, &Scope::ALL)
        .diags
        .into_iter()
        .filter_map(|x| match x.diag {
            StateDiag::ConstraintViolated { name, .. } => Some(name),
            _ => None,
        })
        .collect();
    assert!(
        violated.iter().all(|name| name == "Forbidden_Alarm_0"),
        "{violated:?}"
    );
    !violated.is_empty()
}

/// The brace reads both tokens of one grant, and no grant has the pair, so no alarm is
/// raised. Split in two, the conditions read the expired access token of one grant and the
/// active refresh token of another, and at two instances the alarm is raised.
#[test]
fn a_brace_reads_the_siblings_of_one_row_where_two_paths_read_two() {
    assert!(!raised(BRANCH));
    assert!(raised(SPLIT));
}

/// A session belongs to a grant; `Resume` moves the session while `{GUARD}`.
pub(super) const SESSION: &str = r#"
entity Grant "権限" { id: Int @pk }
entity Session "セッション" { id: Int @pk  status: Enum(waiting, resumed) @default(waiting) }
entity Access "アクセストークン" { id: Int @pk  status: Enum(valid, expired) @default(expired) }
entity Refresh "リフレッシュトークン" { id: Int @pk  status: Enum(active, revoked) @default(active) }
relate(Session, Grant, N:1)
relate(Access, Grant, N:1)
relate(Refresh, Grant, N:1)
usecase Open "発行"
usecase Begin "開始"
usecase IssueAccess "アクセス発行"
usecase IssueRefresh "リフレッシュ発行"
usecase Renew "更新"
usecase Revoke "失効"
usecase Resume "再開"
creates(Open, Grant)
creates(Begin, Session)
creates(IssueAccess, Access)
creates(IssueRefresh, Refresh)
transitions(Renew, Access.status, expired -> valid)
transitions(Revoke, Refresh.status, active -> revoked)
transitions(Resume, Session.status, waiting -> resumed)
condition CanResume "再開できる"
holds(CanResume, Access.status == valid, Refresh.status == active){GUARD}
applies_to(CanResume, Resume)
{EXTRA}
"#;

fn session(guard: &str, extra: &str) -> String {
    SESSION.replace("{GUARD}", guard).replace("{EXTRA}", extra)
}

fn unjoined(src: &str) -> Vec<String> {
    built_from(src, Bounds::STATES)
        .diags
        .into_iter()
        .filter_map(|d| match d.diag {
            StateDiag::UnjoinedGuardRead { entity, .. } => Some(entity),
            _ => None,
        })
        .collect()
}

/// A path to one sibling leaves the other read on any row (`UnjoinedGuardRead`); the brace
/// joins both.
#[test]
fn a_brace_joins_both_siblings_a_plain_path_one() {
    let one = session(".along(Session, Grant, Access)", "");
    assert_eq!(unjoined(&one), ["Refresh"]);
    let both = session(".along(Session, Grant, {Access, Refresh})", "");
    assert_eq!(unjoined(&both), Vec::<String>::new());
}

/// An `after` atom on a sibling reads the row the guard joins, through the entity before the
/// brace: at two grants, another grant's revoked refresh token does not fail it.
#[test]
fn an_after_atom_reads_a_braced_sibling_of_the_guard() {
    let assert = "after(Resume).assert(Session.status == resumed, Refresh.status == active)";
    let src = session(".along(Session, Grant, {Access, Refresh})", assert);
    let built = built_from(&src, Bounds::STATES);
    let unread: Vec<&StateDiag> = (built.diags.iter().map(|d| &d.diag))
        .filter(|d| {
            matches!(
                d,
                StateDiag::UnboundAfterRead { .. } | StateDiag::AmbiguousAfterRead { .. }
            )
        })
        .collect();
    assert!(unread.is_empty(), "{unread:?}");
    let derived = derive_scoped(&model_from(&src), Bounds::VERIFY, &Scope::ALL);
    assert!(
        !derived
            .diags
            .iter()
            .any(|x| matches!(&x.diag, StateDiag::AfterAssertViolated { .. })),
        "{:?}",
        derived.diags
    );
}

/// A brace of one entity is the path without the brace.
#[test]
fn a_brace_of_one_is_no_brace() {
    let path = |guard: &str| {
        let model = model_from(&session(guard, ""));
        let body = model.conditions.values().find_map(|c| c.body.clone());
        match body.expect("CanResume has a body").along {
            CrossConstraintScope::RelationPath {
                path,
                branches,
                links,
                ..
            } => (path, branches, links),
            CrossConstraintScope::GlobalProduct => panic!("no path"),
        }
    };
    let braced = path(".along(Session, Grant, {Access})");
    assert_eq!(braced, path(".along(Session, Grant, Access)"));
    assert_eq!(braced.1, 0);
}

/// A sibling no key joins to the entity before the brace binds nothing, as on a plain path.
#[test]
fn a_brace_with_an_unrelated_sibling_is_unbindable() {
    let src = session(".along(Grant, Session, {Access, Refresh})", "");
    let diags = built_from(&src, Bounds::STATES).diags;
    let reasons: Vec<&str> = (diags.iter())
        .filter_map(|d| match &d.diag {
            StateDiag::UnbindableCondition { reason, .. } => Some(reason.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        reasons.contains(&"no N:1, 1:N, or 1:1 relate binds Session and Access"),
        "{reasons:?}"
    );
    assert!(
        reasons.contains(&"no N:1, 1:N, or 1:1 relate binds Session and Refresh"),
        "{reasons:?}"
    );
}

fn errors(src: &str) -> Vec<String> {
    let (ast, parse_errors) = parse(src);
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:?}");
    let (_, diags) = build_model(&ast);
    (diags.iter())
        .filter(|d| !d.is_warning)
        .map(|d| d.error.to_string())
        .collect()
}

/// What `check` says of a brace it cannot read: outside a `holds` body, with nothing before
/// it, naming an entity twice, on a path a quantifier counts along, or naming an unknown
/// entity, which is reported as on a plain path.
#[test]
fn a_misplaced_brace_is_an_error_that_says_why() {
    let cases = [
        (
            session("", "forbidden(Access, Refresh, Access.status == expired, Refresh.status == active).along(Grant, {Access, Refresh})"),
            "a brace `{A, B}` in `.along(...)` is for a `holds` body; `forbidden` takes a path with no brace",
        ),
        (
            session(".along({Access, Refresh})", ""),
            ".along({Access, Refresh}) has no entity before its brace",
        ),
        (
            session(".along(Session, Grant, {Access, Access})", ""),
            ".along(Session, Grant, {Access, Access}) names Access twice",
        ),
        (
            session(".along(Session, Grant, {Access, Grant})", ""),
            "names Grant twice",
        ),
        (
            session(".along(Session, Grant, {Access, Refresh}).none(Refresh.status == revoked)", ""),
            "`.none(...)` counts Refresh, which is on a branching `.along(...)` path",
        ),
        (
            session(".along(Session, Grant, {Access, Token})", ""),
            "Token",
        ),
    ];
    for (src, message) in cases {
        let errors = errors(&src);
        assert!(
            errors.iter().any(|e| e.contains(message)),
            "{message:?} not in {errors:?}"
        );
    }
    // The unknown entity gets the error a plain path gives it.
    let braced = errors(&session(".along(Session, Grant, {Access, Token})", ""));
    let plain = errors(&session(".along(Session, Grant, Token)", ""));
    assert_eq!(braced, plain);
}
