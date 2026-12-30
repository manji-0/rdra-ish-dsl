//! The prover with a real z3. Without `z3` on PATH (or `RDRA_Z3`) each test is skipped with a
//! printed reason; `RDRA_REQUIRE_Z3=1` turns the skip into a failure.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::*;
use crate::lifecycle::prove::{self, ProveOptions, Unproved, Verdict, Z3};
use crate::lifecycle::types::Value;

fn z3() -> Option<PathBuf> {
    let found = std::env::var_os("RDRA_Z3").map(PathBuf::from).or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|d| d.join("z3"))
            .find(|p| p.is_file())
    });
    if found.is_none() {
        assert!(
            std::env::var("RDRA_REQUIRE_Z3").as_deref() != Ok("1"),
            "RDRA_REQUIRE_Z3=1 but z3 is not on PATH (run inside `nix develop`)"
        );
        println!("skipped: z3 is not on PATH");
    }
    found
}

const DOOR: &str = r#"
entity Door "扉" { id: Int @pk  state: Enum(closed, open) @default(closed) }
usecase Open "開ける"
transitions(Open, Door.state, closed -> open)
forbidden(Door, state == open)
"#;

/// Every check of a proof assumes the declarations and the initial states. Were they
/// contradictory, every check would be `unsat` and every rule `proved`, the false ones too.
/// No model loads with such a premise: the encoding over-approximates the explorer (B1 in
/// docs/theory/claims.md), so the explorer's initial state is a model of it. The test stands
/// in for a builder or encoder bug that breaks that: it gives the existence of a pre-existing
/// `Door` the base value `present`, which the encoding gives the `nil` row too, while the
/// declarations say `nil` is never a row. The explorer starts every pre-existing row present
/// whatever the base, so it runs as before; the prover's initial states are empty. Then no
/// rule is proved, and the verdict says why.
#[test]
fn a_contradictory_premise_proves_no_rule() {
    let Some(z3) = z3() else { return };
    let mut ts = system_from(DOOR, Bounds::VERIFY);
    let exists = ts.entity(ent(&ts, "Door")).exists;
    let rules: Vec<usize> = (0..ts.invariants().len()).collect();
    let solve = |ts: &TransitionSystem| {
        let mut solvers = [Z3::start(&z3).expect("z3 starts")];
        prove::prove(
            ts,
            None,
            &rules,
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        )
        .expect("z3 answers")
    };

    // As built, the rule is false (Open breaks it) and the premise has a model.
    let proof = solve(&ts);
    assert!(
        proof.rules.iter().all(|r| matches!(
            r.verdict,
            Verdict::Unproved(Unproved::Initial | Unproved::NotInductive(_))
        )),
        "{proof:?}"
    );

    ts.vars[exists.index()].base = Value::PRESENT;
    let proof = solve(&ts);
    assert_eq!(
        proof.proved(),
        0,
        "a contradictory premise proved {proof:?}"
    );
    for r in &proof.rules {
        match &r.verdict {
            Verdict::Unproved(Unproved::Premise(why)) => {
                assert!(
                    why.contains("the canary `false` survived initiation")
                        && why.contains("inconsistent"),
                    "{why}"
                )
            }
            other => panic!("{}: {other:?}", ts.invariants()[r.inv].name),
        }
    }
}

/// Three rules that hold at no bound, each broken by a step of its own.
const DOORS: &str = r#"
entity Door "扉" { id: Int @pk  state: Enum(closed, open) @default(closed) }
entity Gate "門" { id: Int @pk  state: Enum(shut, ajar) @default(shut) }
entity Hatch "ハッチ" { id: Int @pk  state: Enum(down, up) @default(down) }
usecase Open "開ける"
usecase Push "押す"
usecase Lift "上げる"
transitions(Open, Door.state, closed -> open)
transitions(Push, Gate.state, shut -> ajar)
transitions(Lift, Hatch.state, down -> up)
forbidden(Door, state == open)
forbidden(Gate, state == ajar)
forbidden(Hatch, state == up)
"#;

