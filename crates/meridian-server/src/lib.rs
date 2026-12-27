use meridian_core::{
    export_gpx, parse_gpx, parse_json, search_places, Coordinate, DataStore, JsonValue, LoopMode,
    SimulationEngine,
};
use meridian_device::{DeviceManager, DevicePlatform, Transport};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub struct AppState {
    pub engine: SimulationEngine,
    pub devices: DeviceManager,
    pub store: DataStore,
    last_hw_dispatch: Instant,
}

impl AppState {
    pub fn new(data_path: impl AsRef<Path>) -> Self {
        let initial = Coordinate::new(37.8087, -122.4098); // Pier 39, San Francisco
        Self {
            engine: SimulationEngine::new(initial),
            devices: DeviceManager::new(initial),
            store: DataStore::load_or_default(data_path),
            last_hw_dispatch: Instant::now(),
        }
    }

    pub fn full_state_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("simulation", self.engine.snapshot_json()),
            ("fleet", self.devices.snapshot_json()),
            ("store", self.store.to_json()),
        ])
    }

    pub fn telemetry_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("simulation", self.engine.snapshot_json()),
            ("fleet", self.devices.snapshot_json()),
        ])
    }
}

pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub web_dir: PathBuf,
    pub data_path: PathBuf,
}

pub fn run_server(config: ServerConfig) -> std::io::Result<()> {
    let state = Arc::new(Mutex::new(AppState::new(&config.data_path)));

    // Background 20 Hz simulation tick loop
    let tick_state = Arc::clone(&state);
    thread::spawn(move || {
        let mut last = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(50));
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64();
            last = now;

            if let Ok(mut app) = tick_state.lock() {
                app.engine.tick(dt);
                if app.engine.spoofing_active
                    && now.duration_since(app.last_hw_dispatch) >= Duration::from_millis(250)
                {
                    let pos = app.engine.current_position;
                    app.devices.broadcast_location(pos);
                    app.last_hw_dispatch = now;
                }
            }
        }
    });

    let addr = format!("{}:{}", config.host, config.port);
    let listener = TcpListener::bind(&addr)?;
    println!("Meridian GPS Studio running at http://{addr}");
    println!("  Desktop Studio: http://{addr}/");
    println!("  Mobile PC-Free: http://{addr}/?view=mobile");

    let web_dir = Arc::new(config.web_dir);
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let state = Arc::clone(&state);
                let web_dir = Arc::clone(&web_dir);
                thread::spawn(move || {
                    let _ = handle_connection(stream, state, &web_dir);
                });
            }
            Err(e) => eprintln!("Accept error: {e}"),
        }
    }
    Ok(())
}

struct HttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: String,
}

fn handle_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<AppState>>,
    web_dir: &Path,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let Some(req) = parse_request(&mut stream)? else {
        return Ok(());
    };

    if req.method == "OPTIONS" {
        return write_response(&mut stream, "204 No Content", "text/plain", b"");
    }

    // Live SSE telemetry stream
    if req.method == "GET" && req.path == "/api/events" {
        return handle_sse(stream, state);
    }

    // REST API routes
    if req.path.starts_with("/api/") {
        let (status, content_type, body) = handle_api(&req, &state);
        return write_response(&mut stream, status, content_type, body.as_bytes());
    }

    // Static assets
    serve_static(&mut stream, &req.path, web_dir)
}

fn handle_sse(mut stream: TcpStream, state: Arc<Mutex<AppState>>) -> std::io::Result<()> {
    let headers = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream\r\n",
        "Cache-Control: no-cache\r\n",
        "Connection: keep-alive\r\n",
        "Access-Control-Allow-Origin: *\r\n\r\n"
    );
    stream.write_all(headers.as_bytes())?;
    stream.flush()?;

    loop {
        let payload = {
            let app = state.lock().unwrap();
            app.telemetry_json().to_json_string()
        };
        let frame = format!("data: {payload}\n\n");
        if stream.write_all(frame.as_bytes()).is_err() {
            break;
        }
        if stream.flush().is_err() {
            break;
        }
        thread::sleep(Duration::from_millis(120));
    }
    Ok(())
}

