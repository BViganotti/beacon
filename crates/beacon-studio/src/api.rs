//! JSON projections of simulation snapshots for the Studio API.

use beacon_json::Value;
use beacon_route::{NeighborInfo, RouteEntry};
use beacon_sim::{
    DropCause, LinkSnapshot, MetricSample, MetricsSnapshot, RecentPacket, Scenario, Sim, Snapshot,
    TraceEntry, TransmissionSnapshot,
};
use std::collections::BTreeMap;

/// Build the complete Studio state document.
pub fn state_json(
    snapshot: &Snapshot,
    paused: bool,
    speed: u32,
    version: u64,
    scenario_key: Option<&str>,
) -> Value {
    let mut root = Value::object();
    root.insert("app", Value::from("beacon"));
    root.insert("api", Value::from(1u32));
    root.insert("tick", Value::from(snapshot.tick));
    root.insert("finished", Value::from(snapshot.finished));
    root.insert("paused", Value::from(paused));
    root.insert("speed", Value::from(speed));
    root.insert("state_version", Value::from(version));
    root.insert(
        "scenario_key",
        scenario_key.map_or(Value::Null, Value::from),
    );
    root.insert("scenario", scenario_info_json(snapshot));
    root.insert(
        "nodes",
        Value::Array(snapshot.nodes.iter().map(node_json).collect()),
    );
    root.insert(
        "links",
        Value::Array(snapshot.links.iter().map(link_json).collect()),
    );
    root.insert(
        "obstacles",
        Value::Array(snapshot.obstacles.iter().map(obstacle_json).collect()),
    );
    root.insert(
        "jammers",
        Value::Array(snapshot.jammers.iter().map(jammer_json).collect()),
    );
    root.insert(
        "flows",
        Value::Array(snapshot.flows.iter().map(flow_json).collect()),
    );
    root.insert("metrics", metrics_json(&snapshot.metrics));
    root.insert(
        "history",
        Value::Array(snapshot.history.iter().map(sample_json).collect()),
    );
    root.insert(
        "tx",
        Value::Array(
            snapshot
                .transmissions
                .iter()
                .map(transmission_json)
                .collect(),
        ),
    );
    root.insert(
        "recent",
        Value::Array(snapshot.recent.iter().map(recent_json).collect()),
    );
    root.insert(
        "trace",
        Value::Array(snapshot.trace.iter().map(trace_json).collect()),
    );
    root.insert("trace_hash", Value::from(snapshot.trace_hash));
    root.insert("trace_total", Value::from(snapshot.trace_total));
    root
}

fn scenario_info_json(snapshot: &Snapshot) -> Value {
    let info = &snapshot.scenario;
    let mut value = Value::object();
    value.insert("name", Value::from(info.name.clone()));
    value.insert("description", Value::from(info.description.clone()));
    value.insert("seed", Value::from(info.seed));
    value.insert("width", Value::from(info.width));
    value.insert("height", Value::from(info.height));
    value.insert("duration_ticks", Value::from(info.duration_ticks));
    value.insert("sample_interval", Value::from(info.sample_interval));
    value
}

fn node_json(node: &beacon_sim::NodeSnapshot) -> Value {
    let mut value = Value::object();
    value.insert("id", Value::from(node.id));
    value.insert("name", Value::from(node.name.clone()));
    value.insert("x", Value::from(node.x));
    value.insert("y", Value::from(node.y));
    value.insert("tx_power_dbm", Value::from(node.tx_power_dbm));
    value.insert("alive", Value::from(node.alive));
    value.insert("queue", Value::from(node.queue_depth));
    value.insert("routes", Value::from(node.route_count));
    value.insert("neighbors", Value::from(node.neighbor_count));
    value
}

fn link_json(link: &LinkSnapshot) -> Value {
    let mut value = Value::object();
    value.insert("a", Value::from(link.a));
    value.insert("b", Value::from(link.b));
    value.insert("quality", Value::from(round(link.quality, 4.0)));
    value.insert("snr_db", Value::from(round(link.snr_db, 2.0)));
    value.insert("path_loss_db", Value::from(round(link.path_loss_db, 2.0)));
    value.insert("active", Value::from(link.active));
    value.insert("cut", Value::from(link.cut));
    value.insert("usable", Value::from(link.usable));
    value
}

