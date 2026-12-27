import Foundation
import CoreLocation

struct CoordDTO: Codable, Equatable {
    let lat: Double
    let lng: Double
    let alt: Double?

    var clCoordinate: CLLocationCoordinate2D {
        CLLocationCoordinate2D(latitude: lat, longitude: lng)
    }
}

struct RealismDTO: Codable {
    let base_speed_kmh: Double
    let realistic_mode: Bool
    let fluctuation_mode: Bool
}

struct CooldownDTO: Codable {
    let enabled: Bool
    let last_jump_distance_km: Double
    let total_cooldown_s: Int
    let remaining_s: Int
    let warning_level: String
}

struct LoopModeDTO: Codable {
    let kind: String
    let target_count: Int
    let completed: Int
}

struct SimulationDTO: Codable {
    let mode: String
    let spoofing_active: Bool
    let running: Bool
    let paused: Bool
    let position: CoordDTO
    let heading_deg: Double
    let effective_speed_kmh: Double
    let speed_multiplier: Double
    let drift_meters: Double
    let effective_path: [CoordDTO]
    let total_distance_m: Double
    let traveled_distance_m: Double
    let progress_pct: Double
    let eta_seconds: Int
    let loop_mode: LoopModeDTO
    let jump_spots: [CoordDTO]
    let jump_index: Int
    let realism: RealismDTO
    let cooldown: CooldownDTO
}

struct DeviceDTO: Codable {
    let id: String
    let name: String
    let platform: String
    let os_version: String
    let transport: String
    let selected: Bool
    let connected: Bool
    let battery_pct: Int
    let latency_ms: Int
    let last_dispatch_status: String
}

struct FleetDTO: Codable {
    let max_devices: Int
    let active_count: Int
    let ble_relay_active: Bool
    let devices: [DeviceDTO]
}

struct FavoriteDTO: Codable {
    let id: String
    let name: String
    let coord: CoordDTO
}

struct SavedRouteDTO: Codable {
    let id: String
    let name: String
    let points: [CoordDTO]
    let default_speed_kmh: Double
}

struct StoreDTO: Codable {
    let favorites: [FavoriteDTO]
    let routes: [SavedRouteDTO]
}

struct FullStateDTO: Codable {
    let simulation: SimulationDTO
    let fleet: FleetDTO
    let store: StoreDTO?
}

struct SearchPlaceDTO: Codable {
    let name: String
    let country: String
    let coord: CoordDTO
}

struct SearchResponseDTO: Codable {
    let results: [SearchPlaceDTO]
}

/// Thread-safe Swift bridge directly invoking the compiled Rust `libmeridian_ffi.a` static library.
final class RustEngineBridge {
    private let handle: OpaquePointer
    private let decoder = JSONDecoder()

