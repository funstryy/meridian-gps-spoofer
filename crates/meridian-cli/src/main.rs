use meridian_core::{export_gpx, parse_gpx, recommended_cooldown_seconds, Coordinate};
use meridian_device::DeviceManager;
use meridian_server::{run_server, ServerConfig};
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("serve");

    match cmd {
        "serve" | "--port" => {
            let mut port: u16 = 7878;
            let mut host = "0.0.0.0".to_string();
            let mut web_dir = default_web_dir();
            let mut data_path = default_data_path();

            let mut i = if cmd == "serve" { 1 } else { 0 };
            while i < args.len() {
                match args[i].as_str() {
                    "--port" | "-p" => {
                        if let Some(v) = args.get(i + 1).and_then(|s| s.parse().ok()) {
                            port = v;
                            i += 1;
                        }
                    }
                    "--host" => {
                        if let Some(v) = args.get(i + 1) {
                            host = v.clone();
                            i += 1;
                        }
                    }
                    "--web-dir" => {
                        if let Some(v) = args.get(i + 1) {
                            web_dir = PathBuf::from(v);
                            i += 1;
                        }
                    }
                    "--data" => {
                        if let Some(v) = args.get(i + 1) {
                            data_path = PathBuf::from(v);
                            i += 1;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }

            if let Err(e) = run_server(ServerConfig {
                host,
                port,
                web_dir,
                data_path,
            }) {
                eprintln!("Server error: {e}");
                std::process::exit(1);
            }
        }

        "devices" => {
            let mgr = DeviceManager::new(Coordinate::new(37.8087, -122.4098));
            println!("{}", mgr.snapshot_json().to_json_string());
        }

        "cooldown" => {
            let km: f64 = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| {
                    eprintln!("Usage: meridian cooldown <distance_km>");
                    std::process::exit(1);
                });
            let secs = recommended_cooldown_seconds(km);
            println!(
                "Distance: {:.2} km -> Recommended cooldown: {}m {:02}s ({}s)",
                km,
                secs / 60,
                secs % 60,
                secs
            );
        }

        "gpx-inspect" => {
            let Some(path) = args.get(1) else {
                eprintln!("Usage: meridian gpx-inspect <file.gpx>");
                std::process::exit(1);
            };
            let xml = fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("Failed to read {path}: {e}");
                std::process::exit(1);
            });
            match parse_gpx(&xml) {
                Ok((name, pts)) => {
                    println!("GPX Route: {name} ({} points)", pts.len());
                    if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
                        println!("  Start: {:.6}, {:.6}", first.lat, first.lng);
                        println!("  End:   {:.6}, {:.6}", last.lat, last.lng);
                    }
                }
                Err(e) => {
                    eprintln!("Invalid GPX: {e}");
                    std::process::exit(1);
                }
            }
        }

        "gpx-sample" => {
            let xml = export_gpx(
                "Pier 39 Sample Loop",
                &[
                    Coordinate::new(37.8087, -122.4098),
                    Coordinate::new(37.8044, -122.4018),
                    Coordinate::new(37.7955, -122.3937),
                ],
            );
            print!("{xml}");
        }

        "-h" | "--help" | "help" => {
            println!("Meridian — High-Precision Rust GPS Location Simulator & Multi-Device Controller");
            println!();
            println!("Usage:");
            println!("  meridian serve [--port 7878] [--host 0.0.0.0] [--web-dir ./web]");
            println!("  meridian devices                   List connected & managed devices");
            println!("  meridian cooldown <distance_km>    Calculate soft-ban cooldown timer");
            println!("  meridian gpx-inspect <file.gpx>    Inspect a GPX route file");
            println!("  meridian gpx-sample                Print a sample GPX 1.1 document");
        }

        other => {
            eprintln!("Unknown command '{other}'. Run `meridian --help`.");
            std::process::exit(1);
        }
    }
}

fn default_web_dir() -> PathBuf {
    let cwd_web = PathBuf::from("web");
    if cwd_web.exists() {
        return cwd_web;
    }
    PathBuf::from("/home/antigravity/meridian/web")
}

fn default_data_path() -> PathBuf {
    PathBuf::from("/home/antigravity/meridian/.meridian/store.json")
}
