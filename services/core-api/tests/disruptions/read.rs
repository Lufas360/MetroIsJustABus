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

/// A live trip of `planned` on `service_date`, driven by `vehicle`.
async fn live_trip_on(
    pool: &PgPool,
    dated: &str,
    planned: &str,
    service_date: &str,
    vehicle: &str,
) {
    sqlx::query(
        "INSERT INTO live_trips (dated_trip_id, planned_trip_id, service_date, line_id, vehicle_id,
             state, activated_at, last_telemetry_at)
         VALUES ($1, $2, $3::date, 'S1', $4, 'active', now(), now())",
    )
    .bind(dated)
    .bind(planned)
    .bind(service_date)
    .bind(vehicle)
    .execute(pool)
    .await
    .unwrap();
}

fn item(reply: &Value, id: Uuid) -> &Value {
    reply["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id.to_string())
        .expect("the disruption is listed")
}

/// André's review of #90 (2026-11-30): an automatic disruption names the dated trip it belongs
/// to, so 009 tells two instances of one planned trip apart, including a trip that runs past
/// midnight; the scope keeps the planned trip id that subscriptions use (DIS-005, DIS-017).
#[sqlx::test]
async fn an_automatic_disruption_names_its_dated_trip_and_scopes_the_planned_trip(pool: PgPool) {
    let mut snapshot = crate::common::network::mini_snapshot();
    let table = &mut snapshot.timetables[0];
    assert_eq!(table.id, "S1.wd.official");
    let late = table
        .trips
        .iter_mut()
        .find(|t| t.id == "S1-out.wd.2")
        .unwrap();
    // 23:50, 23:55 and 00:05 the next calendar day.
    crate::common::network::set_times(late, vec![85_800, 86_100, 86_700]);
    core_api::network::load::load(&pool, &crate::common::network::bytes(&snapshot))
        .await
        .unwrap();
    live_trip_on(
        &pool,
        "S1-out.wd.1@2026-11-16",
        "S1-out.wd.1",
        "2026-11-16",
        "bus-01",
    )
    .await;
    live_trip_on(
        &pool,
        "S1-out.wd.1@2026-11-17",
        "S1-out.wd.1",
        "2026-11-17",
        "bus-02",
    )
    .await;
    live_trip_on(
        &pool,
        "S1-out.wd.2@2026-11-16",
        "S1-out.wd.2",
        "2026-11-16",
        "bus-03",
    )
    .await;
    let on_time = "S1-out.wd.1@2026-11-16";
    log(&pool, on_time, "delay_changed", Some(60), None, ago(10)).await;
    log(
        &pool,
        "S1-out.wd.1@2026-11-17",
        "delay_changed",
        Some(400),
        None,
        ago(9),
    )
    .await;
    // The late trip of 16 November is delayed after midnight, on 17 November.
    let after_midnight: chrono::DateTime<chrono::Utc> = "2026-11-17T00:03:00Z".parse().unwrap();
    log(
        &pool,
        "S1-out.wd.2@2026-11-16",
        "delay_changed",
        Some(420),
        None,
        after_midnight,
    )
    .await;
    pass(&pool).await;
    let operator =
        operator_disruption(&pool, "other", &[Trip("S1-out.wd.1".into())], ago(5), None).await;

    let reply = api(&pool)
        .get("/api/v1/disruptions?trip=S1-out.wd.1", &[])
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    let automatic: Vec<&Value> = reply.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["origin"] == "automatic")
        .collect();
    assert_eq!(
        automatic.len(),
        1,
        "only the delayed instance: {}",
        reply.json
    );
    assert_eq!(automatic[0]["dated_trip_id"], "S1-out.wd.1@2026-11-17");
    assert_eq!(
        automatic[0]["scopes"],
        serde_json::json!([{ "kind": "trip", "id": "S1-out.wd.1" }])
    );
    assert_eq!(item(&reply.json, operator)["dated_trip_id"], Value::Null);

    let reply = api(&pool)
        .get("/api/v1/disruptions?trip=S1-out.wd.2", &[])
        .await;
    let past_midnight = reply.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["origin"] == "automatic")
        .expect("the late trip's disruption");
    assert_eq!(past_midnight["dated_trip_id"], "S1-out.wd.2@2026-11-16");
    assert!(
        past_midnight["starts_local"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-17"),
        "opened after midnight: {past_midnight}"
    );
}

