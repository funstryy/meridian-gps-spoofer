use crate::geo::{destination_point, haversine_meters, Coordinate};
use crate::json::JsonValue;

pub const MIN_SPEED_KMH: f64 = 3.6;
pub const MAX_SPEED_KMH: f64 = 120.0;

/// Deterministic fast PRNG (xorshift64*) for realistic speed variation and micro-drift.
#[derive(Debug, Clone)]
pub struct FastRng {
    state: u64,
}

impl FastRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Returns a float in [0.0, 1.0).
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// Returns a float in [-1.0, 1.0].
    pub fn next_signed(&mut self) -> f64 {
        self.next_f64() * 2.0 - 1.0
    }
}

/// Controls Realistic Mode (±30% speed variation every 5 seconds) and Fluctuation Mode (stationary micro-drift).
#[derive(Debug, Clone)]
pub struct RealismConfig {
    pub base_speed_kmh: f64,
    pub realistic_mode: bool,
    pub fluctuation_mode: bool,
    pub fluctuation_radius_m: f64,
}

impl Default for RealismConfig {
    fn default() -> Self {
        Self {
            base_speed_kmh: 10.8,
            realistic_mode: true,
            fluctuation_mode: true,
            fluctuation_radius_m: 3.2,
        }
    }
}

impl RealismConfig {
    pub fn set_speed_kmh(&mut self, kmh: f64) {
        self.base_speed_kmh = kmh.clamp(MIN_SPEED_KMH, MAX_SPEED_KMH);
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("base_speed_kmh", JsonValue::from((self.base_speed_kmh * 10.0).round() / 10.0)),
            ("min_speed_kmh", JsonValue::from(MIN_SPEED_KMH)),
            ("max_speed_kmh", JsonValue::from(MAX_SPEED_KMH)),
            ("realistic_mode", JsonValue::from(self.realistic_mode)),
            ("fluctuation_mode", JsonValue::from(self.fluctuation_mode)),
            ("fluctuation_radius_m", JsonValue::from(self.fluctuation_radius_m)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct RealismState {
    pub config: RealismConfig,
    rng: FastRng,
    elapsed_since_speed_shift_s: f64,
    current_speed_multiplier: f64,
    target_speed_multiplier: f64,
    drift_phase: f64,
    drift_angle_deg: f64,
    drift_radius_m: f64,
}

impl RealismState {
    pub fn new(seed: u64) -> Self {
        Self {
            config: RealismConfig::default(),
            rng: FastRng::new(seed),
            elapsed_since_speed_shift_s: 0.0,
            current_speed_multiplier: 1.0,
            target_speed_multiplier: 1.0,
            drift_phase: 0.0,
            drift_angle_deg: 0.0,
            drift_radius_m: 0.0,
        }
    }

    /// Advances realism timers by `dt_s` and returns the effective travel speed in m/s.
    /// In Realistic Mode, chooses a new speed multiplier within [0.70, 1.30] every 5.0 seconds
    /// and eases smoothly toward it to mimic natural human pacing.
    pub fn effective_speed_mps(&mut self, dt_s: f64) -> f64 {
        if self.config.realistic_mode {
            self.elapsed_since_speed_shift_s += dt_s;
            if self.elapsed_since_speed_shift_s >= 5.0 {
                self.elapsed_since_speed_shift_s -= 5.0;
                // Vary by up to ±30%
                let delta = self.rng.next_signed() * 0.30;
                self.target_speed_multiplier = (1.0 + delta).clamp(0.70, 1.30);
            }
            let blend = (dt_s * 1.4).min(1.0);
            self.current_speed_multiplier +=
                (self.target_speed_multiplier - self.current_speed_multiplier) * blend;
        } else {
            self.current_speed_multiplier = 1.0;
            self.target_speed_multiplier = 1.0;
            self.elapsed_since_speed_shift_s = 0.0;
        }

        let kmh = (self.config.base_speed_kmh * self.current_speed_multiplier)
            .clamp(MIN_SPEED_KMH * 0.70, MAX_SPEED_KMH);
        kmh / 3.6
    }

    pub fn current_speed_kmh(&self) -> f64 {
        (self.config.base_speed_kmh * self.current_speed_multiplier)
            .clamp(MIN_SPEED_KMH * 0.70, MAX_SPEED_KMH)
    }

    pub fn speed_multiplier(&self) -> f64 {
        self.current_speed_multiplier
    }

    /// Computes subtle micro-movement around `anchor` when standing still.
    pub fn apply_stationary_fluctuation(&mut self, anchor: Coordinate, dt_s: f64) -> Coordinate {
        if !self.config.fluctuation_mode {
            self.drift_radius_m = 0.0;
            return anchor;
        }
        self.drift_phase += dt_s;
        let radius_limit = self.config.fluctuation_radius_m.clamp(0.8, 8.0);
        // Smooth orbital + subtle stochastic wobble centered on `anchor`
        let target_angle = (self.drift_phase * 28.0 + (self.drift_phase * 0.7).sin() * 65.0) % 360.0;
        let jitter = self.rng.next_signed() * 0.15;
        self.drift_angle_deg = (target_angle + 360.0) % 360.0;
        self.drift_radius_m = (radius_limit * (0.45 + 0.40 * (self.drift_phase * 0.9).sin().abs()) + jitter)
            .clamp(0.3, radius_limit);
        destination_point(anchor, self.drift_angle_deg, self.drift_radius_m)
    }

    pub fn current_drift_meters(&self) -> f64 {
        self.drift_radius_m
    }
}

/// Recommended soft-ban cooldown duration in seconds based on teleport distance in km.
/// Follows standard location-based game anti-cheat travel speed envelopes (capped at 120 minutes).
pub fn recommended_cooldown_seconds(distance_km: f64) -> u64 {
    if distance_km < 0.5 {
        return 0;
    }
    const TABLE: &[(f64, u64)] = &[
        (1.0, 30),
        (2.0, 60),
        (4.0, 120),
        (8.0, 300),
        (10.0, 420),
        (15.0, 540),
        (25.0, 900),
        (50.0, 1200),
        (80.0, 1500),
        (100.0, 2100),
        (250.0, 2700),
        (500.0, 3720),
        (750.0, 4920),
        (1000.0, 6000),
        (1250.0, 7020),
        (1350.0, 7200),
    ];

    for (i, &(km, secs)) in TABLE.iter().enumerate() {
        if distance_km <= km {
            if i == 0 {
                return secs;
            }
            let (prev_km, prev_secs) = TABLE[i - 1];
            let frac = (distance_km - prev_km) / (km - prev_km);
            return prev_secs + ((secs - prev_secs) as f64 * frac).round() as u64;
        }
    }
    7200
}

#[derive(Debug, Clone)]
pub struct CooldownTracker {
    pub last_jump_distance_km: f64,
    pub total_cooldown_s: u64,
    pub remaining_s: f64,
    pub warning_level: String,
    pub enabled: bool,
}

impl Default for CooldownTracker {
    fn default() -> Self {
        Self {
            last_jump_distance_km: 0.0,
            total_cooldown_s: 0,
            remaining_s: 0.0,
            warning_level: "safe".to_string(),
            enabled: true,
        }
    }
}

impl CooldownTracker {
    pub fn record_teleport(&mut self, from: Coordinate, to: Coordinate) {
        let dist_km = haversine_meters(from, to) / 1000.0;
        let cd = recommended_cooldown_seconds(dist_km);
        self.last_jump_distance_km = dist_km;
        if cd > 0 {
            // Keep the larger of any active cooldown or the new jump cooldown
            let new_remaining = (cd as f64).max(self.remaining_s);
            self.total_cooldown_s = new_remaining.ceil() as u64;
            self.remaining_s = new_remaining;
            self.update_warning_level();
        }
    }

    pub fn tick(&mut self, dt_s: f64) {
        if self.remaining_s > 0.0 {
            self.remaining_s = (self.remaining_s - dt_s).max(0.0);
        }
        self.update_warning_level();
    }

    pub fn clear(&mut self) {
        self.remaining_s = 0.0;
        self.total_cooldown_s = 0;
        self.last_jump_distance_km = 0.0;
        self.warning_level = "safe".to_string();
    }

    fn update_warning_level(&mut self) {
        self.warning_level = if self.remaining_s <= 0.0 {
            "safe".to_string()
        } else if self.remaining_s < 120.0 {
            "caution".to_string()
        } else {
            "cooldown_active".to_string()
        };
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("enabled", JsonValue::from(self.enabled)),
            (
                "last_jump_distance_km",
                JsonValue::from((self.last_jump_distance_km * 100.0).round() / 100.0),
            ),
            ("total_cooldown_s", JsonValue::from(self.total_cooldown_s)),
            ("remaining_s", JsonValue::from(self.remaining_s.ceil() as u64)),
            ("warning_level", JsonValue::from(self.warning_level.as_str())),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realistic_mode_varies_within_30_percent() {
        let mut r = RealismState::new(42);
        r.config.base_speed_kmh = 20.0;
        r.config.realistic_mode = true;
        for _ in 0..40 {
            let mps = r.effective_speed_mps(1.0);
            let kmh = mps * 3.6;
            assert!(kmh >= 13.9 && kmh <= 26.1, "speed out of ±30% range: {kmh}");
        }
    }

    #[test]
    fn cooldown_caps_at_two_hours() {
        assert_eq!(recommended_cooldown_seconds(0.1), 0);
        assert_eq!(recommended_cooldown_seconds(10.0), 420);
        assert_eq!(recommended_cooldown_seconds(5000.0), 7200);
    }
}
