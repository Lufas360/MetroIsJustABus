//! Public, read-only network routes (NET-015 to NET-020).

use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::Deserialize;

use super::{
    answers::{Answer, begin_read, invalid_date, invalid_query, require_loaded},
    query,
};
use crate::{AppState, http};

fn reply<T: serde::Serialize>(answer: Answer<T>) -> Response {
    match answer {
        Ok(body) => Json(body).into_response(),
        Err(fail) => fail.into_response(),
    }
}

pub async fn list_lines(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::lines(&mut tx).await
        }
        .await,
    )
}

pub async fn get_line(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            match query::line(&mut tx, &id).await? {
                Some(line) => Ok(line),
                None => Err(http::not_found("no such line").into()),
            }
        }
        .await,
    )
}

pub async fn list_stops(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::stops(&mut tx).await
        }
        .await,
    )
}

pub async fn get_stop(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            match query::stop(&mut tx, &id).await? {
                Some(stop) => Ok(stop),
                None => Err(http::not_found("no such stop").into()),
            }
        }
        .await,
    )
}

#[derive(Deserialize)]
pub struct TripsQuery {
    date: Option<String>,
    line: Option<String>,
    stop: Option<String>,
}

#[derive(Deserialize)]
pub struct TripQuery {
    date: Option<String>,
}