/// André's review of #90 (2026-11-30): a filtered list is a list of candidates. On a line with two
/// variants where only one calls at `hub`, `line=S1` lists the `hub` disruption for both, and the
/// trip filter, which widens to the trip's own stops, lists it only for the trip that calls there.
#[sqlx::test]
async fn a_stop_disruption_is_a_candidate_for_the_line_and_listed_only_for_trips_calling_there(
    pool: PgPool,
) {
    use core_api::network::snapshot::{
        PlannedTrip, RouteVariant, Stop as NetworkStop, VariantStop,
    };
    let mut snapshot = crate::common::network::mini_snapshot();
    snapshot.stops.push(NetworkStop {
        id: "extra".into(),
        name: "Extra".into(),
        lat: Some(40.12),
        lon: Some(-8.42),
    });
    let position = |stop_id: &str, lat| VariantStop {
        stop_id: stop_id.into(),
        lat: Some(lat),
        lon: Some(-8.42),
        relation: Some(1),
    };
    snapshot.variants.push(RouteVariant {
        id: "S1-extra".into(),
        line_id: "S1".into(),
        direction: "outbound".into(),
        shape: vec![[-8.42, 40.10], [-8.42, 40.12]],
        stops: vec![position("s1-a", 40.10), position("extra", 40.12)],
    });
    snapshot.timetables[0].trips.push(PlannedTrip {
        id: "S1-extra.wd.9".into(),
        variant_id: "S1-extra".into(),
        source_ref: None,
        times: vec![43_200, 43_500],
        arrivals: vec![Some(43_200), Some(43_500)],
    });
    core_api::network::load::load(&pool, &crate::common::network::bytes(&snapshot))
        .await
        .unwrap();
    let at_hub = operator_disruption(&pool, "other", &[Stop("hub".into())], ago(10), None).await;
    let on_line = operator_disruption(&pool, "other", &[Line("S1".into())], ago(9), None).await;

    let listed = |query: &str| {
        let api = api(&pool);
        let query = query.to_owned();
        async move {
            let reply = api.get(&format!("/api/v1/disruptions?{query}"), &[]).await;
            assert_eq!(reply.status, StatusCode::OK, "{query}: {}", reply.json);
            sorted(ids(&reply.json))
        }
    };
    let both = sorted(vec![at_hub, on_line]);
    assert_eq!(
        listed("line=S1").await,
        both,
        "candidates for every trip of S1"
    );
    assert_eq!(
        listed("trip=S1-out.wd.1").await,
        both,
        "S1-out calls at hub"
    );
    assert_eq!(
        listed("trip=S1-extra.wd.9").await,
        [on_line],
        "S1-extra does not"
    );
    assert_eq!(listed("stop=extra").await, [on_line]);
}

/// Test added for cargo-mutants survivors (2026-11-30): a filter id of 64 characters is read and
/// looked up (an unknown stop, 404); one of 65 is refused as a bad query (400) (handlers.rs
/// `parse_passenger_query`, `>` to `==` and `>=`).
#[sqlx::test]
async fn a_filter_id_of_64_characters_is_looked_up_and_one_of_65_is_refused(pool: PgPool) {
    load_network(&pool).await;
    let long = api(&pool)
        .get(&format!("/api/v1/disruptions?stop={}", "x".repeat(64)), &[])
        .await;
    assert_eq!(long.status, StatusCode::NOT_FOUND, "{}", long.json);
    let too_long = api(&pool)
        .get(&format!("/api/v1/disruptions?stop={}", "x".repeat(65)), &[])
        .await;
    assert_eq!(
        too_long.status,
        StatusCode::BAD_REQUEST,
        "{}",
        too_long.json
    );
}

/// Test added for cargo-mutants survivors (2026-11-30): the passenger list pages exactly at the
/// limit, so a full last page has no cursor (store.rs `passenger_page`, `>` to `>=`).
#[sqlx::test]
async fn a_full_last_page_of_the_passenger_list_has_no_cursor(pool: PgPool) {
    load_network(&pool).await;
    for minutes in [20, 10] {
        operator_disruption(&pool, "other", &[Line("U1".into())], ago(minutes), None).await;
    }
    let reply = api(&pool).get("/api/v1/disruptions?limit=2", &[]).await;
    assert_eq!(ids(&reply.json).len(), 2);
    assert_eq!(reply.json["next_cursor"], Value::Null);
}
