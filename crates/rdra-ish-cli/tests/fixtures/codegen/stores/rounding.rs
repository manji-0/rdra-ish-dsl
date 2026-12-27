//! The program of rounding.ts in Rust. `ran!` gives the value of a call of a store, which the
//! `prepared` of the async ones awaits.
use shop::domain::{
    Charge, ChargeStore, Db, PaidRate, PaidSlot, RaisedEvent, RateId, RateRow, RateStatus,
    RateStore, RunStore, SlotId, SlotRow, SlotStatus, SlotStore, StoreTx,
};

#[macro_use]
mod prepared;

fn main() {
    prepared::run(rounding());
}

#[allow(unused_mut)] // the async stores begin on a shared database
async fn rounding() {
    let mut db = prepared::prepared().await;
    let texts = [
        (Some("1.0005"), "2.5", "2026-11-07T09:00:00.1234567Z"),
        (Some("-1.0005"), "-2.5", "2026-12-31T23:59:59.9999996Z"),
        (Some("1673.93549999"), "99.49", "2027-01-01T05:29:59.9999999+05:30"),
        (Some("-0.0004"), "-0.4", "2028-02-28T23:59:59.99999951-00:30"),
        (None, "99.5", "2026-11-07T09:00:00.00000049999Z"),
    ];
    for (id, (amount, units, at)) in (1..).zip(texts) {
        let mut tx = ran!(db.begin());
        let row = Charge {
            id: id.into(),
            amount: amount.map(|text| text.parse().unwrap()),
            units: units.parse().unwrap(),
            at: at.parse().unwrap(),
        };
        assert!(ran!(tx.insert_charge(&row)));
        let held = ran!(tx.load_charge(&row.id)).unwrap();
        let amount = held.amount.map_or("null".to_string(), |v| v.to_string());
        println!("{amount} {} {}", held.units, held.at);
        ran!(tx.commit());
    }

    let mut tx = ran!(db.begin());
    let [long, held, next] = ["2.675", "2.68", "2.6800"].map(|t| t.parse::<RateId>().unwrap());
    let mut written = Vec::new();
    for pct in [&long, &held] {
        let row = RateRow { pct: pct.clone(), status: RateStatus::Open };
        written.push(ran!(tx.insert_rate(&row)));
    }
    let row = ran!(tx.load_rate(&next)).unwrap();
    let event = |rate_id| RaisedEvent::PaidRate(PaidRate { rate_id });
    ran!(tx.record_raised_event(&event(long)));
    let raised = ran!(tx.has_raised_event(&event(held)));
    println!("{} {} {} {raised}", written[0], written[1], row.pct);

    let texts = ["2026-11-07T18:00:00.1234567+09:00", "2026-11-07T09:00:00.123457Z"];
    let [long, held] = texts.map(|t| t.parse::<SlotId>().unwrap());
    let mut written = Vec::new();
    for at in [&long, &held] {
        let row = SlotRow { at: at.clone(), status: SlotStatus::Open };
        written.push(ran!(tx.insert_slot(&row)));
    }
    let row = ran!(tx.load_slot(&long)).unwrap();
    let event = |slot_id| RaisedEvent::PaidSlot(PaidSlot { slot_id });
    ran!(tx.record_raised_event(&event(held)));
    let raised = ran!(tx.has_raised_event(&event(long)));
    println!("{} {} {} {raised}", written[0], written[1], row.at);
    ran!(tx.commit());
}
