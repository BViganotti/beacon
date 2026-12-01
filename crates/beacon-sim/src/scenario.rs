//! Scenario model, JSON parsing, validation and built-in examples.

use beacon_core::limits::{
    MAX_DURATION_TICKS, MAX_EVENTS, MAX_FLOWS, MAX_JAMMERS, MAX_LABEL_BYTES, MAX_OBSTACLES,
    MAX_PAYLOAD_BYTES, MAX_SCENARIO_BYTES,
};
use beacon_core::{NodeId, MAX_NODES};
use beacon_json::{parse, to_string, to_string_pretty, Value};
use beacon_mac::{MacConfig, QueueConfig};
use beacon_radio::{Jammer, Obstacle, ObstacleShape, RadioConfig, Vec2};
use beacon_route::RouteConfig;
use std::collections::{BTreeMap, BTreeSet};

const MAX_DESCRIPTION_BYTES: usize = 400;

/// A node definition in a scenario.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeSpec {
    /// Node id, unique in the scenario and below [`MAX_NODES`].
    pub id: NodeId,
    /// Display name.
    pub name: String,
    /// X position in metres.
    pub x: f64,
    /// Y position in metres.
    pub y: f64,
    /// Transmit power in dBm.
    pub tx_power_dbm: f64,
    /// Antenna gain in dBi.
    pub antenna_gain_db: f64,
}

impl NodeSpec {
    /// Convenience constructor using default radio settings.
    pub fn new(id: NodeId, name: impl Into<String>, x: f64, y: f64) -> Self {
        let config = RadioConfig::default();
        Self {
            id,
            name: name.into(),
            x,
            y,
            tx_power_dbm: config.tx_power_dbm,
            antenna_gain_db: config.antenna_gain_db,
        }
    }

    /// Position vector.
    pub fn pos(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
}

/// A traffic flow definition.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowSpec {
    /// Optional display name.
    pub name: Option<String>,
    /// Source node.
    pub src: NodeId,
    /// Destination node.
    pub dst: NodeId,
    /// First tick at which packets may be generated.
    pub start_tick: u64,
    /// First tick at which generation stops.
    pub end_tick: u64,
    /// Ticks between packets.
    pub interval_ticks: u64,
    /// Application payload size.
    pub payload_bytes: usize,
}

/// A scheduled topology event.
#[derive(Clone, Debug, PartialEq)]
pub enum EventAction {
    /// Cut a radio link in both directions.
    CutLink {
        /// First endpoint.
        a: NodeId,
        /// Second endpoint.
        b: NodeId,
    },
    /// Restore a cut link.
    RestoreLink {
        /// First endpoint.
        a: NodeId,
        /// Second endpoint.
        b: NodeId,
    },
    /// Power a node down and discard its queues.
    FailNode {
        /// Node.
        node: NodeId,
    },
    /// Power a node back up.
    RestoreNode {
        /// Node.
        node: NodeId,
    },
    /// Move a node to a new position.
    MoveNode {
        /// Node.
        node: NodeId,
        /// New x.
        x: f64,
        /// New y.
        y: f64,
    },
}

impl EventAction {
    /// Stable action name.
    pub fn name(&self) -> &'static str {
        match self {
            EventAction::CutLink { .. } => "cut_link",
            EventAction::RestoreLink { .. } => "restore_link",
            EventAction::FailNode { .. } => "fail_node",
            EventAction::RestoreNode { .. } => "restore_node",
            EventAction::MoveNode { .. } => "move_node",
        }
    }
}

/// A scheduled event.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioEvent {
    /// Tick at which the event fires, at least 1.
    pub at_tick: u64,
    /// Action to apply.
    pub action: EventAction,
}

/// A complete, self-contained simulation scenario.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    /// Display name.
    pub name: String,
    /// Human description.
    pub description: String,
    /// Deterministic simulation seed.
    pub seed: u64,
    /// Map width in metres.
    pub width: f64,
    /// Map height in metres.
    pub height: f64,
    /// Total simulation ticks.
    pub duration_ticks: u64,
    /// Ticks between metric samples.
    pub sample_interval: u64,
    /// Radio parameters.
    pub radio: RadioConfig,
    /// MAC parameters.
    pub mac: MacConfig,
    /// Routing parameters.
    pub route: RouteConfig,
    /// Nodes.
    pub nodes: Vec<NodeSpec>,
    /// Obstacles.
    pub obstacles: Vec<Obstacle>,
    /// Traffic flows.
    pub flows: Vec<FlowSpec>,
    /// Interference sources.
    pub jammers: Vec<Jammer>,
    /// Scheduled events.
    pub events: Vec<ScenarioEvent>,
}