/// The rules that fell are dealt out to the solvers, each of which starts over for each rule:
/// the CTIs and the lemmas made from them are the same on one solver and on three, and on a
/// proof of one rule alone.
#[test]
fn a_counterexample_to_induction_does_not_depend_on_the_solvers_that_share_the_rules() {
    let Some(z3) = z3() else { return };
    let ts = system_from(DOORS, Bounds::VERIFY);
    let all: Vec<usize> = (0..ts.invariants().len()).collect();
    assert_eq!(all.len(), 3);
    let ctis = |rules: &[usize], solvers: usize| -> Vec<String> {
        let mut solvers: Vec<Z3> = (0..solvers)
            .map(|_| Z3::start(&z3).expect("z3 starts"))
            .collect();
        let proof = prove::prove(
            &ts,
            None,
            rules,
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        )
        .expect("z3 answers");
        (proof.rules.iter())
            .map(|r| match &r.verdict {
                Verdict::Unproved(Unproved::NotInductive(cti)) => format!("{cti:?}"),
                other => panic!("{}: {other:?}", ts.invariants()[r.inv].name),
            })
            .collect()
    };
    let one = ctis(&all, 1);
    assert_eq!(one, ctis(&all, 3));
    let alone: Vec<String> = all.iter().flat_map(|r| ctis(&[*r], 1)).collect();
    assert_eq!(one, alone);
}

/// Each answer is read for the check that asked it (H4 of docs/theory/z3.md): with nothing
/// planted, FILL's rule is proved; with a batch's output left unread (every later batch would
/// read the one before's) or a stray `unsat` printed after a batch's marker (which a reader
/// that reads up to an unnumbered marker takes for the next check's answer), at each of the
/// first six batches in turn, the proof stops with a `SolverError` that names the fault, and the
/// session refuses every later batch.
#[test]
fn a_planted_mispairing_of_answers_stops_the_proof() {
    use crate::lifecycle::prove::{Plant, Solver};
    let Some(z3) = z3() else { return };
    let ts = system_from(FILL, Bounds::VERIFY);
    let rules: Vec<usize> = (0..ts.invariants().len()).collect();
    let solve = |plant: Option<Plant>| {
        let mut solvers = [Z3::start(&z3).expect("z3 starts")];
        if let Some(p) = plant {
            solvers[0].plant(p);
        }
        let out = prove::prove(
            &ts,
            None,
            &rules,
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        );
        (out, solvers)
    };
    let (proof, _) = solve(None);
    assert_eq!(proof.expect("z3 answers").proved(), rules.len());
    for n in 0..6 {
        for (plant, says) in [
            // A check left unread has no answer; any other batch left unread leaves its
            // marker for the next one to meet.
            (
                Plant::Unread(n),
                &["another batch's marker", "answer: (nothing)"][..],
            ),
            (Plant::LateLine(n), &["unsat"][..]),
        ] {
            let (out, [mut solver]) = solve(Some(plant));
            let e = out.expect_err(&format!("{plant:?} is caught"));
            assert!(says.iter().any(|s| e.0.contains(s)), "{plant:?}: {e}");
            let again = solver
                .run("(push)")
                .expect_err("a failed session refuses a batch");
            assert!(again.0.contains("used after an error"), "{again}");
        }
    }
}

/// A rule that holds for any number of rows, beside a guard that compares with `<`.
const FILL: &str = r#"
entity Item "商品" { id: Int @pk  k: Int @null  n: Int }
usecase Add "追加"
usecase Bump "増加"
usecase Fill "記入"
creates(Add, Item)
updates(Bump, Item)
sets(Bump, Item.k == present)
updates(Fill, Item)
condition Small "小さい"
holds(Small, Item.k < 3)
sets(Fill, Item.n == 1).when(Small)
forbidden(Item, n == 2)
"#;

