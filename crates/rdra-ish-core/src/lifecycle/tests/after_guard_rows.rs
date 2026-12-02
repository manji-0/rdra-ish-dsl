//! An `after(UC).assert` atom on an entity no step of the run binds reads the row the use
//! case's guard joins through its `.along(..)` path (#687).

use super::*;
use crate::lifecycle::diag::Severity;

/// A member signs in and out; a post is written and published by its author. `guard` is
/// what guards `Publish`, `extra` any other line.
fn blog(guard: &str, extra: &str) -> String {
    format!(
        r#"
entity Member "会員" {{ id: Int @pk }}
entity Token "トークン" {{ id: Int @pk  status: Enum(none, valid) @default(none) }}
entity Post "投稿" {{ id: Int @pk  status: Enum(draft, published) @default(draft) }}
relate(Post, Member, N:1)
relate(Token, Member, 1:1)
usecase SignIn "ログイン"
usecase SignOut "ログアウト"
usecase Write "下書き"
usecase Publish "公開"
updates(SignIn, Token)
transitions(SignIn, Token.status, none -> valid)
updates(SignOut, Token)
transitions(SignOut, Token.status, valid -> none)
creates(Write, Post)
reads(Write, Member)
updates(Publish, Post)
transitions(Publish, Post.status, draft -> published)
{guard}
{extra}
after(Publish).assert(Post.status == published, Token.status == valid)
"#
    )
}

const SIGNED_IN: &str = "condition SignedIn \"ログイン中\"\n\
    holds(SignedIn, Token.status == valid).along(Post, Member, Token)\n\
    applies_to(SignedIn, Publish)";

fn violated(src: &str) -> bool {
    let d = derive_scoped(&model_from(src), Bounds::VERIFY, &Scope::ALL);
    d.diags.iter().any(
        |x| matches!(&x.diag, StateDiag::AfterAssertViolated { anchor, .. } if anchor == "Publish"),
    )
}

fn after_reads(src: &str) -> Vec<String> {
    built_from(src, Bounds::STATES)
        .diags
        .iter()
        .filter_map(|d| match &d.diag {
            StateDiag::UnboundAfterRead { anchor, entity, .. } => {
                Some(format!("unbound {anchor} {entity}"))
            }
            StateDiag::AmbiguousAfterRead {
                anchor,
                entity,
                paths,
                ..
            } => Some(format!("ambiguous {anchor} {entity}: {}", paths.join("; "))),
            _ => None,
        })
        .collect()
}

/// The token is read on the author's row, the one `SignedIn` joins: at two members, the
/// other member's signed-out token does not fail the assert, and nothing warns.
#[test]
fn an_after_atom_reads_the_row_the_guard_joins() {
    let src = blog(SIGNED_IN, "");
    assert_eq!(after_reads(&src), Vec::<String>::new());
    assert!(!violated(&src));
}

/// Without the guard the token is read on every present row, as before, and a publish while
/// signed out fails the assert.
#[test]
fn an_after_atom_with_the_guard_dropped_fails() {
    let src = blog("", "");
    assert_eq!(after_reads(&src), ["unbound Publish Token"]);
    assert!(violated(&src));
}

/// A guard that joins the token but does not read its status protects nothing: the assert
/// reads the joined row and fails on a signed-out author.
#[test]
fn a_guard_that_joins_the_row_without_reading_it_fails_the_assert() {
    let src = blog(
        "condition Linked \"連携\"\nholds(Linked, Post.status == draft).along(Post, Member, Token)\napplies_to(Linked, Publish)",
        "",
    );
    assert_eq!(after_reads(&src), Vec::<String>::new());
    assert!(violated(&src));
}

/// A guard whose path does not reach the entity leaves today's reading: every present row,
/// with `UnboundAfterRead`.
#[test]
fn a_guard_whose_path_misses_the_entity_leaves_it_unbound() {
    let src = blog(
        "condition Owned \"所有\"\nholds(Owned, Post.status == draft).along(Post, Member)\napplies_to(Owned, Publish)",
        "",
    );
    assert_eq!(after_reads(&src), ["unbound Publish Token"]);
}

