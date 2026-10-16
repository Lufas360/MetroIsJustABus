//! Route geometry: buses move along a polyline and turn back at each end.

/// A polyline of (lat, lon) points.
pub struct Route {
    points: Vec<(f64, f64)>,
    /// Cumulative distance in metres at each point.
    cumulative: Vec<f64>,
}

impl Route {
    pub fn new(points: Vec<(f64, f64)>) -> Self {
        assert!(points.len() >= 2, "a route needs at least two points");
        let mut cumulative = vec![0.0];
        for pair in points.windows(2) {
            cumulative.push(cumulative.last().unwrap() + haversine_m(pair[0], pair[1]));
        }
        Self { points, cumulative }
    }

    /// PLACEHOLDER approximating Coimbra-B -> Portagem -> Praça da República.
    /// Replace with real Metrobus shapes loaded from core-api (FR-01.2, FR-16).
    pub fn placeholder() -> Self {
        Self::new(vec![
            (40.2229, -8.4400),
            (40.2160, -8.4340),
            (40.2085, -8.4300),
            (40.2070, -8.4245),
            (40.2075, -8.4199),
        ])
    }

    pub fn length_m(&self) -> f64 {
        *self.cumulative.last().unwrap()
    }

    /// Position after travelling `distance` metres, bouncing between the ends.
    pub fn position_at(&self, distance: f64) -> (f64, f64) {
        let length = self.length_m();
        let lap = distance.rem_euclid(2.0 * length);
        let along = if lap <= length {
            lap
        } else {
            2.0 * length - lap
        };
        let index = self
            .cumulative
            .windows(2)
            .position(|w| along <= w[1])
            .unwrap_or(self.points.len() - 2);
        let (start, end) = (self.cumulative[index], self.cumulative[index + 1]);
        let t = if end > start {
            (along - start) / (end - start)
        } else {
            0.0
        };
        let (a, b) = (self.points[index], self.points[index + 1]);
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }
}

fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let (lat1, lat2) = (a.0.to_radians(), b.0.to_radians());
    let dlat = lat2 - lat1;
    let dlon = (b.1 - a.1).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_along_and_bounces_back() {
        let route = Route::new(vec![(0.0, 0.0), (0.0, 1.0)]);
        let length = route.length_m();
        assert!((length - 111_195.0).abs() < 100.0);
        assert_eq!(route.position_at(0.0), (0.0, 0.0));
        let (_, lon) = route.position_at(length / 2.0);
        assert!((lon - 0.5).abs() < 1e-9);
        let (_, back) = route.position_at(length * 1.5);
        assert!((back - 0.5).abs() < 1e-9);
    }
}