/// The checks of a proof's own output (claims B1 and B16): with nothing planted the rule is
/// proved and no check fails; a planted wrong comparison in the encoding (`<` written as
/// `<=`) and a planted false lemma kept beside the rule are each caught, and the proof then
/// proves nothing and says why.
#[test]
fn a_planted_fault_in_the_proof_proves_nothing() {
    use crate::lifecycle::planted::dropping;
    let Some(z3) = z3() else { return };
    let ts = system_from(FILL, Bounds::VERIFY);
    let rules: Vec<usize> = (0..ts.invariants().len()).collect();
    let solve = || {
        let mut solvers = [Z3::start(&z3).expect("z3 starts")];
        prove::prove(
            &ts,
            None,
            &rules,
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        )
        .expect("z3 answers")
    };
    let proof = solve();
    assert_eq!(proof.proved(), rules.len(), "{proof:?}");
    assert!(proof.faults.is_empty(), "{:?}", proof.faults);
    for (plant, says) in [
        ("prove_compare", "disagrees with the native comparison"),
        (
            "prove_false_lemma",
            "the kept formula `a planted false lemma` fails",
        ),
    ] {
        let proof = dropping(plant, solve);
        assert_eq!(proof.proved(), 0, "{plant}: {proof:?}");
        assert!(
            proof.faults.iter().any(|f| f.contains(says)),
            "{plant}: {:?}",
            proof.faults
        );
        assert!(proof.lemmas.is_empty(), "{plant}");
        assert!(
            proof
                .rules
                .iter()
                .all(|r| matches!(r.verdict, Verdict::Unproved(Unproved::Uncertified(_)))),
            "{plant}: {proof:?}"
        );
    }
}

/// The encoding's `-` turned into `+` (`Enc::arith`): the check of a comparison against the
/// native one finds it wherever a rule reads a difference, and the proof proves nothing.
#[test]
fn planted_arithmetic_proves_nothing() {
    use crate::lifecycle::planted::dropping;
    let Some(z3) = z3() else { return };
    let ts = system_from(
        r#"
entity Line "明細" {
  id: Int @pk
  qty: Int
  off: Int @null
  net: Int @null @derived(qty - off)
}
usecase Add "追加"
usecase Cut "値引き"
creates(Add, Line)
chooses(Add, Line.qty)
condition Covers "値引き以上"
holds(Covers, Line.qty >= 2)
applies_to(Covers, Cut)
sets(Cut, Line.off == 2)
forbidden(Line, net < 0)
"#,
        Bounds::VERIFY,
    );
    let solve = || {
        let mut solvers = [Z3::start(&z3).expect("z3 starts")];
        prove::prove(
            &ts,
            None,
            &[0],
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        )
        .expect("z3 answers")
    };
    let proof = solve();
    assert_eq!(proof.proved(), 1, "{proof:?}");
    assert!(proof.faults.is_empty(), "{:?}", proof.faults);
    let proof = dropping("prove_arith", solve);
    assert_eq!(proof.proved(), 0, "{proof:?}");
    let says = "disagrees with the native comparison";
    assert!(
        proof.faults.iter().any(|f| f.contains(says)),
        "{:?}",
        proof.faults
    );
}

/// The encoding's steps against the native ones at one instance (claim B1, C23): a proof at
/// the run's bounds is checked on the twin's graph. Nothing planted, the rule is proved; a
/// choice of every number narrowed in `Enc::one_of` (the numbers start one higher, so the
/// encoding loses a step the explorer makes) is caught, and the proof then proves nothing.
#[test]
fn a_narrowed_step_proves_nothing() {
    use crate::lifecycle::planted::dropping;
    let Some(z3) = z3() else { return };
    let model = model_from(FILL);
    let ts = TransitionSystem::build(&model, Bounds::VERIFY, &Scope::ALL).ts;
    let twin = prove::mining_twin(&model, &Scope::ALL, &ts).expect("a twin at one instance");
    let rules: Vec<usize> = (0..ts.invariants().len()).collect();
    let solve = || {
        let mut solvers = [Z3::start(&z3).expect("z3 starts")];
        prove::prove(
            &ts,
            Some(&twin),
            &rules,
            &BTreeSet::new(),
            &mut solvers,
            ProveOptions::default(),
        )
        .expect("z3 answers")
    };
    let proof = solve();
    assert_eq!(proof.proved(), rules.len(), "{proof:?}");
    assert!(proof.faults.is_empty(), "{:?}", proof.faults);
    let proof = dropping("prove_one_of", solve);
    assert_eq!(proof.proved(), 0, "{proof:?}");
    assert!(
        proof
            .faults
            .iter()
            .any(|f| f.contains("the step Bump") && f.contains("no model of `Enc::step`")),
        "{:?}",
        proof.faults
    );
}