fn obstacle_json(obstacle: &beacon_radio::Obstacle) -> Value {
    let mut value = Value::object();
    value.insert("id", Value::from(obstacle.id));
    match obstacle.shape {
        beacon_radio::ObstacleShape::Rect { x, y, w, h } => {
            value.insert("kind", Value::from("rect"));
            value.insert("x", Value::from(x));
            value.insert("y", Value::from(y));
            value.insert("w", Value::from(w));
            value.insert("h", Value::from(h));
        }
        beacon_radio::ObstacleShape::Circle { x, y, r } => {
            value.insert("kind", Value::from("circle"));
            value.insert("x", Value::from(x));
            value.insert("y", Value::from(y));
            value.insert("r", Value::from(r));
        }
    }
    value.insert("attenuation_db", Value::from(obstacle.attenuation_db));
    value
}

fn jammer_json(jammer: &beacon_radio::Jammer) -> Value {
    let mut value = Value::object();
    value.insert("id", Value::from(jammer.id));
    value.insert("x", Value::from(jammer.pos.x));
    value.insert("y", Value::from(jammer.pos.y));
    value.insert("radius", Value::from(jammer.radius_m));
    value.insert("power_dbm", Value::from(jammer.power_dbm));
    value.insert("start", Value::from(jammer.start_tick));
    value.insert("end", Value::from(jammer.end_tick));
    value
}

fn flow_json(flow: &beacon_sim::FlowSnapshot) -> Value {
    let mut value = Value::object();
    value.insert("index", Value::from(flow.index));
    value.insert(
        "name",
        flow.name
            .as_ref()
            .map_or(Value::Null, |name| Value::from(name.clone())),
    );
    value.insert("src", Value::from(flow.src));
    value.insert("dst", Value::from(flow.dst));
    value.insert("start", Value::from(flow.start_tick));
    value.insert("end", Value::from(flow.end_tick));
    value.insert("interval", Value::from(flow.interval_ticks));
    value.insert("payload", Value::from(flow.payload_bytes as u64));
    value.insert("active", Value::from(flow.active));
    value.insert("next_tick", flow.next_tick.map_or(Value::Null, Value::from));
    value
}

