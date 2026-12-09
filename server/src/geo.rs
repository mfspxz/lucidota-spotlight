//! Geography primitives shared by the in-memory store.
//!
//! The production radius match is PostGIS:
//! `ST_DWithin(location, point, radius_m)` over a `geography` column, which
//! measures on the WGS 84 spheroid. The in-memory implementation uses the
//! haversine formula on a sphere of mean radius 6,371,008.8 m — the same
//! metre semantics (a point is "within" iff distance <= radius), with a
//! worst-case deviation from spheroidal distance well under 0.5%. The SQL
//! is authoritative in production; this exists so tests exercise the same
//! contract.

use serde::{Deserialize, Serialize};

pub const EARTH_MEAN_RADIUS_M: f64 = 6_371_008.8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

impl GeoPoint {
    pub fn new(lat: f64, lon: f64) -> Self {
        GeoPoint { lat, lon }
    }

    /// Great-circle distance to `other`, in metres (haversine).
    pub fn distance_m(&self, other: &GeoPoint) -> f64 {
        let lat1 = self.lat.to_radians();
        let lat2 = other.lat.to_radians();
        let dlat = (other.lat - self.lat).to_radians();
        let dlon = (other.lon - self.lon).to_radians();
        let a = (dlat / 2.0).sin().powi(2)
            + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
        2.0 * EARTH_MEAN_RADIUS_M * a.sqrt().asin()
    }

    /// ST_DWithin semantics: within (or exactly on) the radius.
    pub fn within_m(&self, other: &GeoPoint, radius_m: f64) -> bool {
        self.distance_m(other) <= radius_m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vancouver_to_burnaby_about_10_8_km() {
        let vancouver = GeoPoint::new(49.2827, -123.1207);
        let burnaby = GeoPoint::new(49.2488, -122.9805);
        let d = vancouver.distance_m(&burnaby);
        assert!((10_000.0..11_500.0).contains(&d), "distance was {d}");
        assert!(vancouver.within_m(&burnaby, 15_000.0));
        assert!(!vancouver.within_m(&burnaby, 5_000.0));
    }

    #[test]
    fn zero_distance_to_self() {
        let p = GeoPoint::new(49.2827, -123.1207);
        assert!(p.distance_m(&p) < 0.01);
        assert!(p.within_m(&p, 0.0));
    }
}
