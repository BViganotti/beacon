//! The loopback Studio server: HTTP API, SSE stream and simulation host.

use crate::api;
use crate::assets;
use crate::http::{self, Request, Response};
use beacon_core::limits::{MAX_CONNECTIONS, MAX_SSE_CLIENTS};
use beacon_core::rng::mix64;
use beacon_json::{parse, to_string, Value};
use beacon_radio::Jammer;
use beacon_sim::scenario::BUILTIN_DOCS;
use beacon_sim::{builtin_scenario, Scenario, Sim, SimError};
use std::fs::File;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Studio launch configuration.
#[derive(Clone, Debug)]
pub struct StudioConfig {
    /// Port on `127.0.0.1`; zero chooses an ephemeral port.
    pub port: u16,
    /// Fixed token, or generated when `None` or empty.
    pub token: Option<String>,
    /// Initial simulation speed in ticks per second.
    pub speed_ticks_per_sec: u32,
}

impl Default for StudioConfig {
    fn default() -> Self {
        Self {
            port: 0,
            token: None,
            speed_ticks_per_sec: 50,
        }
    }
}

/// Server start-up failure.
#[derive(Debug)]
pub enum StudioError {
    /// Socket or thread setup failed.
    Io(std::io::Error),
    /// The initial scenario could not be simulated.
    Sim(SimError),
}

impl std::fmt::Display for StudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StudioError::Io(error) => write!(f, "studio io: {error}"),
            StudioError::Sim(error) => write!(f, "studio simulation: {error}"),
        }
    }
}

impl std::error::Error for StudioError {}

impl From<std::io::Error> for StudioError {
    fn from(error: std::io::Error) -> Self {
        StudioError::Io(error)
    }
}

/// A running Studio. Dropping the handle stops the simulation and server.
pub struct StudioHandle {
    addr: SocketAddr,
    token: String,
    shutdown: Arc<AtomicBool>,
    hub: Arc<Hub>,
    server_thread: Option<JoinHandle<()>>,
    sim_thread: Option<JoinHandle<()>>,
}

impl StudioHandle {
    /// Bound loopback address.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Generated or configured auth token.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Tokenized URL to open in a browser.
    pub fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/?token={}",
            self.addr.port(),
            percent_encode(&self.token)
        )
    }

    /// Base URL without a token.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }

    /// Whether the server is still marked alive.
    pub fn is_running(&self) -> bool {
        !self.shutdown.load(Ordering::SeqCst)
    }
}

impl Drop for StudioHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.hub.cv.notify_all();
        if let Some(thread) = self.server_thread.take() {
            let _ = thread.join();
        }
        if let Some(thread) = self.sim_thread.take() {
            let _ = thread.join();
        }
    }
}

/// Start a Studio server and its simulation thread.
pub fn start(
    scenario: Scenario,
    key: Option<String>,
    config: StudioConfig,
) -> Result<StudioHandle, StudioError> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port)))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let token = match config.token {
        Some(token) if !token.is_empty() => token,
        _ => generate_token(),
    };
    let speed = config.speed_ticks_per_sec.clamp(1, 500);
    let builtins = load_builtins();
    let hub = Arc::new(Hub::new(scenario, key, speed, builtins)?);
    let shutdown = Arc::new(AtomicBool::new(false));
    let sim_hub = Arc::clone(&hub);
    let sim_shutdown = Arc::clone(&shutdown);
    let sim_thread = thread::Builder::new()
        .name("beacon-sim".to_string())
        .spawn(move || sim_loop(sim_hub, sim_shutdown))?;
    let server_hub = Arc::clone(&hub);
    let server_shutdown = Arc::clone(&shutdown);
    let server_token = token.clone();
    let server_thread = thread::Builder::new()
        .name("beacon-http".to_string())
        .spawn(move || server_loop(listener, server_hub, server_token, server_shutdown))?;
    Ok(StudioHandle {
        addr,
        token,
        shutdown,
        hub,
        server_thread: Some(server_thread),
        sim_thread: Some(sim_thread),
    })
}