fn metrics_json(metrics: &MetricsSnapshot) -> Value {
    let mut value = Value::object();
    value.insert("offered", Value::from(metrics.offered));
    value.insert("offered_bytes", Value::from(metrics.offered_bytes));
    value.insert("delivered", Value::from(metrics.delivered));
    value.insert("delivered_bytes", Value::from(metrics.delivered_bytes));
    value.insert("duplicates", Value::from(metrics.duplicates));
    value.insert("dropped_total", Value::from(metrics.dropped_total));
    value.insert(
        "delivery_ratio",
        Value::from(round(metrics.delivery_ratio, 4.0)),
    );
    value.insert(
        "mean_latency_ms",
        Value::from(round(metrics.mean_latency_ms, 1.0)),
    );
    value.insert(
        "p50_latency_ms",
        Value::from(round(metrics.p50_latency_ms, 1.0)),
    );
    value.insert(
        "p95_latency_ms",
        Value::from(round(metrics.p95_latency_ms, 1.0)),
    );
    value.insert(
        "p99_latency_ms",
        Value::from(round(metrics.p99_latency_ms, 1.0)),
    );
    value.insert(
        "throughput_per_sec",
        Value::from(round(metrics.throughput_per_sec, 2.0)),
    );
    value.insert("queue_depth", Value::from(metrics.queue_depth as u64));
    value.insert("active_links", Value::from(metrics.active_links as u64));
    value.insert("avg_quality", Value::from(round(metrics.avg_quality, 4.0)));
    let mut drops = Value::object();
    for cause in all_drop_causes() {
        let count = metrics.drops.get(&cause).copied().unwrap_or(0);
        if count > 0 {
            drops.insert(cause.as_str(), Value::from(count));
        }
    }
    value.insert("drops", drops);
    let mut route = Value::object();
    route.insert("rreq_sent", Value::from(metrics.route.rreq_sent));
    route.insert("rreq_forwarded", Value::from(metrics.route.rreq_forwarded));
    route.insert("rrep_sent", Value::from(metrics.route.rrep_sent));
    route.insert("rrep_forwarded", Value::from(metrics.route.rrep_forwarded));
    route.insert("rerr_sent", Value::from(metrics.route.rerr_sent));
    route.insert("rerr_forwarded", Value::from(metrics.route.rerr_forwarded));
    route.insert("data_sent", Value::from(metrics.route.data_sent));
    route.insert("data_forwarded", Value::from(metrics.route.data_forwarded));
    route.insert("data_delivered", Value::from(metrics.route.data_delivered));
    route.insert("data_dropped", Value::from(metrics.route.data_dropped));
    route.insert("duplicates", Value::from(metrics.route.duplicates));
    route.insert("discoveries", Value::from(metrics.route.discoveries));
    route.insert("repairs", Value::from(metrics.route.repairs));
    route.insert("expirations", Value::from(metrics.route.expirations));
    route.insert(
        "pending_flushed",
        Value::from(metrics.route.pending_flushed),
    );
    route.insert(
        "discovery_failures",
        Value::from(metrics.route.discovery_failures),
    );
    value.insert("route", route);
    let mut mac = Value::object();
    mac.insert("attempts", Value::from(metrics.mac.attempts));
    mac.insert("successes", Value::from(metrics.mac.successes));
    mac.insert("failed_attempts", Value::from(metrics.mac.failed_attempts));
    mac.insert("retry_drops", Value::from(metrics.mac.retry_drops));
    mac.insert("expired_drops", Value::from(metrics.mac.expired_drops));
    mac.insert("queue_drops", Value::from(metrics.mac.queue_drops));
    mac.insert("disabled_drops", Value::from(metrics.mac.disabled_drops));
    mac.insert(
        "max_queue_depth",
        Value::from(metrics.mac.max_queue_depth as u64),
    );
    mac.insert("queue_depth", Value::from(metrics.mac.queue_depth as u64));
    value.insert("mac", mac);
    value
}

fn sample_json(sample: &MetricSample) -> Value {
    let mut value = Value::object();
    value.insert("tick", Value::from(sample.tick));
    value.insert("offered", Value::from(sample.window_offered));
    value.insert("delivered", Value::from(sample.window_delivered));
    value.insert("dropped", Value::from(sample.window_dropped));
    value.insert("offered_total", Value::from(sample.offered_total));
    value.insert("delivered_total", Value::from(sample.delivered_total));
    value.insert(
        "throughput",
        Value::from(round(sample.throughput_per_sec, 2.0)),
    );
    value.insert("latency", Value::from(round(sample.latency_mean_ms, 1.0)));
    value.insert("p95", Value::from(round(sample.latency_p95_ms, 1.0)));
    value.insert("queue", Value::from(sample.queue_depth as u64));
    value.insert("links", Value::from(sample.active_links as u64));
    value.insert("quality", Value::from(round(sample.avg_quality, 4.0)));
    value
}

fn transmission_json(transmission: &TransmissionSnapshot) -> Value {
    let mut value = Value::object();
    value.insert("tick", Value::from(transmission.tick));
    value.insert("src", Value::from(transmission.src));
    value.insert("dst", transmission.dst.map_or(Value::Null, Value::from));
    value.insert("success", Value::from(transmission.success));
    value.insert(
        "receivers",
        Value::Array(
            transmission
                .receivers
                .iter()
                .map(|&id| Value::from(id))
                .collect(),
        ),
    );
    value.insert("kind", Value::from(transmission.kind));
    value.insert("frame", Value::from(transmission.frame_id));
    value
}

