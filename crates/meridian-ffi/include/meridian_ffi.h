#ifndef MERIDIAN_FFI_H
#define MERIDIAN_FFI_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MeridianHandle MeridianHandle;

/* Lifecycle */
MeridianHandle *meridian_create(const char *data_path);
void meridian_destroy(MeridianHandle *handle);
void meridian_free_string(char *ptr);

/* 20 Hz simulation tick & JSON snapshots */
void meridian_tick(MeridianHandle *handle, double dt_s);
char *meridian_get_state_json(MeridianHandle *handle);
char *meridian_get_telemetry_json(MeridianHandle *handle);

/* Movement modes */
char *meridian_teleport(MeridianHandle *handle, double lat, double lng, const char *label);
char *meridian_set_jump_spots(MeridianHandle *handle, const char *coords_json, bool auto_jump);
char *meridian_jump(MeridianHandle *handle, const char *action, uint32_t index);
char *meridian_start_two_spot(
    MeridianHandle *handle,
    double start_lat,
    double start_lng,
    double end_lat,
    double end_lng,
    const char *profile,
    const char *loop_kind,
    uint32_t loop_count
);
char *meridian_start_multi_spot(
    MeridianHandle *handle,
    const char *coords_json,
    const char *loop_kind,
    uint32_t loop_count
);
char *meridian_update_joystick(
    MeridianHandle *handle,
    double angle_deg,
    double magnitude,
    int32_t cruise_lock /* -1 = unchanged, 0 = false, 1 = true */
);

/* Playback, reset, realism & cooldown */
char *meridian_control(MeridianHandle *handle, const char *action);
char *meridian_set_realism(
    MeridianHandle *handle,
    double base_speed_kmh, /* <= 0 to keep unchanged */
    int32_t realistic_mode,
    int32_t fluctuation_mode,
    int32_t cooldown_enabled
);
char *meridian_clear_cooldown(MeridianHandle *handle);

/* Search, GPX, Favorites, Routes */
char *meridian_search_places(const char *query);
char *meridian_import_gpx(MeridianHandle *handle, const char *xml);
char *meridian_export_gpx(MeridianHandle *handle);
char *meridian_add_favorite(MeridianHandle *handle, const char *name, double lat, double lng);
char *meridian_save_route(MeridianHandle *handle, const char *name, const char *coords_json, double speed_kmh);

/* Multi-device control (up to 10 devices) & BLE Relay */
char *meridian_scan_devices(MeridianHandle *handle);
char *meridian_add_device(
    MeridianHandle *handle,
    const char *name,
    const char *platform,
    const char *transport,
    const char *address
);
char *meridian_remove_device(MeridianHandle *handle, const char *device_id);
char *meridian_toggle_device(MeridianHandle *handle, const char *device_id, bool selected);
char *meridian_set_ble_relay(MeridianHandle *handle, bool active);

#ifdef __cplusplus
}
#endif

#endif /* MERIDIAN_FFI_H */
