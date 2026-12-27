pub mod engine;
pub mod geo;
pub mod gpx;
pub mod json;
pub mod realism;
pub mod storage;

pub use engine::{JoystickInput, LoopMode, MovementMode, SimulationEngine};
pub use geo::{
    destination_point, generate_two_spot_path, haversine_meters, initial_bearing_deg,
    polyline_distance_m, sample_polyline, Coordinate,
};
pub use gpx::{export_gpx, parse_gpx};
pub use json::{parse_json, JsonValue};
pub use realism::{
    recommended_cooldown_seconds, CooldownTracker, RealismConfig, RealismState, MAX_SPEED_KMH,
    MIN_SPEED_KMH,
};
pub use storage::{
    search_places, CloudSyncProfile, DataStore, FavoriteSpot, HistoryEntry, SavedRoute,
};
