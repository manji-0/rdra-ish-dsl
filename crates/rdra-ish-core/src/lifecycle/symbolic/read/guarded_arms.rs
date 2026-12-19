use super::{arms, ArmTaken, Reader, Stop, Taken, View};
use crate::lifecycle::symbolic::learn::{reach_with, Budget, Order, Refine};
use crate::lifecycle::symbolic::CALL_BUDGET;
use crate::lifecycle::tests::{ent, system_from};
use crate::lifecycle::{Bounds, Caps, LabelledEdges};

fn item_arms(src: &str) -> Vec<ArmTaken> {
    let ts = system_from(src, Bounds::VERIFY);
    let item = ent(&ts, "Item");
    let run = ts.clone().run(Caps::VERIFY);
    assert!(run.complete);
    let explicit = ts.state_model_findings(item, &run.graph()).arms;

    let orbits = ts.clone().run_annotated_orbits(Caps::VERIFY);
    assert!(orbits.complete());
    assert_eq!(orbits.state_model_findings(item).arms, explicit);

    let labels = LabelledEdges::new(&ts, run.graph().edges());
    let graph = labels.graph(&run.states, true);
    assert_eq!(ts.state_model_findings(item, &graph).arms, explicit);

    for refine in [Refine::Never, Refine::Always] {
        let reached = reach_with(&ts, Budget::calls(CALL_BUDGET), refine, Order::Actions).unwrap();
        let symbolic = arms(&View::new(&ts, &reached), item);
        if explicit.iter().any(|a| matches!(a.taken, Taken::Never(_))) {
            assert_eq!(symbolic, Err(Stop::Found(Reader::Arm)));
        } else {
            assert_eq!(symbolic.unwrap(), explicit);
        }
    }
    explicit
}

#[test]
fn a_self_loop_does_not_choose_the_value_of_another_row() {
    let found = item_arms(
        r#"
entity Item "Item" { id: Int @pk tier: Enum(a, b) @default(a) }
usecase Create "Create"
usecase SetB "SetB"
usecase Pick "Pick"
creates(Create, Item)
sets(SetB, Item.tier == b)
condition IsA "IsA"
holds(IsA, Item.tier == a)
condition IsB "IsB"
holds(IsB, Item.tier == b)
applies_to(IsA, Pick)
sets(Pick, Item.tier == a).when(IsA)
sets(Pick, Item.tier == b).when(IsB)
"#,
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].taken, Taken::Yes);
    let Taken::Never(warning) = &found[1].taken else {
        panic!("{found:?}");
    };
    assert_eq!(warning.name(&[]), "Choice_Pick_Item_tier_b");
}

#[test]
fn an_untouched_row_does_not_take_a_self_transition() {
    let found = item_arms(
        r#"
entity Item "Item" { id: Int @pk status: Enum(open, done) @default(open) }
usecase Make "Make"
usecase Go "Go"
creates(Make, Item)
condition Closed "Closed"
holds(Closed, Item.status == done)
transitions(Go, Item.status, open -> open).when(Closed)
transitions(Go, Item.status, open -> done)
"#,
    );
    assert_eq!(found.len(), 1);
    let Taken::Never(warning) = &found[0].taken else {
        panic!("{found:?}");
    };
    assert_eq!(warning.name(&[]), "Arm_Go_open_open");
}

#[test]
fn choosing_the_current_value_counts_when_only_another_entity_changes() {
    let found = item_arms(
        r#"
variation Color "Color" {
  red "red"
  blue "blue"
}
entity Item "Item" { id: Int @pk color: Color }
entity Job "Job" { id: Int @pk status: Enum(open, done) @default(open) }
relate(Job, Item, N:1)
usecase Make "Make"
usecase Finish "Finish"
creates(Make, Item)
creates(Make, Job)
sets(Make, Item.color == red)
condition Red "Red"
holds(Red, Item.color == red)
transitions(Finish, Job.status, open -> done)
chooses(Finish, Item.color, red).when(Red)
after(Finish).assert(Item.color == blue)
"#,
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].taken, Taken::Yes);
}
