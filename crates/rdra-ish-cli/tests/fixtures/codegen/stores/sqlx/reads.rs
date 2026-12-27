//! The declared reads over the exported schema: the pages of each sort put together are the one
//! page that holds every row, whatever its nulls are.
use shop::domain::{Date, DateTime, Db, Decimal, MemberId, Money, Parcel, ParcelStore, StoreTx, TeamId};
use shop::svc::{db::Database, reads::*};
use sqlx::AssertSqlSafe;

fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    runtime.unwrap().block_on(run());
}

/// Reads the pages of `$read` by `$query`, a few rows at a time, and gives all rows in order.
macro_rules! paged {
    ($db:expr, $read:ident, $query:expr, $after:ident, $limit:ident) => {{
        let mut whole = $query;
        whole.$limit = 1000;
        let all = $read(&$db.0, &whole).await.unwrap();
        assert!(all.next.is_none());
        for size in [1, 3, 7] {
            let mut query = whole.clone();
            query.$limit = size;
            let (mut rows, mut pages) = (Vec::new(), 0);
            loop {
                let page = $read(&$db.0, &query).await.unwrap();
                rows.extend(page.rows);
                pages += 1;
                assert!(pages < 1000, "the pages of {} never end", stringify!($read));
                match page.next {
                    Some(next) => query.$after = Some(next),
                    None => break,
                }
            }
            assert_eq!(rows, all.rows, "{} by {size}", stringify!($read));
        }
        all.rows
    }};
}

