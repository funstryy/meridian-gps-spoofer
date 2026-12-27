use crate::geo::{
    destination_point, generate_two_spot_path, polyline_distance_m, sample_polyline, Coordinate,
};
use crate::json::JsonValue;
use crate::realism::{CooldownTracker, RealismState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementMode {
    Teleport,
    JumpTeleport,
    TwoSpot,
    MultiSpot,
    Joystick360,
}

impl MovementMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            MovementMode::Teleport => "teleport",
            MovementMode::JumpTeleport => "jump_teleport",
            MovementMode::TwoSpot => "two_spot",
            MovementMode::MultiSpot => "multi_spot",
            MovementMode::Joystick360 => "joystick",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "teleport" => Some(MovementMode::Teleport),
            "jump_teleport" => Some(MovementMode::JumpTeleport),
            "two_spot" => Some(MovementMode::TwoSpot),
            "multi_spot" => Some(MovementMode::MultiSpot),
            "joystick" => Some(MovementMode::Joystick360),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopMode {
    Once,
    Repeat(u32),
    Infinite,
    RoundTrip(u32),
    CircleLoop(u32),
}

impl LoopMode {
    pub fn from_parts(kind: &str, count: u32) -> Self {
        let count = count.max(1);
        match kind {
            "once" => LoopMode::Once,
            "repeat" => LoopMode::Repeat(count),
            "infinite" => LoopMode::Infinite,
            "round_trip" => LoopMode::RoundTrip(count),
            "circle" => LoopMode::CircleLoop(count),
            _ => LoopMode::Once,
        }
    }

    pub fn kind_str(&self) -> &'static str {
        match self {
            LoopMode::Once => "once",
            LoopMode::Repeat(_) => "repeat",
            LoopMode::Infinite => "infinite",
            LoopMode::RoundTrip(_) => "round_trip",
            LoopMode::CircleLoop(_) => "circle",
        }
    }

    pub fn target_count(&self) -> u32 {
        match self {
            LoopMode::Once => 1,
            LoopMode::Repeat(n) | LoopMode::RoundTrip(n) | LoopMode::CircleLoop(n) => *n,
            LoopMode::Infinite => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct JoystickInput {
    pub angle_deg: f64,
    pub magnitude: f64,
    pub cruise_lock: bool,
}

impl Default for JoystickInput {
    fn default() -> Self {
        Self {
            angle_deg: 0.0,
            magnitude: 0.0,
            cruise_lock: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SimulationEngine {
    pub mode: MovementMode,
    pub spoofing_active: bool,
    pub running: bool,
    pub paused: bool,
    pub real_location: Coordinate,
    pub anchor_position: Coordinate,
    pub current_position: Coordinate,
    pub heading_deg: f64,
    pub travel_profile: String,
    pub route_points: Vec<Coordinate>,
    pub effective_path: Vec<Coordinate>,
    pub total_distance_m: f64,
    pub traveled_distance_m: f64,
    pub loop_mode: LoopMode,
    pub completed_loops: u32,
    pub jump_spots: Vec<Coordinate>,
    pub jump_index: usize,
    pub auto_jump_on_cooldown: bool,
    pub joystick: JoystickInput,
    pub realism: RealismState,
    pub cooldown: CooldownTracker,
}

impl SimulationEngine {
    pub fn new(initial_location: Coordinate) -> Self {
        Self {
            mode: MovementMode::Teleport,
            spoofing_active: true,
            running: false,
            paused: false,
            real_location: initial_location,
            anchor_position: initial_location,
            current_position: initial_location,
            heading_deg: 0.0,
            travel_profile: "walking".to_string(),
            route_points: Vec::new(),
            effective_path: Vec::new(),
            total_distance_m: 0.0,
            traveled_distance_m: 0.0,
            loop_mode: LoopMode::Once,
            completed_loops: 0,
            jump_spots: Vec::new(),
            jump_index: 0,
            auto_jump_on_cooldown: false,
            joystick: JoystickInput::default(),
            realism: RealismState::new(0x5EED_CAFE_1234_5678),
            cooldown: CooldownTracker::default(),
        }
    }

    /// Teleport Mode: instantly jump to any coordinate with cooldown tracking.
    pub fn teleport(&mut self, dest: Coordinate) {
        let prev = self.anchor_position;
        self.mode = MovementMode::Teleport;
        self.spoofing_active = true;
        self.running = false;
        self.paused = false;
        self.cooldown.record_teleport(prev, dest);
        self.anchor_position = dest;
        self.current_position = dest;
    }

    /// Configure Jump Teleport queue.
    pub fn set_jump_spots(&mut self, spots: Vec<Coordinate>, auto_jump: bool) {
        self.mode = MovementMode::JumpTeleport;
        self.jump_spots = spots;
        self.jump_index = 0;
        self.auto_jump_on_cooldown = auto_jump;
        self.running = false;
        self.paused = false;
    }

    /// Jump to a specific spot in the Jump Teleport queue.
    pub fn jump_to_spot(&mut self, idx: usize) -> Option<Coordinate> {
        let target = *self.jump_spots.get(idx)?;
        let prev = self.anchor_position;
        self.mode = MovementMode::JumpTeleport;
        self.spoofing_active = true;
        self.jump_index = idx;
        self.cooldown.record_teleport(prev, target);
        self.anchor_position = target;
        self.current_position = target;
        Some(target)
    }

    pub fn jump_next(&mut self) -> Option<Coordinate> {
        if self.jump_spots.is_empty() {
            return None;
        }
        let next = (self.jump_index + 1) % self.jump_spots.len();
        self.jump_to_spot(next)
    }

    pub fn jump_prev(&mut self) -> Option<Coordinate> {
        if self.jump_spots.is_empty() {
            return None;
        }
        let prev = if self.jump_index == 0 {
            self.jump_spots.len() - 1
        } else {
            self.jump_index - 1
        };
        self.jump_to_spot(prev)
    }

    /// Two-Spot Mode: generate realistic walking/cycling/driving path between start and end.
    pub fn start_two_spot(
        &mut self,
        start: Coordinate,
        end: Coordinate,
        profile: &str,
        loop_mode: LoopMode,
    ) {
        self.mode = MovementMode::TwoSpot;
        self.travel_profile = profile.to_string();
        let generated = generate_two_spot_path(start, end, profile);
        self.route_points = vec![start, end];
        self.load_path(generated, loop_mode);
    }

    /// Multi-Spot Mode: follow custom waypoints with loop or round-trip support.
    pub fn start_multi_spot(&mut self, waypoints: Vec<Coordinate>, loop_mode: LoopMode) {
        if waypoints.len() < 2 {
            return;
        }
        self.mode = MovementMode::MultiSpot;
        self.route_points = waypoints.clone();
        self.load_path(waypoints, loop_mode);
    }

    fn load_path(&mut self, mut base_path: Vec<Coordinate>, loop_mode: LoopMode) {
        if base_path.len() < 2 {
            return;
        }
        let prev = self.anchor_position;
        self.cooldown.record_teleport(prev, base_path[0]);

        match loop_mode {
            LoopMode::RoundTrip(_) => {
                // Append reverse leg so one full cycle is out-and-back
                let mut rev = base_path.clone();
                rev.reverse();
                if rev.len() > 1 {
                    base_path.extend_from_slice(&rev[1..]);
                }
            }
            LoopMode::CircleLoop(_) => {
                // Close the loop back to the first point
                if let (Some(first), Some(last)) = (base_path.first().copied(), base_path.last().copied()) {
                    if first != last {
                        base_path.push(first);
                    }
                }
            }
            _ => {}
        }

        self.loop_mode = loop_mode;
        self.completed_loops = 0;
        self.effective_path = base_path;
        self.total_distance_m = polyline_distance_m(&self.effective_path);
        self.traveled_distance_m = 0.0;
        let (pos, heading) = sample_polyline(&self.effective_path, 0.0);
        self.anchor_position = pos;
        self.current_position = pos;
        self.heading_deg = heading;
        self.spoofing_active = true;
        self.running = true;
        self.paused = false;
    }

    /// 360° Joystick Mode: real-time directional control.
    pub fn update_joystick(&mut self, angle_deg: f64, magnitude: f64, cruise_lock: Option<bool>) {
        self.mode = MovementMode::Joystick360;
        self.spoofing_active = true;
        self.joystick.angle_deg = ((angle_deg % 360.0) + 360.0) % 360.0;
        self.joystick.magnitude = magnitude.clamp(0.0, 1.0);
        if let Some(lock) = cruise_lock {
            self.joystick.cruise_lock = lock;
        }
        let moving = self.joystick.magnitude > 0.05 || self.joystick.cruise_lock;
        self.running = moving;
        if moving {
            self.paused = false;
            self.heading_deg = self.joystick.angle_deg;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn stop_route(&mut self) {
        self.running = false;
        self.paused = false;
        self.joystick.magnitude = 0.0;
        self.joystick.cruise_lock = false;
    }

    /// Instant Reset: restores the device's real GPS location with a single tap.
    pub fn instant_reset(&mut self) {
        self.spoofing_active = false;
        self.running = false;
        self.paused = false;
        self.joystick = JoystickInput::default();
        self.anchor_position = self.real_location;
        self.current_position = self.real_location;
        self.traveled_distance_m = 0.0;
        self.completed_loops = 0;
        self.cooldown.clear();
    }

    /// Advances the simulation by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f64) {
        let dt_s = dt_s.clamp(0.001, 1.0);
        self.cooldown.tick(dt_s);

        if !self.spoofing_active {
            return;
        }

        // Auto-jump in Jump Teleport mode once cooldown hits zero
        if self.mode == MovementMode::JumpTeleport
            && self.auto_jump_on_cooldown
            && !self.jump_spots.is_empty()
            && self.cooldown.remaining_s <= 0.0
            && self.jump_index + 1 < self.jump_spots.len()
        {
            self.jump_next();
            return;
        }

        let speed_mps = self.realism.effective_speed_mps(dt_s);

        match self.mode {
            MovementMode::TwoSpot | MovementMode::MultiSpot => {
                if self.running && !self.paused && self.total_distance_m > 0.0 {
                    self.traveled_distance_m += speed_mps * dt_s;
                    if self.traveled_distance_m >= self.total_distance_m {
                        self.completed_loops += 1;
                        let should_continue = match self.loop_mode {
                            LoopMode::Once => false,
                            LoopMode::Infinite => true,
                            LoopMode::Repeat(n)
                            | LoopMode::RoundTrip(n)
                            | LoopMode::CircleLoop(n) => self.completed_loops < n,
                        };
                        if should_continue {
                            self.traveled_distance_m %= self.total_distance_m;
                        } else {
                            self.traveled_distance_m = self.total_distance_m;
                            self.running = false;
                        }
                    }
                    let (pos, heading) =
                        sample_polyline(&self.effective_path, self.traveled_distance_m);
                    self.anchor_position = pos;
                    self.current_position = pos;
                    self.heading_deg = heading;
                } else {
                    self.current_position = self
                        .realism
                        .apply_stationary_fluctuation(self.anchor_position, dt_s);
                }
            }
            MovementMode::Joystick360 => {
                let mag = if self.joystick.cruise_lock {
                    self.joystick.magnitude.max(1.0)
                } else {
                    self.joystick.magnitude
                };
                if mag > 0.05 && !self.paused {
                    let step_m = speed_mps * mag * dt_s;
                    self.heading_deg = self.joystick.angle_deg;
                    self.anchor_position =
                        destination_point(self.anchor_position, self.heading_deg, step_m);
                    self.current_position = self.anchor_position;
                    self.running = true;
                } else {
                    self.running = false;
                    self.current_position = self
                        .realism
                        .apply_stationary_fluctuation(self.anchor_position, dt_s);
                }
            }
            MovementMode::Teleport | MovementMode::JumpTeleport => {
                self.current_position = self
                    .realism
                    .apply_stationary_fluctuation(self.anchor_position, dt_s);
            }
        }
    }

    pub fn progress_pct(&self) -> f64 {
        if self.total_distance_m <= 0.0 {
            0.0
        } else {
            ((self.traveled_distance_m / self.total_distance_m) * 100.0).clamp(0.0, 100.0)
        }
    }

    pub fn eta_seconds(&self) -> u64 {
        if !self.running || self.total_distance_m <= 0.0 {
            return 0;
        }
        let rem = (self.total_distance_m - self.traveled_distance_m).max(0.0);
        let speed_mps = (self.realism.current_speed_kmh() / 3.6).max(0.5);
        (rem / speed_mps).ceil() as u64
    }

    pub fn snapshot_json(&self) -> JsonValue {
        let effective_speed = if self.running && !self.paused {
            (self.realism.current_speed_kmh() * 10.0).round() / 10.0
        } else {
            0.0
        };
        JsonValue::object(vec![
            ("mode", JsonValue::from(self.mode.as_str())),
            ("spoofing_active", JsonValue::from(self.spoofing_active)),
            ("running", JsonValue::from(self.running)),
            ("paused", JsonValue::from(self.paused)),
            ("position", self.current_position.to_json()),
            ("anchor_position", self.anchor_position.to_json()),
            ("real_location", self.real_location.to_json()),
            ("heading_deg", JsonValue::from((self.heading_deg * 10.0).round() / 10.0)),
            ("effective_speed_kmh", JsonValue::from(effective_speed)),
            (
                "speed_multiplier",
                JsonValue::from((self.realism.speed_multiplier() * 100.0).round() / 100.0),
            ),
            (
                "drift_meters",
                JsonValue::from((self.realism.current_drift_meters() * 100.0).round() / 100.0),
            ),
            ("travel_profile", JsonValue::from(self.travel_profile.as_str())),
            (
                "route_points",
                JsonValue::Array(self.route_points.iter().map(|p| p.to_json()).collect()),
            ),
            (
                "effective_path",
                JsonValue::Array(self.effective_path.iter().map(|p| p.to_json()).collect()),
            ),
            (
                "total_distance_m",
                JsonValue::from(self.total_distance_m.round()),
            ),
            (
                "traveled_distance_m",
                JsonValue::from(self.traveled_distance_m.round()),
            ),
            (
                "progress_pct",
                JsonValue::from((self.progress_pct() * 10.0).round() / 10.0),
            ),
            ("eta_seconds", JsonValue::from(self.eta_seconds())),
            (
                "loop_mode",
                JsonValue::object(vec![
                    ("kind", JsonValue::from(self.loop_mode.kind_str())),
                    ("target_count", JsonValue::from(self.loop_mode.target_count())),
                    ("completed", JsonValue::from(self.completed_loops)),
                ]),
            ),
            (
                "jump_spots",
                JsonValue::Array(self.jump_spots.iter().map(|p| p.to_json()).collect()),
            ),
            ("jump_index", JsonValue::from(self.jump_index)),
            (
                "auto_jump_on_cooldown",
                JsonValue::from(self.auto_jump_on_cooldown),
            ),
            (
                "joystick",
                JsonValue::object(vec![
                    ("angle_deg", JsonValue::from(self.joystick.angle_deg.round())),
                    (
                        "magnitude",
                        JsonValue::from((self.joystick.magnitude * 100.0).round() / 100.0),
                    ),
                    ("cruise_lock", JsonValue::from(self.joystick.cruise_lock)),
                ]),
            ),
            ("realism", self.realism.config.to_json()),
            ("cooldown", self.cooldown.to_json()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_spot_completes_and_loops() {
        let start = Coordinate::new(37.8087, -122.4098);
        let end = Coordinate::new(37.8097, -122.4098); // ~111m north
        let mut engine = SimulationEngine::new(start);
        engine.realism.config.set_speed_kmh(36.0); // 10 m/s
        engine.realism.config.realistic_mode = false;
        engine.start_two_spot(start, end, "walking", LoopMode::Repeat(2));

        for _ in 0..30 {
            engine.tick(1.0);
        }
        assert_eq!(engine.completed_loops, 2);
        assert!(!engine.running);
    }

    #[test]
    fn instant_reset_restores_real_location() {
        let real = Coordinate::new(37.8087, -122.4098);
        let tokyo = Coordinate::new(35.6595, 139.7004);
        let mut engine = SimulationEngine::new(real);
        engine.teleport(tokyo);
        assert!(engine.cooldown.remaining_s > 7000.0);
        engine.instant_reset();
        assert!(!engine.spoofing_active);
        assert_eq!(engine.current_position, real);
        assert_eq!(engine.cooldown.remaining_s, 0.0);
    }
}