/// A real date written as `YYYY-MM-DD` (NET-017).
fn service_date(text: Option<&str>) -> Answer<NaiveDate> {
    text.filter(|t| t.len() == 10)
        .and_then(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
        .ok_or_else(|| invalid_date().into())
}

pub async fn list_trips(
    State(state): State<AppState>,
    Query(query): Query<TripsQuery>,
) -> Response {
    reply(
        async {
            let date = service_date(query.date.as_deref())?;
            if query.line.is_some() == query.stop.is_some() {
                return Err(invalid_query().into());
            }
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            let active = state.active_timetable;
            match (&query.line, &query.stop) {
                (Some(line), _) => query::trips_of_line(&mut tx, line, date, active).await,
                (_, Some(stop)) => query::trips_at_stop(&mut tx, stop, date, active).await,
                _ => Err(invalid_query().into()),
            }
        }
        .await,
    )
}

pub async fn get_trip(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<TripQuery>,
) -> Response {
    reply(
        async {
            let date = service_date(query.date.as_deref())?;
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::trip(&mut tx, &id, date, state.active_timetable).await
        }
        .await,
    )
}

pub async fn get_sources(State(state): State<AppState>) -> Response {
    reply(
        async {
            let mut tx = begin_read(&state.db).await?;
            require_loaded(&mut tx).await?;
            query::sources(&mut tx, state.active_timetable).await
        }
        .await,
    )
}

// ---------------------------------------------------------------------------------------------
// Staff network editing (005 US4, T039; contracts/network-editing.md).

pub mod staff {
    use axum::{
        Json,
        extract::{Path, State},
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
    };
    use contracts::{
        auth::error as auth_error,
        network_edit::{
            Edit, InUse, Input, ItemKind, LineValues, RetireInput, StopValues, TimetableValues,
            TripValues, ValidationFailed, VariantValues, error,
        },
    };
    use platform::auth::{Caller, PrincipalExt};
    use serde::de::DeserializeOwned;
    use serde_json::json;

    use crate::{
        AppState,
        http::{
            ApiJson, client_address, conflict, database_unavailable, invalid_request, not_found,
        },
        network::{
            answers::network_not_loaded,
            edit::{self, Actor, EditError, Outcome, Values},
        },
    };

    /// The values type of one kind of item, and its route segment.
    pub trait Kind: DeserializeOwned + Send + 'static {
        const KIND: ItemKind;
        fn into_values(self) -> Values;
    }

    impl Kind for LineValues {
        const KIND: ItemKind = ItemKind::Line;
        fn into_values(self) -> Values {
            Values::Line(self)
        }
    }

    impl Kind for StopValues {
        const KIND: ItemKind = ItemKind::Stop;
        fn into_values(self) -> Values {
            Values::Stop(self)
        }
    }

    impl Kind for VariantValues {
        const KIND: ItemKind = ItemKind::Variant;
        fn into_values(self) -> Values {
            Values::Variant(self)
        }
    }

    impl Kind for TimetableValues {
        const KIND: ItemKind = ItemKind::Timetable;
        fn into_values(self) -> Values {
            Values::Timetable(self)
        }
    }

    impl Kind for TripValues {
        const KIND: ItemKind = ItemKind::Trip;
        fn into_values(self) -> Values {
            Values::Trip(self)
        }
    }

    fn unauthenticated() -> Response {
        platform::error(
            StatusCode::UNAUTHORIZED,
            auth_error::UNAUTHENTICATED,
            "a staff session is required",
        )
    }

    fn no_such(kind: ItemKind) -> Response {
        not_found(&format!("no such {}", kind.as_str()))
    }

    fn respond(kind: ItemKind, result: Result<Outcome, EditError>) -> Response {
        match result {
            Ok(Outcome::Created(item)) => {
                (StatusCode::CREATED, Json(item.to_json())).into_response()
            }
            Ok(Outcome::Applied(item) | Outcome::Unchanged(item)) => {
                Json(item.to_json()).into_response()
            }
            Err(EditError::NotFound) => no_such(kind),
            Err(EditError::Invalid(message)) => invalid_request(&message),
            Err(EditError::Validation(problems)) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(ValidationFailed::new(problems)),
            )
                .into_response(),
            Err(EditError::AlreadyExists(_)) => conflict(
                error::ALREADY_EXISTS,
                "an item with this id exists with other values; ids are never reused",
            ),
            Err(EditError::VersionConflict(current)) => (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": error::VERSION_CONFLICT,
                    "message": "the item changed since it was read",
                    "current": current.to_json(),
                })),
            )
                .into_response(),
            Err(EditError::InUse(used_by)) => {
                (StatusCode::CONFLICT, Json(InUse::new(used_by))).into_response()
            }
            Err(EditError::NotLoaded) => network_not_loaded(),
            Err(EditError::Database(cause)) => database_unavailable(&cause),
        }
    }

    fn actor<'a>(state: &'a AppState, caller: &Caller, address: &'a str) -> Option<Actor<'a>> {
        Some(Actor {
            account: caller.0.account_id()?,
            role: caller.0.role()?,
            address,
            sink: state.events.as_ref(),
        })
    }

    /// `POST /api/v1/admin/{kind}` (Op, NED-001, NED-007).
    pub async fn create<V: Kind>(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        ApiJson(input): ApiJson<Input<V>>,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        respond(
            V::KIND,
            edit::create(&state.db, &actor, &input.id, input.values.into_values()).await,
        )
    }

    /// `GET /api/v1/admin/{kind}/{id}` (Op): in service or retired.
    pub async fn read<V: Kind>(State(state): State<AppState>, Path(id): Path<String>) -> Response {
        match edit::get(&state.db, V::KIND, &id).await {
            Ok(Some(item)) => Json(item.to_json()).into_response(),
            Ok(None) => no_such(V::KIND),
            Err(cause) => database_unavailable(&cause),
        }
    }

    /// `PUT /api/v1/admin/{kind}/{id}` (Op, FR-44, NED-005, NED-008).
    pub async fn update<V: Kind>(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        Path(id): Path<String>,
        ApiJson(input): ApiJson<Edit<V>>,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        respond(
            V::KIND,
            edit::edit(
                &state.db,
                &actor,
                &id,
                input.values.into_values(),
                input.expected_version,
            )
            .await,
        )
    }

    /// `POST /api/v1/admin/{kind}/{id}/retire` (Op, NED-002, NED-004).
    pub async fn retire<V: Kind>(
        State(state): State<AppState>,
        headers: HeaderMap,
        caller: Caller,
        Path(id): Path<String>,
        ApiJson(input): ApiJson<RetireInput>,
    ) -> Response {
        let address = client_address(&headers);
        let Some(actor) = actor(&state, &caller, &address) else {
            return unauthenticated();
        };
        respond(
            V::KIND,
            edit::retire(&state.db, &actor, V::KIND, &id, input.expected_version).await,
        )
    }
}
