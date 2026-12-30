//! A rename edits the text as it is now: a change just sent, or a file changed on disk that no
//! event told the server of.

mod common;

use std::path::Path;

use common::{offset, position, uri, Client};
use serde_json::{json, Value};

const DECLARES: &str = "entity Order \"Order\" { id: Int @pk }\n";
const USES: &str = "usecase Place \"Place\"\ncreates(Place, Order)\n";

fn rename(client: &mut Client, path: &Path, text: &str) -> Value {
    let at = text.find("Order").unwrap() + 1;
    client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri(path)}, "position": position(text, at),
            "newName": "Purchase"}),
    )
}

/// `text` with the edits `answer` has for `path`.
fn edited(answer: &Value, path: &Path, text: &str) -> String {
    let mut edits: Vec<_> = answer["result"]["changes"][uri(path)]
        .as_array()
        .unwrap_or_else(|| panic!("no edit of {}: {answer}", path.display()))
        .iter()
        .map(|e| {
            let (start, end) = (&e["range"]["start"], &e["range"]["end"]);
            (offset(text, start)..offset(text, end), &e["newText"])
        })
        .collect();
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut out = text.to_string();
    for (range, new) in edits {
        out.replace_range(range, new.as_str().unwrap());
    }
    out
}

#[test]
fn a_file_changed_on_disk_is_renamed_as_it_is_now() {
    let root = common::workspace("rdra_lsp_rename_disk");
    let (declares, uses) = (root.join("a.rdra"), root.join("b.rdra"));
    std::fs::write(&declares, DECLARES).unwrap();
    std::fs::write(&uses, USES).unwrap();
    let mut client = Client::initialized(&root);
    client.open(&declares, DECLARES);

    let now = format!("actor Clerk \"Clerk\"\n\n{USES}updates(Place, Order)\n");
    std::fs::write(&uses, &now).unwrap();
    let answer = rename(&mut client, &declares, DECLARES);

    assert_eq!(
        edited(&answer, &uses, &now),
        now.replace("Order", "Purchase")
    );
}

#[test]
fn a_rename_right_after_a_change_edits_the_changed_text() {
    let root = common::workspace("rdra_lsp_rename_change");
    let file = root.join("a.rdra");
    let text = format!("{DECLARES}{USES}");
    std::fs::write(&file, &text).unwrap();
    let mut client = Client::initialized(&root);
    client.open(&file, &text);

    // Two texts in one notification: the last one stands.
    let now = format!("actor Clerk \"Clerk\"\n\n{text}");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri(&file), "version": 2},
            "contentChanges": [{"text": "actor Old \"Old\"\n"}, {"text": now}]}),
    );
    let answer = rename(&mut client, &file, &now);

    assert_eq!(
        edited(&answer, &file, &now),
        now.replace("entity Order", "entity Purchase")
            .replace("Place, Order", "Place, Purchase")
    );
}
