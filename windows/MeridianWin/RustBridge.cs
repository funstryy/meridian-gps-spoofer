using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace MeridianWin;

public record CoordDto(
    [property: JsonPropertyName("lat")] double Lat,
    [property: JsonPropertyName("lng")] double Lng,
    [property: JsonPropertyName("alt")] double? Alt = 12.0
);

public record RealismDto(
    [property: JsonPropertyName("base_speed_kmh")] double BaseSpeedKmh,
    [property: JsonPropertyName("realistic_mode")] bool RealisticMode,
    [property: JsonPropertyName("fluctuation_mode")] bool FluctuationMode
);

public record CooldownDto(
    [property: JsonPropertyName("enabled")] bool Enabled,
    [property: JsonPropertyName("last_jump_distance_km")] double LastJumpDistanceKm,
    [property: JsonPropertyName("remaining_s")] int RemainingS,
    [property: JsonPropertyName("warning_level")] string WarningLevel
);

public record SimulationDto(
    [property: JsonPropertyName("mode")] string Mode,
    [property: JsonPropertyName("spoofing_active")] bool SpoofingActive,
    [property: JsonPropertyName("running")] bool Running,
    [property: JsonPropertyName("paused")] bool Paused,
    [property: JsonPropertyName("position")] CoordDto Position,
    [property: JsonPropertyName("heading_deg")] double HeadingDeg,
    [property: JsonPropertyName("effective_speed_kmh")] double EffectiveSpeedKmh,
    [property: JsonPropertyName("drift_meters")] double DriftMeters,
    [property: JsonPropertyName("effective_path")] List<CoordDto> EffectivePath,
    [property: JsonPropertyName("total_distance_m")] double TotalDistanceM,
    [property: JsonPropertyName("progress_pct")] double ProgressPct,
    [property: JsonPropertyName("eta_seconds")] int EtaSeconds,
    [property: JsonPropertyName("realism")] RealismDto Realism,
    [property: JsonPropertyName("cooldown")] CooldownDto Cooldown
);

public record DeviceDto(
    [property: JsonPropertyName("id")] string Id,
    [property: JsonPropertyName("name")] string Name,
    [property: JsonPropertyName("platform")] string Platform,
    [property: JsonPropertyName("transport")] string Transport,
    [property: JsonPropertyName("selected")] bool Selected,
    [property: JsonPropertyName("battery_pct")] int BatteryPct
);

public record FleetDto(
    [property: JsonPropertyName("max_devices")] int MaxDevices,
    [property: JsonPropertyName("active_count")] int ActiveCount,
    [property: JsonPropertyName("ble_relay_active")] bool BleRelayActive,
    [property: JsonPropertyName("devices")] List<DeviceDto> Devices
);

public record FavoriteDto(
    [property: JsonPropertyName("id")] string Id,
    [property: JsonPropertyName("name")] string Name,
    [property: JsonPropertyName("coord")] CoordDto Coord
);

public record StoreDto(
    [property: JsonPropertyName("favorites")] List<FavoriteDto> Favorites
);

public record FullStateDto(
    [property: JsonPropertyName("simulation")] SimulationDto Simulation,
    [property: JsonPropertyName("fleet")] FleetDto Fleet,
    [property: JsonPropertyName("store")] StoreDto? Store
);

public record SearchPlaceDto(
    [property: JsonPropertyName("name")] string Name,
    [property: JsonPropertyName("country")] string Country,
    [property: JsonPropertyName("coord")] CoordDto Coord
);

public record SearchResponseDto(
    [property: JsonPropertyName("results")] List<SearchPlaceDto> Results
);

/// <summary>P/Invoke wrapper calling our compiled native Rust meridian_ffi.dll directly in-process.</summary>
public sealed class RustBridge : IDisposable
{
    private const string Dll = "meridian_ffi";
    private IntPtr _handle;

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_create([MarshalAs(UnmanagedType.LPUTF8Str)] string dataPath);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void meridian_destroy(IntPtr handle);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void meridian_free_string(IntPtr ptr);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern void meridian_tick(IntPtr handle, double dtS);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_get_state_json(IntPtr handle);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_get_telemetry_json(IntPtr handle);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_teleport(IntPtr handle, double lat, double lng, [MarshalAs(UnmanagedType.LPUTF8Str)] string label);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_set_jump_spots(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string coordsJson, [MarshalAs(UnmanagedType.I1)] bool autoJump);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_jump(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, uint index);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_start_two_spot(IntPtr handle, double sLat, double sLng, double eLat, double eLng, [MarshalAs(UnmanagedType.LPUTF8Str)] string profile, [MarshalAs(UnmanagedType.LPUTF8Str)] string loopKind, uint loopCount);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_start_multi_spot(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string coordsJson, [MarshalAs(UnmanagedType.LPUTF8Str)] string loopKind, uint loopCount);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_update_joystick(IntPtr handle, double angleDeg, double magnitude, int cruiseLock);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_control(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string action);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_set_realism(IntPtr handle, double speedKmh, int realistic, int fluctuation, int cooldown);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_search_places([MarshalAs(UnmanagedType.LPUTF8Str)] string query);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_import_gpx(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string xml);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_export_gpx(IntPtr handle);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_add_favorite(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, double lat, double lng);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_scan_devices(IntPtr handle);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_toggle_device(IntPtr handle, [MarshalAs(UnmanagedType.LPUTF8Str)] string id, [MarshalAs(UnmanagedType.I1)] bool selected);