impl Scenario {
    /// A tiny valid fallback used only if built-in example files fail to parse.
    pub fn minimal() -> Self {
        let radio = RadioConfig::default();
        Self {
            name: "Fallback".to_string(),
            description: "Two connected nodes and one flow.".to_string(),
            seed: 1,
            width: 800.0,
            height: 500.0,
            duration_ticks: 1200,
            sample_interval: 20,
            radio,
            mac: MacConfig::default(),
            route: RouteConfig::default(),
            nodes: vec![
                NodeSpec::new(0, "A", 250.0, 250.0),
                NodeSpec::new(1, "B", 450.0, 250.0),
            ],
            obstacles: Vec::new(),
            flows: vec![FlowSpec {
                name: Some("fallback".into()),
                src: 0,
                dst: 1,
                start_tick: 20,
                end_tick: 1100,
                interval_ticks: 40,
                payload_bytes: 64,
            }],
            jammers: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Parse and validate a scenario from JSON bytes.
    pub fn from_json(bytes: &[u8]) -> Result<Self, ScenarioError> {
        if bytes.len() > MAX_SCENARIO_BYTES {
            return Err(ScenarioError::new("$", "scenario exceeds size limit"));
        }
        let value = parse(bytes).map_err(|error| {
            ScenarioError::new(
                "$",
                if error.message().is_empty() {
                    "invalid json"
                } else {
                    error.message()
                },
            )
        })?;
        Self::from_value(&value)
    }

    /// Parse a scenario from a JSON string.
    pub fn from_json_str(text: &str) -> Result<Self, ScenarioError> {
        Self::from_json(text.as_bytes())
    }

    /// Parse and validate a scenario from an already parsed JSON value.
    pub fn from_value(root: &Value) -> Result<Self, ScenarioError> {
        let object = expect_object(root, "$")?;
        check_keys(object, ROOT_KEYS, "$")?;
        let name = optional_string(object, "name", "$")?.unwrap_or_else(|| "Untitled".to_string());
        let description = optional_string(object, "description", "$")?
            .unwrap_or_else(|| "Beacon mesh scenario".to_string());
        let seed = optional_u64(object, "seed", "$")?.unwrap_or(1);
        let area = match object.get("area") {
            Some(value) => {
                let object = expect_object(value, "$.area")?;
                check_keys(object, &["width", "height"], "$.area")?;
                (
                    optional_f64(object, "width", "$.area")?.unwrap_or(1000.0),
                    optional_f64(object, "height", "$.area")?.unwrap_or(700.0),
                )
            }
            None => (1000.0, 700.0),
        };
        let duration_ticks = optional_u64(object, "duration_ticks", "$")?.unwrap_or(3000);
        let sample_interval = optional_u64(object, "sample_interval", "$")?.unwrap_or(25);
        let radio = match object.get("radio") {
            Some(value) => parse_radio(value)?,
            None => RadioConfig::default(),
        };
        let mac = match object.get("mac") {
            Some(value) => parse_mac(value)?,
            None => MacConfig::default(),
        };
        let route = match object.get("route") {
            Some(value) => parse_route(value)?,
            None => RouteConfig::default(),
        };
        let nodes_value = object
            .get("nodes")
            .ok_or_else(|| ScenarioError::new("$.nodes", "missing required field"))?;
        let nodes_array = expect_array(nodes_value, "$.nodes")?;
        if nodes_array.len() > MAX_NODES {
            return Err(ScenarioError::new("$.nodes", "too many nodes"));
        }
        let mut nodes = Vec::with_capacity(nodes_array.len());
        for (index, value) in nodes_array.iter().enumerate() {
            nodes.push(parse_node(value, index, &radio)?);
        }
        let obstacles = match object.get("obstacles") {
            Some(value) => parse_obstacles(value)?,
            None => Vec::new(),
        };
        let flows = match object.get("flows") {
            Some(value) => parse_flows(value, duration_ticks)?,
            None => Vec::new(),
        };
        let jammers = match object.get("jammers") {
            Some(value) => parse_jammers(value)?,
            None => Vec::new(),
        };
        let events = match object.get("events") {
            Some(value) => parse_events(value)?,
            None => Vec::new(),
        };
        let scenario = Self {
            name,
            description,
            seed,
            width: area.0,
            height: area.1,
            duration_ticks,
            sample_interval,
            radio,
            mac,
            route,
            nodes,
            obstacles,
            flows,
            jammers,
            events,
        };
        scenario.validate()?;
        Ok(scenario)
    }

    /// Validate every field, reference and limit.
    pub fn validate(&self) -> Result<(), ScenarioError> {
        validate_label(&self.name, "$.name", false)?;
        if self.description.chars().count() > MAX_DESCRIPTION_BYTES {
            return Err(ScenarioError::new(
                "$.description",
                "description is too long",
            ));
        }
        if self.description.chars().any(|c| c.is_control()) {
            return Err(ScenarioError::new(
                "$.description",
                "description contains control characters",
            ));
        }
        if !(100.0..=10_000.0).contains(&self.width) || !self.width.is_finite() {
            return Err(ScenarioError::new("$.area.width", "width is out of range"));
        }
        if !(100.0..=10_000.0).contains(&self.height) || !self.height.is_finite() {
            return Err(ScenarioError::new(
                "$.area.height",
                "height is out of range",
            ));
        }
        if self.duration_ticks == 0 || self.duration_ticks > MAX_DURATION_TICKS {
            return Err(ScenarioError::new(
                "$.duration_ticks",
                "duration is out of range",
            ));
        }
        if self.sample_interval == 0 || self.sample_interval > 1000 {
            return Err(ScenarioError::new(
                "$.sample_interval",
                "sample interval is out of range",
            ));
        }
        self.radio
            .validate()
            .map_err(|error| ScenarioError::new("$.radio", error_message(error)))?;
        self.mac
            .validate()
            .map_err(|error| ScenarioError::new("$.mac", mac_error_message(error)))?;
        self.route
            .validate()
            .map_err(|error| ScenarioError::new("$.route", route_error_message(error)))?;

        if self.nodes.is_empty() {
            return Err(ScenarioError::new(
                "$.nodes",
                "at least one node is required",
            ));
        }
        if self.nodes.len() > MAX_NODES {
            return Err(ScenarioError::new("$.nodes", "too many nodes"));
        }
        let mut node_ids = BTreeSet::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let path = format!("$.nodes[{index}]");
            if node.id as usize >= MAX_NODES {
                return Err(ScenarioError::new(path, "node id is out of range"));
            }
            if !node_ids.insert(node.id) {
                return Err(ScenarioError::new(path, "duplicate node id"));
            }
            validate_label(&node.name, &path, true)?;
            if !node.x.is_finite() || !node.y.is_finite() {
                return Err(ScenarioError::new(path, "node position is not finite"));
            }
            if !(0.0..=self.width).contains(&node.x) || !(0.0..=self.height).contains(&node.y) {
                return Err(ScenarioError::new(path, "node is outside the area"));
            }
            let radio = beacon_radio::NodeRadio {
                id: node.id,
                pos: node.pos(),
                tx_power_dbm: node.tx_power_dbm,
                antenna_gain_db: node.antenna_gain_db,
                enabled: true,
            };
            radio
                .validate()
                .map_err(|error| ScenarioError::new(path, error_message(error)))?;
        }

        if self.obstacles.len() > MAX_OBSTACLES {
            return Err(ScenarioError::new("$.obstacles", "too many obstacles"));
        }
        let mut obstacle_ids = BTreeSet::new();
        for (index, obstacle) in self.obstacles.iter().enumerate() {
            let path = format!("$.obstacles[{index}]");
            if !obstacle_ids.insert(obstacle.id) {
                return Err(ScenarioError::new(path, "duplicate obstacle id"));
            }
            obstacle
                .validate()
                .map_err(|error| ScenarioError::new(path.clone(), obstacle_error_message(error)))?;
            if !obstacle_inside(obstacle, self.width, self.height) {
                return Err(ScenarioError::new(path, "obstacle is outside the area"));
            }
        }

        if self.flows.len() > MAX_FLOWS {
            return Err(ScenarioError::new("$.flows", "too many flows"));
        }
        for (index, flow) in self.flows.iter().enumerate() {
            let path = format!("$.flows[{index}]");
            if !node_ids.contains(&flow.src) || !node_ids.contains(&flow.dst) {
                return Err(ScenarioError::new(path, "flow references an unknown node"));
            }
            if flow.src == flow.dst {
                return Err(ScenarioError::new(path, "flow source equals destination"));
            }
            if flow.start_tick >= flow.end_tick {
                return Err(ScenarioError::new(path, "flow window is empty"));
            }
            if flow.end_tick > self.duration_ticks {
                return Err(ScenarioError::new(path, "flow ends after the scenario"));
            }
            if flow.interval_ticks == 0 || flow.interval_ticks > 100_000 {
                return Err(ScenarioError::new(path, "flow interval is out of range"));
            }
            if flow.payload_bytes > MAX_PAYLOAD_BYTES {
                return Err(ScenarioError::new(path, "flow payload is too large"));
            }
            if let Some(name) = &flow.name {
                validate_label(name, &path, false)?;
            }
        }

        if self.jammers.len() > MAX_JAMMERS {
            return Err(ScenarioError::new("$.jammers", "too many jammers"));
        }
        let mut jammer_ids = BTreeSet::new();
        for (index, jammer) in self.jammers.iter().enumerate() {
            let path = format!("$.jammers[{index}]");
            if !jammer_ids.insert(jammer.id) {
                return Err(ScenarioError::new(path, "duplicate jammer id"));
            }
            jammer
                .validate()
                .map_err(|error| ScenarioError::new(path.clone(), jammer_error_message(error)))?;
            if !jammer.pos.is_finite()
                || !(0.0..=self.width).contains(&jammer.pos.x)
                || !(0.0..=self.height).contains(&jammer.pos.y)
            {
                return Err(ScenarioError::new(path, "jammer is outside the area"));
            }
            if jammer.radius_m > self.width.max(self.height) {
                return Err(ScenarioError::new(path, "jammer radius is too large"));
            }
            if jammer.start_tick > self.duration_ticks {
                return Err(ScenarioError::new(path, "jammer starts after the scenario"));
            }
        }

        if self.events.len() > MAX_EVENTS {
            return Err(ScenarioError::new("$.events", "too many events"));
        }
        for (index, event) in self.events.iter().enumerate() {
            let path = format!("$.events[{index}]");
            if event.at_tick == 0 || event.at_tick > self.duration_ticks {
                return Err(ScenarioError::new(path, "event tick is out of range"));
            }
            match &event.action {
                EventAction::CutLink { a, b } | EventAction::RestoreLink { a, b } => {
                    if a == b {
                        return Err(ScenarioError::new(path, "link endpoints are equal"));
                    }
                    if !node_ids.contains(a) || !node_ids.contains(b) {
                        return Err(ScenarioError::new(path, "link references an unknown node"));
                    }
                }
                EventAction::FailNode { node } | EventAction::RestoreNode { node } => {
                    if !node_ids.contains(node) {
                        return Err(ScenarioError::new(path, "event references an unknown node"));
                    }
                }
                EventAction::MoveNode { node, x, y } => {
                    if !node_ids.contains(node) {
                        return Err(ScenarioError::new(path, "event references an unknown node"));
                    }
                    if !x.is_finite()
                        || !y.is_finite()
                        || !(0.0..=self.width).contains(x)
                        || !(0.0..=self.height).contains(y)
                    {
                        return Err(ScenarioError::new(path, "move target is outside the area"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Deterministic JSON representation.
    pub fn to_json(&self) -> Value {
        let mut root = Value::object();
        root.insert("name", Value::from(self.name.clone()));
        root.insert("description", Value::from(self.description.clone()));
        root.insert("seed", Value::from(self.seed));
        let mut area = Value::object();
        area.insert("width", Value::from(self.width));
        area.insert("height", Value::from(self.height));
        root.insert("area", area);
        root.insert("duration_ticks", Value::from(self.duration_ticks));
        root.insert("sample_interval", Value::from(self.sample_interval));

        let mut radio = Value::object();
        radio.insert("tx_power_dbm", Value::from(self.radio.tx_power_dbm));
        radio.insert("antenna_gain_db", Value::from(self.radio.antenna_gain_db));
        radio.insert(
            "path_loss_exponent",
            Value::from(self.radio.path_loss_exponent),
        );
        radio.insert("ref_distance_m", Value::from(self.radio.ref_distance_m));
        radio.insert("ref_loss_db", Value::from(self.radio.ref_loss_db));
        radio.insert("noise_floor_dbm", Value::from(self.radio.noise_floor_dbm));
        radio.insert(
            "sinr_threshold_db",
            Value::from(self.radio.sinr_threshold_db),
        );
        radio.insert("min_quality", Value::from(self.radio.min_quality));
        radio.insert("max_range_m", Value::from(self.radio.max_range_m));
        root.insert("radio", radio);

        let mut mac = Value::object();
        mac.insert("max_retries", Value::from(u64::from(self.mac.max_retries)));
        mac.insert(
            "control_queue",
            Value::from(self.mac.queue.control_capacity as u64),
        );
        mac.insert(
            "data_queue",
            Value::from(self.mac.queue.data_capacity as u64),
        );
        mac.insert("cw_min", Value::from(u64::from(self.mac.backoff.cw_min)));
        mac.insert("cw_max", Value::from(u64::from(self.mac.backoff.cw_max)));
        mac.insert("frame_ttl_ticks", Value::from(self.mac.frame_ttl_ticks));
        root.insert("mac", mac);

        let mut route = Value::object();
        route.insert("hello_interval", Value::from(self.route.hello_interval));
        route.insert("hello_jitter", Value::from(self.route.hello_jitter));
        route.insert("neighbor_timeout", Value::from(self.route.neighbor_timeout));
        route.insert("route_lifetime", Value::from(self.route.route_lifetime));
        route.insert("max_hops", Value::from(u64::from(self.route.max_hops)));
        route.insert(
            "pending_capacity",
            Value::from(self.route.pending_capacity as u64),
        );
        route.insert(
            "rreq_cache_capacity",
            Value::from(self.route.rreq_cache_capacity as u64),
        );
        route.insert(
            "discovery_interval",
            Value::from(self.route.discovery_interval),
        );
        route.insert(
            "max_discovery_attempts",
            Value::from(u64::from(self.route.max_discovery_attempts)),
        );
        route.insert("data_ttl", Value::from(u64::from(self.route.data_ttl)));
        route.insert(
            "pending_burst",
            Value::from(self.route.pending_burst as u64),
        );
        root.insert("route", route);

        let nodes = self
            .nodes
            .iter()
            .map(|node| {
                let mut object = Value::object();
                object.insert("id", Value::from(node.id));
                object.insert("name", Value::from(node.name.clone()));
                object.insert("x", Value::from(node.x));
                object.insert("y", Value::from(node.y));
                object.insert("tx_power_dbm", Value::from(node.tx_power_dbm));
                object.insert("antenna_gain_db", Value::from(node.antenna_gain_db));
                object
            })
            .collect();
        root.insert("nodes", Value::Array(nodes));

        let obstacles = self
            .obstacles
            .iter()
            .map(|obstacle| {
                let mut object = Value::object();
                object.insert("id", Value::from(obstacle.id));
                match obstacle.shape {
                    ObstacleShape::Rect { x, y, w, h } => {
                        object.insert("kind", Value::from("rect"));
                        object.insert("x", Value::from(x));
                        object.insert("y", Value::from(y));
                        object.insert("w", Value::from(w));
                        object.insert("h", Value::from(h));
                    }
                    ObstacleShape::Circle { x, y, r } => {
                        object.insert("kind", Value::from("circle"));
                        object.insert("x", Value::from(x));
                        object.insert("y", Value::from(y));
                        object.insert("r", Value::from(r));
                    }
                }
                object.insert("attenuation_db", Value::from(obstacle.attenuation_db));
                object
            })
            .collect();
        root.insert("obstacles", Value::Array(obstacles));

        let flows = self
            .flows
            .iter()
            .map(|flow| {
                let mut object = Value::object();
                if let Some(name) = &flow.name {
                    object.insert("name", Value::from(name.clone()));
                }
                object.insert("src", Value::from(flow.src));
                object.insert("dst", Value::from(flow.dst));
                object.insert("start", Value::from(flow.start_tick));
                object.insert("end", Value::from(flow.end_tick));
                object.insert("interval", Value::from(flow.interval_ticks));
                object.insert("payload", Value::from(flow.payload_bytes as u64));
                object
            })
            .collect();
        root.insert("flows", Value::Array(flows));

        let jammers = self
            .jammers
            .iter()
            .map(|jammer| {
                let mut object = Value::object();
                object.insert("id", Value::from(jammer.id));
                object.insert("x", Value::from(jammer.pos.x));
                object.insert("y", Value::from(jammer.pos.y));
                object.insert("radius", Value::from(jammer.radius_m));
                object.insert("power_dbm", Value::from(jammer.power_dbm));
                object.insert("start", Value::from(jammer.start_tick));
                object.insert("end", Value::from(jammer.end_tick));
                object
            })
            .collect();
        root.insert("jammers", Value::Array(jammers));

        let events = self
            .events
            .iter()
            .map(|event| {
                let mut object = Value::object();
                object.insert("at", Value::from(event.at_tick));
                object.insert("action", Value::from(event.action.name()));
                match event.action {
                    EventAction::CutLink { a, b } | EventAction::RestoreLink { a, b } => {
                        object.insert("a", Value::from(a));
                        object.insert("b", Value::from(b));
                    }
                    EventAction::FailNode { node } | EventAction::RestoreNode { node } => {
                        object.insert("node", Value::from(node));
                    }
                    EventAction::MoveNode { node, x, y } => {
                        object.insert("node", Value::from(node));
                        object.insert("x", Value::from(x));
                        object.insert("y", Value::from(y));
                    }
                }
                object
            })
            .collect();
        root.insert("events", Value::Array(events));
        root
    }

    /// Compact deterministic JSON.
    pub fn to_json_string(&self) -> String {
        to_string(&self.to_json())
    }

    /// Pretty deterministic JSON.
    pub fn to_json_pretty(&self) -> String {
        to_string_pretty(&self.to_json())
    }
}

const ROOT_KEYS: &[&str] = &[
    "name",
    "description",
    "seed",
    "area",
    "duration_ticks",
    "sample_interval",
    "radio",
    "mac",
    "route",
    "nodes",
    "obstacles",
    "flows",
    "jammers",
    "events",
];

fn parse_node(value: &Value, index: usize, radio: &RadioConfig) -> Result<NodeSpec, ScenarioError> {
    let path = format!("$.nodes[{index}]");
    let object = expect_object(value, &path)?;
    check_keys(
        object,
        &["id", "name", "x", "y", "tx_power_dbm", "antenna_gain_db"],
        &path,
    )?;
    let id = required_u64(object, "id", &path)?;
    if id >= MAX_NODES as u64 {
        return Err(ScenarioError::new(path, "node id is out of range"));
    }
    let name = optional_string(object, "name", &path)?.unwrap_or_else(|| format!("N{id}"));
    let x = required_f64(object, "x", &path)?;
    let y = required_f64(object, "y", &path)?;
    let tx = optional_f64(object, "tx_power_dbm", &path)?.unwrap_or(radio.tx_power_dbm);
    let gain = optional_f64(object, "antenna_gain_db", &path)?.unwrap_or(radio.antenna_gain_db);
    Ok(NodeSpec {
        id: id as NodeId,
        name,
        x,
        y,
        tx_power_dbm: tx,
        antenna_gain_db: gain,
    })
}

fn parse_radio(value: &Value) -> Result<RadioConfig, ScenarioError> {
    let path = "$.radio";
    let object = expect_object(value, path)?;
    check_keys(
        object,
        &[
            "tx_power_dbm",
            "antenna_gain_db",
            "path_loss_exponent",
            "ref_distance_m",
            "ref_loss_db",
            "noise_floor_dbm",
            "sinr_threshold_db",
            "min_quality",
            "max_range_m",
        ],
        path,
    )?;
    let default = RadioConfig::default();
    Ok(RadioConfig {
        tx_power_dbm: optional_f64(object, "tx_power_dbm", path)?.unwrap_or(default.tx_power_dbm),
        antenna_gain_db: optional_f64(object, "antenna_gain_db", path)?
            .unwrap_or(default.antenna_gain_db),
        path_loss_exponent: optional_f64(object, "path_loss_exponent", path)?
            .unwrap_or(default.path_loss_exponent),
        ref_distance_m: optional_f64(object, "ref_distance_m", path)?
            .unwrap_or(default.ref_distance_m),
        ref_loss_db: optional_f64(object, "ref_loss_db", path)?.unwrap_or(default.ref_loss_db),
        noise_floor_dbm: optional_f64(object, "noise_floor_dbm", path)?
            .unwrap_or(default.noise_floor_dbm),
        sinr_threshold_db: optional_f64(object, "sinr_threshold_db", path)?
            .unwrap_or(default.sinr_threshold_db),
        min_quality: optional_f64(object, "min_quality", path)?.unwrap_or(default.min_quality),
        max_range_m: optional_f64(object, "max_range_m", path)?.unwrap_or(default.max_range_m),
    })
}

fn parse_mac(value: &Value) -> Result<MacConfig, ScenarioError> {
    let path = "$.mac";
    let object = expect_object(value, path)?;
    check_keys(
        object,
        &[
            "max_retries",
            "control_queue",
            "data_queue",
            "cw_min",
            "cw_max",
            "frame_ttl_ticks",
        ],
        path,
    )?;
    let default = MacConfig::default();
    let control_queue = optional_u64(object, "control_queue", path)?
        .map(|v| v as usize)
        .unwrap_or(default.queue.control_capacity);
    let data_queue = optional_u64(object, "data_queue", path)?
        .map(|v| v as usize)
        .unwrap_or(default.queue.data_capacity);
    Ok(MacConfig {
        queue: QueueConfig {
            control_capacity: control_queue,
            data_capacity: data_queue,
        },
        backoff: beacon_mac::BackoffConfig {
            cw_min: optional_u64(object, "cw_min", path)?
                .map(|v| v.min(u64::from(u32::MAX)) as u32)
                .unwrap_or(default.backoff.cw_min),
            cw_max: optional_u64(object, "cw_max", path)?
                .map(|v| v.min(u64::from(u32::MAX)) as u32)
                .unwrap_or(default.backoff.cw_max),
        },
        max_retries: optional_u64(object, "max_retries", path)?
            .map(|v| v.min(255) as u8)
            .unwrap_or(default.max_retries),
        frame_ttl_ticks: optional_u64(object, "frame_ttl_ticks", path)?
            .unwrap_or(default.frame_ttl_ticks),
    })
}

fn parse_route(value: &Value) -> Result<RouteConfig, ScenarioError> {
    let path = "$.route";
    let object = expect_object(value, path)?;
    check_keys(
        object,
        &[
            "hello_interval",
            "hello_jitter",
            "neighbor_timeout",
            "route_lifetime",
            "max_hops",
            "pending_capacity",
            "rreq_cache_capacity",
            "discovery_interval",
            "max_discovery_attempts",
            "data_ttl",
            "pending_burst",
        ],
        path,
    )?;
    let default = RouteConfig::default();
    Ok(RouteConfig {
        hello_interval: optional_u64(object, "hello_interval", path)?
            .unwrap_or(default.hello_interval),
        hello_jitter: optional_u64(object, "hello_jitter", path)?.unwrap_or(default.hello_jitter),
        neighbor_timeout: optional_u64(object, "neighbor_timeout", path)?
            .unwrap_or(default.neighbor_timeout),
        route_lifetime: optional_u64(object, "route_lifetime", path)?
            .unwrap_or(default.route_lifetime),
        max_hops: optional_u64(object, "max_hops", path)?
            .map(|v| v.min(255) as u8)
            .unwrap_or(default.max_hops),
        pending_capacity: optional_u64(object, "pending_capacity", path)?
            .map(|v| v as usize)
            .unwrap_or(default.pending_capacity),
        rreq_cache_capacity: optional_u64(object, "rreq_cache_capacity", path)?
            .map(|v| v as usize)
            .unwrap_or(default.rreq_cache_capacity),
        discovery_interval: optional_u64(object, "discovery_interval", path)?
            .unwrap_or(default.discovery_interval),
        max_discovery_attempts: optional_u64(object, "max_discovery_attempts", path)?
            .map(|v| v.min(255) as u8)
            .unwrap_or(default.max_discovery_attempts),
        data_ttl: optional_u64(object, "data_ttl", path)?
            .map(|v| v.min(255) as u8)
            .unwrap_or(default.data_ttl),
        pending_burst: optional_u64(object, "pending_burst", path)?
            .map(|v| v as usize)
            .unwrap_or(default.pending_burst),
    })
}

fn parse_obstacles(value: &Value) -> Result<Vec<Obstacle>, ScenarioError> {
    let array = expect_array(value, "$.obstacles")?;
    if array.len() > MAX_OBSTACLES {
        return Err(ScenarioError::new("$.obstacles", "too many obstacles"));
    }
    let mut obstacles = Vec::with_capacity(array.len());
    for (index, value) in array.iter().enumerate() {
        let path = format!("$.obstacles[{index}]");
        let object = expect_object(value, &path)?;
        let kind = required_string(object, "kind", &path)?;
        let attenuation = optional_f64(object, "attenuation_db", &path)?.unwrap_or(10.0);
        let id = optional_u64(object, "id", &path)?.unwrap_or(index as u64) as u32;
        let shape = match kind.as_str() {
            "rect" => {
                check_keys(
                    object,
                    &["id", "kind", "x", "y", "w", "h", "attenuation_db"],
                    &path,
                )?;
                ObstacleShape::Rect {
                    x: required_f64(object, "x", &path)?,
                    y: required_f64(object, "y", &path)?,
                    w: required_f64(object, "w", &path)?,
                    h: required_f64(object, "h", &path)?,
                }
            }
            "circle" => {
                check_keys(
                    object,
                    &["id", "kind", "x", "y", "r", "attenuation_db"],
                    &path,
                )?;
                ObstacleShape::Circle {
                    x: required_f64(object, "x", &path)?,
                    y: required_f64(object, "y", &path)?,
                    r: required_f64(object, "r", &path)?,
                }
            }
            _ => return Err(ScenarioError::new(path, "unknown obstacle kind")),
        };
        obstacles.push(Obstacle::new(id, shape, attenuation));
    }
    Ok(obstacles)
}

fn parse_flows(value: &Value, duration: u64) -> Result<Vec<FlowSpec>, ScenarioError> {
    let array = expect_array(value, "$.flows")?;
    if array.len() > MAX_FLOWS {
        return Err(ScenarioError::new("$.flows", "too many flows"));
    }
    let mut flows = Vec::with_capacity(array.len());
    for (index, value) in array.iter().enumerate() {
        let path = format!("$.flows[{index}]");
        let object = expect_object(value, &path)?;
        check_keys(
            object,
            &["name", "src", "dst", "start", "end", "interval", "payload"],
            &path,
        )?;
        let src = required_u64(object, "src", &path)?;
        let dst = required_u64(object, "dst", &path)?;
        flows.push(FlowSpec {
            name: optional_string(object, "name", &path)?,
            src: src.min(u32::MAX as u64) as NodeId,
            dst: dst.min(u32::MAX as u64) as NodeId,
            start_tick: optional_u64(object, "start", &path)?.unwrap_or(0),
            end_tick: optional_u64(object, "end", &path)?.unwrap_or(duration),
            interval_ticks: optional_u64(object, "interval", &path)?.unwrap_or(20),
            payload_bytes: optional_u64(object, "payload", &path)?.unwrap_or(64) as usize,
        });
    }
    Ok(flows)
}

fn parse_jammers(value: &Value) -> Result<Vec<Jammer>, ScenarioError> {
    let array = expect_array(value, "$.jammers")?;
    if array.len() > MAX_JAMMERS {
        return Err(ScenarioError::new("$.jammers", "too many jammers"));
    }
    let mut jammers = Vec::with_capacity(array.len());
    for (index, value) in array.iter().enumerate() {
        let path = format!("$.jammers[{index}]");
        let object = expect_object(value, &path)?;
        check_keys(
            object,
            &["id", "x", "y", "radius", "power_dbm", "start", "end"],
            &path,
        )?;
        let id = optional_u64(object, "id", &path)?.unwrap_or(index as u64) as u32;
        let pos = Vec2::new(
            required_f64(object, "x", &path)?,
            required_f64(object, "y", &path)?,
        );
        let radius = required_f64(object, "radius", &path)?;
        let power = required_f64(object, "power_dbm", &path)?;
        let start = optional_u64(object, "start", &path)?.unwrap_or(0);
        let end = optional_u64(object, "end", &path)?.unwrap_or(u64::MAX);
        jammers.push(Jammer::new(id, pos, radius, power).with_window(start, end));
    }
    Ok(jammers)
}

fn parse_events(value: &Value) -> Result<Vec<ScenarioEvent>, ScenarioError> {
    let array = expect_array(value, "$.events")?;
    if array.len() > MAX_EVENTS {
        return Err(ScenarioError::new("$.events", "too many events"));
    }
    let mut events = Vec::with_capacity(array.len());
    for (index, value) in array.iter().enumerate() {
        let path = format!("$.events[{index}]");
        let object = expect_object(value, &path)?;
        check_keys(object, &["at", "action", "a", "b", "node", "x", "y"], &path)?;
        let at_tick = required_u64(object, "at", &path)?;
        let action = match required_string(object, "action", &path)?.as_str() {
            "cut_link" => EventAction::CutLink {
                a: required_u64(object, "a", &path)?.min(u32::MAX as u64) as NodeId,
                b: required_u64(object, "b", &path)?.min(u32::MAX as u64) as NodeId,
            },
            "restore_link" => EventAction::RestoreLink {
                a: required_u64(object, "a", &path)?.min(u32::MAX as u64) as NodeId,
                b: required_u64(object, "b", &path)?.min(u32::MAX as u64) as NodeId,
            },
            "fail_node" => EventAction::FailNode {
                node: required_u64(object, "node", &path)?.min(u32::MAX as u64) as NodeId,
            },
            "restore_node" => EventAction::RestoreNode {
                node: required_u64(object, "node", &path)?.min(u32::MAX as u64) as NodeId,
            },
            "move_node" => EventAction::MoveNode {
                node: required_u64(object, "node", &path)?.min(u32::MAX as u64) as NodeId,
                x: required_f64(object, "x", &path)?,
                y: required_f64(object, "y", &path)?,
            },
            _ => return Err(ScenarioError::new(path, "unknown event action")),
        };
        events.push(ScenarioEvent { at_tick, action });
    }
    Ok(events)
}

fn expect_object<'a>(
    value: &'a Value,
    path: &str,
) -> Result<&'a BTreeMap<String, Value>, ScenarioError> {
    value
        .as_object()
        .ok_or_else(|| ScenarioError::new(path, "expected an object"))
}

fn expect_array<'a>(value: &'a Value, path: &str) -> Result<&'a [Value], ScenarioError> {
    value
        .as_array()
        .ok_or_else(|| ScenarioError::new(path, "expected an array"))
}

fn check_keys(
    object: &BTreeMap<String, Value>,
    allowed: &[&str],
    path: &str,
) -> Result<(), ScenarioError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(ScenarioError::new(format!("{path}.{key}"), "unknown field"));
        }
    }
    Ok(())
}

fn optional_string(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<Option<String>, ScenarioError> {
    match object.get(key) {
        Some(value) => value
            .as_str()
            .map(|text| Some(text.to_string()))
            .ok_or_else(|| ScenarioError::new(format!("{path}.{key}"), "expected a string")),
        None => Ok(None),
    }
}

fn required_string(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<String, ScenarioError> {
    optional_string(object, key, path)?
        .ok_or_else(|| ScenarioError::new(format!("{path}.{key}"), "missing required field"))
}

fn optional_f64(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<Option<f64>, ScenarioError> {
    match object.get(key) {
        Some(value) => value
            .as_f64()
            .map(Some)
            .ok_or_else(|| ScenarioError::new(format!("{path}.{key}"), "expected a finite number")),
        None => Ok(None),
    }
}

fn required_f64(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<f64, ScenarioError> {
    optional_f64(object, key, path)?
        .ok_or_else(|| ScenarioError::new(format!("{path}.{key}"), "missing required field"))
}

fn optional_u64(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<Option<u64>, ScenarioError> {
    match object.get(key) {
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            ScenarioError::new(format!("{path}.{key}"), "expected an unsigned integer")
        }),
        None => Ok(None),
    }
}

fn required_u64(
    object: &BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<u64, ScenarioError> {
    optional_u64(object, key, path)?
        .ok_or_else(|| ScenarioError::new(format!("{path}.{key}"), "missing required field"))
}

fn validate_label(value: &str, path: &str, required: bool) -> Result<(), ScenarioError> {
    if required && value.trim().is_empty() {
        return Err(ScenarioError::new(path, "name is empty"));
    }
    if value.len() > MAX_LABEL_BYTES {
        return Err(ScenarioError::new(path, "name is too long"));
    }
    if value.chars().any(|c| c.is_control()) {
        return Err(ScenarioError::new(path, "name contains control characters"));
    }
    Ok(())
}

fn obstacle_inside(obstacle: &Obstacle, width: f64, height: f64) -> bool {
    match obstacle.shape {
        ObstacleShape::Rect { x, y, w, h } => {
            x >= 0.0 && y >= 0.0 && x + w <= width && y + h <= height
        }
        ObstacleShape::Circle { x, y, r } => {
            x - r >= 0.0 && y - r >= 0.0 && x + r <= width && y + r <= height
        }
    }
}

fn error_message(error: beacon_radio::RadioConfigError) -> &'static str {
    match error {
        beacon_radio::RadioConfigError::NonFinite => "radio value is not finite",
        beacon_radio::RadioConfigError::TxPower => "transmit power is out of range",
        beacon_radio::RadioConfigError::AntennaGain => "antenna gain is out of range",
        beacon_radio::RadioConfigError::Exponent => "path loss exponent is out of range",
        beacon_radio::RadioConfigError::RefDistance => "reference distance is out of range",
        beacon_radio::RadioConfigError::RefLoss => "reference loss is out of range",
        beacon_radio::RadioConfigError::NoiseFloor => "noise floor is out of range",
        beacon_radio::RadioConfigError::Threshold => "SINR threshold is out of range",
        beacon_radio::RadioConfigError::MinQuality => "minimum quality is out of range",
        beacon_radio::RadioConfigError::MaxRange => "maximum range is out of range",
    }
}

fn mac_error_message(error: beacon_mac::MacConfigError) -> &'static str {
    use beacon_mac::MacConfigError;
    match error {
        MacConfigError::Queue(_) => "queue configuration is invalid",
        MacConfigError::Backoff(_) => "backoff configuration is invalid",
        MacConfigError::Retries => "retry count is out of range",
        MacConfigError::Lifetime => "frame lifetime is out of range",
    }
}

fn route_error_message(error: beacon_route::RouteConfigError) -> &'static str {
    use beacon_route::RouteConfigError;
    match error {
        RouteConfigError::HelloInterval => "hello interval is out of range",
        RouteConfigError::Jitter => "hello jitter is out of range",
        RouteConfigError::NeighborTimeout => "neighbor timeout is out of range",
        RouteConfigError::Lifetime => "route lifetime is out of range",
        RouteConfigError::Hops => "hop limit is out of range",
        RouteConfigError::Pending => "pending capacity is out of range",
        RouteConfigError::Cache => "request cache is out of range",
        RouteConfigError::DiscoveryInterval => "discovery interval is out of range",
        RouteConfigError::Attempts => "discovery attempts are out of range",
        RouteConfigError::DataTtl => "data TTL is out of range",
        RouteConfigError::Burst => "pending burst is out of range",
    }
}

fn obstacle_error_message(error: beacon_radio::ObstacleError) -> &'static str {
    use beacon_radio::ObstacleError;
    match error {
        ObstacleError::NonFinite => "obstacle value is not finite",
        ObstacleError::Degenerate => "obstacle size is not positive",
        ObstacleError::AttenuationRange => "obstacle attenuation is out of range",
        ObstacleError::TooMany => "too many obstacles",
    }
}

fn jammer_error_message(error: beacon_radio::JammerError) -> &'static str {
    use beacon_radio::JammerError;
    match error {
        JammerError::NonFinite => "jammer value is not finite",
        JammerError::Radius => "jammer radius is invalid",
        JammerError::Power => "jammer power is out of range",
        JammerError::Window => "jammer window is inverted",
        JammerError::TooMany => "too many jammers",
    }
}

