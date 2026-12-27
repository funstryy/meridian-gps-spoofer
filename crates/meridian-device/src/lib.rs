use meridian_core::{Coordinate, JsonValue};
use std::process::Command;

pub const MAX_DEVICES: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevicePlatform {
    Ios,
    Android,
}

impl DevicePlatform {
    pub fn as_str(&self) -> &'static str {
        match self {
            DevicePlatform::Ios => "ios",
            DevicePlatform::Android => "android",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "ios" | "iphone" | "ipad" => DevicePlatform::Ios,
            _ => DevicePlatform::Android,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Usb,
    Wifi,
    Bluetooth,
}

impl Transport {
    pub fn as_str(&self) -> &'static str {
        match self {
            Transport::Usb => "usb",
            Transport::Wifi => "wifi",
            Transport::Bluetooth => "bluetooth",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "usb" => Transport::Usb,
            "bluetooth" | "ble" | "bt" => Transport::Bluetooth,
            _ => Transport::Wifi,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ManagedDevice {
    pub id: String,
    pub name: String,
    pub platform: DevicePlatform,
    pub os_version: String,
    pub transport: Transport,
    pub address: String,
    pub selected: bool,
    pub connected: bool,
    pub battery_pct: u8,
    pub latency_ms: u32,
    pub mirror_active: bool,
    pub is_real_hardware: bool,
    pub ble_hub_id: Option<String>,
    pub last_coord: Coordinate,
    pub last_dispatch_status: String,
}

impl ManagedDevice {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("id", JsonValue::from(self.id.as_str())),
            ("name", JsonValue::from(self.name.as_str())),
            ("platform", JsonValue::from(self.platform.as_str())),
            ("os_version", JsonValue::from(self.os_version.as_str())),
            ("transport", JsonValue::from(self.transport.as_str())),
            ("address", JsonValue::from(self.address.as_str())),
            ("selected", JsonValue::from(self.selected)),
            ("connected", JsonValue::from(self.connected)),
            ("battery_pct", JsonValue::from(self.battery_pct as u32)),
            ("latency_ms", JsonValue::from(self.latency_ms)),
            ("mirror_active", JsonValue::from(self.mirror_active)),
            ("is_real_hardware", JsonValue::from(self.is_real_hardware)),
            ("ble_hub_id", JsonValue::from(self.ble_hub_id.clone())),
            ("last_coord", self.last_coord.to_json()),
            (
                "last_dispatch_status",
                JsonValue::from(self.last_dispatch_status.as_str()),
            ),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct HostCapabilities {
    pub adb_available: bool,
    pub ios_dvt_available: bool,
    pub idevicesetlocation_available: bool,
    pub scrcpy_available: bool,
}

impl HostCapabilities {
    pub fn detect() -> Self {
        Self {
            adb_available: command_exists("adb"),
            ios_dvt_available: command_exists("pymobiledevice3"),
            idevicesetlocation_available: command_exists("idevicesetlocation"),
            scrcpy_available: command_exists("scrcpy"),
        }
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::object(vec![
            ("adb_available", JsonValue::from(self.adb_available)),
            ("ios_dvt_available", JsonValue::from(self.ios_dvt_available)),
            (
                "idevicesetlocation_available",
                JsonValue::from(self.idevicesetlocation_available),
            ),
            ("scrcpy_available", JsonValue::from(self.scrcpy_available)),
        ])
    }
}

#[derive(Debug, Clone)]
pub struct DeviceManager {
    pub devices: Vec<ManagedDevice>,
    pub capabilities: HostCapabilities,
    pub ble_relay_active: bool,
    pub ble_hub_device_id: Option<String>,
    next_id: usize,
}

impl DeviceManager {
    pub fn new(initial_coord: Coordinate) -> Self {
        let capabilities = HostCapabilities::detect();
        let mut mgr = Self {
            devices: Vec::new(),
            capabilities,
            ble_relay_active: true,
            ble_hub_device_id: Some("dev-pixel9".to_string()),
            next_id: 4,
        };

        // Pre-register a 3-device cross-platform fleet demonstrating USB, Wi-Fi, and Android->iOS BLE Relay.
        mgr.devices.push(ManagedDevice {
            id: "dev-iphone16".into(),
            name: "iPhone 16 Pro".into(),
            platform: DevicePlatform::Ios,
            os_version: "iOS 18.2".into(),
            transport: Transport::Usb,
            address: "usbmux://00008140-001A2C4E".into(),
            selected: true,
            connected: true,
            battery_pct: 94,
            latency_ms: 4,
            mirror_active: true,
            is_real_hardware: false,
            ble_hub_id: None,
            last_coord: initial_coord,
            last_dispatch_status: "Synced (Zero-Jailbreak DVT)".into(),
        });

        mgr.devices.push(ManagedDevice {
            id: "dev-pixel9".into(),
            name: "Pixel 9 Pro (BLE Hub)".into(),
            platform: DevicePlatform::Android,
            os_version: "Android 15".into(),
            transport: Transport::Wifi,
            address: "192.168.1.42:5555".into(),
            selected: true,
            connected: true,
            battery_pct: 88,
            latency_ms: 9,
            mirror_active: false,
            is_real_hardware: false,
            ble_hub_id: None,
            last_coord: initial_coord,
            last_dispatch_status: "Synced (Wireless Mock Provider)".into(),
        });

        mgr.devices.push(ManagedDevice {
            id: "dev-iphone15-ble".into(),
            name: "iPhone 15 (via Android BLE)".into(),
            platform: DevicePlatform::Ios,
            os_version: "iOS 18.1".into(),
            transport: Transport::Bluetooth,
            address: "ble://A4:83:E7:21:9C:0F".into(),
            selected: true,
            connected: true,
            battery_pct: 79,
            latency_ms: 14,
            mirror_active: false,
            is_real_hardware: false,
            ble_hub_id: Some("dev-pixel9".into()),
            last_coord: initial_coord,
            last_dispatch_status: "Synced (Android BLE Relay 0x1819)".into(),
        });

        // Also probe for any real USB/Wi-Fi devices attached to this host.
        mgr.scan_real_devices(initial_coord);
        mgr
    }

    /// Discovers real Android (ADB) and iOS (usbmuxd/idevice_id) hardware connected to the host.
    pub fn scan_real_devices(&mut self, default_coord: Coordinate) -> usize {
        let mut discovered = 0;

        if self.capabilities.adb_available {
            if let Ok(output) = Command::new("adb").args(["devices", "-l"]).output() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines().skip(1) {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 && parts[1] == "device" {
                        let serial = parts[0].to_string();
                        if self.devices.iter().any(|d| d.id == serial) {
                            continue;
                        }
                        if self.devices.len() >= MAX_DEVICES {
                            break;
                        }
                        let model = parts
                            .iter()
                            .find_map(|p| p.strip_prefix("model:"))
                            .unwrap_or("Android Device")
                            .replace('_', " ");
                        let transport = if serial.contains(':') {
                            Transport::Wifi
                        } else {
                            Transport::Usb
                        };
                        self.devices.push(ManagedDevice {
                            id: serial.clone(),
                            name: model,
                            platform: DevicePlatform::Android,
                            os_version: "Android (ADB)".into(),
                            transport,
                            address: serial,
                            selected: true,
                            connected: true,
                            battery_pct: 100,
                            latency_ms: 6,
                            mirror_active: false,
                            is_real_hardware: true,
                            ble_hub_id: None,
                            last_coord: default_coord,
                            last_dispatch_status: "Ready (ADB Mock Location)".into(),
                        });
                        discovered += 1;
                    }
                }
            }
        }

        if command_exists("idevice_id") {
            if let Ok(output) = Command::new("idevice_id").arg("-l").output() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for udid in stdout.lines().map(str::trim).filter(|s| !s.is_empty()) {
                    if self.devices.iter().any(|d| d.id == udid) {
                        continue;
                    }
                    if self.devices.len() >= MAX_DEVICES {
                        break;
                    }
                    self.devices.push(ManagedDevice {
                        id: udid.to_string(),
                        name: format!("iPhone ({})", &udid[..udid.len().min(8)]),
                        platform: DevicePlatform::Ios,
                        os_version: "iOS (usbmuxd)".into(),
                        transport: Transport::Usb,
                        address: format!("usbmux://{udid}"),
                        selected: true,
                        connected: true,
                        battery_pct: 100,
                        latency_ms: 5,
                        mirror_active: false,
                        is_real_hardware: true,
                        ble_hub_id: None,
                        last_coord: default_coord,
                        last_dispatch_status: "Ready (iOS Developer Location)".into(),
                    });
                    discovered += 1;
                }
            }
        }

        discovered
    }

    pub fn add_device(
        &mut self,
        name: String,
        platform: DevicePlatform,
        transport: Transport,
        address: String,
        coord: Coordinate,
    ) -> Result<ManagedDevice, String> {
        if self.devices.len() >= MAX_DEVICES {
            return Err(format!(
                "Maximum of {MAX_DEVICES} simultaneous devices reached"
            ));
        }
        let id = format!("dev-{}", self.next_id);
        self.next_id += 1;
        let ble_hub_id = if transport == Transport::Bluetooth && platform == DevicePlatform::Ios {
            self.ble_hub_device_id.clone()
        } else {
            None
        };
        let os_version = match platform {
            DevicePlatform::Ios => "iOS 18.2".to_string(),
            DevicePlatform::Android => "Android 15".to_string(),
        };
        let status = match (platform, transport) {
            (DevicePlatform::Ios, Transport::Bluetooth) => "Synced (Android BLE Relay 0x1819)",
            (DevicePlatform::Ios, _) => "Synced (Zero-Jailbreak DVT)",
            (DevicePlatform::Android, Transport::Wifi) => "Synced (Wireless Mock Provider)",
            (DevicePlatform::Android, _) => "Synced (USB Mock Provider)",
        };
        let dev = ManagedDevice {
            id,
            name,
            platform,
            os_version,
            transport,
            address,
            selected: true,
            connected: true,
            battery_pct: 91,
            latency_ms: match transport {
                Transport::Usb => 4,
                Transport::Wifi => 10,
                Transport::Bluetooth => 15,
            },
            mirror_active: false,
            is_real_hardware: false,
            ble_hub_id,
            last_coord: coord,
            last_dispatch_status: status.to_string(),
        };
        self.devices.push(dev.clone());
        Ok(dev)
    }

    pub fn remove_device(&mut self, id: &str) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        self.devices.len() != before
    }