fn handle_api(req: &HttpRequest, state: &Arc<Mutex<AppState>>) -> (&'static str, &'static str, String) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/health") => (
            "200 OK",
            "application/json",
            JsonValue::object(vec![("status", "ok".into()), ("engine", "meridian-rust".into())])
                .to_json_string(),
        ),

        ("GET", "/api/state") => {
            let app = state.lock().unwrap();
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("GET", "/api/search") => {
            let q = req.query.get("q").map(String::as_str).unwrap_or("");
            let matches: Vec<JsonValue> = search_places(q)
                .into_iter()
                .map(|(name, country, coord)| {
                    JsonValue::object(vec![
                        ("name", JsonValue::from(name)),
                        ("country", JsonValue::from(country)),
                        ("coord", coord.to_json()),
                    ])
                })
                .collect();
            (
                "200 OK",
                "application/json",
                JsonValue::object(vec![("results", JsonValue::Array(matches))]).to_json_string(),
            )
        }

        ("POST", "/api/teleport") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let Some(coord) = extract_coord(&json) else {
                return bad_request("Missing lat/lng coordinates");
            };
            let label = json
                .get("label")
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| format!("{:.5}, {:.5}", coord.lat, coord.lng));

            let mut app = state.lock().unwrap();
            app.engine.teleport(coord);
            app.devices.broadcast_location(coord);
            app.store.record_history(label, "teleport", coord);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/jump-spots") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let spots: Vec<Coordinate> = json
                .get("spots")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(Coordinate::from_json).collect())
                .unwrap_or_default();
            let auto_jump = json
                .get("auto_jump")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let mut app = state.lock().unwrap();
            app.engine.set_jump_spots(spots, auto_jump);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/jump") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let action = json
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("next");
            let mut app = state.lock().unwrap();
            let jumped = match action {
                "prev" => app.engine.jump_prev(),
                "index" => {
                    let idx = json.get("index").and_then(|v| v.as_usize()).unwrap_or(0);
                    app.engine.jump_to_spot(idx)
                }
                _ => app.engine.jump_next(),
            };
            if let Some(c) = jumped {
                let jump_label = format!("Jump Spot #{}", app.engine.jump_index + 1);
                app.devices.broadcast_location(c);
                app.store.record_history(jump_label, "jump_teleport", c);
            }
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/two-spot") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let Some(start) = json.get("start").and_then(Coordinate::from_json) else {
                return bad_request("Missing start coordinate");
            };
            let Some(end) = json.get("end").and_then(Coordinate::from_json) else {
                return bad_request("Missing end coordinate");
            };
            let profile = json
                .get("profile")
                .and_then(|v| v.as_str())
                .unwrap_or("walking");
            let loop_kind = json
                .get("loop_kind")
                .and_then(|v| v.as_str())
                .unwrap_or("once");
            let loop_count = json
                .get("loop_count")
                .and_then(|v| v.as_u32())
                .unwrap_or(1);

            let mut app = state.lock().unwrap();
            app.engine
                .start_two_spot(start, end, profile, LoopMode::from_parts(loop_kind, loop_count));
            let pos = app.engine.current_position;
            app.devices.broadcast_location(pos);
            app.store
                .record_history(format!("Two-Spot ({profile})"), "two_spot", end);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/multi-spot") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let waypoints: Vec<Coordinate> = json
                .get("waypoints")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(Coordinate::from_json).collect())
                .unwrap_or_default();
            if waypoints.len() < 2 {
                return bad_request("At least 2 waypoints required");
            }
            let loop_kind = json
                .get("loop_kind")
                .and_then(|v| v.as_str())
                .unwrap_or("once");
            let loop_count = json
                .get("loop_count")
                .and_then(|v| v.as_u32())
                .unwrap_or(1);

            let mut app = state.lock().unwrap();
            let first = waypoints[0];
            app.engine
                .start_multi_spot(waypoints, LoopMode::from_parts(loop_kind, loop_count));
            app.devices.broadcast_location(first);
            app.store
                .record_history("Multi-Spot Route".to_string(), "multi_spot", first);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/joystick") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let angle = json.get("angle_deg").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mag = json.get("magnitude").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let cruise = json.get("cruise_lock").and_then(|v| v.as_bool());

            let mut app = state.lock().unwrap();
            app.engine.update_joystick(angle, mag, cruise);
            ("200 OK", "application/json", app.telemetry_json().to_json_string())
        }

        ("POST", "/api/control") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let action = json.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let mut app = state.lock().unwrap();
            match action {
                "pause" => app.engine.set_paused(true),
                "resume" => app.engine.set_paused(false),
                "stop" => app.engine.stop_route(),
                "reset" => {
                    app.engine.instant_reset();
                    let real = app.engine.real_location;
                    app.devices.broadcast_reset(real);
                    app.store
                        .record_history("Instant Reset (Real GPS)".to_string(), "reset", real);
                }
                _ => return bad_request("Unknown control action"),
            }
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/realism") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let mut app = state.lock().unwrap();
            if let Some(speed) = json.get("base_speed_kmh").and_then(|v| v.as_f64()) {
                app.engine.realism.config.set_speed_kmh(speed);
            }
            if let Some(r) = json.get("realistic_mode").and_then(|v| v.as_bool()) {
                app.engine.realism.config.realistic_mode = r;
            }
            if let Some(f) = json.get("fluctuation_mode").and_then(|v| v.as_bool()) {
                app.engine.realism.config.fluctuation_mode = f;
            }
            if let Some(rad) = json.get("fluctuation_radius_m").and_then(|v| v.as_f64()) {
                app.engine.realism.config.fluctuation_radius_m = rad.clamp(0.8, 8.0);
            }
            if let Some(cd) = json.get("cooldown_enabled").and_then(|v| v.as_bool()) {
                app.engine.cooldown.enabled = cd;
            }
            ("200 OK", "application/json", app.telemetry_json().to_json_string())
        }

        ("POST", "/api/cooldown/clear") => {
            let mut app = state.lock().unwrap();
            app.engine.cooldown.clear();
            ("200 OK", "application/json", app.telemetry_json().to_json_string())
        }

        ("POST", "/api/gpx/import") => {
            let xml = if req.body.trim_start().starts_with('{') {
                match parse_json(&req.body) {
                    Ok(j) => j
                        .get("xml")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    Err(_) => return bad_request("Invalid JSON"),
                }
            } else {
                req.body.clone()
            };
            match parse_gpx(&xml) {
                Ok((name, points)) => {
                    let mut app = state.lock().unwrap();
                    let speed = app.engine.realism.config.base_speed_kmh;
                    let saved = app.store.save_route(name, points.clone(), speed);
                    if points.len() >= 2 {
                        app.engine.start_multi_spot(points, LoopMode::Once);
                    } else if let Some(pt) = points.first().copied() {
                        app.engine.teleport(pt);
                    }
                    let resp = JsonValue::object(vec![
                        ("route", saved.to_json()),
                        ("state", app.full_state_json()),
                    ]);
                    ("200 OK", "application/json", resp.to_json_string())
                }
                Err(e) => bad_request(&e),
            }
        }

        ("GET", "/api/gpx/export") => {
            let app = state.lock().unwrap();
            let (name, points) = if let Some(id) = req.query.get("id") {
                if let Some(r) = app.store.routes.iter().find(|r| &r.id == id) {
                    (r.name.clone(), r.points.clone())
                } else {
                    ("Meridian Active Route".to_string(), app.engine.effective_path.clone())
                }
            } else if !app.engine.effective_path.is_empty() {
                ("Meridian Active Route".to_string(), app.engine.effective_path.clone())
            } else if !app.engine.jump_spots.is_empty() {
                ("Meridian Jump Spots".to_string(), app.engine.jump_spots.clone())
            } else {
                ("Meridian Current Position".to_string(), vec![app.engine.current_position])
            };
            let xml = export_gpx(&name, &points);
            ("200 OK", "application/gpx+xml", xml)
        }

        ("POST", "/api/favorites") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let Some(coord) = extract_coord(&json) else {
                return bad_request("Missing lat/lng");
            };
            let name = json
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Saved Spot")
                .to_string();
            let category = json
                .get("category")
                .and_then(|v| v.as_str())
                .unwrap_or("hotspot")
                .to_string();
            let mut app = state.lock().unwrap();
            app.store.add_favorite(name, category, coord);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("DELETE", p) if p.starts_with("/api/favorites/") => {
            let id = &p["/api/favorites/".len()..];
            let mut app = state.lock().unwrap();
            app.store.remove_favorite(id);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/routes") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON body");
            };
            let name = json
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Custom Route")
                .to_string();
            let points: Vec<Coordinate> = json
                .get("points")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(Coordinate::from_json).collect())
                .unwrap_or_default();
            if points.len() < 2 {
                return bad_request("Route needs at least 2 points");
            }
            let speed = json
                .get("speed_kmh")
                .and_then(|v| v.as_f64())
                .unwrap_or(10.8);
            let mut app = state.lock().unwrap();
            app.store.save_route(name, points, speed);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("GET", "/api/sync/export") => {
            let app = state.lock().unwrap();
            ("200 OK", "application/json", app.store.to_json().to_json_string())
        }

        ("POST", "/api/sync/import") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid sync bundle JSON");
            };
            let mut app = state.lock().unwrap();
            let (added_favs, added_routes) = app.store.merge_sync_bundle(&json);
            let resp = JsonValue::object(vec![
                ("added_favorites", JsonValue::from(added_favs)),
                ("added_routes", JsonValue::from(added_routes)),
                ("state", app.full_state_json()),
            ]);
            ("200 OK", "application/json", resp.to_json_string())
        }

        ("POST", "/api/sync/config") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON");
            };
            let mut app = state.lock().unwrap();
            if let Some(w) = json.get("workspace_id").and_then(|v| v.as_str()) {
                app.store.sync.workspace_id = w.to_string();
            }
            if let Some(u) = json.get("endpoint_url").and_then(|v| v.as_str()) {
                app.store.sync.endpoint_url = u.to_string();
            }
            if let Some(a) = json.get("auto_sync").and_then(|v| v.as_bool()) {
                app.store.sync.auto_sync = a;
            }
            let _ = app.store.save();
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/devices/scan") => {
            let mut app = state.lock().unwrap();
            let pos = app.engine.current_position;
            let found = app.devices.scan_real_devices(pos);
            let resp = JsonValue::object(vec![
                ("discovered", JsonValue::from(found)),
                ("fleet", app.devices.snapshot_json()),
            ]);
            ("200 OK", "application/json", resp.to_json_string())
        }

        ("POST", "/api/devices") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON");
            };
            let name = json
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("New Device")
                .to_string();
            let platform = DevicePlatform::from_str(
                json.get("platform").and_then(|v| v.as_str()).unwrap_or("ios"),
            );
            let transport = Transport::from_str(
                json.get("transport").and_then(|v| v.as_str()).unwrap_or("wifi"),
            );
            let address = json
                .get("address")
                .and_then(|v| v.as_str())
                .unwrap_or("auto")
                .to_string();

            let mut app = state.lock().unwrap();
            let pos = app.engine.current_position;
            match app.devices.add_device(name, platform, transport, address, pos) {
                Ok(_) => ("200 OK", "application/json", app.full_state_json().to_json_string()),
                Err(e) => bad_request(&e),
            }
        }

        ("DELETE", p) if p.starts_with("/api/devices/") => {
            let id = &p["/api/devices/".len()..];
            let mut app = state.lock().unwrap();
            app.devices.remove_device(id);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/devices/toggle") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON");
            };
            let Some(id) = json.get("id").and_then(|v| v.as_str()) else {
                return bad_request("Missing device id");
            };
            let mut app = state.lock().unwrap();
            if let Some(sel) = json.get("selected").and_then(|v| v.as_bool()) {
                app.devices.toggle_selected(id, sel);
            }
            if let Some(mir) = json.get("mirror_active").and_then(|v| v.as_bool()) {
                app.devices.toggle_mirror(id, mir);
            }
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        ("POST", "/api/devices/ble-relay") => {
            let Ok(json) = parse_json(&req.body) else {
                return bad_request("Invalid JSON");
            };
            let active = json.get("active").and_then(|v| v.as_bool()).unwrap_or(true);
            let hub_id = json.get("hub_id").and_then(|v| v.as_str()).map(String::from);
            let mut app = state.lock().unwrap();
            app.devices.set_ble_relay(active, hub_id);
            ("200 OK", "application/json", app.full_state_json().to_json_string())
        }

        _ => (
            "404 Not Found",
            "application/json",
            JsonValue::object(vec![("error", "Not Found".into())]).to_json_string(),
        ),
    }
}

