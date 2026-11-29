//! 005 T020: the passenger disruption list (Story 2; DIS-019, DIS-020, DIS-024, DIS-025, DIS-027;
//! SC-011). Requests go through the full router, so the access rule (P) is exercised too.

use axum::http::StatusCode;
use contracts::core_events::DisruptionScope::{Line, Stop, Trip};
use core_api::disruptions::Config;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    common::{Api, state},
    support::*,
};

fn api(pool: &PgPool) -> Api {
    Api::new(state(pool.clone()))
}

fn ids(reply: &Value) -> Vec<Uuid> {
    reply["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    ids.sort();
    ids
}

/// Story 2 scenario 2, on the mini network: `u1-a` is served only by U1, `U1-out.wd.1` calls at it.
#[sqlx::test]
async fn filters_include_the_related_lines_stops_and_trips_once_each(pool: PgPool) {
    load_network(&pool).await;
    let diversion =
        operator_disruption(&pool, "diversion", &[Line("U1".into())], ago(10), None).await;
    let cancellation = operator_disruption(
        &pool,
        "cancellation",
        &[Trip("U1-out.wd.1".into())],
        ago(10),
        None,
    )
    .await;
    let closure = operator_disruption(&pool, "other", &[Stop("u1-a".into())], ago(10), None).await;
    let elsewhere = operator_disruption(&pool, "delay", &[Line("S1".into())], ago(10), None).await;
    // Matches the stop filter twice (its stop and its line): listed once.
    let both = operator_disruption(
        &pool,
        "other",
        &[Stop("u1-a".into()), Line("U1".into())],
        ago(9),
        None,
    )
    .await;
    let api = api(&pool);

    let expected = sorted(vec![diversion, cancellation, closure, both]);
    for path in [
        "/api/v1/disruptions?stop=u1-a",
        "/api/v1/disruptions?line=U1",
        "/api/v1/disruptions?trip=U1-out.wd.1",
    ] {
        let reply = api.get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::OK, "{path}");
        let listed = ids(&reply.json);
        assert_eq!(listed.len(), expected.len(), "{path}: each once");
        assert_eq!(sorted(listed), expected, "{path}");
    }
    let all = ids(&api.get("/api/v1/disruptions", &[]).await.json);
    assert_eq!(
        sorted(all),
        sorted(vec![diversion, cancellation, closure, elsewhere, both])
    );
}

