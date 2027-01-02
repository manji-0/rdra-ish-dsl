//! The handlers of two calls that a condition on a total guards. `FAULT` names a mistake to plant.

use crate::domain::*;
use crate::dto::ApiFailure;
use crate::service::db::Database;

fn fault(name: &str) -> bool {
    std::env::var("FAULT").is_ok_and(|f| f == name)
}

fn refused<E: Into<ApiFailure>>(e: E) -> u16 {
    e.into().refusal().status
}

fn enrol(db: &mut Database, course: CourseId) -> u16 {
    let values =
        |_: &EnrolContext, _: &mut _| Ok::<_, EnrolError>(EnrolValues { enrolment_id: None });
    match execute_enrol(db, course, values) {
        Ok(_) => 204,
        // Says that the seat was given.
        Err(_) if fault("full_hidden") => 204,
        Err(e) => refused(e),
    }
}

fn file(db: &mut Database, claim: ClaimId) -> u16 {
    if fault("nothing_filed") {
        return 204;
    }
    execute_file_claim(db, claim).map_or_else(refused, |_| 204)
}

pub fn answer(db: &mut Database, path: &str) -> u16 {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let id = |text: &str| text.parse::<i64>().unwrap();
    match parts[..] {
        ["courses", course, "enrol"] => enrol(db, id(course).into()),
        ["claims", claim, "file"] => file(db, id(claim).into()),
        _ => 404,
    }
}
