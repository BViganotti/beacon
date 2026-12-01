//! Studio command validation over the real loopback API.

use beacon_json::{parse_str, Value};
use beacon_sim::builtin_scenario;
use beacon_studio::{start, StudioConfig, StudioHandle};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const TOKEN: &str = "command-token-0123456789";

fn launch() -> StudioHandle {
    let scenario = builtin_scenario("crossroads").unwrap();
    start(
        scenario,
        Some("crossroads".to_string()),
        StudioConfig {
            port: 0,
            token: Some(TOKEN.to_string()),
            speed_ticks_per_sec: 5,
        },
    )
    .unwrap()
}

fn call(studio: &StudioHandle, method: &str, path: &str, body: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(studio.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let separator = if path.contains('?') { '&' } else { '?' };
    let request = format!(
        "{method} {path}{separator}token={TOKEN} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = std::str::from_utf8(&bytes[..split]).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse::<u16>().unwrap();
    let body = std::str::from_utf8(&bytes[split + 4..]).unwrap();
    let value = parse_str(body).unwrap_or(Value::Null);
    (status, value)
}

fn command(studio: &StudioHandle, body: &str) -> (u16, Value) {
    call(studio, "POST", "/api/command", body)
}

#[test]
fn invalid_commands_return_400() {
    let studio = launch();
    let cases = [
        "",
        "null",
        "[]",
        "{}",
        r#"{"cmd":1}"#,
        r#"{"cmd":"unknown"}"#,
        r#"{"cmd":"speed"}"#,
        r#"{"cmd":"speed","value":0}"#,
        r#"{"cmd":"speed","value":501}"#,
        r#"{"cmd":"cut","a":0}"#,
        r#"{"cmd":"cut","a":99,"b":1}"#,
        r#"{"cmd":"cut","a":0,"b":0}"#,
        r#"{"cmd":"fail","node":99}"#,
        r#"{"cmd":"move","node":0,"x":-1,"y":0}"#,
        r#"{"cmd":"move","node":0,"x":1,"y":99999}"#,
        r#"{"cmd":"add_jammer","x":-5,"y":0,"radius":10,"power_dbm":-60}"#,
        r#"{"cmd":"add_jammer","x":100,"y":100,"radius":0,"power_dbm":-60}"#,
        r#"{"cmd":"add_jammer","x":100,"y":100,"radius":50000,"power_dbm":-60}"#,
        r#"{"cmd":"add_jammer","x":100,"y":100,"radius":10,"power_dbm":-600}"#,
        r#"{"cmd":"add_jammer","x":100,"y":100,"radius":10,"power_dbm":-60,"start":10,"end":10}"#,
        r#"{"cmd":"load_key","key":"nope"}"#,
    ];
    for body in cases {
        let (status, value) = command(&studio, body);
        assert_eq!(status, 400, "accepted invalid command {body}: {value:?}");
        assert_eq!(value.get("ok").and_then(Value::as_bool), Some(false));
        assert!(value.get("error").and_then(Value::as_str).is_some());
    }
}

#[test]
fn changed_flag_reports_noop_operations() {
    let studio = launch();
    let (status, value) = command(&studio, r#"{"cmd":"restore","a":0,"b":1}"#);
    assert_eq!(status, 200);
    assert_eq!(value.get("changed").and_then(Value::as_bool), Some(false));
    let (status, value) = command(&studio, r#"{"cmd":"cut","a":0,"b":1}"#);
    assert_eq!(status, 200);
    assert_eq!(value.get("changed").and_then(Value::as_bool), Some(true));
    let (_, value) = command(&studio, r#"{"cmd":"cut","a":0,"b":1}"#);
    assert_eq!(value.get("changed").and_then(Value::as_bool), Some(false));
    let (_, value) = command(&studio, r#"{"cmd":"restore","a":0,"b":1}"#);
    assert_eq!(value.get("changed").and_then(Value::as_bool), Some(true));
}

#[test]
fn valid_runtime_jammer_is_bounded_and_removable() {
    let studio = launch();
    let (status, value) = command(
        &studio,
        r#"{"cmd":"add_jammer","id":4,"x":500,"y":350,"radius":120,"power_dbm":-70,"start":10,"end":100}"#,
    );
    assert_eq!(status, 200, "{value:?}");
    let (status, value) = call(&studio, "GET", "/api/state", "");
    assert_eq!(status, 200);
    let jammers = value.get("jammers").unwrap().as_array().unwrap();
    assert_eq!(jammers.len(), 1);
    assert_eq!(jammers[0].get("id").and_then(Value::as_u64), Some(4));
    let (status, value) = command(&studio, r#"{"cmd":"remove_jammer","id":4}"#);
    assert_eq!(status, 200);
    assert_eq!(value.get("changed").and_then(Value::as_bool), Some(true));
    let (_, value) = call(&studio, "GET", "/api/state", "");
    assert!(value.get("jammers").unwrap().as_array().unwrap().is_empty());
}

#[test]
fn unknown_command_fields_do_not_bypass_validation() {
    let studio = launch();
    let (status, _) = command(
        &studio,
        r#"{"cmd":"speed","value":25,"extra":"ignored","nested":{"x":1}}"#,
    );
    assert_eq!(status, 200);
    let (_, state) = call(&studio, "GET", "/api/state", "");
    assert_eq!(state.get("speed").and_then(Value::as_u64), Some(25));

    // A non-object nested value is still rejected by the scenario parser.
    let (status, _) = command(
        &studio,
        r#"{"cmd":"load_scenario","scenario":{"nodes":"nope"}}"#,
    );
    assert_eq!(status, 400);
}

#[test]
fn trace_endpoint_clamps_limit_and_returns_digest() {
    let studio = launch();
    for (query, expected) in [
        ("", 200u64),
        ("?limit=0", 1),
        ("?limit=1", 1),
        ("?limit=999999", 2000),
    ] {
        let (status, value) = call(&studio, "GET", &format!("/api/trace{query}"), "");
        assert_eq!(status, 200);
        assert!(value.get("trace_hash").and_then(Value::as_u64).is_some());
        assert_eq!(value.get("limit").and_then(Value::as_u64), Some(expected));
    }
}

#[test]
fn commands_survive_a_burst_without_corrupting_state() {
    let studio = launch();
    let mut statuses = Vec::new();
    for index in 0..40 {
        let body = if index % 2 == 0 {
            r#"{"cmd":"cut","a":0,"b":1}"#.to_string()
        } else {
            r#"{"cmd":"restore","a":0,"b":1}"#.to_string()
        };
        statuses.push(command(&studio, &body).0);
    }
    assert!(statuses.iter().all(|status| *status == 200));
    let (status, value) = call(&studio, "GET", "/api/state", "");
    assert_eq!(status, 200);
    assert!(value.get("links").unwrap().as_array().unwrap().len() > 0);
}
