//! Reads of the network. Each function runs inside one read transaction (R9).

use contracts::{
    api::LineSummary,
    network::{Direction, LineDetail, StopSummary, Variant, VariantStop},
};
use sqlx::{Postgres, Transaction};

use super::answers::Answer;

type Tx = Transaction<'static, Postgres>;

pub fn direction(text: &str) -> Direction {
    match text {
        "inbound" => Direction::Inbound,
        _ => Direction::Outbound,
    }
}

/// The five lines (FR-01).
pub async fn lines(tx: &mut Tx) -> Answer<Vec<LineSummary>> {
    let rows = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines ORDER BY code",
    )
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, code, name, color)| LineSummary {
            id,
            code,
            name,
            color,
        })
        .collect())
}

/// A line with its in-service variants, or `None` if it does not exist.
pub async fn line(tx: &mut Tx, id: &str) -> Answer<Option<LineDetail>> {
    let Some((id, code, name, color)) = sqlx::query_as::<_, (String, String, String, String)>(
        "SELECT id, code, name, color FROM lines WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let rows = sqlx::query_as::<_, (String, String, String, String, serde_json::Value)>(
        "SELECT id, direction, origin_stop_id, destination_stop_id, shape
         FROM route_variants WHERE line_id = $1 AND in_service ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&mut **tx)
    .await?;
    let stops = sqlx::query_as::<_, (String, i32, String, String, f64, f64)>(
        "SELECT vs.variant_id, vs.position, vs.stop_id, s.name, vs.lat, vs.lon
         FROM variant_stops vs
         JOIN stops s ON s.id = vs.stop_id
         JOIN route_variants v ON v.id = vs.variant_id
         WHERE v.line_id = $1 AND v.in_service
         ORDER BY vs.variant_id, vs.position",
    )
    .bind(&id)
    .fetch_all(&mut **tx)
    .await?;
    let variants = rows
        .into_iter()
        .map(|(variant, way, origin, destination, shape)| Variant {
            stops: stops
                .iter()
                .filter(|row| row.0 == variant)
                .map(|row| VariantStop {
                    position: row.1,
                    stop_id: row.2.clone(),
                    name: row.3.clone(),
                    lat: row.4,
                    lon: row.5,
                })
                .collect(),
            id: variant,
            direction: direction(&way),
            origin_stop_id: origin,
            destination_stop_id: destination,
            shape: serde_json::from_value(shape).unwrap_or_default(),
        })
        .collect();
    Ok(Some(LineDetail {
        id,
        code,
        name,
        color,
        variants,
    }))
}

const STOPS: &str = "SELECT s.id, s.name, s.lat, s.lon,
        COALESCE(array_agg(DISTINCT v.line_id) FILTER (WHERE v.line_id IS NOT NULL), '{}')
     FROM stops s
     LEFT JOIN variant_stops vs ON vs.stop_id = s.id
     LEFT JOIN route_variants v ON v.id = vs.variant_id AND v.in_service
     WHERE s.in_service";

fn summary((id, name, lat, lon, lines): (String, String, f64, f64, Vec<String>)) -> StopSummary {
    StopSummary {
        id,
        name,
        lat,
        lon,
        lines,
    }
}

/// In-service stops, each once, with the lines serving it.
pub async fn stops(tx: &mut Tx) -> Answer<Vec<StopSummary>> {
    let rows = sqlx::query_as(&format!("{STOPS} GROUP BY s.id ORDER BY s.id"))
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows.into_iter().map(summary).collect())
}

/// One in-service stop, or `None`.
pub async fn stop(tx: &mut Tx, id: &str) -> Answer<Option<StopSummary>> {
    let row = sqlx::query_as(&format!("{STOPS} AND s.id = $1 GROUP BY s.id"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.map(summary))
}