#[sqlx::test]
async fn bad_queries_answer_400_and_unknown_items_404(pool: PgPool) {
    load_network(&pool).await;
    let api = api(&pool);
    for path in [
        "/api/v1/disruptions?line=U1&stop=hub",
        "/api/v1/disruptions?lines=U1",
        "/api/v1/disruptions?limit=0",
        "/api/v1/disruptions?cursor=nope",
    ] {
        let reply = api.get(path, &[]).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{path}");
        assert_eq!(reply.json["error"], "invalid_query", "{path}");
    }
    for path in [
        "/api/v1/disruptions?line=U9",
        "/api/v1/disruptions?stop=nowhere",
        "/api/v1/disruptions?trip=U1-out.wd.99",
    ] {
        assert_eq!(
            api.get(path, &[]).await.status,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

#[sqlx::test]
async fn only_active_disruptions_whose_period_has_not_ended_are_listed(pool: PgPool) {
    load_network(&pool).await;
    let current = operator_disruption(&pool, "other", &[Line("U1".into())], ago(10), None).await;
    let upcoming = operator_disruption(
        &pool,
        "other",
        &[Line("U1".into())],
        ago(-60),
        Some(ago(-120)),
    )
    .await;
    let ended =
        operator_disruption(&pool, "other", &[Line("U1".into())], ago(60), Some(ago(30))).await;
    let closed = operator_disruption(&pool, "other", &[Line("U1".into())], ago(10), None).await;
    let dismissed = operator_disruption(&pool, "other", &[Line("U1".into())], ago(10), None).await;
    sqlx::query("UPDATE disruptions SET status = 'closed', close_cause = 'operator' WHERE id = $1")
        .bind(closed)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE disruptions SET status = 'dismissed' WHERE id = $1")
        .bind(dismissed)
        .execute(&pool)
        .await
        .unwrap();
    let listed = ids(&api(&pool).get("/api/v1/disruptions", &[]).await.json);
    // Newest start first: the upcoming one starts in an hour.
    assert_eq!(listed, [upcoming, current]);
    assert!(!listed.contains(&ended));
}

#[sqlx::test]
async fn a_never_published_automatic_disruption_is_hidden_from_passengers(pool: PgPool) {
    setup(&pool).await;
    // Opened and back under 5 minutes in one read: active, hold running, never published.
    delay(&pool, 301, ago(2)).await;
    delay(&pool, 250, ago(1)).await;
    pass(&pool).await;
    assert_eq!(automatic(&pool, S1_TRIP).await[0].status, "active");
    let reply = api(&pool).get("/api/v1/disruptions", &[]).await;
    assert!(ids(&reply.json).is_empty());
    // Staff still see it (their list is US3; the row is there).
    assert_eq!(automatic(&pool, S1_TRIP).await.len(), 1);
}

#[sqlx::test]
async fn the_passenger_body_has_no_delay_figure_and_returns_markup_as_text(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 400, ago(2)).await;
    pass(&pool).await;
    let markup = "<script>alert(1)</script> & <b>closed</b>";
    let id = operator_disruption(&pool, "other", &[Stop("hub".into())], ago(1), None).await;
    sqlx::query("UPDATE disruptions SET description = $2 WHERE id = $1")
        .bind(id)
        .bind(markup)
        .execute(&pool)
        .await
        .unwrap();
    let reply = api(&pool).get("/api/v1/disruptions", &[]).await;
    let items = reply.json["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 2);
    for item in &items {
        let text = item.to_string();
        assert!(
            !text.contains("delay_seconds") && !text.contains("delay_minutes"),
            "{text}"
        );
    }
    let automatic = items.iter().find(|i| i["origin"] == "automatic").unwrap();
    assert_eq!(automatic["kind"], "delay");
    assert_eq!(automatic["source"], "telemetry");
    assert_eq!(
        automatic["scopes"],
        serde_json::json!([{ "kind": "trip", "id": S1_PLANNED }])
    );
    assert_eq!(
        automatic["description"],
        "Trip delayed by more than 5 minutes."
    );
    assert!(automatic["starts_local"].as_str().is_some());
    let operator = items.iter().find(|i| i["origin"] == "operator").unwrap();
    assert_eq!(operator["description"], markup);
}

#[sqlx::test]
async fn paging_returns_every_item_once_in_order(pool: PgPool) {
    load_network(&pool).await;
    let mut created = Vec::new();
    for n in 0..5 {
        created.push(
            operator_disruption(&pool, "other", &[Line("U1".into())], ago(50 - n), None).await,
        );
    }
    let api = api(&pool);
    let mut seen = Vec::new();
    let mut path = "/api/v1/disruptions?limit=2".to_owned();
    loop {
        let reply = api.get(&path, &[]).await;
        seen.extend(ids(&reply.json));
        match reply.json["next_cursor"].as_str() {
            Some(cursor) => path = format!("/api/v1/disruptions?limit=2&cursor={cursor}"),
            None => break,
        }
    }
    created.reverse();
    assert_eq!(seen, created);
}

#[sqlx::test]
async fn the_out_of_date_flag_follows_processing_and_readiness_is_unaffected(pool: PgPool) {
    setup(&pool).await;
    let api = api(&pool);
    let flag = |reply: &Value| reply["automatic_may_be_out_of_date"].as_bool().unwrap();
    // No pass has run yet.
    assert!(flag(&api.get("/api/v1/disruptions", &[]).await.json));
    // A pass with nothing to process: no notice.
    pass(&pool).await;
    assert!(!flag(&api.get("/api/v1/disruptions", &[]).await.json));
    // An unread entry older than the threshold: behind.
    delay(&pool, 120, ago(5)).await;
    assert!(flag(&api.get("/api/v1/disruptions", &[]).await.json));
    pass(&pool).await;
    assert!(!flag(&api.get("/api/v1/disruptions", &[]).await.json));
    // The worker stopped: its last pass is older than the threshold.
    sqlx::query("UPDATE disruption_processing SET last_pass_at = now() - interval '2 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(flag(&api.get("/api/v1/disruptions", &[]).await.json));
    // A longer threshold counts the same two-minute-old pass as current.
    let mut conn = pool.acquire().await.unwrap();
    let lenient = Config {
        lag_threshold: std::time::Duration::from_secs(600),
        ..Config::default()
    };
    assert!(
        !core_api::disruptions::store::processing(&mut conn, &lenient)
            .await
            .unwrap()
            .may_be_out_of_date
    );
}

#[sqlx::test]
async fn with_the_database_gone_the_list_answers_503_never_an_empty_list(pool: PgPool) {
    load_network(&pool).await;
    let api = api(&pool);
    pool.close().await;
    let reply = api.get("/api/v1/disruptions", &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "database_unavailable");
}

#[sqlx::test]
async fn a_failing_worker_does_not_affect_line_browsing(pool: PgPool) {
    setup(&pool).await;
    delay(&pool, 400, ago(2)).await;
    // Every attempt to write a disruption fails, so each pass fails for this trip.
    sqlx::raw_sql(
        "CREATE FUNCTION fail_insert() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'injected failure'; END; $$;
         CREATE TRIGGER fail_insert BEFORE INSERT ON disruptions
             FOR EACH ROW EXECUTE FUNCTION fail_insert();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(pass(&pool).await.failures, 1);
    let api = api(&pool);
    assert_eq!(api.get("/api/v1/lines", &[]).await.status, StatusCode::OK);
    assert_eq!(
        api.get("/api/v1/stops/hub", &[]).await.status,
        StatusCode::OK
    );
    // The disruption list still answers, and says automatic ones may be out of date once the
    // failed pass is not recorded as complete.
    sqlx::query("UPDATE disruption_processing SET last_pass_at = now() - interval '2 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    let reply = api.get("/api/v1/disruptions", &[]).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["automatic_may_be_out_of_date"], true);
}

/// Story 2 scenario 1: the list is the same with and without an account.
#[sqlx::test]
async fn a_signed_in_passenger_sees_the_same_list(pool: PgPool) {
    use crate::common::{bearer, insert_account};
    use contracts::auth::Role;
    load_network(&pool).await;
    operator_disruption(&pool, "other", &[Line("U1".into())], ago(10), None).await;
    let passenger = insert_account(
        &pool,
        "rider@example.com",
        Role::Passenger,
        "a long password",
    )
    .await;
    let token = bearer(passenger, Role::Passenger);
    let api = api(&pool);
    let anonymous = api.get("/api/v1/disruptions", &[]).await;
    let signed_in = api
        .get("/api/v1/disruptions", &[("authorization", token.as_str())])
        .await;
    assert_eq!(signed_in.status, StatusCode::OK);
    assert_eq!(ids(&signed_in.json), ids(&anonymous.json));
    assert_eq!(ids(&signed_in.json).len(), 1);
}

/// Story 2 scenario 6: disruption data cannot be reached while the network can, so the list
/// answers 503 (never an empty list) and line, stop and schedule browsing keeps working.
#[sqlx::test]
async fn unreachable_disruption_data_answers_503_while_browsing_keeps_working(pool: PgPool) {
    load_network(&pool).await;
    operator_disruption(&pool, "other", &[Line("U1".into())], ago(10), None).await;
    sqlx::query("ALTER TABLE disruptions RENAME TO disruptions_unreachable")
        .execute(&pool)
        .await
        .unwrap();
    let api = api(&pool);
    let reply = api.get("/api/v1/disruptions", &[]).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.json["error"], "database_unavailable");
    assert_eq!(api.get("/api/v1/lines", &[]).await.status, StatusCode::OK);
    assert_eq!(
        api.get("/api/v1/stops/hub", &[]).await.status,
        StatusCode::OK
    );
    assert_eq!(
        api.get(&format!("/api/v1/trips?line=U1&date={MONDAY}"), &[])
            .await
            .status,
        StatusCode::OK
    );
}

/// Story 2 scenario 7: while processing is behind, the list still has what is stored.
#[sqlx::test]
async fn while_processing_is_behind_the_list_still_shows_what_is_stored(pool: PgPool) {
    setup(&pool).await;
    let stored = operator_disruption(&pool, "diversion", &[Line("U1".into())], ago(10), None).await;
    pass(&pool).await;
    delay(&pool, 120, ago(5)).await; // unread for longer than the threshold
    let reply = api(&pool).get("/api/v1/disruptions", &[]).await;
    assert_eq!(reply.json["automatic_may_be_out_of_date"], true);
    assert_eq!(ids(&reply.json), [stored]);
}