fn load_builtins() -> Vec<(String, Scenario)> {
    let mut list = Vec::new();
    for (key, _) in BUILTIN_DOCS {
        if let Ok(scenario) = builtin_scenario(key) {
            list.push(((*key).to_string(), scenario));
        }
    }
    list
}

/// Generate a 64-hex-character token from `/dev/urandom`, falling back to a
/// mixed time/pid value when that file is unavailable.
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    if let Ok(mut file) = File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            return to_hex(&bytes);
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    let pid = u64::from(std::process::id());
    for (index, chunk) in bytes.chunks_mut(8).enumerate() {
        let value = mix64(now ^ pid.rotate_left((index as u32) % 64) ^ (index as u64));
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    to_hex(&bytes)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push_str(&format!("{byte:02X}"));
        }
    }
    out
}

struct Inner {
    sim: Sim,
    paused: bool,
    speed: u32,
    version: u64,
    cached: String,
    last_publish: Instant,
    scenario_key: Option<String>,
}

struct Hub {
    inner: Mutex<Inner>,
    cv: Condvar,
    builtins: Vec<(String, Scenario)>,
    sse_clients: AtomicUsize,
}

impl Hub {
    fn new(
        scenario: Scenario,
        key: Option<String>,
        speed: u32,
        builtins: Vec<(String, Scenario)>,
    ) -> Result<Self, StudioError> {
        let sim = Sim::new(scenario).map_err(StudioError::Sim)?;
        let mut inner = Inner {
            sim,
            paused: false,
            speed,
            version: 0,
            cached: String::new(),
            last_publish: Instant::now(),
            scenario_key: key,
        };
        inner.refresh();
        Ok(Self {
            inner: Mutex::new(inner),
            cv: Condvar::new(),
            builtins,
            sse_clients: AtomicUsize::new(0),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn state(&self) -> String {
        let mut inner = self.lock();
        if inner.cached.is_empty() {
            inner.refresh();
        }
        inner.cached.clone()
    }

    fn wait_state(&self, last_version: u64) -> Option<(u64, String)> {
        let mut inner = self.lock();
        if inner.version > last_version {
            return Some((inner.version, inner.cached.clone()));
        }
        let result = self.cv.wait_timeout(inner, Duration::from_millis(500));
        inner = match result {
            Ok((guard, _)) => guard,
            Err(poisoned) => poisoned.into_inner().0,
        };
        if inner.version > last_version {
            Some((inner.version, inner.cached.clone()))
        } else {
            None
        }
    }

    fn apply(&self, command: &Value) -> Result<Value, String> {
        let object = command
            .as_object()
            .ok_or_else(|| "command must be a JSON object".to_string())?;
        let cmd = object
            .get("cmd")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing cmd".to_string())?;
        let mut inner = self.lock();
        let mut changed = true;
        match cmd {
            "pause" => inner.paused = true,
            "resume" => inner.paused = false,
            "toggle" => inner.paused = !inner.paused,
            "step" => {
                inner.paused = true;
                if !inner.sim.finished() {
                    inner.sim.step();
                } else {
                    changed = false;
                }
            }
            "speed" => {
                let value = get_u64(object, "value")?;
                if !(1..=500).contains(&value) {
                    return Err("speed must be between 1 and 500 ticks per second".to_string());
                }
                inner.speed = value as u32;
            }
            "reset" => {
                let scenario = inner.sim.scenario().clone();
                inner.sim = Sim::new(scenario).map_err(|error| error.to_string())?;
                inner.paused = false;
            }
            "load_key" => {
                let key = object
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "missing key".to_string())?;
                let scenario = self
                    .builtins
                    .iter()
                    .find(|(candidate, _)| candidate == key)
                    .map(|(_, scenario)| scenario.clone())
                    .ok_or_else(|| "unknown scenario key".to_string())?;
                inner.sim = Sim::new(scenario).map_err(|error| error.to_string())?;
                inner.scenario_key = Some(key.to_string());
                inner.paused = false;
            }
            "load_scenario" => {
                let value = object
                    .get("scenario")
                    .ok_or_else(|| "missing scenario".to_string())?;
                let scenario = Scenario::from_value(value).map_err(|error| error.to_string())?;
                inner.sim = Sim::new(scenario).map_err(|error| error.to_string())?;
                inner.scenario_key = None;
                inner.paused = false;
            }
            "cut" | "restore" => {
                let a = get_u64(object, "a")?;
                let b = get_u64(object, "b")?;
                let (a, b) = (valid_node(a)?, valid_node(b)?);
                if a == b {
                    return Err("link endpoints must differ".to_string());
                }
                let result = if cmd == "cut" {
                    inner.sim.cut_link(a, b)
                } else {
                    inner.sim.restore_link(a, b)
                };
                changed = result;
            }
            "fail" | "restore_node" => {
                let node = valid_node(get_u64(object, "node")?)?;
                let result = if cmd == "fail" {
                    inner.sim.fail_node(node)
                } else {
                    inner.sim.restore_node(node)
                };
                changed = result;
            }
            "move" => {
                let node = valid_node(get_u64(object, "node")?)?;
                let x = get_f64(object, "x")?;
                let y = get_f64(object, "y")?;
                if !(0.0..=inner.sim.scenario().width).contains(&x)
                    || !(0.0..=inner.sim.scenario().height).contains(&y)
                {
                    return Err("move target is outside the map".to_string());
                }
                changed = inner.sim.move_node(node, x, y);
            }
            "add_jammer" => {
                let id = object
                    .get("id")
                    .map(|value| {
                        value
                            .as_u64()
                            .ok_or_else(|| "invalid jammer id".to_string())
                    })
                    .transpose()?
                    .unwrap_or_else(|| {
                        inner
                            .sim
                            .jammers()
                            .iter()
                            .map(|jammer| jammer.id)
                            .max()
                            .unwrap_or(0u32)
                            .saturating_add(1) as u64
                    });
                let x = get_f64(object, "x")?;
                let y = get_f64(object, "y")?;
                let radius = get_f64(object, "radius")?;
                let power = get_f64(object, "power_dbm")?;
                if !(0.0..=inner.sim.scenario().width).contains(&x)
                    || !(0.0..=inner.sim.scenario().height).contains(&y)
                {
                    return Err("jammer centre is outside the map".to_string());
                }
                if radius <= 0.0
                    || radius > inner.sim.scenario().width.max(inner.sim.scenario().height)
                {
                    return Err("jammer radius is out of range".to_string());
                }
                let start = object
                    .get("start")
                    .map(|value| value.as_u64().ok_or_else(|| "invalid start".to_string()))
                    .transpose()?
                    .unwrap_or(inner.sim.tick());
                let end = object
                    .get("end")
                    .map(|value| value.as_u64().ok_or_else(|| "invalid end".to_string()))
                    .transpose()?
                    .unwrap_or(inner.sim.scenario().duration_ticks);
                if start >= end {
                    return Err("jammer window is empty".to_string());
                }
                let jammer = Jammer::new(
                    id.min(u32::MAX as u64) as u32,
                    beacon_radio::Vec2::new(x, y),
                    radius,
                    power,
                )
                .with_window(start, end);
                inner
                    .sim
                    .add_jammer(jammer)
                    .map_err(|error| error.to_string())?;
            }
            "remove_jammer" => {
                let id = get_u64(object, "id")?;
                changed = inner.sim.remove_jammer(id.min(u32::MAX as u64) as u32);
            }
            _ => return Err("unknown command".to_string()),
        }
        let response = api::ok_json(inner.sim.tick(), inner.paused, inner.speed);
        if changed {
            inner.refresh();
            drop(inner);
            self.cv.notify_all();
        }
        let mut response = response;
        response.insert("changed", Value::from(changed));
        Ok(response)
    }

    fn replace_scenario(&self, scenario: Scenario) -> Result<(), String> {
        let mut inner = self.lock();
        inner.sim = Sim::new(scenario).map_err(|error| error.to_string())?;
        inner.scenario_key = None;
        inner.paused = false;
        inner.refresh();
        drop(inner);
        self.cv.notify_all();
        Ok(())
    }

    fn routes(&self, node: u32) -> Option<Value> {
        let inner = self.lock();
        api::routes_json(&inner.sim, node)
    }

    fn trace(&self, limit: usize) -> Value {
        let inner = self.lock();
        api::trace_response(&inner.sim, limit)
    }

    fn scenarios(&self) -> Value {
        api::scenarios_json(&self.builtins)
    }

    fn scenario_json(&self) -> Value {
        self.lock().sim.scenario().to_json()
    }
}

impl Inner {
    fn refresh(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
        let snapshot = self.sim.snapshot();
        let value = api::state_json(
            &snapshot,
            self.paused,
            self.speed,
            self.version,
            self.scenario_key.as_deref(),
        );
        self.cached = to_string(&value);
        self.last_publish = Instant::now();
    }
}

fn valid_node(value: u64) -> Result<u32, String> {
    if value < u64::from(beacon_core::MAX_NODES as u32) {
        Ok(value as u32)
    } else {
        Err("node id is out of range".to_string())
    }
}

fn get_u64(object: &std::collections::BTreeMap<String, Value>, key: &str) -> Result<u64, String> {
    object
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

fn get_f64(object: &std::collections::BTreeMap<String, Value>, key: &str) -> Result<f64, String> {
    object
        .get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing or invalid {key}"))
}

fn sim_loop(hub: Arc<Hub>, shutdown: Arc<AtomicBool>) {
    let mut last = Instant::now();
    let mut accumulator = 0.0f64;
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let (paused, finished, speed) = {
            let inner = hub.lock();
            (inner.paused, inner.sim.finished(), inner.speed)
        };
        if paused || finished {
            let inner = hub.lock();
            let _ = hub.cv.wait_timeout(inner, Duration::from_millis(100));
            last = Instant::now();
            accumulator = 0.0;
            continue;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(last).as_secs_f64();
        last = now;
        accumulator += elapsed * f64::from(speed);
        let ticks = accumulator.floor().min(50.0) as u64;
        accumulator -= ticks as f64;
        if ticks == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let mut inner = hub.lock();
        let mut stepped = false;
        for _ in 0..ticks {
            if inner.sim.finished() {
                break;
            }
            inner.sim.step();
            stepped = true;
        }
        if stepped {
            let finished = inner.sim.finished();
            if finished || inner.last_publish.elapsed() >= Duration::from_millis(100) {
                inner.refresh();
                drop(inner);
                hub.cv.notify_all();
            }
        }
    }
}

fn server_loop(listener: TcpListener, hub: Arc<Hub>, token: String, shutdown: Arc<AtomicBool>) {
    let connections = Arc::new(AtomicUsize::new(0));
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let current = connections.fetch_add(1, Ordering::SeqCst);
                if current >= MAX_CONNECTIONS {
                    connections.fetch_sub(1, Ordering::SeqCst);
                    let mut stream = stream;
                    let _ = http::write_response(
                        &mut stream,
                        &Response::new(
                            503,
                            "text/plain; charset=utf-8",
                            "server busy".as_bytes().to_vec(),
                        ),
                    );
                    continue;
                }
                let hub = Arc::clone(&hub);
                let token = token.clone();
                let shutdown = Arc::clone(&shutdown);
                let connections = Arc::clone(&connections);
                let _ = thread::Builder::new()
                    .name("beacon-http-conn".to_string())
                    .spawn(move || {
                        handle_connection(stream, &hub, &token, &shutdown);
                        connections.fetch_sub(1, Ordering::SeqCst);
                    });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn handle_connection(mut stream: TcpStream, hub: &Hub, token: &str, shutdown: &AtomicBool) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let request = match http::read_request(&mut stream) {
        Ok(request) => request,
        Err(error) => {
            let response = Response::new(
                error.status,
                "text/plain; charset=utf-8",
                error.message.as_bytes().to_vec(),
            );
            let _ = http::write_response(&mut stream, &response);
            return;
        }
    };
    if !is_local_host(&request) {
        send_text(&mut stream, 403, "invalid host");
        return;
    }
    let authorized = is_authorized(&request, token);
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            if !authorized {
                send_text(&mut stream, 401, "open the tokenized URL printed by Beacon");
                return;
            }
            let response = Response::new(200, "text/html; charset=utf-8", assets::INDEX_HTML.as_bytes().to_vec())
                .header(
                    "Content-Security-Policy",
                    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; font-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
                );
            let _ = http::write_response(&mut stream, &response);
        }
        ("GET", path) if path.starts_with("/assets/") => {
            let name = &path["/assets/".len()..];
            match assets::find(name) {
                Some(asset) => {
                    let response = Response::new(200, asset.content_type, asset.body.to_vec());
                    let _ = http::write_response(&mut stream, &response);
                }
                None => send_text(&mut stream, 404, "asset not found"),
            }
        }
        ("GET", "/api/health") => send_json(&mut stream, 200, &api::health_json()),
        ("GET", "/api/state") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            let state = hub.state();
            let _ = http::write_response(
                &mut stream,
                &Response::new(200, "application/json; charset=utf-8", state.into_bytes()),
            );
        }
        ("GET", "/api/scenarios") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            send_json(&mut stream, 200, &hub.scenarios());
        }
        ("GET", "/api/scenario") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            send_json(&mut stream, 200, &hub.scenario_json());
        }
        ("POST", "/api/scenario") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            let value = match parse(&request.body) {
                Ok(value) => value,
                Err(error) => {
                    send_json(&mut stream, 400, &api::error_json(&error.to_string()));
                    return;
                }
            };
            let scenario = match Scenario::from_value(&value) {
                Ok(scenario) => scenario,
                Err(error) => {
                    send_json(&mut stream, 400, &api::error_json(&error.to_string()));
                    return;
                }
            };
            match hub.replace_scenario(scenario) {
                Ok(()) => {
                    let (tick, paused, speed) = {
                        let inner = hub.lock();
                        (inner.sim.tick(), inner.paused, inner.speed)
                    };
                    send_json(&mut stream, 200, &api::ok_json(tick, paused, speed));
                }
                Err(error) => send_json(&mut stream, 400, &api::error_json(&error)),
            }
        }
        ("POST", "/api/command") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            let value = match parse(&request.body) {
                Ok(value) => value,
                Err(error) => {
                    send_json(&mut stream, 400, &api::error_json(&error.to_string()));
                    return;
                }
            };
            match hub.apply(&value) {
                Ok(value) => send_json(&mut stream, 200, &value),
                Err(error) => send_json(&mut stream, 400, &api::error_json(&error)),
            }
        }
        ("GET", "/api/routes") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            let node = request
                .query_get("node")
                .and_then(|value| value.parse::<u32>().ok());
            match node {
                Some(node) => match hub.routes(node) {
                    Some(value) => send_json(&mut stream, 200, &value),
                    None => send_json(&mut stream, 400, &api::error_json("unknown node")),
                },
                None => send_json(&mut stream, 400, &api::error_json("missing node")),
            }
        }
        ("GET", "/api/trace") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            let limit = request
                .query_get("limit")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(200);
            send_json(&mut stream, 200, &hub.trace(limit));
        }
        ("GET", "/api/stream") => {
            if !authorized {
                send_text(&mut stream, 401, "unauthorized");
                return;
            }
            serve_sse(stream, hub, shutdown);
        }
        // Wrong method for a known endpoint is a 405 rather than a 404.
        ("GET", path) if is_post_path(path) => send_text(&mut stream, 405, "method not allowed"),
        ("POST", path) if is_get_path(path) => send_text(&mut stream, 405, "method not allowed"),
        ("GET", _) => send_text(&mut stream, 404, "not found"),
        ("POST", _) => send_text(&mut stream, 404, "not found"),
        _ => send_text(&mut stream, 405, "method not allowed"),
    }
}