/// A located scenario error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioError {
    path: String,
    message: &'static str,
}

impl ScenarioError {
    /// Construct an error at a JSON-style path.
    pub fn new(path: impl Into<String>, message: &'static str) -> Self {
        Self {
            path: path.into(),
            message,
        }
    }

    /// Path to the offending field.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Reason.
    pub fn message(&self) -> &'static str {
        self.message
    }
}

impl std::fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "scenario error at {}: {}", self.path, self.message)
    }
}

impl std::error::Error for ScenarioError {}

/// Embedded built-in scenario documents.
pub const BUILTIN_DOCS: &[(&str, &str)] = &[
    (
        "crossroads",
        include_str!("../../../examples/crossroads.json"),
    ),
    ("line", include_str!("../../../examples/line.json")),
    (
        "partition-repair",
        include_str!("../../../examples/partition-repair.json"),
    ),
    (
        "obstacle-course",
        include_str!("../../../examples/obstacle-course.json"),
    ),
    (
        "dense-grid",
        include_str!("../../../examples/dense-grid.json"),
    ),
    ("jammer", include_str!("../../../examples/jammer.json")),
    ("star", include_str!("../../../examples/star.json")),
    (
        "moving-relay",
        include_str!("../../../examples/moving-relay.json"),
    ),
];

