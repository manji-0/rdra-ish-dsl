//! Places an order with 1, 2 and 20 lines over the test tables, a mark before each.

use shop::domain::*;
use shop::svc::db::test_port;

fn main() {
    let mut port = test_port();
    let db = port.0.database();
    let mut tx = db.begin().unwrap();
    for n in 1..=20 {
        let row = Product {
            id: n.into(),
            stock: 100,
        };
        assert!(tx.insert_product(&row).unwrap());
    }
    StoreTx::commit(tx).unwrap();
    for lines in [1, 2, 20] {
        println!("-- {lines}");
        let placed = execute_place::<_, PlaceError>(db, 1.into(), |_, _| {
            Ok(PlaceValues {
                line_id: None,
                line_qty: 1,
                order_id: None,
                more_line_rows: (2..=lines)
                    .map(|n| PlaceMoreLineRow {
                        product: n.into(),
                        values: PlaceMoreLineValues {
                            line_id: None,
                            line_qty: 1,
                        },
                    })
                    .collect(),
            })
        });
        placed.unwrap();
    }
}