/// Two guards whose paths reach the token through different keys name no one row: an error
/// naming both. Two guards along one path agree.
#[test]
fn two_guard_paths_to_one_entity_along_different_keys_are_ambiguous() {
    let session = "entity Session \"セッション\" { id: Int @pk }\n\
        relate(Session, Member, 1:1)\n\
        relate(Token, Session, N:1)";
    let via_session = "condition Live \"有効\"\n\
        holds(Live, Token.status == valid).along(Post, Member, Session, Token)\n\
        applies_to(Live, Publish)";
    let src = blog(SIGNED_IN, &format!("{session}\n{via_session}"));
    assert_eq!(
        after_reads(&src),
        ["ambiguous Publish Token: SignedIn: Post -> Member -> Token; Live: Post -> Member -> Session -> Token"]
    );
    let built = built_from(&src, Bounds::STATES);
    assert!(built.diags.iter().any(|d| {
        matches!(d.diag, StateDiag::AmbiguousAfterRead { .. })
            && d.diag.severity() == Severity::Error
    }));

    let again = "condition Again \"再\"\n\
        holds(Again, Token.status == valid).along(Post, Member, Token)\n\
        applies_to(Again, Publish)";
    let src = blog(SIGNED_IN, again);
    assert_eq!(after_reads(&src), Vec::<String>::new());
    assert!(!violated(&src));
}

/// A row the step binds keeps its binding: the guard path is only for an entity no step
/// binds. `Publish` writes the token here, so the assert reads the token it writes, not the
/// author's.
#[test]
fn a_bound_entity_keeps_its_row() {
    let src = blog(
        SIGNED_IN,
        "updates(Publish, Token)\ntransitions(Publish, Token.status, valid -> none)",
    );
    assert_eq!(after_reads(&src), Vec::<String>::new());
    assert!(violated(&src));
}

/// A split use case's guard sits on its first step; the assert reads, after the last step,
/// the row the path joins to the post the run wrote in step 1 (the last step's `Earlier`
/// row). With no sign-out the guard keeps the token valid for the run; a sign-out between the
/// two steps leaves the row the assert reads signed out, since the assert reads it after the
/// run, not as the guard saw it.
#[test]
fn a_split_use_case_reads_the_row_the_first_steps_guard_joins() {
    let split = |guard: &str, sign_out: bool| {
        let sign_out = match sign_out {
            true => "usecase SignOut \"ログアウト\"\nupdates(SignOut, Token)\ntransitions(SignOut, Token.status, valid -> none)",
            false => "",
        };
        format!(
            r#"
entity Member "会員" {{ id: Int @pk }}
entity Token "トークン" {{ id: Int @pk  status: Enum(none, valid) @default(none) }}
entity Post "投稿" {{ id: Int @pk  status: Enum(draft, published) @default(draft) }}
entity Feed "フィード" {{ id: Int @pk  status: Enum(stale, fresh) @default(stale) }}
relate(Post, Member, N:1)
relate(Token, Member, 1:1)
relate(Feed, Post, 1:1)
api PostApi "post"
api FeedApi "feed"
usecase SignIn "ログイン"
usecase Write "下書き"
usecase Publish "公開"
updates(SignIn, Token)
transitions(SignIn, Token.status, none -> valid)
creates(Write, Post)
creates(Write, Feed)
reads(Write, Member)
invokes(Publish, PostApi)
invokes(Publish, FeedApi)
updates(PostApi, Post)
updates(FeedApi, Feed)
transitions(Publish, Post.status, draft -> published)
transitions(Publish, Feed.status, stale -> fresh)
{sign_out}
{guard}
after(Publish).assert(Feed.status == fresh, Token.status == valid)
"#
        )
    };
    let guarded = split(SIGNED_IN, false);
    let ts = system_from(&guarded, Bounds::STATES);
    let steps = ts
        .actions()
        .iter()
        .filter(|a| a.name.starts_with("Publish"))
        .count();
    assert_eq!(steps, 2, "Publish runs in two steps");
    assert_eq!(after_reads(&guarded), Vec::<String>::new());
    assert!(!violated(&guarded));
    assert!(violated(&split("", false)));
    assert!(violated(&split(SIGNED_IN, true)));
}

/// The reference interpreter reads the assert on the guard's row on its own (D17), and finds
/// it broken exactly where the build does: with the guard, without it, and with a guard
/// that joins the row without reading it.
#[test]
fn the_reference_breaks_the_assert_where_the_build_does() {
    let linked = "condition Linked \"連携\"\nholds(Linked, Post.status == draft).along(Post, Member, Token)\napplies_to(Linked, Publish)";
    for (guard, broken) in [(SIGNED_IN, false), ("", true), (linked, true)] {
        let model = model_from(&blog(guard, ""));
        let r = crate::semref::RefModel::read(&model, |_| 2, 3).expect("in the subset");
        let x = r.explore(100_000).expect("under the cap");
        assert_eq!(
            x.violated.contains("AfterAssert_Publish_0"),
            broken,
            "guard {guard:?}"
        );
        assert_eq!(violated(&blog(guard, "")), broken, "guard {guard:?}");
    }
}