fn is_get_path(path: &str) -> bool {
    matches!(
        path,
        "/" | "/index.html"
            | "/api/health"
            | "/api/state"
            | "/api/scenarios"
            | "/api/scenario"
            | "/api/routes"
            | "/api/trace"
            | "/api/stream"
    ) || path.starts_with("/assets/")
}

fn is_post_path(path: &str) -> bool {
    matches!(path, "/api/scenario" | "/api/command")
}

fn is_authorized(request: &Request, token: &str) -> bool {
    if let Some(candidate) = request.query_get("token") {
        if http::constant_time_eq(candidate, token) {
            return true;
        }
    }
    if let Some(candidate) = request.header("x-beacon-token") {
        if http::constant_time_eq(candidate, token) {
            return true;
        }
    }
    false
}

/// Only accept loopback Host values. This blocks DNS-rebinding style requests
/// that reach 127.0.0.1 through an attacker-controlled hostname.
fn is_local_host(request: &Request) -> bool {
    let Some(host) = request.header("host") else {
        return false;
    };
    let host = host.trim();
    let without_port = if host.starts_with('[') {
        match host.split_once(']') {
            Some((address, rest)) if rest.is_empty() || rest.starts_with(':') => {
                format!("{address}]")
            }
            _ => return false,
        }
    } else {
        match host.rsplit_once(':') {
            Some((address, port))
                if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) =>
            {
                address.to_string()
            }
            _ => host.to_string(),
        }
    };
    matches!(
        without_port.to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost" | "[::1]"
    )
}

