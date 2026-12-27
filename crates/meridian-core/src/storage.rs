use crate::geo::Coordinate;
use crate::json::{parse_json, JsonValue};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn unix_timestamp_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct FavoriteSpot {
    pub id: String,
    pub name: String,
    pub category: String,
    pub coord: Coordinate,
    pub created_at: u64,
}

impl FavoriteSpot {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("id", JsonValue::from(self.id.as_str())),
            ("name", JsonValue::from(self.name.as_str())),
            ("category", JsonValue::from(self.category.as_str())),
            ("coord", self.coord.to_json()),
            ("created_at", JsonValue::from(self.created_at)),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        Some(Self {
            id: v.get("id")?.as_str()?.to_string(),
            name: v.get("name")?.as_str()?.to_string(),
            category: v
                .get("category")
                .and_then(|c| c.as_str())
                .unwrap_or("hotspot")
                .to_string(),
            coord: Coordinate::from_json(v.get("coord")?)?,
            created_at: v.get("created_at").and_then(|c| c.as_u64()).unwrap_or(0),
        })
    }
}

#[derive(Debug, Clone)]
pub struct SavedRoute {
    pub id: String,
    pub name: String,
    pub points: Vec<Coordinate>,
    pub default_speed_kmh: f64,
    pub created_at: u64,
}

impl SavedRoute {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("id", JsonValue::from(self.id.as_str())),
            ("name", JsonValue::from(self.name.as_str())),
            (
                "points",
                JsonValue::Array(self.points.iter().map(|p| p.to_json()).collect()),
            ),
            ("default_speed_kmh", JsonValue::from(self.default_speed_kmh)),
            ("created_at", JsonValue::from(self.created_at)),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let pts = v
            .get("points")?
            .as_array()?
            .iter()
            .filter_map(Coordinate::from_json)
            .collect();
        Some(Self {
            id: v.get("id")?.as_str()?.to_string(),
            name: v.get("name")?.as_str()?.to_string(),
            points: pts,
            default_speed_kmh: v
                .get("default_speed_kmh")
                .and_then(|s| s.as_f64())
                .unwrap_or(10.8),
            created_at: v.get("created_at").and_then(|c| c.as_u64()).unwrap_or(0),
        })
    }
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub id: String,
    pub label: String,
    pub mode: String,
    pub coord: Coordinate,
    pub timestamp: u64,
}

impl HistoryEntry {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("id", JsonValue::from(self.id.as_str())),
            ("label", JsonValue::from(self.label.as_str())),
            ("mode", JsonValue::from(self.mode.as_str())),
            ("coord", self.coord.to_json()),
            ("timestamp", JsonValue::from(self.timestamp)),
        ])
    }

    pub fn from_json(v: &JsonValue) -> Option<Self> {
        Some(Self {
            id: v.get("id")?.as_str()?.to_string(),
            label: v.get("label")?.as_str()?.to_string(),
            mode: v
                .get("mode")
                .and_then(|m| m.as_str())
                .unwrap_or("teleport")
                .to_string(),
            coord: Coordinate::from_json(v.get("coord")?)?,
            timestamp: v.get("timestamp").and_then(|t| t.as_u64()).unwrap_or(0),
        })
    }
}

#[derive(Debug, Clone)]
pub struct CloudSyncProfile {
    pub workspace_id: String,
    pub endpoint_url: String,
    pub auto_sync: bool,
    pub last_synced_at: u64,
    pub revision: u64,
}

impl Default for CloudSyncProfile {
    fn default() -> Self {
        Self {
            workspace_id: "meridian-local-vault".to_string(),
            endpoint_url: "https://sync.meridian.local/v1/vault".to_string(),
            auto_sync: true,
            last_synced_at: unix_timestamp_s(),
            revision: 1,
        }
    }
}

impl CloudSyncProfile {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("workspace_id", JsonValue::from(self.workspace_id.as_str())),
            ("endpoint_url", JsonValue::from(self.endpoint_url.as_str())),
            ("auto_sync", JsonValue::from(self.auto_sync)),
            ("last_synced_at", JsonValue::from(self.last_synced_at)),
            ("revision", JsonValue::from(self.revision)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct DataStore {
    pub path: PathBuf,
    pub favorites: Vec<FavoriteSpot>,
    pub routes: Vec<SavedRoute>,
    pub history: Vec<HistoryEntry>,
    pub sync: CloudSyncProfile,
}

impl DataStore {
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(json) = parse_json(&raw) {
                if let Some(store) = Self::from_json(path.clone(), &json) {
                    return store;
                }
            }
        }
        let store = Self::with_defaults(path);
        let _ = store.save();
        store
    }

