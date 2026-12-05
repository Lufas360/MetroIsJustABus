//! 010c complete staff discovery (FR-36). Search the stored inventory without the public
//! service-date, active-kind or parent-state constraints.

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderValue, StatusCode, Uri, header::CACHE_CONTROL},
    response::Response,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use contracts::network::{DayType, TimetableKind, error::INVALID_QUERY};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, QueryBuilder};

use super::answers::{Answer, Fail, begin_read, require_loaded};
use crate::AppState;

const DEFAULT_LIMIT: u16 = 50;
const MAX_LIMIT: u16 = 100;
const MAX_CURSOR_BYTES: usize = 1024;
const CURSOR_VERSION: u8 = 1;

#[derive(Clone, Copy, Serialize)]
enum Collection {
    Lines,
    Stops,
    Variants,
    Timetables,
    Trips,
}

impl Collection {
    /// SQL fragments are fixed by the route, never supplied by a caller. The projection lists
    /// only the contract fields. Foreign keys preserve context even after a parent is retired.
    fn source(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Lines => ("r.code, r.name", "lines r", "r.id, r.code, r.name"),
            Self::Stops => ("r.name", "stops r", "r.id, r.name"),
            Self::Variants => (
                "r.line_id, l.code AS line_code, l.name AS line_name, r.direction",
                "route_variants r JOIN lines l ON l.id = r.line_id",
                "r.id, r.direction, l.id, l.code, l.name",
            ),
            Self::Timetables => (
                "r.line_id, l.code AS line_code, l.name AS line_name, r.day_type,
                 r.kind AS timetable_kind, r.valid_from",
                "timetables r JOIN lines l ON l.id = r.line_id",
                "r.id, l.id, l.code, l.name, r.day_type, r.kind",
            ),
            Self::Trips => (
                "r.timetable_id, r.variant_id, t.line_id, l.code AS line_code,
                 l.name AS line_name, t.kind AS timetable_kind, t.day_type",
                "planned_trips r JOIN timetables t ON t.id = r.timetable_id
                 JOIN lines l ON l.id = t.line_id",
                "r.id, r.variant_id, r.timetable_id, l.id, l.code, l.name",
            ),
        }
    }

    fn schedule_columns(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Timetables => Some(("r.kind", "r.day_type")),
            Self::Trips => Some(("t.kind", "t.day_type")),
            _ => None,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parameters {
    q: Option<String>,
    #[serde(default)]
    status: ServiceState,
    timetable_kind: Option<TimetableKind>,
    day_type: Option<DayType>,
    limit: Option<u16>,
    cursor: Option<String>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ServiceState {
    #[default]
    All,
    InService,
    Retired,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    version: u8,
    after: String,
    scope: String,
}

#[derive(Serialize)]
pub(crate) struct Page {
    items: Vec<Value>,
    next_cursor: Option<String>,
}

fn invalid(message: &'static str) -> Fail {
    platform::error(StatusCode::BAD_REQUEST, INVALID_QUERY, message).into()
}

/// URL form decoding in the extractor is lossy for invalid UTF-8/percent escapes. Reject those
/// inputs first so two different malformed requests cannot turn into the same valid search.
fn valid_encoding(raw: &str) -> bool {
    if raw.len() > 4096 {
        return false;
    }
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = |b: u8| char::from(b).to_digit(16);
            let Some(high) = bytes.next().and_then(hex) else {
                return false;
            };
            let Some(low) = bytes.next().and_then(hex) else {
                return false;
            };
            decoded.push((high * 16 + low) as u8);
        } else {
            decoded.push(byte);
        }
    }
    !decoded.contains(&0) && std::str::from_utf8(&decoded).is_ok()
}

impl Parameters {
    fn parse(uri: &Uri, collection: Collection) -> Answer<Self> {
        if uri.query().is_some_and(|raw| !valid_encoding(raw)) {
            return Err(invalid("invalid query encoding or length"));
        }
        let Query(mut params) = Query::<Self>::try_from_uri(uri)
            .map_err(|_| invalid("invalid or repeated search parameter"))?;
        if let Some(q) = params.q.as_mut() {
            *q = q.trim().to_owned();
            if !(1..=100).contains(&q.chars().count()) {
                return Err(invalid("q must contain 1 to 100 characters after trimming"));
            }
        }
        if params
            .limit
            .is_some_and(|limit| !(1..=MAX_LIMIT).contains(&limit))
        {
            return Err(invalid("limit must be between 1 and 100"));
        }
        if collection.schedule_columns().is_none()
            && (params.timetable_kind.is_some() || params.day_type.is_some())
        {
            return Err(invalid(
                "schedule filters are only available for timetables and trips",
            ));
        }
        Ok(params)
    }

