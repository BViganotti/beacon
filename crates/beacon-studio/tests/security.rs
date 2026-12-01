//! Security-header and static-asset boundary checks.

use beacon_sim::builtin_scenario;
use beacon_studio::{start, StudioConfig};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const TOKEN: &str = "security-token";

struct Reply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn request(path: &str, host: &str) -> Reply {
    let scenario = builtin_scenario("line").unwrap();
    let studio = start(
        scenario,
        None,
        StudioConfig {
            port: 0,
            token: Some(TOKEN.to_string()),
            speed_ticks_per_sec: 1,
        },
    )
    .unwrap();
    let mut stream = TcpStream::connect(studio.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let raw = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(raw.as_bytes()).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = std::str::from_utf8(&bytes[..split]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    Reply {
        status,
        headers,
        body: bytes[split + 4..].to_vec(),
    }
}

#[test]
fn index_carries_a_restrictive_security_policy() {
    let reply = request(&format!("/?token={TOKEN}"), "127.0.0.1");
    assert_eq!(reply.status, 200);
    let csp = reply.headers.get("content-security-policy").unwrap();
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("script-src 'self'"));
    assert!(!csp.contains("unsafe-eval"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert_eq!(reply.headers.get("x-frame-options").unwrap(), "DENY");
    assert_eq!(
        reply.headers.get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(reply.headers.get("referrer-policy").unwrap(), "no-referrer");
    assert_eq!(reply.headers.get("cache-control").unwrap(), "no-store");
    assert!(!reply.headers.contains_key("access-control-allow-origin"));
    assert!(String::from_utf8_lossy(&reply.body).contains("Beacon"));
}

#[test]
fn api_has_no_cors_and_requires_token() {
    let reply = request("/api/state", "127.0.0.1");
    assert_eq!(reply.status, 401);
    assert!(!reply.headers.contains_key("access-control-allow-origin"));

    let reply = request(&format!("/api/state?token={TOKEN}"), "127.0.0.1");
    assert_eq!(reply.status, 200);
    assert!(!reply.headers.contains_key("access-control-allow-origin"));
    assert_eq!(
        reply.headers.get("content-type").unwrap(),
        "application/json; charset=utf-8"
    );
}

#[test]
fn assets_and_health_are_public_but_contain_no_state() {
    for path in [
        "/api/health",
        "/assets/app.js",
        "/assets/style.css",
        "/assets/favicon.svg",
    ] {
        let reply = request(path, "127.0.0.1");
        assert_eq!(reply.status, 200, "{path}");
        assert!(!reply.headers.contains_key("access-control-allow-origin"));
        if path == "/api/health" {
            assert!(!String::from_utf8_lossy(&reply.body).contains("tick"));
        }
    }
}

#[test]
fn index_without_token_is_not_served() {
    let reply = request("/", "127.0.0.1");
    assert_eq!(reply.status, 401);
    assert!(!String::from_utf8_lossy(&reply.body).contains("BEACON"));
    let reply = request("/", "evil.example");
    assert_eq!(reply.status, 403);
}

#[test]
fn asset_paths_cannot_escape_the_embedded_set() {
    for path in [
        "/assets/../Cargo.toml",
        "/assets/app.js/../../Cargo.toml",
        "/assets/%2e%2e/Cargo.toml",
        "/assets/",
    ] {
        let reply = request(path, "127.0.0.1");
        assert!(reply.status >= 400, "{path} returned {}", reply.status);
    }
}