    pub fn with_defaults(path: PathBuf) -> Self {
        let now = unix_timestamp_s();
        Self {
            path,
            favorites: vec![
                FavoriteSpot {
                    id: "fav-pier39".into(),
                    name: "Pier 39, San Francisco".into(),
                    category: "hotspot".into(),
                    coord: Coordinate::new(37.8087, -122.4098),
                    created_at: now,
                },
                FavoriteSpot {
                    id: "fav-shibuya".into(),
                    name: "Shibuya Crossing, Tokyo".into(),
                    category: "hotspot".into(),
                    coord: Coordinate::new(35.6595, 139.7004),
                    created_at: now,
                },
                FavoriteSpot {
                    id: "fav-centralpark".into(),
                    name: "Central Park, New York".into(),
                    category: "park".into(),
                    coord: Coordinate::new(40.7812, -73.9665),
                    created_at: now,
                },
                FavoriteSpot {
                    id: "fav-zaragoza".into(),
                    name: "Parque José Antonio Labordeta, Zaragoza".into(),
                    category: "gaming".into(),
                    coord: Coordinate::new(41.6366, -0.8975),
                    created_at: now,
                },
                FavoriteSpot {
                    id: "fav-sydney".into(),
                    name: "Circular Quay, Sydney".into(),
                    category: "waterfront".into(),
                    coord: Coordinate::new(-33.8617, 151.2108),
                    created_at: now,
                },
            ],
            routes: vec![
                SavedRoute {
                    id: "route-sf-embarcadero".into(),
                    name: "SF Embarcadero Loop".into(),
                    points: vec![
                        Coordinate::new(37.8087, -122.4098),
                        Coordinate::new(37.8044, -122.4018),
                        Coordinate::new(37.7955, -122.3937),
                        Coordinate::new(37.8002, -122.4036),
                        Coordinate::new(37.8087, -122.4098),
                    ],
                    default_speed_kmh: 9.5,
                    created_at: now,
                },
                SavedRoute {
                    id: "route-tokyo-yoyogi".into(),
                    name: "Shibuya to Yoyogi Park".into(),
                    points: vec![
                        Coordinate::new(35.6595, 139.7004),
                        Coordinate::new(35.6641, 139.6989),
                        Coordinate::new(35.6695, 139.6968),
                        Coordinate::new(35.6717, 139.6949),
                    ],
                    default_speed_kmh: 6.2,
                    created_at: now,
                },
            ],
            history: vec![HistoryEntry {
                id: "hist-init".into(),
                label: "Pier 39, San Francisco".into(),
                mode: "teleport".into(),
                coord: Coordinate::new(37.8087, -122.4098),
                timestamp: now,
            }],
            sync: CloudSyncProfile::default(),
        }
    }

    pub fn add_favorite(&mut self, name: String, category: String, coord: Coordinate) -> FavoriteSpot {
        let now = unix_timestamp_s();
        let spot = FavoriteSpot {
            id: format!("fav-{}-{}", now, self.favorites.len() + 1),
            name,
            category,
            coord,
            created_at: now,
        };
        self.favorites.insert(0, spot.clone());
        self.bump_revision();
        let _ = self.save();
        spot
    }

    pub fn remove_favorite(&mut self, id: &str) -> bool {
        let before = self.favorites.len();
        self.favorites.retain(|f| f.id != id);
        if self.favorites.len() != before {
            self.bump_revision();
            let _ = self.save();
            true
        } else {
            false
        }
    }

    pub fn save_route(&mut self, name: String, points: Vec<Coordinate>, speed_kmh: f64) -> SavedRoute {
        let now = unix_timestamp_s();
        let route = SavedRoute {
            id: format!("route-{}-{}", now, self.routes.len() + 1),
            name,
            points,
            default_speed_kmh: speed_kmh,
            created_at: now,
        };
        self.routes.insert(0, route.clone());
        self.bump_revision();
        let _ = self.save();
        route
    }

    pub fn record_history(&mut self, label: String, mode: &str, coord: Coordinate) {
        let now = unix_timestamp_s();
        self.history.insert(
            0,
            HistoryEntry {
                id: format!("hist-{}-{}", now, self.history.len() + 1),
                label,
                mode: mode.to_string(),
                coord,
                timestamp: now,
            },
        );
        if self.history.len() > 100 {
            self.history.truncate(100);
        }
        let _ = self.save();
    }