async fn run() {
    let args: Vec<String> = std::env::args().collect();
    let (url, before) = (&args[1], &args[2]);
    let db = Database::open(url).await.unwrap();
    let schema = std::fs::read_to_string("schema.sql").unwrap();
    let mut rows = r#"INSERT INTO "Team" ("id", "name") VALUES (1, 'a'), (2, 'b');"#.to_string();
    let mut n = 0;
    for rank in ["NULL", "'low'", "'mid'", "'top'"] {
        for score in ["NULL", "1", "9007199254740991"] {
            for paid in ["NULL", "9.50", "10.25"] {
                for team in [1, 1, 2] {
                    n += 1;
                    let (kind, limit, after, day) = (n % 2, n % 5, n % 3 == 0, 1 + n % 4);
                    rows.push_str(&format!(
                        r#"INSERT INTO "members" ("team_id", "email", "rank", "type", "limit", "after", "score", "paidIn", "joined_on")
                           VALUES ({team}, 'm{n:03}@example.com', {rank}, {kind}, {limit}, {after}, {score}, {paid}, '2026-12-{day:02}');"#
                    ));
                }
            }
        }
    }
    for (i, at) in ["09:00:00Z", "09:00:00.25Z", "09:00:00.250001Z", "10:00:00Z"].iter().enumerate() {
        for (j, cost) in ["9.5", "10", "10.01"].iter().enumerate() {
            for gone in ["NULL", "'2026-12-26T00:00:00Z'"] {
                let id = format!("{i}{j}{}", gone.len());
                rows.push_str(&format!(
                    r#"INSERT INTO "Visit" ("id", "member_id", "at", "cost", "gone_at") VALUES ('{id}', 1, '2026-12-25T{at}', {cost}, {gone});"#
                ));
            }
        }
    }
    for number in 1..=9 {
        rows.push_str(&format!(r#"INSERT INTO "Slot" ("room", "number") VALUES ('x', {number});"#));
    }
    for sql in [before.as_str(), &schema, &rows] {
        sqlx::raw_sql(AssertSqlSafe(sql)).execute(&db.0).await.unwrap();
    }
    let team_id = TeamId::from(1);

    // The page of a read by a use case, and one by an API that maps other names.
    let limit = 0;
    let by_rank = paged!(db, members_member, MembersMemberQuery { team_id, after: None, limit }, after, limit);
    let ranks = paged!(db, members_member_2, MembersMember2Query { team_id, after: None, limit }, after, limit);
    let limits = paged!(db, member_api_member_2, MemberApiMember2Query { team_id, after: None, limit }, after, limit);
    println!("pages of {} {} {}", by_rank.len(), ranks.len(), limits.len());

    // A column may be called `limit` or `after`.
    let of = MembersMember3Query { team_id, r#type: 1, limit: 2, after: false, after_: None, limit_2: 0 };
    let named = paged!(db, members_member_3, of, after_, limit_2);
    assert!(!named.is_empty());
    assert!(named.iter().all(|m| m.r#type == 1 && m.limit == 2 && !m.after && m.team_id == team_id));

    // The instants differ by less than the seconds, and a deleted visit is on no page.
    let of = MembersVisitQuery { member_id: MemberId::from(1), after: None, limit };
    let visits = paged!(db, members_visit, of, after, limit);
    let costs: Vec<&str> = visits.iter().map(|v| v.cost.as_str()).collect();
    println!("{} visits, {}", visits.len(), costs[..3].join(" "));
    assert_eq!(visits[0].cost, "9.5".parse::<Money>().unwrap());
    assert_eq!(visits[0].at.as_str(), "2026-12-25T10:00:00Z");
    assert!(visits.iter().all(|v| v.gone_at.is_none()));

    let of = MembersSlotQuery { room: "x".to_string(), after: None, limit };
    let slots = paged!(db, members_slot, of, after, limit);
    let numbers: Vec<String> = slots.iter().map(|s| s.number.to_string()).collect();
    println!("slots {}", numbers.join(" "));

    // A page by its place, over a transaction as well as the pool.
    let mut tx = db.0.begin().await.unwrap();
    let mut offset = MembersMember4Query { team_id, limit: 50, offset: 0 };
    let all = members_member_4(&mut *tx, &offset).await.unwrap();
    (offset.limit, offset.offset) = (5, 10);
    assert_eq!(members_member_4(&mut *tx, &offset).await.unwrap(), all[10..15]);
    drop(tx);

    // The end of a range is not in it, and no row has no sum.
    let day = |text: &str| text.parse::<Date>().unwrap();
    let mut of = MembersMember5Query { team_id, joined_on_from: day("2026-12-01"), joined_on_to: day("2026-12-03") };
    let inside = by_rank.iter().filter(|m| m.joined_on < of.joined_on_to);
    let cents = |d: &Decimal| d.as_str().replace('.', "").parse::<i64>().unwrap();
    let expected: i64 = inside.filter_map(|m| m.paidIn.as_ref()).map(cents).sum();
    let sum = members_member_5(&db.0, &of).await.unwrap();
    assert_eq!(sum.as_ref().map(cents), Some(expected));
    of.joined_on_to = of.joined_on_from.clone();
    assert_eq!(members_member_5(&db.0, &of).await.unwrap(), None);
    println!("no rank: {}", members_member_6(&db.0, &MembersMember6Query { team_id }).await.unwrap());

    // The marked column is there and does not print.
    let mut of = MemberApiMemberQuery { team_id, email: "m001@example.com".to_string() };
    let found = member_api_member(&db.0, &of).await.unwrap();
    assert_eq!(found[0].mail, of.email);
    println!("{of:?}\n{:?}", found[0]);
    of.team_id = TeamId::from(2);
    assert!(member_api_member(&db.0, &of).await.unwrap().is_empty());
    parcels(&db).await;
}

/// Times in several offsets and amounts finer than their scale or very small, which the stores
/// write and the reads sort and bound by what they are worth.
async fn parcels(db: &Database) {
    let times = [
        "2026-12-31T23:30:00-01:00",
        "2027-01-01T00:29:59.999999Z",
        "2027-01-01T09:30:00.5+09:00",
        "2027-01-01T00:30:00.25Z",
        "2027-01-01T00:30:00Z",
        "2028-03-01T00:10:00+00:20",
    ];
    let fees = ["10.005", "10.001", "10.01", "9.999", "10", "-0.004"];
    let weights = ["0.00001", "0.0000123456789", "0.1", "12345678901234", "-0.00002", "0"];
    let mut sent = Vec::new();
    let mut tx = db.begin().await.unwrap();
    for i in 0..36 {
        let (a, b) = (i % 6, i / 6);
        let row = Parcel {
            id: format!("00000000-0000-4000-8000-0000000000{i:02}").parse().unwrap(),
            sent_at: times[a].parse().unwrap(),
            back_at: (b != 0).then(|| times[b].parse().unwrap()),
            fee: fees[a].parse().unwrap(),
            tax: (b != 1).then(|| fees[b].parse().unwrap()),
            weight: weights[(a + b) % 6].parse().unwrap(),
        };
        assert!(tx.insert_parcel(&row).await.unwrap());
        sent.push(row);
    }
    tx.commit().await.unwrap();

    let limit = 0;
    let by_time = paged!(db, members_parcel, MembersParcelQuery { after: None, limit }, after, limit);
    assert_eq!(by_time.len(), sent.len());
    assert!(by_time.is_sorted_by_key(|p| p.sent_at.clone()));
    for p in &by_time {
        let row = sent.iter().find(|s| s.id == p.id).unwrap();
        assert_eq!((&p.sent_at, &p.back_at, &p.weight), (&row.sent_at, &row.back_at, &row.weight));
    }
    let back = paged!(db, members_parcel_2, MembersParcel2Query { after: None, limit }, after, limit);
    let times: Vec<&DateTime> = back.iter().filter_map(|p| p.back_at.as_ref()).collect();
    assert!(times.is_sorted_by(|a, b| a >= b));
    let by_fee = paged!(db, members_parcel_3, MembersParcel3Query { after: None, limit }, after, limit);
    assert!(by_fee.is_sorted_by_key(|p| p.fee.clone()));
    let by_weight = paged!(db, members_parcel_4, MembersParcel4Query { after: None, limit }, after, limit);
    assert!(by_weight.is_sorted_by(|a, b| a.weight >= b.weight));

    // The sum is of the amounts as the rows show them, and the bounds are instants.
    let time = |text: &str| text.parse::<DateTime>().unwrap();
    let of = MembersParcel5Query {
        sent_at_from: time("2027-01-01T09:30:00+09:00"),
        sent_at_to: time("2026-12-31T19:30:00.500-05:00"),
    };
    let cents = |m: &Money| m.as_str().replace('.', "").parse::<i64>().unwrap();
    let inside = by_time.iter().filter(|p| p.sent_at >= of.sent_at_from && p.sent_at < of.sent_at_to);
    let (rows, expected) = inside.fold((0, 0), |(n, sum), p| (n + 1, sum + cents(&p.fee)));
    let sum = members_parcel_5(&db.0, &of).await.unwrap();
    assert_eq!((rows, sum.as_ref().map(cents)), (18, Some(expected)));
    println!("{rows} parcels, {}", sum.unwrap().as_str());
}
