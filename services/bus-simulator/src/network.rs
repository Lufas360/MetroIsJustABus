//! Reads only the public 001 contract; no direct core DB access (NFR-01/02).
use crate::{
    geometry::Geometry,
    model::{Journey, stop_arrival},
};
use chrono::{DateTime, Utc};
use contracts::{
    api::LineSummary,
    network::{Availability, LineDetail, SourcesAnswer, TripsAnswer},
};

#[derive(Clone, Default)]
pub struct Schedule {
    pub journeys: Vec<Journey>,
    pub attributions: Vec<String>,
}
impl Schedule {
    pub async fn load(
        client: &reqwest::Client,
        base: &str,
        now: DateTime<Utc>,
    ) -> Result<Self, platform::BoxError> {
        let base = base.trim_end_matches('/');
        let sources: SourcesAnswer = client
            .get(format!("{base}/api/v1/network/sources"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let lines: Vec<LineSummary> = client
            .get(format!("{base}/api/v1/lines"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let [yesterday, today] = service_dates(now)?;
        let mut journeys = Vec::new();
        for line in lines {
            let detail: LineDetail = client
                .get(format!("{base}/api/v1/lines/{}", line.id))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            for date in [yesterday, today] {
                let answer: TripsAnswer = client
                    .get({
                        let mut url = reqwest::Url::parse(&format!("{base}/api/v1/trips"))?;
                        url.query_pairs_mut()
                            .append_pair("line", &line.id)
                            .append_pair("date", &date.to_string());
                        url
                    })
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                if answer.availability != Availability::Service {
                    continue;
                }
                for trip in answer.trips {
                    if trip.stop_times.len() < 2
                        || trip
                            .stop_times
                            .iter()
                            .any(|stop| stop_arrival(stop) > stop.expected_at)
                        || trip
                            .stop_times
                            .windows(2)
                            .any(|w| w[0].expected_at > stop_arrival(&w[1]))
                    {
                        return Err("invalid ordered trip times".into());
                    }
                    if trip.timetable_kind != sources.active_timetable {
                        return Err("timetable changed during refresh; retry".into());
                    }
                    let variant = detail
                        .variants
                        .iter()
                        .find(|v| v.id == trip.variant_id)
                        .ok_or("trip variant missing")?
                        .clone();
                    if variant.stops.len() != trip.stop_times.len()
                        || variant
                            .stops
                            .iter()
                            .zip(&trip.stop_times)
                            .any(|(s, t)| s.stop_id != t.stop_id)
                    {
                        return Err("trip stop order does not match shape variant".into());
                    }
                    let geometry = Geometry::new(variant.shape.clone())?;
                    let distances = geometry
                        .stops(&variant, f64::from(sources.validation.shape_tolerance_m))?;
                    journeys.push(Journey {
                        trip,
                        variant,
                        distances,
                    });
                }
            }
        }
        journeys.sort_by(|a, b| {
            stop_arrival(&a.trip.stop_times[0])
                .cmp(&stop_arrival(&b.trip.stop_times[0]))
                .then_with(|| {
                    a.trip.stop_times[0]
                        .expected_at
                        .cmp(&b.trip.stop_times[0].expected_at)
                })
                .then_with(|| a.trip.dated_trip_id.cmp(&b.trip.dated_trip_id))
        });
        Ok(Self {
            journeys,
            attributions: sources.attributions,
        })
    }
    pub fn candidates(&self, now: DateTime<Utc>, assigned: &[String]) -> Vec<Journey> {
        self.journeys
            .iter()
            .filter(|j| {
                stop_arrival(&j.trip.stop_times[0]) <= now
                    && j.trip
                        .stop_times
                        .last()
                        .is_some_and(|s| s.expected_at > now)
                    && !assigned.contains(&j.trip.dated_trip_id)
            })
            .cloned()
            .collect()
    }
}

/// Always include yesterday for trips crossing midnight, including DST changes.
pub fn service_dates(now: DateTime<Utc>) -> Result<[chrono::NaiveDate; 2], &'static str> {
    let today = now.with_timezone(&chrono_tz::Europe::Lisbon).date_naive();
    Ok([today.pred_opt().ok_or("service date underflow")?, today])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lisbon_dates_include_yesterday_at_midnight_and_dst_boundaries() {
        for (utc, yesterday, today) in [
            ("2026-07-01T23:30:00Z", "2026-07-01", "2026-07-02"),
            ("2026-10-25T00:30:00Z", "2026-10-24", "2026-10-25"),
            ("2026-10-25T01:30:00Z", "2026-10-24", "2026-10-25"),
            ("2026-03-29T01:30:00Z", "2026-03-28", "2026-03-29"),
        ] {
            let dates = service_dates(utc.parse().unwrap()).unwrap();
            assert_eq!(
                [dates[0].to_string(), dates[1].to_string()],
                [yesterday.to_owned(), today.to_owned()]
            );
        }
    }
}

#[cfg(test)]
mod api_tests {
    use super::*;
    use axum::{
        Json, Router,
        extract::State,
        http::{StatusCode, Uri},
        response::{IntoResponse, Response},
    };
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };
    #[derive(Clone)]
    struct Fixture {
        queries: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }
    async fn handle(State(f): State<Fixture>, uri: Uri) -> Response {
        let path = uri.path();
        if path.ends_with("/sources") {
            return Json(serde_json::json!({"snapshot_date":"2026-11-11","active_timetable":"official","attributions":["fixture attribution"],"sources":[],"gaps":[],"validation":{"area":{"min_lat":40,"max_lat":41,"min_lon":-9,"max_lon":-8},"shape_tolerance_m":10}})).into_response();
        }
        if path.ends_with("/lines") {
            return Json(
                ["S1", "S2", "U1", "U2", "U3"]
                    .map(|id| serde_json::json!({"id":id,"code":id,"name":id,"color":"#000000"})),
            )
            .into_response();
        }
        if path.ends_with("/trips") {
            if f.fail {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            let query = uri.query().unwrap().to_string();
            f.queries.lock().unwrap().push(query.clone());
            let date = query
                .split('&')
                .find_map(|p| p.strip_prefix("date="))
                .unwrap();
            return Json(serde_json::json!({"service_date":date,"day_type":"working_day","availability":"no_service","timetable":{"kind":"official","valid_from":"2026-09-01"},"trips":[]})).into_response();
        }
        let id = path.rsplit('/').next().unwrap();
        Json(serde_json::json!({"id":id,"code":id,"name":id,"color":"#000000","variants":[]}))
            .into_response()
    }
    async fn fixture(fail: bool) -> (String, Fixture, tokio::task::JoinHandle<()>) {
        let f = Fixture {
            queries: Arc::new(Mutex::new(Vec::new())),
            fail,
        };
        let app = Router::new().fallback(handle).with_state(f.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, f, task)
    }
    #[tokio::test]
    async fn no_service_checks_all_five_lines_and_both_dates_without_fabricating_runs() {
        let (base, f, task) = fixture(false).await;
        let client = reqwest::Client::new();
        let schedule = Schedule::load(&client, &base, "2026-11-10T12:00:00Z".parse().unwrap())
            .await
            .unwrap();
        assert!(schedule.journeys.is_empty());
        assert_eq!(schedule.attributions, ["fixture attribution"]);
        let queries = f.queries.lock().unwrap();
        assert_eq!(queries.len(), 10);
        for line in ["S1", "S2", "U1", "U2", "U3"] {
            for date in ["2026-11-09", "2026-11-10"] {
                assert!(
                    queries
                        .iter()
                        .any(|q| q.contains(&format!("line={line}")) && q.contains(date))
                );
            }
        }
        task.abort();
    }
    #[tokio::test]
    async fn unavailable_schedule_is_an_error_not_an_empty_or_placeholder_timetable() {
        let (base, _, task) = fixture(true).await;
        assert!(
            Schedule::load(
                &reqwest::Client::new(),
                &base,
                "2026-11-10T12:00:00Z".parse().unwrap()
            )
            .await
            .is_err()
        );
        task.abort();
    }
    #[tokio::test]
    async fn a_hanging_schedule_request_is_bounded() {
        let app = Router::new().fallback(|| async { std::future::pending::<StatusCode>().await });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(30))
            .build()
            .unwrap();
        let started = std::time::Instant::now();
        assert!(Schedule::load(&client, &base, Utc::now()).await.is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
        task.abort();
    }

    #[tokio::test]
    async fn schedule_load_validates_known_arrival_ordering() {
        async fn serve_trip(stop_times: serde_json::Value) -> Result<Schedule, platform::BoxError> {
            let app = Router::new().fallback(move |uri: Uri| {
                let stop_times = stop_times.clone();
                async move {
                    let path = uri.path();
                    if path.ends_with("/sources") {
                        return Json(serde_json::json!({
                            "snapshot_date": "2026-11-16",
                            "active_timetable": "official",
                            "attributions": [],
                            "sources": [],
                            "gaps": [],
                            "validation": {
                                "area": {"min_lat": 40, "max_lat": 41, "min_lon": -9, "max_lon": -8},
                                "shape_tolerance_m": 10
                            }
                        }))
                        .into_response();
                    }
                    if path.ends_with("/lines") {
                        return Json(serde_json::json!([
                            {"id": "S1", "code": "S1", "name": "S1", "color": "#000000"}
                        ]))
                        .into_response();
                    }
                    if path.ends_with("/trips") {
                        let query = uri.query().unwrap();
                        let date = query
                            .split('&')
                            .find_map(|p| p.strip_prefix("date="))
                            .unwrap();
                        let trips = if date == "2026-11-16" {
                            serde_json::json!([{
                                "planned_trip_id": "t1",
                                "dated_trip_id": "t1@2026-11-16",
                                "line_id": "S1",
                                "variant_id": "v1",
                                "direction": "outbound",
                                "timetable_kind": "official",
                                "stop_times": stop_times
                            }])
                        } else {
                            serde_json::json!([])
                        };
                        return Json(serde_json::json!({
                            "service_date": date,
                            "day_type": "working_day",
                            "availability": if date == "2026-11-16" { "service" } else { "no_service" },
                            "timetable": {"kind": "official", "valid_from": "2026-09-01"},
                            "trips": trips
                        }))
                        .into_response();
                    }
                    Json(serde_json::json!({
                        "id": "S1",
                        "code": "S1",
                        "name": "S1",
                        "color": "#000000",
                        "variants": [{
                            "id": "v1",
                            "direction": "outbound",
                            "origin_stop_id": "s0",
                            "destination_stop_id": "s1",
                            "shape": [[-8.4, 40.2], [-8.39, 40.2]],
                            "stops": [
                                {"position": 1, "stop_id": "s0", "name": "S0", "lat": 40.2, "lon": -8.4},
                                {"position": 2, "stop_id": "s1", "name": "S1", "lat": 40.2, "lon": -8.39}
                            ]
                        }]
                    }))
                    .into_response()
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let res = Schedule::load(
                &reqwest::Client::new(),
                &base,
                "2026-11-16T08:00:00Z".parse().unwrap(),
            )
            .await;
            task.abort();
            res
        }

        let valid = serde_json::json!([
            {
                "position": 1, "stop_id": "s0", "name": "S0",
                "expected_local": "2026-11-16T08:20:00+00:00", "expected_at": "2026-11-16T08:20:00Z",
                "arrival_local": "2026-11-16T08:19:00+00:00", "arrival_at": "2026-11-16T08:19:00Z"
            },
            {
                "position": 2, "stop_id": "s1", "name": "S1",
                "expected_local": "2026-11-16T08:25:00+00:00", "expected_at": "2026-11-16T08:25:00Z",
                "arrival_local": "2026-11-16T08:24:00+00:00", "arrival_at": "2026-11-16T08:24:00Z"
            }
        ]);
        let schedule = serve_trip(valid).await.unwrap();
        assert_eq!(schedule.journeys.len(), 1);
        assert_eq!(
            schedule
                .candidates("2026-11-16T08:19:00Z".parse().unwrap(), &[])
                .len(),
            1,
            "trip becomes a candidate at origin arrival_at"
        );

        let arrival_after_departure = serde_json::json!([
            {
                "position": 1, "stop_id": "s0", "name": "S0",
                "expected_local": "2026-11-16T08:20:00+00:00", "expected_at": "2026-11-16T08:20:00Z",
                "arrival_local": null, "arrival_at": null
            },
            {
                "position": 2, "stop_id": "s1", "name": "S1",
                "expected_local": "2026-11-16T08:25:00+00:00", "expected_at": "2026-11-16T08:25:00Z",
                "arrival_local": "2026-11-16T08:26:00+00:00", "arrival_at": "2026-11-16T08:26:00Z"
            }
        ]);
        assert!(serve_trip(arrival_after_departure).await.is_err());

        let arrival_before_prev_departure = serde_json::json!([
            {
                "position": 1, "stop_id": "s0", "name": "S0",
                "expected_local": "2026-11-16T08:20:00+00:00", "expected_at": "2026-11-16T08:20:00Z",
                "arrival_local": null, "arrival_at": null
            },
            {
                "position": 2, "stop_id": "s1", "name": "S1",
                "expected_local": "2026-11-16T08:25:00+00:00", "expected_at": "2026-11-16T08:25:00Z",
                "arrival_local": "2026-11-16T08:19:00+00:00", "arrival_at": "2026-11-16T08:19:00Z"
            }
        ]);
        assert!(serve_trip(arrival_before_prev_departure).await.is_err());
    }
}