    /// Merges an incoming Cloud Sync bundle (favorites & routes) by ID without duplicates.
    pub fn merge_sync_bundle(&mut self, bundle: &JsonValue) -> (usize, usize) {
        let mut added_favs = 0;
        let mut added_routes = 0;
        if let Some(arr) = bundle.get("favorites").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(fav) = FavoriteSpot::from_json(item) {
                    if !self.favorites.iter().any(|f| f.id == fav.id) {
                        self.favorites.push(fav);
                        added_favs += 1;
                    }
                }
            }
        }
        if let Some(arr) = bundle.get("routes").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(route) = SavedRoute::from_json(item) {
                    if !self.routes.iter().any(|r| r.id == route.id) {
                        self.routes.push(route);
                        added_routes += 1;
                    }
                }
            }
        }
        self.sync.last_synced_at = unix_timestamp_s();
        self.sync.revision += 1;
        let _ = self.save();
        (added_favs, added_routes)
    }

    fn bump_revision(&mut self) {
        self.sync.revision += 1;
        self.sync.last_synced_at = unix_timestamp_s();
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            (
                "favorites",
                JsonValue::Array(self.favorites.iter().map(|f| f.to_json()).collect()),
            ),
            (
                "routes",
                JsonValue::Array(self.routes.iter().map(|r| r.to_json()).collect()),
            ),
            (
                "history",
                JsonValue::Array(self.history.iter().map(|h| h.to_json()).collect()),
            ),
            ("sync", self.sync.to_json()),
        ])
    }

    fn from_json(path: PathBuf, v: &JsonValue) -> Option<Self> {
        let favorites = v
            .get("favorites")?
            .as_array()?
            .iter()
            .filter_map(FavoriteSpot::from_json)
            .collect();
        let routes = v
            .get("routes")?
            .as_array()?
            .iter()
            .filter_map(SavedRoute::from_json)
            .collect();
        let history = v
            .get("history")
            .and_then(|h| h.as_array())
            .map(|a| a.iter().filter_map(HistoryEntry::from_json).collect())
            .unwrap_or_default();
        let mut sync = CloudSyncProfile::default();
        if let Some(s) = v.get("sync") {
            if let Some(w) = s.get("workspace_id").and_then(|x| x.as_str()) {
                sync.workspace_id = w.to_string();
            }
            if let Some(u) = s.get("endpoint_url").and_then(|x| x.as_str()) {
                sync.endpoint_url = u.to_string();
            }
            if let Some(a) = s.get("auto_sync").and_then(|x| x.as_bool()) {
                sync.auto_sync = a;
            }
            if let Some(l) = s.get("last_synced_at").and_then(|x| x.as_u64()) {
                sync.last_synced_at = l;
            }
            if let Some(r) = s.get("revision").and_then(|x| x.as_u64()) {
                sync.revision = r;
            }
        }
        Some(Self {
            path,
            favorites,
            routes,
            history,
            sync,
        })
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&self.path, self.to_json().to_json_string())
    }
}

/// Built-in offline geocoder for instant address / landmark search.
pub fn search_places(query: &str) -> Vec<(&'static str, &'static str, Coordinate)> {
    const PLACES: &[(&str, &str, f64, f64)] = &[
        ("Pier 39, San Francisco, CA", "USA", 37.8087, -122.4098),
        ("Golden Gate Park, San Francisco, CA", "USA", 37.7694, -122.4862),
        ("Central Park, New York, NY", "USA", 40.7812, -73.9665),
        ("Times Square, New York, NY", "USA", 40.7580, -73.9855),
        ("Santa Monica Pier, Los Angeles, CA", "USA", 34.0094, -118.4973),
        ("Millennium Park, Chicago, IL", "USA", 41.8826, -87.6226),
        ("Shibuya Crossing, Tokyo", "Japan", 35.6595, 139.7004),
        ("Shinjuku Gyoen, Tokyo", "Japan", 35.6852, 139.7101),
        ("Akihabara, Tokyo", "Japan", 35.7023, 139.7745),
        ("Hyde Park, London", "UK", 51.5073, -0.1657),
        ("Big Ben, Westminster, London", "UK", 51.5007, -0.1246),
        ("Eiffel Tower, Paris", "France", 48.8584, 2.2945),
        ("Louvre Museum, Paris", "France", 48.8606, 2.3376),
        ("Parque Labordeta, Zaragoza", "Spain", 41.6366, -0.8975),
        ("Retiro Park, Madrid", "Spain", 40.4153, -3.6845),
        ("Circular Quay, Sydney", "Australia", 33.8617 * -1.0, 151.2108),
        ("Sydney Opera House, Sydney", "Australia", -33.8568, 151.2153),
        ("Gangnam Station, Seoul", "South Korea", 37.4979, 127.0276),
        ("Marina Bay Sands, Singapore", "Singapore", 1.2834, 103.8607),
        ("Brandenburg Gate, Berlin", "Germany", 52.5163, 13.3777),
        ("Colosseum, Rome", "Italy", 41.8902, 12.4922),
        ("CN Tower, Toronto", "Canada", 43.6426, -79.3871),
        ("Ibirapuera Park, São Paulo", "Brazil", -23.5874, -46.6576),
    ];

    let q = query.trim().to_lowercase();
    PLACES
        .iter()
        .filter(|(name, country, _, _)| {
            q.is_empty()
                || name.to_lowercase().contains(&q)
                || country.to_lowercase().contains(&q)
        })
        .map(|(name, country, lat, lng)| (*name, *country, Coordinate::new(*lat, *lng)))
        .collect()
}