    fn scope(&self, collection: Collection) -> String {
        // Keep the cursor short at the largest permitted Unicode query. The digest binds the
        // collection and normalized filters, and is not a credential. Page size may change.
        let filters = serde_json::to_vec(&(
            collection,
            &self.q,
            &self.status,
            &self.timetable_kind,
            &self.day_type,
        ))
        .expect("search filters are serializable");
        URL_SAFE_NO_PAD.encode(Sha256::digest(filters))
    }
}

fn after(token: &str, scope: &str) -> Answer<String> {
    let bad = || invalid("invalid cursor for this search");
    if token.len() > MAX_CURSOR_BYTES {
        return Err(bad());
    }
    let bytes = URL_SAFE_NO_PAD.decode(token).map_err(|_| bad())?;
    let cursor: Cursor = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    if cursor.version != CURSOR_VERSION
        || cursor.scope != scope
        || !contracts::network_edit::valid_id(&cursor.after)
    {
        return Err(bad());
    }
    Ok(cursor.after)
}

async fn search(state: AppState, uri: Uri, collection: Collection) -> Answer<Json<Page>> {
    let params = Parameters::parse(&uri, collection)?;
    let scope = params.scope(collection);
    let after = params
        .cursor
        .as_deref()
        .map(|token| after(token, &scope))
        .transpose()?;
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT);

    let (projection, tables, search_fields) = collection.source();
    let mut sql = QueryBuilder::<Postgres>::new(format!(
        "SELECT id, to_jsonb(result) AS item
         FROM (SELECT r.id, r.in_service, r.origin, {projection} FROM {tables} WHERE TRUE"
    ));
    if let Some(after) = after {
        sql.push(" AND r.id COLLATE \"C\" > ").push_bind(after);
    }
    match params.status {
        ServiceState::All => {}
        ServiceState::InService => {
            sql.push(" AND r.in_service");
        }
        ServiceState::Retired => {
            sql.push(" AND NOT r.in_service");
        }
    }
    if let Some(q) = params.q {
        // strpos uses literal substrings, including percent signs, underscores and backslashes.
        sql.push(format!(
            " AND EXISTS (SELECT 1 FROM unnest(ARRAY[{search_fields}]) field
                          WHERE strpos(lower(field), lower("
        ))
        .push_bind(q)
        .push(")) > 0)");
    }
    if let Some((kind, day_type)) = collection.schedule_columns() {
        if let Some(kind_value) = params.timetable_kind {
            sql.push(format!(" AND {kind} = "))
                .push_bind(match kind_value {
                    TimetableKind::Official => "official",
                    TimetableKind::Derived => "derived",
                });
        }
        if let Some(day_value) = params.day_type {
            sql.push(format!(" AND {day_type} = "))
                .push_bind(match day_value {
                    DayType::WorkingDay => "working_day",
                    DayType::Saturday => "saturday",
                    DayType::SundayHoliday => "sunday_holiday",
                });
        }
    }
    sql.push(" ORDER BY r.id COLLATE \"C\" LIMIT ")
        .push_bind(i64::from(limit) + 1)
        .push(") result ORDER BY id COLLATE \"C\"");

    let mut tx = begin_read(&state.db).await?;
    require_loaded(&mut tx).await?;
    let mut rows: Vec<(String, Value)> = sql.build_query_as().fetch_all(&mut *tx).await?;
    tx.commit().await?;

    let next_cursor = if rows.len() > usize::from(limit) {
        rows.pop();
        let cursor = Cursor {
            version: CURSOR_VERSION,
            after: rows.last().expect("at least one row remains").0.clone(),
            scope,
        };
        Some(URL_SAFE_NO_PAD.encode(serde_json::to_vec(&cursor).expect("cursor serializes")))
    } else {
        None
    };
    Ok(Json(Page {
        items: rows.into_iter().map(|(_, item)| item).collect(),
        next_cursor,
    }))
}

pub(crate) async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

macro_rules! collection_handler {
    ($handler:ident, $collection:ident) => {
        pub(crate) async fn $handler(
            State(state): State<AppState>,
            uri: Uri,
        ) -> Answer<Json<Page>> {
            search(state, uri, Collection::$collection).await
        }
    };
}

collection_handler!(lines, Lines);
collection_handler!(stops, Stops);
collection_handler!(variants, Variants);
collection_handler!(timetables, Timetables);
collection_handler!(trips, Trips);
