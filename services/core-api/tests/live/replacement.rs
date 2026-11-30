//! 004 T021: a replacement bus (LIV-019 b, spec edge case "Replacement bus"; quickstart 8b).

use crate::common;

use common::live::{run::*, *};
use contracts::telemetry::StopEventKind::Departure;
use sqlx::PgPool;

#[sqlx::test]
async fn only_the_current_vehicle_moving_on_ends_the_trip_and_another_bus_revives_it(pool: PgPool) {
    load_network(&pool).await;
    let now = at("2026-11-16T08:10:00Z");
    let t = |s: &str| at(&format!("2026-11-16T08:00:{s}Z"));

    // Bus A runs T and reports a delay; bus B takes over and both name T.
    send_position(&pool, "bus-a", 1, Some(S1_TRIP), t("00"), now).await;
    stop(&pool, "bus-a", 2, S1_TRIP, "s1-a", Departure, t("40"), now).await;
    send_position(&pool, "bus-b", 1, Some(S1_TRIP), t("45"), now).await;
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap().2, "bus-b");

    // A reports no trip while B is the current vehicle: T stays active.
    send_position(&pool, "bus-a", 3, None, t("50"), now).await;
    assert_eq!(
        trip_row(&pool, S1_TRIP).await.unwrap(),
        ("active".into(), None, "bus-b".into(), Some(40))
    );

    // A names T again and becomes its current vehicle, then reports no trip: T ends.
    send_position(&pool, "bus-a", 4, Some(S1_TRIP), t("52"), now).await;
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap().2, "bus-a");
    send_position(&pool, "bus-a", 5, None, t("54"), now).await;
    let ended = (
        "ended".to_owned(),
        Some("vehicle_moved_on".to_owned()),
        "bus-a".to_owned(),
        Some(40),
    );
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap(), ended);

    // A's later message naming T does not revive it.
    send_position(&pool, "bus-a", 6, Some(S1_TRIP), t("56"), now).await;
    assert_eq!(trip_row(&pool, S1_TRIP).await.unwrap(), ended);

    // B's next message within the window does, and the delay is kept.
    send_position(&pool, "bus-b", 2, Some(S1_TRIP), t("58"), now).await;
    assert_eq!(
        trip_row(&pool, S1_TRIP).await.unwrap(),
        ("active".into(), None, "bus-b".into(), Some(40))
    );

    let changes: Vec<_> = delay_log(&pool)
        .await
        .into_iter()
        .map(|(_, change, delay, reason)| (change, delay, reason))
        .collect();
    assert_eq!(
        changes,
        vec![
            ("trip_activated".into(), None, None),
            ("delay_changed".into(), Some(40), None),
            (
                "trip_ended".into(),
                Some(40),
                Some("vehicle_moved_on".into())
            ),
            ("trip_activated".into(), Some(40), None),
        ]
    );
}