fn recent_json(packet: &RecentPacket) -> Value {
    let mut value = Value::object();
    value.insert("tick", Value::from(packet.tick));
    value.insert("src", Value::from(packet.src));
    value.insert("dst", Value::from(packet.dst));
    value.insert("flow", packet.flow.map_or(Value::Null, Value::from));
    value.insert("seq", packet.seq.map_or(Value::Null, Value::from));
    value.insert(
        "hops",
        packet
            .hops
            .map_or(Value::Null, |hops| Value::from(u64::from(hops))),
    );
    value.insert("kind", Value::from(packet.kind));
    value.insert("delivered", Value::from(packet.delivered));
    value.insert("detail", Value::from(packet.detail));
    value
}

fn trace_json(entry: &TraceEntry) -> Value {
    let mut value = Value::object();
    value.insert("tick", Value::from(entry.tick));
    value.insert("kind", Value::from(entry.kind.as_str()));
    value.insert(
        "src",
        if entry.src == u32::MAX {
            Value::Null
        } else {
            Value::from(entry.src)
        },
    );
    value.insert("dst", entry.dst.map_or(Value::Null, Value::from));
    value.insert("detail", Value::from(entry.detail));
    value.insert("value", Value::from(entry.value));
    value
}

/// Route table and neighbour list for a selected node.
pub fn routes_json(sim: &Sim, node: u32) -> Option<Value> {
    let route_node = sim.route_node(node)?;
    let now = sim.tick();
    let mut root = Value::object();
    root.insert("node", Value::from(node));
    root.insert("tick", Value::from(now));
    root.insert("pending", Value::from(route_node.pending_len() as u64));
    root.insert("neighbors", neighbors_json(&sim.neighbors_for(node)));
    let mut routes = Vec::new();
    for route in sim.routes_for(node) {
        routes.push(route_json(&route, now));
    }
    root.insert("routes", Value::Array(routes));
    Some(root)
}

/// Recent trace records plus the full-sequence digest.
pub fn trace_response(sim: &Sim, limit: usize) -> Value {
    let limit = limit.clamp(1, 2000);
    let entries = sim.trace_entries(limit);
    let mut root = Value::object();
    root.insert("tick", Value::from(sim.tick()));
    root.insert("limit", Value::from(limit as u64));
    root.insert("total", Value::from(sim.trace().total()));
    root.insert("trace_hash", Value::from(sim.trace_hash()));
    root.insert(
        "entries",
        Value::Array(entries.iter().map(trace_json).collect()),
    );
    root
}

fn route_json(route: &RouteEntry, now: u64) -> Value {
    let mut value = Value::object();
    value.insert("dst", Value::from(route.dst));
    value.insert("next_hop", Value::from(route.next_hop));
    value.insert("hops", Value::from(u64::from(route.hops)));
    value.insert("cost", Value::from(route.cost));
    value.insert("seq", Value::from(route.seq));
    value.insert(
        "expires_in",
        Value::from(route.expires_at.saturating_sub(now)),
    );
    value.insert(
        "state",
        Value::from(match route.state {
            beacon_route::RouteState::Active => "active",
            beacon_route::RouteState::Broken => "broken",
        }),
    );
    value
}

fn neighbors_json(neighbors: &[NeighborInfo]) -> Value {
    let mut list = Vec::new();
    for neighbor in neighbors {
        let mut value = Value::object();
        value.insert("id", Value::from(neighbor.id));
        value.insert("cost", Value::from(neighbor.cost));
        value.insert("last_heard", Value::from(neighbor.last_heard));
        list.push(value);
    }
    Value::Array(list)
}

/// Metadata for the built-in scenario list.
pub fn scenarios_json(scenarios: &[(String, Scenario)]) -> Value {
    let mut list = Vec::new();
    for (key, scenario) in scenarios {
        let mut value = Value::object();
        value.insert("key", Value::from(key.clone()));
        value.insert("name", Value::from(scenario.name.clone()));
        value.insert("description", Value::from(scenario.description.clone()));
        value.insert("nodes", Value::from(scenario.nodes.len() as u64));
        value.insert("flows", Value::from(scenario.flows.len() as u64));
        value.insert("duration_ticks", Value::from(scenario.duration_ticks));
        value.insert("width", Value::from(scenario.width));
        value.insert("height", Value::from(scenario.height));
        list.push(value);
    }
    let mut root = Value::object();
    root.insert("scenarios", Value::Array(list));
    root
}