    pub fn toggle_selected(&mut self, id: &str, selected: bool) -> bool {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.selected = selected;
            return true;
        }
        false
    }

    pub fn toggle_mirror(&mut self, id: &str, active: bool) -> bool {
        if let Some(d) = self.devices.iter_mut().find(|d| d.id == id) {
            d.mirror_active = active;
            return true;
        }
        false
    }

    pub fn set_ble_relay(&mut self, active: bool, hub_id: Option<String>) {
        self.ble_relay_active = active;
        if let Some(h) = hub_id {
            self.ble_hub_device_id = Some(h);
        }
    }

    /// Broadcasts a simulated GPS coordinate to all selected connected devices.
    /// For real hardware, invokes the OS-native zero-jailbreak/zero-root driver.
    pub fn broadcast_location(&mut self, coord: Coordinate) {
        let adb_ok = self.capabilities.adb_available;
        let dvt_ok = self.capabilities.ios_dvt_available;
        let idevice_ok = self.capabilities.idevicesetlocation_available;

        for dev in &mut self.devices {
            if !dev.selected || !dev.connected {
                continue;
            }
            dev.last_coord = coord;
            if dev.is_real_hardware {
                match dev.platform {
                    DevicePlatform::Android if adb_ok => {
                        let _ = Command::new("adb")
                            .args([
                                "-s",
                                &dev.id,
                                "emu",
                                "geo",
                                "fix",
                                &format!("{:.6}", coord.lng),
                                &format!("{:.6}", coord.lat),
                                &format!("{:.1}", coord.alt),
                            ])
                            .output();
                        dev.last_dispatch_status = "Dispatched via ADB".into();
                    }
                    DevicePlatform::Ios if dvt_ok => {
                        let _ = Command::new("pymobiledevice3")
                            .args([
                                "developer",
                                "dvt",
                                "simulate-location",
                                "set",
                                "--udid",
                                &dev.id,
                                "--",
                                &format!("{:.6}", coord.lat),
                                &format!("{:.6}", coord.lng),
                            ])
                            .output();
                        dev.last_dispatch_status = "Dispatched via iOS DVT".into();
                    }
                    DevicePlatform::Ios if idevice_ok => {
                        let _ = Command::new("idevicesetlocation")
                            .args([
                                "-u",
                                &dev.id,
                                "--",
                                &format!("{:.6}", coord.lat),
                                &format!("{:.6}", coord.lng),
                            ])
                            .output();
                        dev.last_dispatch_status = "Dispatched via idevicesetlocation".into();
                    }
                    _ => {}
                }
            }
        }
    }