fn send_text(stream: &mut TcpStream, status: u16, text: &str) {
    let response = Response::new(
        status,
        "text/plain; charset=utf-8",
        text.as_bytes().to_vec(),
    );
    let _ = http::write_response(stream, &response);
}

fn send_json(stream: &mut TcpStream, status: u16, value: &Value) {
    let body = to_string(value);
    let response = Response::new(status, "application/json; charset=utf-8", body.into_bytes());
    let _ = http::write_response(stream, &response);
}

struct SseGuard<'a> {
    counter: &'a AtomicUsize,
}

impl Drop for SseGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

fn serve_sse(mut stream: TcpStream, hub: &Hub, shutdown: &AtomicBool) {
    let current = hub.sse_clients.fetch_add(1, Ordering::SeqCst);
    if current >= MAX_SSE_CLIENTS {
        hub.sse_clients.fetch_sub(1, Ordering::SeqCst);
        send_text(&mut stream, 503, "too many event streams");
        return;
    }
    let _guard = SseGuard {
        counter: &hub.sse_clients,
    };
    let head = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream; charset=utf-8\r\n",
        "Cache-Control: no-store\r\n",
        "Connection: keep-alive\r\n",
        "Server: beacon\r\n",
        "X-Content-Type-Options: nosniff\r\n",
        "Referrer-Policy: no-referrer\r\n",
        "X-Accel-Buffering: no\r\n",
        "\r\n",
        "retry: 1000\n\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let _ = stream.flush();
    let mut last_version = 0u64;
    let mut last_ping = Instant::now();
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        match hub.wait_state(last_version) {
            Some((version, state)) => {
                let frame = format!("id: {version}\ndata: {state}\n\n");
                if stream.write_all(frame.as_bytes()).is_err() {
                    break;
                }
                if stream.flush().is_err() {
                    break;
                }
                last_version = version;
                last_ping = Instant::now();
            }
            None => {
                if last_ping.elapsed() >= Duration::from_secs(10) {
                    if stream.write_all(b": ping\n\n").is_err() {
                        break;
                    }
                    let _ = stream.flush();
                    last_ping = Instant::now();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_generation_is_hex_and_unique() {
        let a = generate_token();
        let b = generate_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn percent_encode_roundtrips() {
        assert_eq!(percent_encode("abc"), "abc");
        assert_eq!(percent_encode("a b&c"), "a%20b%26c");
    }

    #[test]
    fn node_validation_bounds() {
        assert_eq!(valid_node(0).unwrap(), 0);
        assert!(valid_node(99).is_err());
    }
}
