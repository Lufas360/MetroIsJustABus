//! FR-12/16: transaction rollback, races, replay and storage recovery.
use bus_simulator::{
    model::FaultRequest,
    store::{ControlError, MIGRATOR, Store},
};
use chrono::{TimeZone, Utc};
use contracts::telemetry::{PositionReport, TelemetryMessage};
use sqlx::PgPool;
use uuid::Uuid;
fn at(seconds: i64) -> chrono::DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + seconds, 0).unwrap()
}
fn report(id: &str) -> TelemetryMessage {
    TelemetryMessage::Position(PositionReport {
        vehicle_id: id.into(),
        trip_id: None,
        lat: 40.2,
        lon: -8.4,
        recorded_at: at(0),
        sequence: 0,
    })
}
async fn setup(pool: PgPool) -> Store {
    MIGRATOR.run(&pool).await.unwrap();
    let store = Store(pool);
    store.register("bus-01").await.unwrap();
    store
}
#[sqlx::test]
async fn concurrent_ticks_allocate_once_and_restart_never_reuses_sequence(pool: PgPool) {
    let s = setup(pool).await;
    let (a, b) = tokio::join!(
        s.tick("bus-01", at(0), |_, _| vec![report("bus-01")]),
        s.tick("bus-01", at(0), |_, _| vec![report("bus-01")])
    );
    assert_ne!(a.unwrap(), b.unwrap());
    assert_eq!(s.state("bus-01").await.unwrap().sequence, 1);
    let pending = s.claim("bus-01", at(0)).await.unwrap().unwrap();
    // Lost ack + replacement process reclaims exactly the original message after timeout.
    assert!(s.claim("bus-01", at(9)).await.unwrap().is_none());
    let restarted = Store(s.0.clone());
    assert_eq!(
        restarted.claim("bus-01", at(10)).await.unwrap(),
        Some(pending.clone())
    );
    restarted
        .delivered("bus-01", &pending, true, at(10))
        .await
        .unwrap();
    restarted
        .tick("bus-01", at(15), |_, _| vec![report("bus-01")])
        .await
        .unwrap();
    assert_eq!(
        restarted
            .claim("bus-01", at(15))
            .await
            .unwrap()
            .unwrap()
            .sequence(),
        2
    );
}
#[sqlx::test]
async fn invalid_batch_rolls_back_progress_and_queue(pool: PgPool) {
    let s = setup(pool).await;
    assert!(
        s.tick("bus-01", at(0), |v, _| {
            v.delay_ms = 500;
            vec![report("bus-01"), report("another-bus")]
        })
        .await
        .is_err()
    );
    assert_eq!(s.pending("bus-01").await.unwrap(), 0);
    let state = s.state("bus-01").await.unwrap();
    assert_eq!(state.sequence, 0);
    assert_eq!(state.delay_ms, 0);
}
#[sqlx::test]
async fn positions_coalesce_but_claimed_messages_are_immutable(pool: PgPool) {
    let s = setup(pool).await;
    for n in [0, 5, 10] {
        s.tick("bus-01", at(n), |_, _| vec![report("bus-01")])
            .await
            .unwrap();
    }
    assert_eq!(s.pending("bus-01").await.unwrap(), 1);
    let m = s.claim("bus-01", at(10)).await.unwrap().unwrap();
    assert_eq!(m.sequence(), 3);
    s.tick("bus-01", at(15), |_, _| vec![report("bus-01")])
        .await
        .unwrap();
    assert_eq!(s.pending("bus-01").await.unwrap(), 2);
    s.delivered("bus-01", &m, false, at(15)).await.unwrap();
    assert!(s.claim("bus-01", at(15)).await.unwrap().is_none());
    assert_eq!(s.claim("bus-01", at(16)).await.unwrap(), Some(m));
}
#[sqlx::test]
async fn fault_replay_is_atomic_across_vehicles_and_survives_expiry(pool: PgPool) {
    let s = setup(pool).await;
    s.register("bus-02").await.unwrap();
    let id = Uuid::new_v4();
    let req = FaultRequest::Offline {
        duration_seconds: 31,
    };
    let (a, b) = tokio::join!(
        s.control("bus-01", id, req.clone(), at(0)),
        s.control("bus-01", id, req.clone(), at(0))
    );
    assert_eq!(a.unwrap(), b.unwrap());
    assert!(matches!(
        s.control("bus-02", id, req.clone(), at(1)).await,
        Err(ControlError::Conflict)
    ));
    s.tick("bus-01", at(0), |_, _| vec![report("bus-01")])
        .await
        .unwrap();
    assert!(s.claim("bus-01", at(30)).await.unwrap().is_none());
    assert!(s.claim("bus-01", at(31)).await.unwrap().is_some());
    let original = s.control("bus-01", id, req, at(99)).await.unwrap();
    assert_eq!(original.expires_at, Some(at(31)));
    assert!(matches!(
        s.control("bus-01", id, FaultRequest::Reset, at(99)).await,
        Err(ControlError::Conflict)
    ));
}
#[sqlx::test]
async fn duplicate_replays_original_identity_and_does_not_allocate(pool: PgPool) {
    let s = setup(pool).await;
    assert!(matches!(
        s.control("bus-01", Uuid::new_v4(), FaultRequest::Duplicate, at(0))
            .await,
        Err(ControlError::NoMessage)
    ));
    s.tick("bus-01", at(0), |_, _| vec![report("bus-01")])
        .await
        .unwrap();
    let m = s.claim("bus-01", at(0)).await.unwrap().unwrap();
    s.delivered("bus-01", &m, true, at(0)).await.unwrap();
    s.control("bus-01", Uuid::new_v4(), FaultRequest::Duplicate, at(1))
        .await
        .unwrap();
    assert_eq!(s.claim("bus-01", at(1)).await.unwrap(), Some(m));
    assert_eq!(s.state("bus-01").await.unwrap().sequence, 1);
}
