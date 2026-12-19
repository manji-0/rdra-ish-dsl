#[path = "common/scratch.rs"]
mod scratch;

use std::process::Command;

fn check_after(uc: &str, model: &str, cap: &str) {
    let dir = scratch::scratch(&format!("classes_after_{uc}"));
    std::fs::write(dir.join("model.rdra"), model).unwrap();
    let name = format!("AfterAssert_{uc}_0");
    for symbolic in ["0", "1"] {
        for capped in [true, false] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_rdra-ish"));
            cmd.current_dir(&dir)
                .env("RDRA_ISH_SYMBOLIC", symbolic)
                .args(["verify", "--no-prove", "--deny-undecided"])
                .args(["--format", "json"]);
            if capped {
                cmd.args(["--max-states", cap]);
            }
            let out = cmd.arg("model.rdra").output().unwrap();
            assert_eq!(out.status.code(), Some(1), "{cmd:?}: {out:?}");
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                !stderr.contains(&format!("Vacuous_{name}")),
                "{cmd:?}: {stderr}"
            );
            let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            let check = report["checks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["name"] == name)
                .unwrap();
            assert!(
                check["verdict"] == "violated" || (capped && check["verdict"] == "not_decided"),
                "{cmd:?}: {report}"
            );
        }
    }
}

#[test]
fn a_create_choice_can_make_a_later_literal_write_change_the_state() {
    check_after(
        "Pick",
        r#"variation Color "Color" {
  red "red"
  blue "blue"
}
entity Item "Item" { id: Int @pk color: Color ok: Bool @default(false) }
usecase Pick "Pick"
usecase Make "Make"
creates(Make, Item)
sets(Pick, Item.color == red)
after(Pick).assert(Item.ok == true)
"#,
        "5",
    );
}

#[test]
fn a_choice_within_one_class_can_change_the_state_even_on_a_failing_row() {
    check_after(
        "Reroute",
        r#"variation Channel "Channel" {
  c1
  c2
  c3
  stop
}
entity Request "Request" { id: Int @pk channel: Channel ok: Bool @default(false) }
usecase A "A"
usecase B "B"
usecase Reroute "Reroute"
creates(A, Request)
sets(A, Request.channel == stop)
sets(A, Request.ok == true)
creates(B, Request)
chooses(Reroute, Request.channel, c1)
chooses(Reroute, Request.channel, c2)
after(Reroute).assert(Request.ok == true)
"#,
        "13",
    );
}