fn extract_coord(json: &JsonValue) -> Option<Coordinate> {
    if let Some(c) = json.get("coord").and_then(Coordinate::from_json) {
        return Some(c);
    }
    Coordinate::from_json(json)
}

fn bad_request(msg: &str) -> (&'static str, &'static str, String) {
    (
        "400 Bad Request",
        "application/json",
        JsonValue::object(vec![("error", JsonValue::from(msg))]).to_json_string(),
    )
}

fn serve_static(stream: &mut TcpStream, req_path: &str, web_dir: &Path) -> std::io::Result<()> {
    let rel = match req_path {
        "/" | "" => "index.html",
        p => p.trim_start_matches('/'),
    };
    if rel.contains("..") {
        return write_response(stream, "403 Forbidden", "text/plain", b"Forbidden");
    }
    let full = web_dir.join(rel);
    if let Ok(bytes) = fs::read(&full) {
        let mime = match full.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "js" => "application/javascript; charset=utf-8",
            "json" => "application/json; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            _ => "application/octet-stream",
        };
        write_response(stream, "200 OK", mime, &bytes)
    } else {
        write_response(stream, "404 Not Found", "text/plain", b"Not Found")
    }
}

fn parse_request(stream: &mut TcpStream) -> std::io::Result<Option<HttpRequest>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line)?;
    if n == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_string();
    let raw_target = parts[1];
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (raw_target.to_string(), HashMap::new()),
    };

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body_bytes = vec![0u8; content_length.min(4 * 1024 * 1024)];
    if !body_bytes.is_empty() {
        reader.read_exact(&mut body_bytes)?;
    }
    let body = String::from_utf8_lossy(&body_bytes).to_string();
    Ok(Some(HttpRequest {
        method,
        path,
        query,
        body,
    }))
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        }
    }
    map
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}
