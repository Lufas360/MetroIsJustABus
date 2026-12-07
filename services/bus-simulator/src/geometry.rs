//! Directed route geometry; distances clamp at endpoints, never bounce (FR-16).
use contracts::network::Variant;
#[derive(Clone)]
pub struct Geometry {
    pub points: Vec<[f64; 2]>,
    pub cumulative: Vec<f64>,
}
fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let x = (b[0] - a[0]).to_radians() * ((a[1] + b[1]) / 2.0).to_radians().cos();
    let y = (b[1] - a[1]).to_radians();
    6_371_000.0 * x.hypot(y)
}
impl Geometry {
    pub fn new(points: Vec<[f64; 2]>) -> Result<Self, String> {
        if points.len() < 2
            || points.iter().any(|p| {
                !p[0].is_finite() || !p[1].is_finite() || p[0].abs() > 180.0 || p[1].abs() > 90.0
            })
        {
            return Err("invalid shape".into());
        }
        let mut cumulative = vec![0.0];
        for pair in points.windows(2) {
            cumulative.push(cumulative.last().unwrap() + metres(pair[0], pair[1]));
        }
        if *cumulative.last().unwrap() <= 0.0 {
            return Err("zero length shape".into());
        }
        Ok(Self { points, cumulative })
    }
    pub fn position(&self, d: f64) -> [f64; 2] {
        let d = d.clamp(0.0, *self.cumulative.last().unwrap());
        let i = self
            .cumulative
            .windows(2)
            .position(|v| d <= v[1])
            .unwrap_or(self.points.len() - 2);
        let span = self.cumulative[i + 1] - self.cumulative[i];
        let t = if span > 0.0 {
            (d - self.cumulative[i]) / span
        } else {
            0.0
        };
        let a = self.points[i];
        let b = self.points[i + 1];
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }
    pub fn stops(&self, variant: &Variant, tolerance: f64) -> Result<Vec<f64>, String> {
        let mut result = Vec::new();
        let mut lower = 0.0;
        for stop in &variant.stops {
            let p = [stop.lon, stop.lat];
            let mut best = (f64::MAX, 0.0);
            for (i, pair) in self.points.windows(2).enumerate() {
                let a = pair[0];
                let b = pair[1];
                let scale = p[1].to_radians().cos();
                let ax = (a[0] - p[0]) * scale;
                let ay = a[1] - p[1];
                let dx = (b[0] - a[0]) * scale;
                let dy = b[1] - a[1];
                let norm = dx * dx + dy * dy;
                let span = self.cumulative[i + 1] - self.cumulative[i];
                if self.cumulative[i + 1] + 1e-6 < lower {
                    continue;
                }
                let min_t = if span > 0.0 {
                    ((lower - self.cumulative[i]) / span).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let t = if norm > 0.0 {
                    (-(ax * dx + ay * dy) / norm).clamp(min_t, 1.0)
                } else {
                    0.0
                };
                let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let error = metres(p, q);
                let along = self.cumulative[i] + span * t;
                if error < best.0 {
                    best = (error, along);
                }
            }
            if best.0 > tolerance {
                return Err(format!(
                    "stop {} is outside directed shape tolerance",
                    stop.stop_id
                ));
            }
            lower = best.1;
            result.push(lower);
        }
        Ok(result)
    }
}
