# Meridian GPS Spoofer by Cashout PT. 5

**Meridian GPS Spoofer by Cashout PT. 5** is a 100% native Rust-powered GPS location simulator, custom route drawer, and 10-device controller — packaged as a native macOS `.app` + `.dmg` installer (AppKit + Apple MapKit + `libmeridian_ffi.a`, zero WebView / zero browser).

## Building the Native macOS `.dmg` Installer

On any Mac (Apple Silicon or Intel) with Rust and Apple Command Line Tools installed:

```bash
chmod +x packaging/macos/build_dmg.sh
./packaging/macos/build_dmg.sh
```

This compiles the native `libmeridian_ffi.a` Rust engine, compiles the Swift/AppKit/MapKit app, generates `Meridian.icns`, bundles `Meridian GPS Spoofer by Cashout PT. 5.app`, and creates a drag-to-Applications installer at `dist/macos/Meridian-GPS-Spoofer-by-Cashout-PT5-macOS.dmg`. You can also run `.github/workflows/build-dmg.yml` on GitHub Actions (`macos-14`) to build the `.dmg` automatically in the cloud.

## Features

### Movement & Teleport Modes
- **Teleport Mode**: Jump to any address, landmark, or `lat, lng` coordinate with one click.
- **Jump Teleport Mode**: Queue multiple map spots and hop sequentially (or auto-hop when the cooldown clears).
- **Two-Spot Mode**: Generate natural curved paths for walking, cycling, or driving between two points.
- **Multi-Spot Mode**: Plan custom multi-waypoint routes with adjustable speed.
- **360° Joystick Mode**: Real-time directional movement via on-screen joystick, WASD/Arrow keys, and Cruise Lock.
- **Circle Route & Loops**: Single pass, repeat `N` times, round-trip (`A ⇄ B`), closed circle loop, or infinite loop.

### Realism & Anti-Detection Controls
- **Dynamic Speed**: Smoothly adjustable from `3.6 km/h` (walking) to `120 km/h` (driving) with one-tap presets.
- **Realistic Mode**: Automatically varies travel speed by up to ±30% every 5 seconds with smooth easing.
- **Fluctuation Mode**: Adds subtle micro-drift around your stationary anchor point so idle GPS looks natural.
- **Cooldown Timer**: Calculates distance-based soft-ban cooldowns with a live countdown banner.
- **Instant Reset**: Restores real device GPS across all connected devices with a single tap.

### Route Management & Connectivity
- **GPX 1.1 Import & Export**: Load `.gpx` tracks/routes or export your custom routes.
- **Favorites, History & Cloud Sync**: Bookmark hotspots, save routes, view location history, and export/merge Cloud Sync vault bundles.
- **Multi-Device Control (up to 10 devices)**: Broadcast live GPS simultaneously to up to 10 iOS/Android devices over USB, Wi-Fi, or Bluetooth.
- **PC-Free Mobile UI & Android → iPhone BLE Relay**: Toggle Mobile UI (`/?view=mobile`) for standalone phone control or relay GATT Location (`0x1819`) from Android to multiple iPhones over BLE.
- **Built-in Desktop Screen Mirroring**: Live mirrored device viewport with real-time GPS HUD overlay.

## Quick Start

```bash
# Build and run tests
cargo test --workspace
cargo build --release

# Launch Meridian Studio on port 7878
./target/release/meridian serve --port 7878

# CLI Utilities
./target/release/meridian devices
./target/release/meridian cooldown 125
./target/release/meridian gpx-sample
```

## Zero-Jailbreak / Zero-Root Device Setup
- **Android (USB or Wi-Fi)**: Enable *Developer Options → Select mock location app* (no root needed) and connect via USB or Wireless ADB (`adb connect <ip>:5555`).
- **iOS 15–18+ (USB, Wi-Fi, or BLE)**: Enable *Developer Mode* on iPhone (no jailbreak needed). Meridian auto-detects `pymobiledevice3` DVT (iOS 17/18+) and `idevicesetlocation` (iOS 15/16), or pairs via Android BLE Relay.