    init() {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let dir = appSupport.appendingPathComponent("MeridianGPSSpoofer", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let storePath = dir.appendingPathComponent("store.json").path
        self.handle = storePath.withCString { meridian_create($0) }
    }

    deinit {
        meridian_destroy(handle)
    }

    private func decodeJSON<T: Decodable>(_ ptr: UnsafeMutablePointer<CChar>?) -> T? {
        guard let ptr else { return nil }
        defer { meridian_free_string(ptr) }
        let str = String(cString: ptr)
        guard let data = str.data(using: .utf8) else { return nil }
        return try? decoder.decode(T.self, from: data)
    }

    func tick(dt: Double) {
        meridian_tick(handle, dt)
    }

    func getState() -> FullStateDTO? {
        decodeJSON(meridian_get_state_json(handle))
    }

    func getTelemetry() -> FullStateDTO? {
        decodeJSON(meridian_get_telemetry_json(handle))
    }

    func teleport(lat: Double, lng: Double, label: String = "") -> FullStateDTO? {
        label.withCString { lbl in
            decodeJSON(meridian_teleport(handle, lat, lng, lbl))
        }
    }

    func setJumpSpots(_ coords: [CLLocationCoordinate2D], autoJump: Bool) -> FullStateDTO? {
        let json = encodeCoords(coords)
        return json.withCString { decodeJSON(meridian_set_jump_spots(handle, $0, autoJump)) }
    }

    func jump(action: String, index: UInt32 = 0) -> FullStateDTO? {
        action.withCString { decodeJSON(meridian_jump(handle, $0, index)) }
    }

    func startTwoSpot(
        start: CLLocationCoordinate2D,
        end: CLLocationCoordinate2D,
        profile: String,
        loopKind: String,
        loopCount: UInt32
    ) -> FullStateDTO? {
        profile.withCString { p in
            loopKind.withCString { lk in
                decodeJSON(meridian_start_two_spot(handle, start.latitude, start.longitude, end.latitude, end.longitude, p, lk, loopCount))
            }
        }
    }

    func startMultiSpot(_ coords: [CLLocationCoordinate2D], loopKind: String, loopCount: UInt32) -> FullStateDTO? {
        let json = encodeCoords(coords)
        return json.withCString { c in
            loopKind.withCString { lk in
                decodeJSON(meridian_start_multi_spot(handle, c, lk, loopCount))
            }
        }
    }

    func updateJoystick(angleDeg: Double, magnitude: Double, cruiseLock: Bool? = nil) -> FullStateDTO? {
        let lockVal: Int32 = cruiseLock == nil ? -1 : (cruiseLock! ? 1 : 0)
        return decodeJSON(meridian_update_joystick(handle, angleDeg, magnitude, lockVal))
    }

    func control(_ action: String) -> FullStateDTO? {
        action.withCString { decodeJSON(meridian_control(handle, $0)) }
    }

    func setRealism(speedKmh: Double = -1, realistic: Bool? = nil, fluctuation: Bool? = nil, cooldown: Bool? = nil) -> FullStateDTO? {
        let r: Int32 = realistic == nil ? -1 : (realistic! ? 1 : 0)
        let f: Int32 = fluctuation == nil ? -1 : (fluctuation! ? 1 : 0)
        let c: Int32 = cooldown == nil ? -1 : (cooldown! ? 1 : 0)
        return decodeJSON(meridian_set_realism(handle, speedKmh, r, f, c))
    }

    func clearCooldown() -> FullStateDTO? {
        decodeJSON(meridian_clear_cooldown(handle))
    }

    func searchPlaces(_ query: String) -> [SearchPlaceDTO] {
        let resp: SearchResponseDTO? = query.withCString { decodeJSON(meridian_search_places($0)) }
        return resp?.results ?? []
    }

    func importGPX(_ xml: String) -> FullStateDTO? {
        xml.withCString { decodeJSON(meridian_import_gpx(handle, $0)) }
    }

    func exportGPX() -> String {
        guard let ptr = meridian_export_gpx(handle) else { return "" }
        defer { meridian_free_string(ptr) }
        return String(cString: ptr)
    }

    func addFavorite(name: String, lat: Double, lng: Double) -> FullStateDTO? {
        name.withCString { decodeJSON(meridian_add_favorite(handle, $0, lat, lng)) }
    }

    func saveRoute(name: String, coords: [CLLocationCoordinate2D], speedKmh: Double) -> FullStateDTO? {
        let json = encodeCoords(coords)
        return name.withCString { n in
            json.withCString { c in
                decodeJSON(meridian_save_route(handle, n, c, speedKmh))
            }
        }
    }

    func scanDevices() -> FullStateDTO? {
        decodeJSON(meridian_scan_devices(handle))
    }

    func addDevice(name: String, platform: String, transport: String, address: String) -> FullStateDTO? {
        name.withCString { n in
            platform.withCString { p in
                transport.withCString { t in
                    address.withCString { a in
                        decodeJSON(meridian_add_device(handle, n, p, t, a))
                    }
                }
            }
        }
    }

    func toggleDevice(id: String, selected: Bool) -> FullStateDTO? {
        id.withCString { decodeJSON(meridian_toggle_device(handle, $0, selected)) }
    }

    func setBleRelay(active: Bool) -> FullStateDTO? {
        decodeJSON(meridian_set_ble_relay(handle, active))
    }

    private func encodeCoords(_ coords: [CLLocationCoordinate2D]) -> String {
        let items = coords.map { "{\"lat\":\($0.latitude),\"lng\":\($0.longitude)}" }
        return "[\(items.joined(separator: ","))]"
    }
}