/// Parse all embedded built-in scenarios.
pub fn builtin_scenarios() -> Result<Vec<Scenario>, ScenarioError> {
    BUILTIN_DOCS
        .iter()
        .map(|(_, text)| Scenario::from_json_str(text))
        .collect()
}

/// Parse one built-in scenario by key, or fall back to the first.
pub fn builtin_scenario(key: &str) -> Result<Scenario, ScenarioError> {
    for (name, text) in BUILTIN_DOCS {
        if *name == key {
            return Scenario::from_json_str(text);
        }
    }
    Err(ScenarioError::new("$", "unknown built-in scenario"))
}

/// The default demo scenario.
pub fn demo_scenario() -> Result<Scenario, ScenarioError> {
    builtin_scenario("crossroads").or_else(|_| Ok(Scenario::minimal()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_core::rng::Rng;

    #[test]
    fn all_builtin_scenarios_validate_and_roundtrip() {
        let scenarios = builtin_scenarios().expect("builtins parse");
        assert_eq!(scenarios.len(), BUILTIN_DOCS.len());
        for scenario in scenarios {
            scenario.validate().unwrap();
            let text = scenario.to_json_string();
            let reparsed = Scenario::from_json_str(&text).expect("roundtrip parses");
            assert_eq!(
                reparsed, scenario,
                "roundtrip mismatch for {}",
                scenario.name
            );
        }
    }

    #[test]
    fn minimal_scenario_is_valid() {
        let scenario = Scenario::minimal();
        scenario.validate().unwrap();
        assert_eq!(scenario.nodes.len(), 2);
        assert_eq!(scenario.flows.len(), 1);
    }

    #[test]
    fn defaults_fill_missing_fields() {
        let text = r#"{"nodes":[{"id":0,"x":10,"y":10},{"id":1,"x":20,"y":20}]}"#;
        let scenario = Scenario::from_json_str(text).unwrap();
        assert_eq!(scenario.name, "Untitled");
        assert_eq!(scenario.width, 1000.0);
        assert_eq!(scenario.duration_ticks, 3000);
        assert_eq!(scenario.nodes[1].name, "N1");
        assert!(scenario.flows.is_empty());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let text = r#"{"nodes":[{"id":0,"x":10,"y":10,"wat":1}]}"#;
        let error = Scenario::from_json_str(text).unwrap_err();
        assert!(error.to_string().contains("unknown field"));
        assert!(error.path().contains("nodes[0]"));
    }

    #[test]
    fn validation_catches_bad_references_and_geometry() {
        let mut scenario = Scenario::minimal();
        scenario.flows[0].dst = 99;
        assert!(scenario.validate().is_err());
        let mut scenario = Scenario::minimal();
        scenario.nodes[0].x = 5000.0;
        assert!(scenario.validate().is_err());
        let mut scenario = Scenario::minimal();
        scenario.nodes.push(scenario.nodes[0].clone());
        assert!(scenario.validate().is_err());
        let mut scenario = Scenario::minimal();
        scenario.duration_ticks = 0;
        assert!(scenario.validate().is_err());
        let mut scenario = Scenario::minimal();
        scenario.flows[0].end_tick = 99_999;
        assert!(scenario.validate().is_err());
        let mut scenario = Scenario::minimal();
        scenario.obstacles.push(Obstacle::new(
            0,
            ObstacleShape::Rect {
                x: -10.0,
                y: 0.0,
                w: 20.0,
                h: 20.0,
            },
            5.0,
        ));
        assert!(scenario.validate().is_err());
    }

    #[test]
    fn malformed_documents_fail_cleanly() {
        let cases = [
            "",
            "null",
            "[]",
            "{}",
            r#"{"nodes":null}"#,
            r#"{"nodes":[1]}"#,
            r#"{"nodes":[{"id":0}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"duration_ticks":0}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"duration_ticks":-1}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"flows":[{"src":0,"dst":0}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"flows":[{"src":0,"dst":9}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"events":[{"at":1,"action":"cut_link","a":0,"b":0}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"events":[{"at":1,"action":"nope"}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"obstacles":[{"kind":"hex"}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"jammers":[{"x":1,"y":1,"radius":0,"power_dbm":-50}]}"#,
            r#"{"nodes":[{"id":0,"x":1,"y":1}],"radio":{"tx_power_dbm":1e99}}"#,
        ];
        for text in cases {
            assert!(
                Scenario::from_json_str(text).is_err(),
                "accepted malformed scenario {text}"
            );
        }
    }

    #[test]
    fn one_thousand_mutated_documents_never_panic() {
        let base = BUILTIN_DOCS[0].1.as_bytes();
        let mut rng = Rng::new(0x5CE_1A21);
        let alphabet = b"{}[]\",:0123456789.-eEtruefalsenull \n\t";
        let mut accepted = 0;
        for _ in 0..1000 {
            let mut bytes = base.to_vec();
            for _ in 0..(1 + rng.below(6)) {
                if bytes.is_empty() {
                    break;
                }
                let index = rng.below(bytes.len() as u64) as usize;
                match rng.below(3) {
                    0 => {
                        bytes.remove(index);
                    }
                    1 => {
                        bytes[index] = alphabet[rng.below(alphabet.len() as u64) as usize];
                    }
                    _ => {
                        bytes.truncate(index.max(1));
                    }
                }
            }
            match Scenario::from_json(&bytes) {
                Ok(scenario) => {
                    accepted += 1;
                    scenario
                        .validate()
                        .expect("accepted scenario must validate");
                }
                Err(error) => assert!(!error.message().is_empty()),
            }
        }
        assert!(accepted < 1000, "mutations must include rejected documents");
    }

    #[test]
    fn pretty_export_is_parseable() {
        let scenario = Scenario::minimal();
        let text = scenario.to_json_pretty();
        let parsed = Scenario::from_json_str(&text).unwrap();
        assert_eq!(parsed, scenario);
    }

    #[test]
    fn errors_display_paths() {
        let error = ScenarioError::new("$.nodes[1].x", "bad");
        assert!(error.to_string().contains("nodes[1].x"));
        assert_eq!(error.path(), "$.nodes[1].x");
        assert_eq!(error.message(), "bad");
    }
}
