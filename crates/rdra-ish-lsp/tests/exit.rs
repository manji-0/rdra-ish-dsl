//! The server ends on `exit` while the client still holds its stdin open.

mod common;

use common::Client;
use serde_json::{json, Value};

#[test]
fn exit_after_shutdown_ends_the_server_with_0() {
    let root = common::workspace("rdra_lsp_exit");
    let mut client = Client::initialized(&root);
    client.send(json!({"jsonrpc": "2.0", "id": 7, "method": "shutdown"}));
    let answer = client.wait_for("the answer to shutdown", |m| m["id"] == 7);
    assert!(answer.get("error").is_none(), "{answer}");
    client.notify("exit", Value::Null);
    assert_eq!(client.exit_code(), Some(0));
}

#[test]
fn exit_without_shutdown_ends_the_server_with_1() {
    let root = common::workspace("rdra_lsp_exit_early");
    let mut client = Client::initialized(&root);
    client.notify("exit", Value::Null);
    assert_eq!(client.exit_code(), Some(1));
}

/// The answer to a `shutdown` still reaches a client that sent `exit` without waiting for it.
#[test]
fn an_answer_on_its_way_is_sent_before_the_end() {
    let root = common::workspace("rdra_lsp_exit_at_once");
    let mut client = Client::initialized(&root);
    client.send(json!({"jsonrpc": "2.0", "id": 7, "method": "shutdown"}));
    client.notify("exit", Value::Null);
    client.wait_for("the answer to shutdown", |m| m["id"] == 7);
    assert_eq!(client.exit_code(), Some(0));
}
