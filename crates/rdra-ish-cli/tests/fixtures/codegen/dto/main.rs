//! Reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or `refused <why>`, then
//! what printing the value and its wire form shows.

use shop::api::dto::{create_order, CreateOrderRequestWire, Names};

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    for line in std::fs::read(path).expect("reads").split(|b| *b == b'\n') {
        if line.is_empty() {
            continue;
        }
        match serde_json::from_slice::<create_order::Request>(line) {
            Ok(v) => {
                println!("ok {}", serde_json::to_string(&v).expect("writes"));
                println!("shown {v:?} {:?}", CreateOrderRequestWire::from(v.clone()));
            }
            Err(e) => println!("refused {e}"),
        }
    }

    let read = |text: &str| serde_json::from_str::<create_order::Response>(text);
    assert!(matches!(
        read(r#"{"order_id":1,"customer_id":2,"status":"paid"}"#),
        Ok(create_order::Response::OrderResponse(_))
    ));
    assert!(matches!(
        read(r#"{"order_id":1}"#),
        Ok(create_order::Response::AcceptedResponse(_))
    ));
    assert!(read(r#"{"order_id":"1"}"#).is_err());
    let at: create_order::PathParams =
        serde_json::from_str(r#"{"tenant-id":"t","id":"7"}"#).expect("the path's parameters");
    assert_eq!((at.tenant_id.as_str(), at.id.as_str()), ("t", "7"));
    serde_json::from_str::<Names>(
        r#"{"string":"a","object":"b","value":"c","text":"abc","self_":true,"match":true,"func":true,"camelCase":1}"#,
    )
    .expect("the names");
    assert_eq!(create_order::PATH, "/tenants/{tenant-id}/orders/{id}");
    println!("contract holds");
}
