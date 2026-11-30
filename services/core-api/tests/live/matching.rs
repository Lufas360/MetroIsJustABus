//! 004 T013: matching a dated trip to the active timetable (research R4 steps 1 and 2,
//! LIV-008, LIV-009).

use crate::common;

use chrono::NaiveDate;
use common::live::*;
use core_api::{
    live::matching::{TripRef, Unmatched, lookup_trip},
    network::ActiveTimetable,
};
use sqlx::PgPool;

async fn lookup(pool: &PgPool, id: &str, active: ActiveTimetable) -> Result<TripRef, Unmatched> {
    let mut conn = pool.acquire().await.unwrap();
    lookup_trip(&mut conn, id, active).await.unwrap()
}

#[sqlx::test]
async fn a_trip_of_the_active_timetable_on_its_day_matches(pool: PgPool) {
    load_network(&pool).await;
    assert_eq!(
        lookup(&pool, S1_TRIP, ActiveTimetable::Official).await,
        Ok(TripRef {
            dated_trip_id: S1_TRIP.into(),
            planned_trip_id: "S1-out.wd.1".into(),
            service_date: NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            line_id: "S1".into(),
        })
    );
}

#[sqlx::test]
async fn malformed_and_missing_trips_are_unknown(pool: PgPool) {
    load_network(&pool).await;
    for id in [
        "S1-out.wd.1",
        "S1-out.wd.1@2026-11-31",
        "@2026-11-16",
        "nope@2026-11-16",
    ] {
        assert_eq!(
            lookup(&pool, id, ActiveTimetable::Official).await,
            Err(Unmatched::UnknownTrip),
            "{id}"
        );
    }
}

#[sqlx::test]
async fn a_trip_of_the_other_timetable_is_inactive(pool: PgPool) {
    load_network(&pool).await;
    let derived = insert_derived_trip(&pool).await;
    let id = format!("{derived}@{MONDAY}");
    assert_eq!(
        lookup(&pool, &id, ActiveTimetable::Official).await,
        Err(Unmatched::InactiveTimetable)
    );
    assert!(lookup(&pool, &id, ActiveTimetable::Derived).await.is_ok());
    assert_eq!(
        lookup(&pool, S1_TRIP, ActiveTimetable::Derived).await,
        Err(Unmatched::InactiveTimetable)
    );
}

#[sqlx::test]
async fn a_retired_trip_does_not_match(pool: PgPool) {
    load_network(&pool).await;
    retire_trip(&pool, "S1-out.wd.1").await;
    assert_eq!(
        lookup(&pool, S1_TRIP, ActiveTimetable::Official).await,
        Err(Unmatched::RetiredTrip)
    );
}

#[sqlx::test]
async fn a_service_date_without_that_timetable_has_no_service(pool: PgPool) {
    load_network(&pool).await;
    for date in ["2026-11-14", "2026-11-15", "2026-12-08", "2026-09-09"] {
        // Saturday, Sunday, national holiday on a Tuesday, working day before valid_from.
        assert_eq!(
            lookup(
                &pool,
                &format!("S1-out.wd.1@{date}"),
                ActiveTimetable::Official
            )
            .await,
            Err(Unmatched::NoService),
            "{date}"
        );
    }
    assert!(
        lookup(&pool, "S1-out.sa.1@2026-11-14", ActiveTimetable::Official)
            .await
            .is_ok()
    );
}

#[sqlx::test]
async fn a_trip_after_midnight_belongs_to_its_service_date(pool: PgPool) {
    load_network(&pool).await;
    let night = insert_after_midnight_trip(&pool).await;
    let matched = lookup(
        &pool,
        &format!("{night}@{MONDAY}"),
        ActiveTimetable::Official,
    )
    .await
    .unwrap();
    assert_eq!(
        matched.service_date,
        NaiveDate::from_ymd_opt(2026, 11, 16).unwrap()
    );
    // The calendar date of its last stops is a Tuesday, but the dated id carries Monday.
    assert_eq!(
        lookup(
            &pool,
            &format!("{night}@2026-11-15"),
            ActiveTimetable::Official
        )
        .await,
        Err(Unmatched::NoService)
    );
}
