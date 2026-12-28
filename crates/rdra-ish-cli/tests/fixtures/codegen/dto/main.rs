//! Reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or `refused <why>`, then
//! what printing the value and its wire form shows.

use shop::api::dto::{api_routes, create_order, ApiHandlers, CreateOrderRequestWire, Keys, Names, Ranges, Rules};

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

    let path = std::env::args().nth(2).expect("a second file");
    for line in std::fs::read_to_string(path).expect("reads").lines() {
        let read = if line.starts_with(r#"{"qty""#) {
            serde_json::from_str::<Ranges>(line).map(|_| ())
        } else {
            serde_json::from_str::<Rules>(line).map(|_| ())
        };
        match read {
            Ok(()) => println!("rule ok"),
            Err(e) => println!("rule refused {e}"),
        }
    }

    let read = |text: &str| serde_json::from_str::<create_order::Response>(text);
    assert!(matches!(
        read(r#"{"order_id":1,"customer_id":2,"status":"paid"}"#),
        Ok(create_order::Response::OrderResponse(_))
    ));
    assert!(matches!(
        read(r#"{"order_id":1.0}"#),
        Ok(create_order::Response::AcceptedResponse(_))
    ));
    assert!(read(r#"{"order_id":"1"}"#).is_err());
    let at: create_order::PathParams =
        serde_json::from_str(r#"{"tenant-id":"t","id":"7"}"#).expect("the path's parameters");
    assert!(serde_json::from_str::<create_order::PathParams>(
        r#"{"tenant-id":"a\u0000","id":"7"}"#
    )
    .is_err());
    assert_eq!((at.tenant_id.as_str(), at.id.as_str()), ("t", "7"));
    let names = r#"{"string":"a","object":"b","value":"c","error":null,"text":"abc","self_":true,"match":true,"func":true,"camelCase":1,"__proto__":2,"a_name_far_longer_than_the_forty_characters_gofmt_aligns":3,"last":4}"#;
    let nul = names.replace(r#""string":"a""#, r#""string":"\u0000""#);
    assert!(serde_json::from_str::<Names>(&nul).is_err());
    let read: Names = serde_json::from_str(names).expect("the names");
    assert_eq!(serde_json::to_string(&read).expect("writes"), names);
    let keys = r#"{"day":"2026-11-07","factor":"1.25","at":"2026-11-07T09:00:00Z","amount":"3.50","is_on":true,"was_on":false}"#;
    let read: Keys = serde_json::from_str(keys).expect("the keys");
    assert_eq!(serde_json::to_string(&read).expect("writes"), keys);
    assert_eq!(create_order::PATH, "/tenants/{tenant-id}/orders/{id}");
    let served = api_routes(ApiHandlers { create_order: 1, cancel_order: 2, open_orders: 3, dto: 4 });
    let served: Vec<_> = served.iter().map(|r| (r.method, r.path, r.handler)).collect();
    assert_eq!(
        served,
        [
            ("GET", "/dto", 4),
            ("DELETE", "/strings.json/open", 3),
            ("DELETE", "/strings.json/{id}", 2),
            ("POST", "/tenants/{tenant-id}/orders/{id}", 1),
        ]
    );
    println!("contract holds");
}
