use meridian_core::{
    export_gpx, parse_gpx, parse_json, search_places, Coordinate, DataStore, JsonValue, LoopMode,
    SimulationEngine,
};
use meridian_device::{DeviceManager, DevicePlatform, Transport};
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct MeridianHandle {
    inner: Mutex<InnerEngine>,
}

struct InnerEngine {
    engine: SimulationEngine,
    devices: DeviceManager,
    store: DataStore,
    last_hw_dispatch: Instant,
}

impl InnerEngine {
    fn full_state_json(&self) -> String {
        JsonValue::object(vec![
            ("simulation", self.engine.snapshot_json()),
            ("fleet", self.devices.snapshot_json()),
            ("store", self.store.to_json()),
        ])
        .to_json_string()
    }

    fn telemetry_json(&self) -> String {
        JsonValue::object(vec![
            ("simulation", self.engine.snapshot_json()),
            ("fleet", self.devices.snapshot_json()),
        ])
        .to_json_string()
    }
}

fn cstr_to_string(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr).to_str().ok().map(String::from) }
}

fn into_c_string(s: String) -> *mut c_char {
    CString::new(s.replace('\0', ""))
        .unwrap_or_else(|_| CString::new("{}").unwrap())
        .into_raw()
}

fn parse_coords_array(json_str: &str) -> Vec<Coordinate> {
    let Ok(val) = parse_json(json_str) else {
        return Vec::new();
    };
    val.as_array()
        .map(|arr| arr.iter().filter_map(Coordinate::from_json).collect())
        .unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_create(data_path: *const c_char) -> *mut MeridianHandle {
    let path = cstr_to_string(data_path).unwrap_or_else(|| "meridian_store.json".to_string());
    let initial = Coordinate::new(37.8087, -122.4098);
    let handle = MeridianHandle {
        inner: Mutex::new(InnerEngine {
            engine: SimulationEngine::new(initial),
            devices: DeviceManager::new(initial),
            store: DataStore::load_or_default(path),
            last_hw_dispatch: Instant::now(),
        }),
    };
    Box::into_raw(Box::new(handle))
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_destroy(handle: *mut MeridianHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_tick(handle: *mut MeridianHandle, dt_s: f64) {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return;
    };
    if let Ok(mut app) = h.inner.lock() {
        app.engine.tick(dt_s);
        let now = Instant::now();
        if app.engine.spoofing_active
            && now.duration_since(app.last_hw_dispatch) >= Duration::from_millis(250)
        {
            let pos = app.engine.current_position;
            app.devices.broadcast_location(pos);
            app.last_hw_dispatch = now;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_get_state_json(handle: *mut MeridianHandle) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let app = h.inner.lock().unwrap();
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_get_telemetry_json(handle: *mut MeridianHandle) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let app = h.inner.lock().unwrap();
    into_c_string(app.telemetry_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_teleport(
    handle: *mut MeridianHandle,
    lat: f64,
    lng: f64,
    label: *const c_char,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let coord = Coordinate::new(lat, lng);
    let lbl = cstr_to_string(label)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{lat:.5}, {lng:.5}"));

    let mut app = h.inner.lock().unwrap();
    app.engine.teleport(coord);
    app.devices.broadcast_location(coord);
    app.store.record_history(lbl, "teleport", coord);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_set_jump_spots(
    handle: *mut MeridianHandle,
    coords_json: *const c_char,
    auto_jump: bool,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let raw = cstr_to_string(coords_json).unwrap_or_default();
    let spots = parse_coords_array(&raw);
    let mut app = h.inner.lock().unwrap();
    app.engine.set_jump_spots(spots, auto_jump);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_jump(
    handle: *mut MeridianHandle,
    action: *const c_char,
    index: u32,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let act = cstr_to_string(action).unwrap_or_else(|| "next".into());
    let mut app = h.inner.lock().unwrap();
    let jumped = match act.as_str() {
        "prev" => app.engine.jump_prev(),
        "index" => app.engine.jump_to_spot(index as usize),
        _ => app.engine.jump_next(),
    };
    if let Some(c) = jumped {
        let lbl = format!("Jump Spot #{}", app.engine.jump_index + 1);
        app.devices.broadcast_location(c);
        app.store.record_history(lbl, "jump_teleport", c);
    }
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_start_two_spot(
    handle: *mut MeridianHandle,
    start_lat: f64,
    start_lng: f64,
    end_lat: f64,
    end_lng: f64,
    profile: *const c_char,
    loop_kind: *const c_char,
    loop_count: u32,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let prof = cstr_to_string(profile).unwrap_or_else(|| "walking".into());
    let lk = cstr_to_string(loop_kind).unwrap_or_else(|| "once".into());
    let start = Coordinate::new(start_lat, start_lng);
    let end = Coordinate::new(end_lat, end_lng);

    let mut app = h.inner.lock().unwrap();
    app.engine
        .start_two_spot(start, end, &prof, LoopMode::from_parts(&lk, loop_count));
    let pos = app.engine.current_position;
    app.devices.broadcast_location(pos);
    app.store
        .record_history(format!("Two-Spot ({prof})"), "two_spot", end);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_start_multi_spot(
    handle: *mut MeridianHandle,
    coords_json: *const c_char,
    loop_kind: *const c_char,
    loop_count: u32,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let raw = cstr_to_string(coords_json).unwrap_or_default();
    let pts = parse_coords_array(&raw);
    let lk = cstr_to_string(loop_kind).unwrap_or_else(|| "once".into());
    let mut app = h.inner.lock().unwrap();
    if pts.len() >= 2 {
        let first = pts[0];
        app.engine
            .start_multi_spot(pts, LoopMode::from_parts(&lk, loop_count));
        app.devices.broadcast_location(first);
        app.store
            .record_history("Custom Route".into(), "multi_spot", first);
    }
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_update_joystick(
    handle: *mut MeridianHandle,
    angle_deg: f64,
    magnitude: f64,
    cruise_lock: i32,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let cruise = match cruise_lock {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let mut app = h.inner.lock().unwrap();
    app.engine.update_joystick(angle_deg, magnitude, cruise);
    into_c_string(app.telemetry_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_control(
    handle: *mut MeridianHandle,
    action: *const c_char,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let act = cstr_to_string(action).unwrap_or_default();
    let mut app = h.inner.lock().unwrap();
    match act.as_str() {
        "pause" => app.engine.set_paused(true),
        "resume" => app.engine.set_paused(false),
        "stop" => app.engine.stop_route(),
        "reset" => {
            app.engine.instant_reset();
            let real = app.engine.real_location;
            app.devices.broadcast_reset(real);
            app.store
                .record_history("Instant Reset (Real GPS)".into(), "reset", real);
        }
        _ => {}
    }
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_set_realism(
    handle: *mut MeridianHandle,
    base_speed_kmh: f64,
    realistic_mode: i32,
    fluctuation_mode: i32,
    cooldown_enabled: i32,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let mut app = h.inner.lock().unwrap();
    if base_speed_kmh > 0.0 {
        app.engine.realism.config.set_speed_kmh(base_speed_kmh);
    }
    if realistic_mode >= 0 {
        app.engine.realism.config.realistic_mode = realistic_mode != 0;
    }
    if fluctuation_mode >= 0 {
        app.engine.realism.config.fluctuation_mode = fluctuation_mode != 0;
    }
    if cooldown_enabled >= 0 {
        app.engine.cooldown.enabled = cooldown_enabled != 0;
    }
    into_c_string(app.telemetry_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_clear_cooldown(handle: *mut MeridianHandle) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let mut app = h.inner.lock().unwrap();
    app.engine.cooldown.clear();
    into_c_string(app.telemetry_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_search_places(query: *const c_char) -> *mut c_char {
    let q = cstr_to_string(query).unwrap_or_default();
    let results: Vec<JsonValue> = search_places(&q)
        .into_iter()
        .map(|(name, country, coord)| {
            JsonValue::object(vec![
                ("name", JsonValue::from(name)),
                ("country", JsonValue::from(country)),
                ("coord", coord.to_json()),
            ])
        })
        .collect();
    into_c_string(JsonValue::object(vec![("results", JsonValue::Array(results))]).to_json_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_import_gpx(
    handle: *mut MeridianHandle,
    xml: *const c_char,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let raw = cstr_to_string(xml).unwrap_or_default();
    match parse_gpx(&raw) {
        Ok((name, points)) => {
            let mut app = h.inner.lock().unwrap();
            let speed = app.engine.realism.config.base_speed_kmh;
            app.store.save_route(name, points.clone(), speed);
            if points.len() >= 2 {
                app.engine.start_multi_spot(points, LoopMode::Once);
            } else if let Some(pt) = points.first().copied() {
                app.engine.teleport(pt);
            }
            into_c_string(app.full_state_json())
        }
        Err(e) => into_c_string(JsonValue::object(vec![("error", JsonValue::from(e))]).to_json_string()),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_export_gpx(handle: *mut MeridianHandle) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string(String::new());
    };
    let app = h.inner.lock().unwrap();
    let (name, points) = if !app.engine.effective_path.is_empty() {
        ("Meridian Active Route", app.engine.effective_path.clone())
    } else if !app.engine.jump_spots.is_empty() {
        ("Meridian Jump Spots", app.engine.jump_spots.clone())
    } else {
        ("Meridian Current Position", vec![app.engine.current_position])
    };
    into_c_string(export_gpx(name, &points))
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_add_favorite(
    handle: *mut MeridianHandle,
    name: *const c_char,
    lat: f64,
    lng: f64,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let n = cstr_to_string(name).unwrap_or_else(|| "Saved Spot".into());
    let mut app = h.inner.lock().unwrap();
    app.store
        .add_favorite(n, "hotspot".into(), Coordinate::new(lat, lng));
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_save_route(
    handle: *mut MeridianHandle,
    name: *const c_char,
    coords_json: *const c_char,
    speed_kmh: f64,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let n = cstr_to_string(name).unwrap_or_else(|| "Custom Route".into());
    let pts = parse_coords_array(&cstr_to_string(coords_json).unwrap_or_default());
    let mut app = h.inner.lock().unwrap();
    if pts.len() >= 2 {
        app.store.save_route(n, pts, speed_kmh.max(3.6));
    }
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_scan_devices(handle: *mut MeridianHandle) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let mut app = h.inner.lock().unwrap();
    let pos = app.engine.current_position;
    app.devices.scan_real_devices(pos);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_add_device(
    handle: *mut MeridianHandle,
    name: *const c_char,
    platform: *const c_char,
    transport: *const c_char,
    address: *const c_char,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let n = cstr_to_string(name).unwrap_or_else(|| "New Device".into());
    let plat = DevicePlatform::from_str(&cstr_to_string(platform).unwrap_or_else(|| "ios".into()));
    let tr = Transport::from_str(&cstr_to_string(transport).unwrap_or_else(|| "usb".into()));
    let addr = cstr_to_string(address).unwrap_or_else(|| "auto".into());
    let mut app = h.inner.lock().unwrap();
    let pos = app.engine.current_position;
    let _ = app.devices.add_device(n, plat, tr, addr, pos);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_remove_device(
    handle: *mut MeridianHandle,
    device_id: *const c_char,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let id = cstr_to_string(device_id).unwrap_or_default();
    let mut app = h.inner.lock().unwrap();
    app.devices.remove_device(&id);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_toggle_device(
    handle: *mut MeridianHandle,
    device_id: *const c_char,
    selected: bool,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let id = cstr_to_string(device_id).unwrap_or_default();
    let mut app = h.inner.lock().unwrap();
    app.devices.toggle_selected(&id, selected);
    into_c_string(app.full_state_json())
}

#[unsafe(no_mangle)]
pub extern "C" fn meridian_set_ble_relay(
    handle: *mut MeridianHandle,
    active: bool,
) -> *mut c_char {
    let Some(h) = (unsafe { handle.as_ref() }) else {
        return into_c_string("{}".into());
    };
    let mut app = h.inner.lock().unwrap();
    app.devices.set_ble_relay(active, None);
    into_c_string(app.full_state_json())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_lifecycle_teleport_and_gpx() {
        let path = CString::new("/tmp/meridian_ffi_test_store.json").unwrap();
        let h = meridian_create(path.as_ptr());
        assert!(!h.is_null());

        let lbl = CString::new("Shibuya").unwrap();
        let state_ptr = meridian_teleport(h, 35.6595, 139.7004, lbl.as_ptr());
        let state_str = unsafe { CStr::from_ptr(state_ptr).to_str().unwrap().to_string() };
        meridian_free_string(state_ptr);
        assert!(state_str.contains("35.6595"));

        meridian_tick(h, 0.05);
        let gpx_ptr = meridian_export_gpx(h);
        let gpx_str = unsafe { CStr::from_ptr(gpx_ptr).to_str().unwrap().to_string() };
        meridian_free_string(gpx_ptr);
        assert!(gpx_str.contains("<gpx"));

        meridian_destroy(h);
    }
}
