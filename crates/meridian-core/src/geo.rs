use crate::json::JsonValue;
use std::f64::consts::PI;

pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinate {
    pub lat: f64,
    pub lng: f64,
    pub alt: f64,
}

impl Coordinate {
    pub fn new(lat: f64, lng: f64) -> Self {
        Self {
            lat: lat.clamp(-89.9999, 89.9999),
            lng: normalize_lng(lng),
            alt: 12.0,
        }
    }

    pub fn with_alt(lat: f64, lng: f64, alt: f64) -> Self {
        Self {
            lat: lat.clamp(-89.9999, 89.9999),
            lng: normalize_lng(lng),
            alt,
        }
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("lat", JsonValue::from((self.lat * 1_000_000.0).round() / 1_000_000.0)),
            ("lng", JsonValue::from((self.lng * 1_000_000.0).round() / 1_000_000.0)),
            ("alt", JsonValue::from((self.alt * 10.0).round() / 10.0)),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let lat = v.get("lat")?.as_f64()?;
        let lng = v.get("lng")?.as_f64()?;
        let alt = v.get("alt").and_then(|a| a.as_f64()).unwrap_or(12.0);
        Some(Self::with_alt(lat, lng, alt))
    }
}

pub fn normalize_lng(mut lng: f64) -> f64 {
    while lng > 180.0 {
        lng -= 360.0;
    }
    while lng < -180.0 {
        lng += 360.0;
    }
    lng
}

/// Great-circle Haversine distance in meters.
pub fn haversine_meters(a: Coordinate, b: Coordinate) -> f64 {
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlat = (b.lat - a.lat).to_radians();
    let dlng = (b.lng - a.lng).to_radians();

    let sin_dlat = (dlat / 2.0).sin();
    let sin_dlng = (dlng / 2.0).sin();
    let h = sin_dlat * sin_dlat + lat1.cos() * lat2.cos() * sin_dlng * sin_dlng;
    let c = 2.0 * h.clamp(0.0, 1.0).sqrt().asin();
    EARTH_RADIUS_M * c
}

/// Initial compass bearing in degrees [0, 360) from `a` to `b`.
pub fn initial_bearing_deg(a: Coordinate, b: Coordinate) -> f64 {
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let dlng = (b.lng - a.lng).to_radians();

    let y = dlng.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlng.cos();
    let brng = y.atan2(x).to_degrees();
    (brng + 360.0) % 360.0
}

/// Destination coordinate after travelling `distance_m` along `bearing_deg` from `start`.
pub fn destination_point(start: Coordinate, bearing_deg: f64, distance_m: f64) -> Coordinate {
    if distance_m.abs() < 1e-6 {
        return start;
    }
    let angular = distance_m / EARTH_RADIUS_M;
    let bearing = bearing_deg.to_radians();
    let lat1 = start.lat.to_radians();
    let lng1 = start.lng.to_radians();

    let sin_lat2 = lat1.sin() * angular.cos() + lat1.cos() * angular.sin() * bearing.cos();
    let lat2 = sin_lat2.clamp(-1.0, 1.0).asin();
    let y = bearing.sin() * angular.sin() * lat1.cos();
    let x = angular.cos() - lat1.sin() * lat2.sin();
    let lng2 = lng1 + y.atan2(x);

    Coordinate::with_alt(lat2.to_degrees(), lng2.to_degrees(), start.alt)
}

/// Linear spherical interpolation along a segment with fraction `t` in [0, 1].
pub fn interpolate_segment(a: Coordinate, b: Coordinate, t: f64) -> Coordinate {
    let t = t.clamp(0.0, 1.0);
    let dist = haversine_meters(a, b);
    if dist < 1e-4 {
        return b;
    }
    let bearing = initial_bearing_deg(a, b);
    let mut pt = destination_point(a, bearing, dist * t);
    pt.alt = a.alt + (b.alt - a.alt) * t;
    pt
}

/// Total polyline length in meters.
pub fn polyline_distance_m(points: &[Coordinate]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    points
        .windows(2)
        .map(|w| haversine_meters(w[0], w[1]))
        .sum()
}

/// Generates a natural road-like curved path between two points for Two-Spot Mode
/// so movement does not look like an artificial straight line across buildings.
pub fn generate_two_spot_path(start: Coordinate, end: Coordinate, profile: &str) -> Vec<Coordinate> {
    let dist = haversine_meters(start, end);
    if dist < 15.0 {
        return vec![start, end];
    }

    let bearing = initial_bearing_deg(start, end);
    let segments = ((dist / 45.0).ceil() as usize).clamp(6, 64);

    // Subtle lateral curvature varies by travel profile (walking hugs sidewalks/turns, driving smoother).
    let curve_factor = match profile {
        "walking" => 0.055,
        "cycling" => 0.04,
        "driving" => 0.025,
        _ => 0.04,
    };
    let max_offset = (dist * curve_factor).min(180.0);

    let mut path = Vec::with_capacity(segments + 1);
    path.push(start);
    for i in 1..segments {
        let t = i as f64 / segments as f64;
        let base = destination_point(start, bearing, dist * t);
        // Smooth S-curve + gentle meander that vanishes cleanly at t=0 and t=1.
        let envelope = (PI * t).sin();
        let meander = (2.0 * PI * t).sin() * 0.65 + (3.0 * PI * t).sin() * 0.35;
        let lateral = max_offset * envelope * meander;
        let perp_bearing = (bearing + if lateral >= 0.0 { 90.0 } else { 270.0 }) % 360.0;
        let mut pt = destination_point(base, perp_bearing, lateral.abs());
        pt.alt = start.alt + (end.alt - start.alt) * t;
        path.push(pt);
    }
    path.push(end);
    path
}

/// Samples a point and current compass heading at `distance_m` along `points`.
pub fn sample_polyline(points: &[Coordinate], distance_m: f64) -> (Coordinate, f64) {
    if points.is_empty() {
        return (Coordinate::new(37.7749, -122.4194), 0.0);
    }
    if points.len() == 1 || distance_m <= 0.0 {
        let heading = if points.len() >= 2 {
            initial_bearing_deg(points[0], points[1])
        } else {
            0.0
        };
        return (points[0], heading);
    }

    let mut remaining = distance_m;
    for w in points.windows(2) {
        let seg_len = haversine_meters(w[0], w[1]);
        if seg_len < 1e-4 {
            continue;
        }
        if remaining <= seg_len {
            let t = remaining / seg_len;
            let heading = initial_bearing_deg(w[0], w[1]);
            return (interpolate_segment(w[0], w[1], t), heading);
        }
        remaining -= seg_len;
    }

    let last = *points.last().unwrap();
    let prev = points[points.len() - 2];
    (last, initial_bearing_deg(prev, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_sf_to_nyc() {
        let sf = Coordinate::new(37.7749, -122.4194);
        let nyc = Coordinate::new(40.7128, -74.0060);
        let km = haversine_meters(sf, nyc) / 1000.0;
        assert!((km - 4129.0).abs() < 20.0, "expected ~4129 km, got {km}");
    }

    #[test]
    fn destination_and_distance_roundtrip() {
        let start = Coordinate::new(35.6595, 139.7004);
        let dest = destination_point(start, 90.0, 1000.0);
        let d = haversine_meters(start, dest);
        assert!((d - 1000.0).abs() < 1.0);
    }
}