    [DllImport(Dll, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr meridian_set_ble_relay(IntPtr handle, [MarshalAs(UnmanagedType.I1)] bool active);

    public RustBridge()
    {
        var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "MeridianGPSSpoofer");
        Directory.CreateDirectory(dir);
        _handle = meridian_create(Path.Combine(dir, "store.json"));
    }

    private static string ConsumeString(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return "{}";
        try
        {
            return Marshal.PtrToStringUTF8(ptr) ?? "{}";
        }
        finally
        {
            meridian_free_string(ptr);
        }
    }

    private static T? Decode<T>(IntPtr ptr)
    {
        var json = ConsumeString(ptr);
        try { return JsonSerializer.Deserialize<T>(json); }
        catch { return default; }
    }

    public void Tick(double dtS) => meridian_tick(_handle, dtS);
    public FullStateDto? GetState() => Decode<FullStateDto>(meridian_get_state_json(_handle));
    public FullStateDto? GetTelemetry() => Decode<FullStateDto>(meridian_get_telemetry_json(_handle));
    public FullStateDto? Teleport(double lat, double lng, string label = "") => Decode<FullStateDto>(meridian_teleport(_handle, lat, lng, label));
    public FullStateDto? SetJumpSpots(IEnumerable<CoordDto> pts, bool autoJump) => Decode<FullStateDto>(meridian_set_jump_spots(_handle, JsonSerializer.Serialize(pts), autoJump));
    public FullStateDto? Jump(string action, uint index = 0) => Decode<FullStateDto>(meridian_jump(_handle, action, index));
    public FullStateDto? StartTwoSpot(CoordDto a, CoordDto b, string profile, string loopKind, uint loopCount) => Decode<FullStateDto>(meridian_start_two_spot(_handle, a.Lat, a.Lng, b.Lat, b.Lng, profile, loopKind, loopCount));
    public FullStateDto? StartMultiSpot(IEnumerable<CoordDto> pts, string loopKind, uint loopCount) => Decode<FullStateDto>(meridian_start_multi_spot(_handle, JsonSerializer.Serialize(pts), loopKind, loopCount));
    public FullStateDto? UpdateJoystick(double angle, double mag, bool? cruise = null) => Decode<FullStateDto>(meridian_update_joystick(_handle, angle, mag, cruise == null ? -1 : (cruise.Value ? 1 : 0)));
    public FullStateDto? Control(string action) => Decode<FullStateDto>(meridian_control(_handle, action));
    public FullStateDto? SetRealism(double speedKmh = -1, bool? realistic = null, bool? fluctuation = null, bool? cooldown = null) =>
        Decode<FullStateDto>(meridian_set_realism(_handle, speedKmh, realistic == null ? -1 : (realistic.Value ? 1 : 0), fluctuation == null ? -1 : (fluctuation.Value ? 1 : 0), cooldown == null ? -1 : (cooldown.Value ? 1 : 0)));
    public List<SearchPlaceDto> SearchPlaces(string q) => Decode<SearchResponseDto>(meridian_search_places(q))?.Results ?? new();
    public FullStateDto? ImportGpx(string xml) => Decode<FullStateDto>(meridian_import_gpx(_handle, xml));
    public string ExportGpx() => ConsumeString(meridian_export_gpx(_handle));
    public FullStateDto? AddFavorite(string name, double lat, double lng) => Decode<FullStateDto>(meridian_add_favorite(_handle, name, lat, lng));
    public FullStateDto? ScanDevices() => Decode<FullStateDto>(meridian_scan_devices(_handle));
    public FullStateDto? ToggleDevice(string id, bool selected) => Decode<FullStateDto>(meridian_toggle_device(_handle, id, selected));
    public FullStateDto? SetBleRelay(bool active) => Decode<FullStateDto>(meridian_set_ble_relay(_handle, active));

    public void Dispose()
    {
        if (_handle != IntPtr.Zero)
        {
            meridian_destroy(_handle);
            _handle = IntPtr.Zero;
        }
    }
}
