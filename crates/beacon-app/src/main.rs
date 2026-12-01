//! Beacon launcher: starts the local Studio and opens a browser.
//!
//! The product surface is the browser application. Command-line flags exist
//! only so tests and batch launchers can choose a port or suppress the browser.

use beacon_sim::{builtin_scenario, demo_scenario, Scenario};
use beacon_studio::{start, StudioConfig};
use std::process::Command;
use std::thread;
use std::time::Duration;

struct Options {
    port: u16,
    open_browser: bool,
    scenario: Option<String>,
    speed: u32,
}

fn main() {
    match run() {
        Ok(()) => {}
        Err(message) => {
            eprintln!("beacon: {message}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<(), String> {
    let options = parse_args()?;
    let (scenario, key) = match &options.scenario {
        Some(key) => (
            builtin_scenario(key).map_err(|error| format!("scenario {key}: {error}"))?,
            Some(key.clone()),
        ),
        None => match demo_scenario() {
            Ok(scenario) => (scenario, Some("crossroads".to_string())),
            Err(_) => (Scenario::minimal(), None),
        },
    };
    let config = StudioConfig {
        port: options.port,
        token: None,
        speed_ticks_per_sec: options.speed,
    };
    let studio = start(scenario, key, config).map_err(|error| error.to_string())?;
    let url = studio.url();
    println!("BEACON_URL={url}");
    println!("Beacon Studio is running on {}", studio.base_url());
    println!("Press Ctrl-C to stop the local server.");
    if options.open_browser {
        open_browser(&url);
    }
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        port: 0,
        open_browser: std::env::var_os("BEACON_NO_OPEN").is_none(),
        scenario: None,
        speed: 50,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--no-open" => options.open_browser = false,
            "--open" => options.open_browser = true,
            "--port" => {
                let value = args.next().ok_or("--port needs a value")?;
                options.port = value.parse().map_err(|_| "invalid port")?;
            }
            "--scenario" => {
                options.scenario = Some(args.next().ok_or("--scenario needs a key")?);
            }
            "--speed" => {
                let value = args.next().ok_or("--speed needs a value")?;
                let speed: u32 = value.parse().map_err(|_| "invalid speed")?;
                options.speed = speed.clamp(1, 500);
            }
            "--help" | "-h" => {
                println!("Beacon: cargo run --release -p beacon-app -- [--port N] [--no-open] [--scenario KEY] [--speed N]");
                std::process::exit(0);
            }
            other if other.starts_with("--port=") => {
                options.port = other[7..].parse().map_err(|_| "invalid port")?;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(options)
}

fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    };
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    let _ = command.spawn();
}