/// A standard API error body.
pub fn error_json(message: &str) -> Value {
    let mut root = Value::object();
    root.insert("ok", Value::from(false));
    root.insert("error", Value::from(message));
    root
}

/// A standard API success body with current control state.
pub fn ok_json(tick: u64, paused: bool, speed: u32) -> Value {
    let mut root = Value::object();
    root.insert("ok", Value::from(true));
    root.insert("tick", Value::from(tick));
    root.insert("paused", Value::from(paused));
    root.insert("speed", Value::from(speed));
    root
}

/// Metadata for the health endpoint.
pub fn health_json() -> Value {
    let mut root = Value::object();
    root.insert("ok", Value::from(true));
    root.insert("app", Value::from("beacon"));
    root.insert("api", Value::from(1u32));
    root
}

fn all_drop_causes() -> [DropCause; 11] {
    [
        DropCause::NoRoute,
        DropCause::PendingFull,
        DropCause::DiscoveryFailed,
        DropCause::HopLimit,
        DropCause::Loop,
        DropCause::Invalid,
        DropCause::QueueFull,
        DropCause::RetryExceeded,
        DropCause::FrameExpired,
        DropCause::NodeFailed,
        DropCause::ScenarioEnd,
    ]
}

fn round(value: f64, factor: f64) -> f64 {
    if value.is_finite() {
        (value * factor).round() / factor
    } else {
        0.0
    }
}

/// Drop cause labels exposed for tests and future API versions.
pub fn drop_cause_labels() -> BTreeMap<&'static str, u8> {
    all_drop_causes()
        .iter()
        .enumerate()
        .map(|(index, cause)| (cause.as_str(), index as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_sim::{builtin_scenario, Sim};

    #[test]
    fn state_projection_contains_expected_fields() {
        let scenario = builtin_scenario("line").unwrap();
        let mut sim = Sim::new(scenario).unwrap();
        sim.run_for(100);
        let snapshot = sim.snapshot();
        let value = state_json(&snapshot, false, 50, 7, Some("line"));
        assert_eq!(value.get("tick").and_then(Value::as_u64), Some(100));
        assert_eq!(value.get("paused").and_then(Value::as_bool), Some(false));
        assert_eq!(value.get("state_version").and_then(Value::as_u64), Some(7));
        assert_eq!(
            value.get("scenario_key").and_then(Value::as_str),
            Some("line")
        );
        assert_eq!(value.get("nodes").map(Value::len), Some(4));
        assert!(value
            .get("metrics")
            .and_then(|m| m.get("delivered"))
            .is_some());
        assert!(!value.get("links").unwrap().as_array().unwrap().is_empty());
        let text = beacon_json::to_string(&value);
        assert!(beacon_json::parse_str(&text).is_ok());
    }

    #[test]
    fn routes_projection_has_neighbors_and_entries() {
        let scenario = builtin_scenario("line").unwrap();
        let mut sim = Sim::new(scenario).unwrap();
        sim.run_for(200);
        let value = routes_json(&sim, 0).unwrap();
        assert_eq!(value.get("node").and_then(Value::as_u64), Some(0));
        assert!(value.get("neighbors").unwrap().as_array().is_some());
        assert!(routes_json(&sim, 99).is_none());
    }

    #[test]
    fn scenario_list_and_errors() {
        let scenario = builtin_scenario("line").unwrap();
        let list = scenarios_json(&[("line".to_string(), scenario)]);
        assert_eq!(list.get("scenarios").map(Value::len), Some(1));
        let error = error_json("bad");
        assert_eq!(error.get("ok").and_then(Value::as_bool), Some(false));
        assert_eq!(error.get("error").and_then(Value::as_str), Some("bad"));
        let ok = ok_json(4, true, 25);
        assert_eq!(ok.get("tick").and_then(Value::as_u64), Some(4));
        assert_eq!(health_json().get("api").and_then(Value::as_u64), Some(1));
        assert_eq!(drop_cause_labels().len(), 11);
    }
}