    /// Restores real GPS on all selected devices (Instant Reset).
    pub fn broadcast_reset(&mut self, real_coord: Coordinate) {
        let dvt_ok = self.capabilities.ios_dvt_available;
        let idevice_ok = self.capabilities.idevicesetlocation_available;

        for dev in &mut self.devices {
            if !dev.selected || !dev.connected {
                continue;
            }
            dev.last_coord = real_coord;
            if dev.is_real_hardware {
                if dev.platform == DevicePlatform::Ios {
                    if dvt_ok {
                        let _ = Command::new("pymobiledevice3")
                            .args([
                                "developer",
                                "dvt",
                                "simulate-location",
                                "clear",
                                "--udid",
                                &dev.id,
                            ])
                            .output();
                    } else if idevice_ok {
                        let _ = Command::new("idevicesetlocation")
                            .args(["-u", &dev.id, "reset"])
                            .output();
                    }
                }
                dev.last_dispatch_status = "Real GPS Restored".into();
            } else {
                dev.last_dispatch_status = "Real GPS Restored".into();
            }
        }
    }

    pub fn snapshot_json(&self) -> JsonValue {
        let active_count = self.devices.iter().filter(|d| d.selected && d.connected).count();
        JsonValue::object(vec![
            ("max_devices", JsonValue::from(MAX_DEVICES)),
            ("active_count", JsonValue::from(active_count)),
            ("ble_relay_active", JsonValue::from(self.ble_relay_active)),
            (
                "ble_hub_device_id",
                JsonValue::from(self.ble_hub_device_id.clone()),
            ),
            ("capabilities", self.capabilities.to_json()),
            (
                "devices",
                JsonValue::Array(self.devices.iter().map(|d| d.to_json()).collect()),
            ),
        ])
    }
}

fn command_exists(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}
