//! Loopback HTTP/SSE integration tests for the Studio server.

use beacon_json::{parse_str, to_string, Value};
use beacon_sim::{builtin_scenario, Scenario, Sim};
use beacon_studio::{start, StudioConfig, StudioHandle};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

const TOKEN: &str = "test-token-0123456789";

fn launch(seed: Option<u64>, speed: u32) -> StudioHandle {
    let mut scenario = builtin_scenario("crossroads").unwrap();
    if let Some(seed) = seed {
        scenario.seed = seed;
    }
    let config = StudioConfig {
        port: 0,
        token: Some(TOKEN.to_string()),
        speed_ticks_per_sec: speed,
    };
    start(scenario, Some("crossroads".to_string()), config).expect("studio starts")
}

struct HttpResponse {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn raw_request(handle: &StudioHandle, raw: &[u8]) -> HttpResponse {
    let mut stream = TcpStream::connect(handle.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(raw).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    parse_response(&bytes)
}

fn request(
    handle: &StudioHandle,
    method: &str,
    path_with_query: &str,
    body: Option<&str>,
    header_token: Option<&str>,
) -> HttpResponse {
    let body = body.unwrap_or("");
    let path = if path_with_query.contains("token=") || header_token.is_some() {
        path_with_query.to_string()
    } else {
        let separator = if path_with_query.contains('?') {
            '&'
        } else {
            '?'
        };
        format!("{path_with_query}{separator}token={TOKEN}")
    };
    let mut raw = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(token) = header_token {
        raw.push_str(&format!("X-Beacon-Token: {token}\r\n"));
    }
    if !body.is_empty() || method == "POST" {
        raw.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    raw.push_str("\r\n");
    raw.push_str(body);
    raw_request(handle, raw.as_bytes())
}

fn parse_response(bytes: &[u8]) -> HttpResponse {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response has headers");
    let head = std::str::from_utf8(&bytes[..split]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    HttpResponse {
        status,
        headers,
        body: bytes[split + 4..].to_vec(),
    }
}

fn json_body(response: &HttpResponse) -> Value {
    parse_str(std::str::from_utf8(&response.body).unwrap()).expect("json body")
}

fn command(handle: &StudioHandle, command: &str) -> HttpResponse {
    request(handle, "POST", "/api/command", Some(command), None)
}

fn pause(handle: &StudioHandle) {
    let response = command(handle, r#"{"cmd":"pause"}"#);
    assert_eq!(response.status, 200);
}

#[test]
fn health_requires_no_token_and_state_requires_auth() {
    let studio = launch(Some(1), 100);
    let health = request(&studio, "GET", "/api/health", None, None);
    assert_eq!(health.status, 200);
    assert_eq!(
        json_body(&health).get("app").and_then(Value::as_str),
        Some("beacon")
    );

    let unauthorized = raw_request(
        &studio,
        b"GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(unauthorized.status, 401);

    let state = request(&studio, "GET", "/api/state", None, Some(TOKEN));
    assert_eq!(state.status, 200);
    let value = json_body(&state);
    assert_eq!(value.get("app").and_then(Value::as_str), Some("beacon"));
    assert!(value.get("nodes").unwrap().as_array().unwrap().len() >= 2);
}

#[test]
fn index_and_assets_are_embedded() {
    let studio = launch(None, 10);
    let index = request(&studio, "GET", "/", None, None);
    assert_eq!(index.status, 200);
    assert!(std::str::from_utf8(&index.body).unwrap().contains("Beacon"));
    assert!(index
        .headers
        .get("content-security-policy")
        .unwrap()
        .contains("default-src 'self'"));

    for (path, content) in [
        ("/assets/app.js", "text/javascript"),
        ("/assets/style.css", "text/css"),
        ("/assets/favicon.svg", "image/svg+xml"),
    ] {
        let response = request(&studio, "GET", path, None, None);
        assert_eq!(response.status, 200, "{path}");
        assert!(response
            .headers
            .get("content-type")
            .unwrap()
            .contains(content));
        assert!(!response.body.is_empty());
    }
    assert_eq!(
        request(&studio, "GET", "/assets/none.js", None, None).status,
        404
    );
}

#[test]
fn state_transport_and_controls_work() {
    let studio = launch(Some(2), 100);
    thread::sleep(Duration::from_millis(150));
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    let tick = state.get("tick").and_then(Value::as_u64).unwrap();
    assert!(tick > 0);

    pause(&studio);
    let paused = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(paused.get("paused").and_then(Value::as_bool), Some(true));
    let paused_tick = paused.get("tick").and_then(Value::as_u64).unwrap();
    thread::sleep(Duration::from_millis(100));
    let still = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(still.get("tick").and_then(Value::as_u64), Some(paused_tick));

    let step = command(&studio, r#"{"cmd":"step"}"#);
    assert_eq!(step.status, 200);
    let stepped = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert!(stepped.get("tick").and_then(Value::as_u64).unwrap() > paused_tick);

    let speed = command(&studio, r#"{"cmd":"speed","value":25}"#);
    assert_eq!(speed.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(state.get("speed").and_then(Value::as_u64), Some(25));

    let resume = command(&studio, r#"{"cmd":"resume"}"#);
    assert_eq!(resume.status, 200);
}

#[test]
fn topology_commands_mutate_state() {
    let studio = launch(Some(3), 5);
    pause(&studio);
    let cut = command(&studio, r#"{"cmd":"cut","a":0,"b":1}"#);
    assert_eq!(cut.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert!(state
        .get("links")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|link| link.get("a").and_then(Value::as_u64) == Some(0)
            && link.get("b").and_then(Value::as_u64) == Some(1)
            && link.get("cut").and_then(Value::as_bool) == Some(true)));
    assert_eq!(
        command(&studio, r#"{"cmd":"restore","a":0,"b":1}"#).status,
        200
    );

    let fail = command(&studio, r#"{"cmd":"fail","node":3}"#);
    assert_eq!(fail.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    let node = state
        .get("nodes")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node.get("id").and_then(Value::as_u64) == Some(3))
        .unwrap();
    assert_eq!(node.get("alive").and_then(Value::as_bool), Some(false));
    assert_eq!(
        command(&studio, r#"{"cmd":"restore_node","node":3}"#).status,
        200
    );

    let add = command(
        &studio,
        r#"{"cmd":"add_jammer","id":9,"x":500,"y":350,"radius":80,"power_dbm":-70}"#,
    );
    assert_eq!(add.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(state.get("jammers").map(Value::len), Some(1));
    assert_eq!(
        command(&studio, r#"{"cmd":"remove_jammer","id":9}"#).status,
        200
    );
    assert_eq!(
        json_body(&request(&studio, "GET", "/api/state", None, None))
            .get("jammers")
            .map(Value::len),
        Some(0)
    );

    assert_eq!(
        command(&studio, r#"{"cmd":"move","node":0,"x":220,"y":220}"#).status,
        200
    );
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    let moved = state
        .get("nodes")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node.get("id").and_then(Value::as_u64) == Some(0))
        .unwrap();
    assert_eq!(moved.get("x").and_then(Value::as_f64), Some(220.0));
    assert_eq!(moved.get("y").and_then(Value::as_f64), Some(220.0));
    assert_eq!(command(&studio, r#"{"cmd":"nonesuch"}"#).status, 400);
    assert_eq!(command(&studio, r#"{"cmd":"speed","value":0}"#).status, 400);
    assert_eq!(command(&studio, r#"{"cmd":"step"}"#).status, 200);
}

#[test]
fn scenarios_load_and_export() {
    let studio = launch(Some(4), 5);
    pause(&studio);
    let list = json_body(&request(&studio, "GET", "/api/scenarios", None, None));
    let names: Vec<&str> = list
        .get("scenarios")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry.get("key").and_then(Value::as_str))
        .collect();
    assert!(names.contains(&"crossroads"));
    assert!(names.contains(&"partition-repair"));

    assert_eq!(
        command(&studio, r#"{"cmd":"load_key","key":"partition-repair"}"#).status,
        200
    );
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(
        state
            .get("scenario")
            .and_then(|scenario| scenario.get("name"))
            .and_then(Value::as_str),
        Some("Partition repair")
    );
    assert_eq!(
        state.get("scenario_key").and_then(Value::as_str),
        Some("partition-repair")
    );

    let exported = json_body(&request(&studio, "GET", "/api/scenario", None, None));
    assert_eq!(
        exported.get("name").and_then(Value::as_str),
        Some("Partition repair")
    );

    let mut scenario = builtin_scenario("line").unwrap();
    scenario.name = "Uploaded".into();
    let body = to_string(&scenario.to_json());
    let upload = request(&studio, "POST", "/api/scenario", Some(&body), None);
    assert_eq!(upload.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(
        state
            .get("scenario")
            .and_then(|scenario| scenario.get("name"))
            .and_then(Value::as_str),
        Some("Uploaded")
    );

    let bad = request(
        &studio,
        "POST",
        "/api/scenario",
        Some(r#"{"nodes":[]}"#),
        None,
    );
    assert_eq!(bad.status, 400);
    assert_eq!(
        command(&studio, r#"{"cmd":"load_key","key":"missing"}"#).status,
        400
    );
}

#[test]
fn routes_api_exposes_tables() {
    let studio = launch(Some(5), 150);
    thread::sleep(Duration::from_millis(250));
    pause(&studio);
    let response = request(&studio, "GET", "/api/routes?node=0", None, None);
    assert_eq!(response.status, 200);
    let value = json_body(&response);
    assert_eq!(value.get("node").and_then(Value::as_u64), Some(0));
    assert!(value.get("routes").unwrap().as_array().is_some());
    assert!(value.get("neighbors").unwrap().as_array().is_some());
    assert_eq!(
        request(&studio, "GET", "/api/routes?node=99", None, None).status,
        400
    );
    assert_eq!(
        request(&studio, "GET", "/api/routes", None, None).status,
        400
    );

    let trace = request(&studio, "GET", "/api/trace?limit=20", None, None);
    assert_eq!(trace.status, 200);
    let trace = json_body(&trace);
    assert!(trace.get("entries").map(Value::len).unwrap_or(0) <= 20);
    assert!(trace.get("trace_hash").and_then(Value::as_u64).is_some());
    assert!(trace.get("total").and_then(Value::as_u64).unwrap() > 0);
}

#[test]
fn sse_delivers_initial_state_and_updates() {
    let studio = launch(Some(6), 50);
    let mut stream = TcpStream::connect(studio.addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let request = format!(
        "GET /api/stream?token={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        TOKEN
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                buffer.extend_from_slice(&chunk[..count]);
                let text = String::from_utf8_lossy(&buffer);
                if let Some(start) = text.find("data: ") {
                    if text[start..].contains("\n\n") {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    assert!(text.contains("HTTP/1.1 200 OK"), "{text}");
    assert!(text.contains("Content-Type: text/event-stream"));
    assert!(text.contains("data: {"));
    let data_start = text.find("data: ").unwrap() + 6;
    let data_end = text[data_start..]
        .find('\n')
        .map(|offset| data_start + offset)
        .unwrap_or(text.len());
    let value = parse_str(&text[data_start..data_end]).expect("SSE data is JSON");
    assert_eq!(value.get("app").and_then(Value::as_str), Some("beacon"));
}

#[test]
fn two_sse_clients_receive_the_same_update() {
    let studio = launch(Some(13), 5);
    pause(&studio);
    let read_event = |stream: &mut TcpStream| -> Option<Value> {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 2048];
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            let count = stream.read(&mut chunk).ok()?;
            if count == 0 {
                return None;
            }
            buffer.extend_from_slice(&chunk[..count]);
            let text = String::from_utf8_lossy(&buffer);
            if let Some(start) = text.find("data: ") {
                if let Some(offset) = text[start..].find('\n') {
                    let end = start + offset;
                    return parse_str(&text[start + 6..end]).ok();
                }
            }
        }
        None
    };
    let mut first = TcpStream::connect(studio.addr()).unwrap();
    let mut second = TcpStream::connect(studio.addr()).unwrap();
    for stream in [&mut first, &mut second] {
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let request = format!("GET /api/stream?token={TOKEN} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
    }
    let first_initial = read_event(&mut first).expect("first initial event");
    let second_initial = read_event(&mut second).expect("second initial event");
    assert_eq!(
        first_initial.get("app").and_then(Value::as_str),
        Some("beacon")
    );
    assert_eq!(
        second_initial.get("app").and_then(Value::as_str),
        Some("beacon")
    );
    let before = first_initial
        .get("tick")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    assert_eq!(command(&studio, r#"{"cmd":"step"}"#).status, 200);
    let first_update = read_event(&mut first).expect("first updated event");
    let second_update = read_event(&mut second).expect("second updated event");
    let first_tick = first_update
        .get("tick")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let second_tick = second_update
        .get("tick")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    assert!(first_tick > before);
    assert_eq!(first_tick, second_tick);
}

#[test]
fn malformed_requests_fail_cleanly() {
    let studio = launch(Some(7), 5);
    assert_eq!(raw_request(&studio, b"NOT HTTP\r\n\r\n").status, 400);
    assert_eq!(raw_request(&studio, b"PUT / HTTP/1.1\r\n\r\n").status, 405);
    assert_eq!(
        raw_request(&studio, b"GET /missing HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").status,
        404
    );
    let huge = format!(
        "POST /api/command HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        2_000_000
    );
    assert_eq!(raw_request(&studio, huge.as_bytes()).status, 413);
    let bad_json = request(&studio, "POST", "/api/command", Some("{"), None);
    assert_eq!(bad_json.status, 400);
    let wrong_method = request(&studio, "POST", "/api/state", Some("{}"), None);
    assert_eq!(wrong_method.status, 405);
    let wrong_method = request(&studio, "GET", "/api/command", None, None);
    assert_eq!(wrong_method.status, 405);
}

#[test]
fn random_http_fragments_never_break_the_server() {
    let studio = launch(Some(8), 5);
    let mut seed = 0x1234_5678u64;
    for _ in 0..100 {
        let length = (seed % 60) as usize + 1;
        let mut path = String::new();
        for _ in 0..length {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let byte = (seed >> 33) as u8;
            let ch = char::from(byte);
            if ch.is_ascii_graphic() && ch != '?' {
                path.push(ch);
            } else {
                path.push('x');
            }
        }
        let raw = format!(
            "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let response = raw_request(&studio, raw.as_bytes());
        assert!(
            matches!(
                response.status,
                200 | 400 | 404 | 405 | 411 | 413 | 414 | 431 | 505
            ),
            "unexpected status {}",
            response.status
        );
    }
    let still = request(&studio, "GET", "/api/health", None, None);
    assert_eq!(still.status, 200);
}

#[test]
fn token_header_is_accepted_and_wrong_tokens_rejected() {
    let studio = launch(Some(9), 5);
    let response = request(&studio, "GET", "/api/state", None, Some(TOKEN));
    assert_eq!(response.status, 200);
    let wrong = request(&studio, "GET", "/api/state", None, Some("wrong"));
    assert_eq!(wrong.status, 401);
    let wrong_query = request(&studio, "GET", "/api/state?token=wrong", None, None);
    assert_eq!(wrong_query.status, 401);
}

#[test]
fn non_loopback_hosts_are_rejected() {
    let studio = launch(Some(12), 5);
    let tokenized =
        format!("GET /api/state?token={TOKEN} HTTP/1.1\r\nHost: attacker.example\r\n\r\n");
    assert_eq!(raw_request(&studio, tokenized.as_bytes()).status, 403);
    let missing = format!("GET /api/state?token={TOKEN} HTTP/1.1\r\n\r\n");
    assert_eq!(raw_request(&studio, missing.as_bytes()).status, 403);
    let localhost = format!("GET /api/state?token={TOKEN} HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert_eq!(raw_request(&studio, localhost.as_bytes()).status, 200);
    let ipv6 = format!("GET /api/state?token={TOKEN} HTTP/1.1\r\nHost: [::1]:1234\r\n\r\n");
    assert_eq!(raw_request(&studio, ipv6.as_bytes()).status, 200);
}

#[test]
fn simulation_can_be_reset_to_tick_zero() {
    let studio = launch(Some(10), 100);
    thread::sleep(Duration::from_millis(100));
    pause(&studio);
    assert!(
        json_body(&request(&studio, "GET", "/api/state", None, None))
            .get("tick")
            .and_then(Value::as_u64)
            .unwrap()
            > 0
    );
    assert_eq!(command(&studio, r#"{"cmd":"reset"}"#).status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(state.get("tick").and_then(Value::as_u64), Some(0));
    assert_eq!(state.get("paused").and_then(Value::as_bool), Some(false));
}

#[test]
fn uploaded_scenario_runs_independently_of_original() {
    let studio = launch(Some(11), 5);
    pause(&studio);
    let mut scenario = Scenario::minimal();
    scenario.name = "Tiny upload".into();
    let mut sim = Sim::new(scenario.clone()).unwrap();
    sim.run_to_end();
    assert!(sim.summary().offered > 0);
    let response = request(
        &studio,
        "POST",
        "/api/scenario",
        Some(&to_string(&scenario.to_json())),
        None,
    );
    assert_eq!(response.status, 200);
    let state = json_body(&request(&studio, "GET", "/api/state", None, None));
    assert_eq!(state.get("nodes").map(Value::len), Some(2));
}
