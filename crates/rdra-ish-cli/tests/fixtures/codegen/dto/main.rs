//! Reads each line of the file as a CreateOrderRequest: `ok <its JSON>` or `refused <why>`, then
//! what printing the value and its wire form shows.

use shop::api::dto::{
    api_routes, create_order, typed, ApiFailure, ApiHandlers, Bag, CreateOrderRequestWire, Keys, Names,
    OrderLinesRequest, OrderLinesRequestWire, Ranges, Rules,
};

use shop::domain;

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

    let path = std::env::args().nth(3).expect("a third file");
    for line in std::fs::read_to_string(path).expect("reads").lines() {
        match serde_json::from_str::<OrderLinesRequest>(line) {
            Ok(v) => {
                println!("list ok {}", serde_json::to_string(&v).expect("writes"));
                println!(
                    "list shown {v:?} {:?}",
                    OrderLinesRequestWire::from(v.clone())
                );
            }
            Err(e) => println!("list refused {e}"),
        }
    }
    assert!(serde_json::from_str::<Bag>(r#"{"items":[]}"#).is_ok());

    // A request does not decide how long its refusal is, and the refusal still says what was expected.
    let long = "é".repeat(1_000_000);
    for text in [
        format!(r#"{{"items":[],"{long}":1}}"#),
        format!(r#"{{"items":"{long}"}}"#),
        format!(r#"{{"items":[{{"{long}":1}}]}}"#),
    ] {
        let error = serde_json::from_str::<Bag>(&text).map(|_| ()).expect_err("too long a name").to_string();
        assert!(error.len() < 600 && error.contains("é…"), "{error}");
        assert!(error.contains(", expected ") && error.contains(" at line 1 column "), "{error}");
    }

    let read = |text: &str| serde_json::from_str::<create_order::Response>(text);
    for (text, says) in [
        (
            r#"{"order_id":1,"customer_id":2,"status":"late"}"#,
            "not one of AcceptedResponse, OrderResponse; closest to OrderResponse: status: not a value of ",
        ),
        (
            r#"{"order_id":"1"}"#,
            "not one of AcceptedResponse, OrderResponse; closest to AcceptedResponse: not an integer",
        ),
        (
            r#"{"order_id":1,"customer_id":2,"status":"paid","note":1,"x":[2]}"#,
            "not one of AcceptedResponse, OrderResponse; closest to OrderResponse: unknown fields `note`, `x`, expected one of `order_id`, ",
        ),
        (r#"[1]"#, "invalid type: sequence, expected an object"),
    ] {
        let error = read(text).expect_err("none of them").to_string();
        assert!(error.starts_with(says), "{error}");
    }
    // An unknown field of an item is no field of the object that holds the item.
    for (text, says) in [
        (r#"{"lines":[{"product_id":1,"qty":2,"price":1}],"coupon":null}"#, "unknown field `price`, expected one of `product_id`, "),
        (r#"{"lines":[{"product_id":1,"qty":2,"price":1,"b":2}],"zz":1}"#, "unknown fields `price`, `b`, expected one of `product_id`, "),
        (r#"{"zz":1,"lines":[],"y":2}"#, "unknown fields `zz`, `y`, expected one of "),
    ] {
        let one = serde_json::from_str::<OrderLinesRequest>(text).expect_err("no field").to_string();
        assert!(one.starts_with(says), "{one}");
        let several = serde_json::from_str::<shop::api::dto::dto::Request>(text).expect_err("no field").to_string();
        assert!(several.contains(&format!("closest to OrderLinesRequest: {says}")), "{several}");
    }
    let many: String = (0..20).map(|i| format!(r#","k{i}":{{"a":[{i}]}}"#)).collect();
    let error = serde_json::from_str::<Bag>(&format!(r#"{{"x":1,"items":[]{many}}}"#)).map(|_| ()).expect_err("no fields").to_string();
    assert!(
        error.starts_with("unknown fields `x`, `k0`, `k1`, `k2`, `k3`, `k4`, `k5`, `k6`, `k7`, `k8`, expected `items` at line 1"),
        "{error}"
    );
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
    assert_eq!(
        (at.tenant_id.as_str(), at.id),
        ("t", domain::OrderId::from(7))
    );
    for (text, answer) in [
        (
            "abc|paid|2026-11-07|3|1.50|1|x",
            "abc|paid|2026-11-07|3|1.50|1|x",
        ),
        ("a|Paid|2026-13-07|4|1.5.0|0|x", "code"),
        ("abc|paid|2026-11-07|03|1|+1|x", "tier"),
        ("abc|paid|2026-11-07|3.0||1e0|x", "tier"),
        ("abc|paid|2026-11-07||1| 1|", "tier"),
        ("a\0b|paid|2026-11-07|1|1|1|x", "code"),
    ] {
        let parts: Vec<&str> = text.split('|').collect();
        let names = ["code", "status", "day", "tier", "amount", "size", "type"];
        let json: std::collections::BTreeMap<_, _> = names.into_iter().zip(parts).collect();
        let json = serde_json::to_string(&json).expect("writes");
        match serde_json::from_str::<typed::PathParams>(&json) {
            Ok(path) => {
                assert_eq!(path.tier, domain::TierId::from(3));
                let back = typed::PathTexts::from(path);
                assert_eq!((back.amount.as_str(), back.tier.as_str()), ("1.50", "3"));
                assert_eq!(text, answer);
            }
            // A NUL is refused before any field is read.
            Err(e) => assert!(
                e.to_string().starts_with(answer) || text.contains('\0'),
                "{e}"
            ),
        }
    }
    let names = r#"{"string":"a","object":"b","value":"c","error":null,"text":"abc","self_":true,"match":true,"func":true,"camelCase":1,"__proto__":2,"a_name_far_longer_than_the_forty_characters_gofmt_aligns":3,"last":4}"#;
    let nul = names.replace(r#""string":"a""#, r#""string":"\u0000""#);
    assert!(serde_json::from_str::<Names>(&nul).is_err());
    let read: Names = serde_json::from_str(names).expect("the names");
    assert_eq!(serde_json::to_string(&read).expect("writes"), names);
    let keys = r#"{"day":"2026-11-07","factor":"1.25","at":"2026-11-07T09:00:00Z","amount":"3.50","is_on":true,"was_on":false}"#;
    let read: Keys = serde_json::from_str(keys).expect("the keys");
    assert_eq!(serde_json::to_string(&read).expect("writes"), keys);
    assert_eq!(create_order::PATH, "/tenants/{tenant-id}/orders/{id}");
    let served = api_routes(ApiHandlers { create_order: 1, cancel_order: 2, open_orders: 3, dto: 4, typed: 5 });
    let served: Vec<_> = served.iter().map(|r| (r.method, r.path, r.handler)).collect();
    assert_eq!(
        served,
        [
            ("GET", "/dto", 4),
            ("DELETE", "/strings.json/open", 3),
            ("DELETE", "/strings.json/{id}", 2),
            ("POST", "/tenants/{tenant-id}/orders/{id}", 1),
            ("GET", "/{code}/{status}/{day}/{tier}/{amount}/{size}/{type}", 5),
        ]
    );
    refusals();
    println!("contract holds");
}

/// What a service of its own makes of a refusal, by `?` from the error of any use case.
#[derive(Debug, PartialEq)]
struct Answer(u16, &'static str, String);

impl<E: Into<ApiFailure>> From<E> for Answer {
    fn from(e: E) -> Self {
        let refusal = e.into().refusal();
        Answer(refusal.status, refusal.code, refusal.detail)
    }
}

fn refusals() {
    fn pay(e: domain::PayOrderError) -> Result<(), Answer> {
        Err(e)?
    }
    fn reopen(e: domain::ReopenOrderError) -> Result<(), Answer> {
        Err(e)?
    }
    let rejected = domain::Rejected { condition: "HasTotal", label: "An order of no debt", site: None };
    let broken = domain::NotEnabled { usecase: "PayOrder", conditions: vec![rejected.clone(), rejected.clone()] };
    let missing = domain::NotFound { usecase: "PayOrder", entity: "Order", id: "LEAK".into() };
    let lost = || domain::StoreFailed::new("PayOrder", std::io::Error::other("LEAK"));
    for (answer, status, code, detail) in [
        (pay(domain::NotEnabled { usecase: "PayOrder", conditions: vec![] }.into()), 409, "NotEnabled", "not possible in the current state"),
        (pay(broken.into()), 409, "NotEnabled", "An order of no debt; An order of no debt"),
        (pay(missing.clone().into()), 404, "NotFound", "no Order has this id"),
        (pay(rejected.into()), 422, "HasTotal", "An order of no debt"),
        (pay(lost().into()), 500, "StoreFailed", ""),
        (reopen(missing.into()), 404, "NotFound", "no Order has this id"),
        (Err(Answer::from(lost())), 500, "StoreFailed", ""),
        (Err(Answer::from(domain::InvalidArgument { usecase: "PayOrder", reason: "LEAK" })), 400, "InvalidArgument", "the arguments do not fit together"),
    ] {
        assert_eq!(answer, Err(Answer(status, code, detail.into())));
    }
}
