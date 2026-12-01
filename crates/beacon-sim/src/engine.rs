//! The deterministic simulation loop: traffic, routing, MAC, radio, metrics.

use crate::metrics::{DropCause, MacTotals, Metrics, RouteTotals};
use crate::scenario::{EventAction, Scenario, ScenarioEvent};
use crate::snapshot::{
    FlowSnapshot, LinkSnapshot, MetricsSnapshot, NodeSnapshot, RecentPacket, ScenarioInfo,
    Snapshot, TransmissionSnapshot,
};
use crate::trace::{TraceEntry, TraceKind, TraceLog};
use crate::traffic::TrafficGenerator;
use beacon_core::limits::{MAX_JAMMERS, MAX_RECENT_PACKETS, MAX_TRACE_ENTRIES};
use beacon_core::ring::Ring;
use beacon_core::{NodeId, PacketClass, Tick, MAX_NODES};
use beacon_mac::{DuplicateCache, MacError, MacScheduler, Transmission, TxOutcome};
use beacon_radio::{sinr_db, InterferenceEnvironment, Jammer, JammerError, LinkGraph, NodeRadio, MIN_DBM};
use beacon_route::{
    DropReason, RouteAction, RouteDrop, RouteEntry, RouteError, RouteEvent, RouteNode, RoutePacket,
    RouteSend, RouteStats, NeighborInfo,
};
use std::collections::{BTreeMap, BTreeSet};

/// One simulation step result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepReport {
    /// Tick that completed.
    pub tick: Tick,
    /// Candidate transmissions attempted.
    pub transmissions: usize,
    /// Attempts considered successful by the MAC.
    pub successes: usize,
    /// Attempts that failed.
    pub failures: usize,
    /// Application packets delivered this tick.
    pub delivered: usize,
    /// Application packets dropped this tick.
    pub dropped: usize,
    /// Duplicate packets suppressed this tick.
    pub duplicates: usize,
    /// Whether the run is complete.
    pub finished: bool,
}

/// Stable run summary used by tests and the final report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SimSummary {
    /// Final tick.
    pub tick: Tick,
    /// Whether the run completed.
    pub finished: bool,
    /// Packets offered.
    pub offered: u64,
    /// Packets delivered.
    pub delivered: u64,
    /// Application losses, excluding duplicates.
    pub dropped: u64,
    /// Duplicates suppressed.
    pub duplicates: u64,
    /// Delivery ratio.
    pub delivery_ratio: f64,
    /// Mean latency in milliseconds.
    pub mean_latency_ms: f64,
    /// Median latency.
    pub p50_latency_ms: f64,
    /// p95 latency.
    pub p95_latency_ms: f64,
    /// p99 latency.
    pub p99_latency_ms: f64,
    /// Overall delivered throughput.
    pub throughput_per_sec: f64,
    /// MAC totals.
    pub mac: MacTotals,
    /// Routing totals.
    pub route: RouteTotals,
    /// Full trace digest.
    pub trace_hash: u64,
}

/// Simulation construction error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SimError {
    /// Scenario failed validation.
    Scenario(crate::scenario::ScenarioError),
    /// Topology could not be built.
    Topology(beacon_radio::TopologyError),
    /// MAC could not be created.
    Mac(MacError),
    /// Routing node could not be created.
    Route(RouteError),
    /// Jammer was invalid.
    Jammer(JammerError),
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SimError::Scenario(error) => write!(f, "scenario: {error}"),
            SimError::Topology(error) => write!(f, "topology: {error}"),
            SimError::Mac(error) => write!(f, "mac: {error}"),
            SimError::Route(error) => write!(f, "route: {error}"),
            SimError::Jammer(error) => write!(f, "jammer: {error}"),
        }
    }
}

impl std::error::Error for SimError {}

/// The deterministic simulator.
#[derive(Debug)]
pub struct Sim {
    scenario: Scenario,
    tick: Tick,
    finished: bool,
    radio: LinkGraph,
    mac: MacScheduler,
    routes: BTreeMap<NodeId, RouteNode>,
    traffic: TrafficGenerator,
    jammers: InterferenceEnvironment,
    alive: BTreeSet<NodeId>,
    metrics: Metrics,
    trace: TraceLog,
    events: Vec<ScenarioEvent>,
    next_event: usize,
    duplicate_caches: BTreeMap<NodeId, DuplicateCache>,
    recent_tx: Ring<TransmissionSnapshot>,
    recent_packets: Ring<RecentPacket>,
    last_report: StepReport,
}

impl Sim {
    /// Build a simulator from a validated scenario.
    pub fn new(scenario: Scenario) -> Result<Self, SimError> {
        scenario.validate().map_err(SimError::Scenario)?;
        let radios: Vec<NodeRadio> = scenario
            .nodes
            .iter()
            .map(|node| NodeRadio {
                id: node.id,
                pos: node.pos(),
                tx_power_dbm: node.tx_power_dbm,
                antenna_gain_db: node.antenna_gain_db,
                enabled: true,
            })
            .collect();
        let radio = LinkGraph::new(
            scenario.radio,
            radios,
            scenario.obstacles.clone(),
        )
        .map_err(SimError::Topology)?;
        let ids: Vec<NodeId> = scenario.nodes.iter().map(|node| node.id).collect();
        let mac = MacScheduler::new(
            scenario.mac,
            &ids,
            scenario.seed ^ 0xA5A5_5A5A_1234_9876,
        )
        .map_err(SimError::Mac)?;
        let mut routes = BTreeMap::new();
        for &id in &ids {
            routes.insert(
                id,
                RouteNode::new(id, scenario.route).map_err(SimError::Route)?,
            );
        }
        let traffic = TrafficGenerator::new(scenario.seed, &scenario.flows);
        let mut jammers = InterferenceEnvironment::new();
        for jammer in &scenario.jammers {
            jammers
                .add(*jammer, MAX_JAMMERS)
                .map_err(SimError::Jammer)?;
        }
        let mut events = scenario.events.clone();
        events.sort_by_key(|event| event.at_tick);
        let alive: BTreeSet<NodeId> = ids.iter().copied().collect();
        let mut duplicate_caches = BTreeMap::new();
        for &id in &ids {
            duplicate_caches.insert(id, DuplicateCache::new(256, 300));
        }
        Ok(Self {
            scenario,
            tick: 0,
            finished: false,
            radio,
            mac,
            routes,
            traffic,
            jammers,
            alive,
            metrics: Metrics::new(),
            trace: TraceLog::new(MAX_TRACE_ENTRIES),
            events,
            next_event: 0,
            duplicate_caches,
            recent_tx: Ring::new(MAX_RECENT_PACKETS * 2),
            recent_packets: Ring::new(MAX_RECENT_PACKETS),
            last_report: StepReport::default(),
        })
    }

    /// Scenario definition.
    pub fn scenario(&self) -> &Scenario {
        &self.scenario
    }

    /// Current tick.
    pub fn tick(&self) -> Tick {
        self.tick
    }

    /// Whether the scenario duration has elapsed.
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Metrics.
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }

    /// Trace log.
    pub fn trace(&self) -> &TraceLog {
        &self.trace
    }

    /// Last step report.
    pub fn last_report(&self) -> StepReport {
        self.last_report
    }

    /// Routing node for inspection.
    pub fn route_node(&self, id: NodeId) -> Option<&RouteNode> {
        self.routes.get(&id)
    }

    /// Active and retained route entries for a node.
    pub fn routes_for(&self, id: NodeId) -> Vec<RouteEntry> {
        self.routes
            .get(&id)
            .map(|node| node.routes())
            .unwrap_or_default()
    }

    /// Neighbour info for a node.
    pub fn neighbors_for(&self, id: NodeId) -> Vec<NeighborInfo> {
        self.routes
            .get(&id)
            .map(|node| node.neighbors())
            .unwrap_or_default()
    }

    /// Whether a node is powered.
    pub fn node_alive(&self, id: NodeId) -> bool {
        self.alive.contains(&id)
    }

    /// Number of usable radio links.
    pub fn active_links(&self) -> usize {
        self.radio.usable_link_count()
    }

    /// Mean usable link quality.
    pub fn mean_quality(&self) -> f64 {
        self.radio.mean_usable_quality()
    }

    /// Configured jammers, including runtime additions.
    pub fn jammers(&self) -> &[Jammer] {
        self.jammers.jammers()
    }

    /// Cut a link immediately and notify both endpoints.
    pub fn cut_link(&mut self, a: NodeId, b: NodeId) -> bool {
        if !self.radio.cut(a, b) {
            return false;
        }
        self.trace_scenario_event(self.tick, a, Some(b), "cut_link");
        self.notify_link_down(a, b);
        true
    }

    /// Restore a cut link.
    pub fn restore_link(&mut self, a: NodeId, b: NodeId) -> bool {
        if !self.radio.restore(a, b) {
            return false;
        }
        self.trace_scenario_event(self.tick, a, Some(b), "restore_link");
        true
    }

    /// Fail a node immediately, discarding its queues and routing state.
    pub fn fail_node(&mut self, id: NodeId) -> bool {
        if !self.alive.remove(&id) {
            return false;
        }
        let neighbors = self.radio.neighbors(id);
        self.radio.set_enabled(id, false);
        self.mac.set_enabled(id, false);
        if let Some(node) = self.routes.get_mut(&id) {
            node.reset_state();
        }
        self.trace_scenario_event(self.tick, id, None, "fail_node");
        for neighbor in neighbors {
            self.notify_link_down(id, neighbor);
        }
        true
    }

    /// Restore a failed node with empty routing and queue state.
    pub fn restore_node(&mut self, id: NodeId) -> bool {
        if self.alive.contains(&id) {
            return false;
        }
        self.alive.insert(id);
        self.radio.set_enabled(id, true);
        self.mac.set_enabled(id, true);
        if let Some(node) = self.routes.get_mut(&id) {
            node.reset_state();
        }
        self.trace_scenario_event(self.tick, id, None, "restore_node");
        true
    }

    /// Move a node and notify endpoints of any links that disappeared.
    pub fn move_node(&mut self, id: NodeId, x: f64, y: f64) -> bool {
        let before = self.radio.neighbors(id);
        if !self.radio.move_node(id, x, y) {
            return false;
        }
        let after: BTreeSet<NodeId> = self.radio.neighbors(id).into_iter().collect();
        self.trace_scenario_event(self.tick, id, None, "move_node");
        for neighbor in before {
            if !after.contains(&neighbor) {
                self.notify_link_down(id, neighbor);
            }
        }
        true
    }

    /// Add a jammer at runtime.
    pub fn add_jammer(&mut self, jammer: Jammer) -> Result<(), JammerError> {
        self.jammers.add(jammer, MAX_JAMMERS)?;
        self.trace_scenario_event(self.tick, 0, None, "add_jammer");
        Ok(())
    }

    /// Remove a jammer at runtime.
    pub fn remove_jammer(&mut self, id: u32) -> bool {
        let removed = self.jammers.remove(id);
        if removed {
            self.trace_scenario_event(self.tick, 0, None, "remove_jammer");
        }
        removed
    }

    /// Advance exactly one tick. Returns immediately when finished.
    pub fn step(&mut self) -> StepReport {
        if self.finished {
            let mut report = self.last_report;
            report.finished = true;
            return report;
        }
        self.tick = self.tick.saturating_add(1);
        let now = self.tick;
        let mut report = StepReport {
            tick: now,
            ..StepReport::default()
        };
        self.apply_due_events(now, &mut report);
        self.inject_traffic(now, &mut report);
        self.run_route_timers(now, &mut report);
        let transmissions = self.mac.begin_slot(now);
        report.transmissions = transmissions.len();
        let outcomes = self.evaluate_radio(now, &transmissions);
        for (candidate, outcome) in transmissions.iter().zip(outcomes.iter()) {
            let kind = RoutePacket::decode(candidate.payload())
                .map(|packet| packet.kind_name())
                .unwrap_or("invalid");
            self.trace.push(TraceEntry {
                tick: now,
                kind: TraceKind::Tx,
                src: candidate.src,
                dst: candidate.dst(),
                detail: kind,
                value: u32::from(candidate.frame.attempts),
            });
            if !outcome.success {
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Collision,
                    src: candidate.src,
                    dst: candidate.dst(),
                    detail: "no_decode",
                    value: 0,
                });
            }
            self.recent_tx.push(TransmissionSnapshot {
                tick: now,
                src: candidate.src,
                dst: candidate.dst(),
                success: outcome.success,
                receivers: outcome.delivered.clone(),
                kind,
                frame_id: candidate.frame_id(),
            });
        }
        let slot = self.mac.complete_slot(now, &outcomes);
        report.successes = slot.successes;
        report.failures = slot.failures;
        self.deliver_transmissions(now, &transmissions, &outcomes, &mut report);

        let route_stats = self.aggregate_route_stats();
        self.metrics.update_route(&route_stats);
        let mac_stats = self.mac.aggregate_stats();
        self.metrics.update_mac(&mac_stats);
        if now % self.scenario.sample_interval == 0 || now >= self.scenario.duration_ticks {
            self.metrics.sample(
                now,
                mac_stats.queue_depth,
                self.radio.usable_link_count(),
                self.radio.mean_usable_quality(),
            );
        }
        if now >= self.scenario.duration_ticks {
            self.finished = true;
            self.trace.push(TraceEntry {
                tick: now,
                kind: TraceKind::Event,
                src: u32::MAX,
                dst: None,
                detail: "scenario_end",
                value: self.scenario.duration_ticks.min(u64::from(u32::MAX)) as u32,
            });
        }
        report.finished = self.finished;
        self.last_report = report;
        report
    }

    /// Run until the scenario duration elapses.
    pub fn run_to_end(&mut self) {
        let mut guard = 0;
        while !self.finished && guard <= self.scenario.duration_ticks + 1 {
            self.step();
            guard += 1;
        }
    }

    /// Run for at most `ticks` steps or until finished.
    pub fn run_for(&mut self, ticks: u64) {
        for _ in 0..ticks {
            if self.finished {
                break;
            }
            self.step();
        }
    }

    /// Full trace digest.
    pub fn trace_hash(&self) -> u64 {
        self.trace.hash()
    }

    /// Retained trace entries, newest `limit` in chronological order.
    pub fn trace_entries(&self, limit: usize) -> Vec<TraceEntry> {
        self.trace.recent(limit)
    }

    /// Compact run summary.
    pub fn summary(&self) -> SimSummary {
        let seconds = if self.tick == 0 {
            0.0
        } else {
            self.tick as f64 * beacon_core::TICK_MS as f64 / 1000.0
        };
        SimSummary {
            tick: self.tick,
            finished: self.finished,
            offered: self.metrics.offered,
            delivered: self.metrics.delivered,
            dropped: self.metrics.dropped_total(),
            duplicates: self.metrics.duplicates,
            delivery_ratio: self.metrics.delivery_ratio(),
            mean_latency_ms: self.metrics.mean_latency_ms(),
            p50_latency_ms: self.metrics.p50_latency_ms(),
            p95_latency_ms: self.metrics.p95_latency_ms(),
            p99_latency_ms: self.metrics.p99_latency_ms(),
            throughput_per_sec: if seconds > 0.0 {
                self.metrics.delivered as f64 / seconds
            } else {
                0.0
            },
            mac: self.metrics.mac,
            route: self.metrics.route,
            trace_hash: self.trace.hash(),
        }
    }

    /// Snapshot for the Studio, bounded to recent history.
    pub fn snapshot(&self) -> Snapshot {
        let now = self.tick;
        let info = ScenarioInfo {
            name: self.scenario.name.clone(),
            description: self.scenario.description.clone(),
            seed: self.scenario.seed,
            width: self.scenario.width,
            height: self.scenario.height,
            duration_ticks: self.scenario.duration_ticks,
            sample_interval: self.scenario.sample_interval,
        };
        let nodes = self
            .scenario
            .nodes
            .iter()
            .map(|node| {
                let radio_node = self.radio.node(node.id);
                NodeSnapshot {
                    id: node.id,
                    name: node.name.clone(),
                    x: radio_node.map_or(node.x, |radio| radio.pos.x),
                    y: radio_node.map_or(node.y, |radio| radio.pos.y),
                    tx_power_dbm: radio_node.map_or(node.tx_power_dbm, |radio| radio.tx_power_dbm),
                    alive: self.alive.contains(&node.id),
                    queue_depth: self.mac.queue_len(node.id),
                    route_count: self
                        .routes
                        .get(&node.id)
                        .map_or(0, |route| route.table().active_len(now)),
                    neighbor_count: self
                        .routes
                        .get(&node.id)
                        .map_or(0, |route| route.neighbor_count()),
                }
            })
            .collect();
        let links = self
            .radio
            .links()
            .filter(|link| link.usable || self.radio.is_cut(link.a, link.b))
            .map(|link| LinkSnapshot {
                a: link.a,
                b: link.b,
                quality: link.quality,
                snr_db: link.snr_db,
                path_loss_db: link.path_loss_db,
                active: self.radio.is_usable(link.a, link.b),
                cut: self.radio.is_cut(link.a, link.b),
                usable: link.usable,
            })
            .collect();
        let flows = self
            .traffic
            .flows()
            .enumerate()
            .map(|(index, flow)| FlowSnapshot {
                index,
                name: flow.name.clone(),
                src: flow.src,
                dst: flow.dst,
                start_tick: flow.start_tick,
                end_tick: flow.end_tick,
                interval_ticks: flow.interval_ticks,
                payload_bytes: flow.payload_bytes,
                active: flow.start_tick <= now && now < flow.end_tick,
                next_tick: self.traffic.next_tick(index),
            })
            .collect();
        let throughput = self.metrics.instantaneous_throughput(now);
        let mac_stats = self.mac.aggregate_stats();
        let metrics = MetricsSnapshot {
            offered: self.metrics.offered,
            offered_bytes: self.metrics.offered_bytes,
            delivered: self.metrics.delivered,
            delivered_bytes: self.metrics.delivered_bytes,
            duplicates: self.metrics.duplicates,
            dropped_total: self.metrics.dropped_total(),
            delivery_ratio: self.metrics.delivery_ratio(),
            mean_latency_ms: self.metrics.mean_latency_ms(),
            p50_latency_ms: self.metrics.p50_latency_ms(),
            p95_latency_ms: self.metrics.p95_latency_ms(),
            p99_latency_ms: self.metrics.p99_latency_ms(),
            throughput_per_sec: throughput,
            queue_depth: mac_stats.queue_depth,
            active_links: self.radio.usable_link_count(),
            avg_quality: self.radio.mean_usable_quality(),
            drops: self.metrics.drops.clone(),
            route: self.metrics.route,
            mac: self.metrics.mac,
        };
        let mut history: Vec<_> = self.metrics.samples.iter().copied().collect();
        if history.len() > 240 {
            history.drain(..history.len() - 240);
        }
        Snapshot {
            tick: now,
            finished: self.finished,
            scenario: info,
            nodes,
            links,
            obstacles: self.scenario.obstacles.clone(),
            jammers: self.jammers.jammers().to_vec(),
            flows,
            metrics,
            history,
            transmissions: self.recent_tx.to_vec(),
            recent: self.recent_packets.to_vec(),
            trace: self.trace.recent(160),
            trace_hash: self.trace.hash(),
            trace_total: self.trace.total(),
        }
    }

    fn inject_traffic(&mut self, now: Tick, report: &mut StepReport) {
        let mut packets = Vec::new();
        self.traffic.advance(now, &mut packets);
        for packet in packets {
            self.metrics
                .record_generated(1, packet.payload.len() as u64);
            self.trace.push(TraceEntry {
                tick: now,
                kind: TraceKind::Traffic,
                src: packet.src,
                dst: Some(packet.dst),
                detail: "flow",
                value: packet.flow as u32,
            });
            if !self.alive.contains(&packet.src) {
                self.metrics.record_drop(DropCause::NodeFailed, 1);
                report.dropped += 1;
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Drop,
                    src: packet.src,
                    dst: Some(packet.dst),
                    detail: "node_failed",
                    value: packet.seq,
                });
                continue;
            }
            let actions = match self.routes.get_mut(&packet.src) {
                Some(node) => node.submit_data(
                    packet.dst,
                    packet.flow as u32,
                    packet.seq,
                    packet.payload,
                    now,
                ),
                None => continue,
            };
            self.dispatch_actions(packet.src, actions, now, report);
        }
    }

    fn run_route_timers(&mut self, now: Tick, report: &mut StepReport) {
        let ids: Vec<NodeId> = self.alive.iter().copied().collect();
        for id in ids {
            let actions = match self.routes.get_mut(&id) {
                Some(node) => node.tick(now),
                None => continue,
            };
            self.dispatch_actions(id, actions, now, report);
        }
    }

    fn dispatch_actions(
        &mut self,
        node: NodeId,
        actions: Vec<RouteAction>,
        now: Tick,
        report: &mut StepReport,
    ) {
        for action in actions {
            match action {
                RouteAction::Send(send) => self.dispatch_send(node, send, now, report),
                RouteAction::Deliver(delivery) => {
                    self.metrics.record_delivered(
                        delivery.created_tick,
                        now,
                        delivery.payload.len() as u64,
                    );
                    report.delivered += 1;
                    self.trace.push(TraceEntry {
                        tick: now,
                        kind: TraceKind::Deliver,
                        src: delivery.origin,
                        dst: Some(delivery.target),
                        detail: "data",
                        value: u32::from(delivery.hops),
                    });
                    self.recent_packets.push(RecentPacket {
                        tick: now,
                        src: delivery.origin,
                        dst: delivery.target,
                        flow: Some(delivery.flow),
                        seq: Some(delivery.seq),
                        hops: Some(delivery.hops),
                        kind: "data",
                        delivered: true,
                        detail: "delivered",
                    });
                }
                RouteAction::Drop(drop) => self.record_drop(drop, now, report),
                RouteAction::Event(event) => self.record_route_event(node, event),
            }
        }
    }

    fn dispatch_send(
        &mut self,
        node: NodeId,
        send: RouteSend,
        now: Tick,
        report: &mut StepReport,
    ) {
        let identity = match &send.packet {
            RoutePacket::Data(data) => Some((data.origin, data.target, data.flow, data.seq)),
            _ => None,
        };
        let kind = send.packet.kind_name();
        if let Some(dst) = send.dst {
            if !self.alive.contains(&dst) {
                if send.class == PacketClass::Data {
                    self.metrics.record_drop(DropCause::NodeFailed, 1);
                    report.dropped += 1;
                    self.note_data_drop(identity, now, "node_failed");
                }
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Drop,
                    src: node,
                    dst: Some(dst),
                    detail: "next_hop_down",
                    value: 0,
                });
                return;
            }
        }
        let bytes = match send.packet.to_bytes() {
            Ok(bytes) => bytes,
            Err(_) => {
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Drop,
                    src: node,
                    dst: send.dst,
                    detail: "encode_error",
                    value: 0,
                });
                if send.class == PacketClass::Data {
                    self.metrics.record_drop(DropCause::Invalid, 1);
                    report.dropped += 1;
                    self.note_data_drop(identity, now, "invalid");
                }
                return;
            }
        };
        match self
            .mac
            .submit(node, send.dst, send.class, bytes, now)
        {
            Ok(frame_id) => {
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Enqueue,
                    src: node,
                    dst: send.dst,
                    detail: kind,
                    value: (frame_id & u64::from(u32::MAX)) as u32,
                });
            }
            Err(error) => {
                let detail = match error {
                    MacError::QueueFull(_) => "queue_full",
                    MacError::Disabled(_) => "node_down",
                    _ => "mac_rejected",
                };
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Drop,
                    src: node,
                    dst: send.dst,
                    detail,
                    value: 0,
                });
                if send.class == PacketClass::Data {
                    let cause = if matches!(error, MacError::QueueFull(_)) {
                        DropCause::QueueFull
                    } else {
                        DropCause::NodeFailed
                    };
                    self.metrics.record_drop(cause, 1);
                    report.dropped += 1;
                    self.note_data_drop(identity, now, detail);
                }
            }
        }
    }

    fn note_data_drop(
        &mut self,
        identity: Option<(NodeId, NodeId, u32, u32)>,
        now: Tick,
        detail: &'static str,
    ) {
        if let Some((origin, target, flow, seq)) = identity {
            self.recent_packets.push(RecentPacket {
                tick: now,
                src: origin,
                dst: target,
                flow: Some(flow),
                seq: Some(seq),
                hops: None,
                kind: "data",
                delivered: false,
                detail,
            });
        }
    }

    fn record_drop(&mut self, drop: RouteDrop, now: Tick, report: &mut StepReport) {
        if drop.reason == DropReason::Duplicate {
            self.metrics.record_duplicate();
            report.duplicates += 1;
            self.trace.push(TraceEntry {
                tick: now,
                kind: TraceKind::Drop,
                src: drop.origin,
                dst: Some(drop.target),
                detail: "duplicate",
                value: drop.seq,
            });
            return;
        }
        if let Some(cause) = Metrics::map_route_drop(drop.reason) {
            self.metrics.record_drop(cause, 1);
            report.dropped += 1;
            self.trace.push(TraceEntry {
                tick: now,
                kind: TraceKind::Drop,
                src: drop.origin,
                dst: Some(drop.target),
                detail: cause.as_str(),
                value: drop.seq,
            });
            self.recent_packets.push(RecentPacket {
                tick: now,
                src: drop.origin,
                dst: drop.target,
                flow: Some(drop.flow),
                seq: Some(drop.seq),
                hops: None,
                kind: "data",
                delivered: false,
                detail: cause.as_str(),
            });
        }
    }

    fn record_route_event(&mut self, node: NodeId, event: RouteEvent) {
        let (kind, src, dst, detail, value) = match event {
            RouteEvent::NeighborUp { node: neighbor } => (
                TraceKind::Event,
                node,
                Some(neighbor),
                "neighbor_up",
                0,
            ),
            RouteEvent::NeighborDown { node: neighbor } => (
                TraceKind::Event,
                node,
                Some(neighbor),
                "neighbor_down",
                0,
            ),
            RouteEvent::RouteDiscovered {
                target,
                next_hop,
                hops,
                cost,
            } => (
                TraceKind::Rrep,
                node,
                Some(target),
                "route_discovered",
                (u64::from(hops) + u64::from(cost)).min(u64::from(u32::MAX)) as u32
                    ^ u32::from(next_hop),
            ),
            RouteEvent::RouteBroken { target, next_hop } => (
                TraceKind::Repair,
                node,
                Some(target),
                "route_broken",
                u32::from(next_hop),
            ),
            RouteEvent::RouteExpired { target } => {
                (TraceKind::Event, node, Some(target), "route_expired", 0)
            }
            RouteEvent::DiscoverySent { target } => {
                (TraceKind::Rreq, node, Some(target), "discovery", 0)
            }
            RouteEvent::ReplySent { origin } => {
                (TraceKind::Rrep, node, Some(origin), "reply", 0)
            }
            RouteEvent::ErrorSent { count } => (
                TraceKind::Rerr,
                node,
                None,
                "route_error",
                count.min(u32::MAX as usize) as u32,
            ),
            RouteEvent::PendingDropped {
                target,
                count,
                reason,
            } => (
                TraceKind::Drop,
                node,
                Some(target),
                reason.as_str(),
                count.min(u32::MAX as usize) as u32,
            ),
        };
        self.trace.push(TraceEntry {
            tick: self.tick,
            kind,
            src,
            dst,
            detail,
            value,
        });
    }

    fn evaluate_radio(&self, now: Tick, transmissions: &[Transmission]) -> Vec<TxOutcome> {
        if transmissions.is_empty() {
            return Vec::new();
        }
        let transmitting: BTreeMap<NodeId, usize> = transmissions
            .iter()
            .enumerate()
            .map(|(index, transmission)| (transmission.src, index))
            .collect();
        // receiver -> (best SINR, transmission index)
        let mut best: BTreeMap<NodeId, (f64, usize)> = BTreeMap::new();
        for (index, transmission) in transmissions.iter().enumerate() {
            if !self.alive.contains(&transmission.src) {
                continue;
            }
            let targets: Vec<NodeId> = match transmission.dst() {
                Some(dst) => vec![dst],
                None => self.radio.neighbors(transmission.src),
            };
            for receiver in targets {
                if receiver == transmission.src
                    || !self.alive.contains(&receiver)
                    || transmitting.contains_key(&receiver)
                {
                    continue;
                }
                if !self.radio.is_usable(transmission.src, receiver) {
                    continue;
                }
                let Some(budget) = self.radio.link_budget(transmission.src, receiver) else {
                    continue;
                };
                let mut interferers: Vec<f64> = Vec::new();
                for (other_index, other) in transmissions.iter().enumerate() {
                    if other_index == index || other.src == receiver || !self.alive.contains(&other.src)
                    {
                        continue;
                    }
                    if let Some(other_budget) = self.radio.link_budget(other.src, receiver) {
                        if self.radio.path_enabled(other.src, receiver) {
                            interferers.push(other_budget.rx_power_dbm);
                        }
                    }
                }
                if let Some(receiver_node) = self.radio.node(receiver) {
                    let jammer_noise = self.jammers.noise_dbm_at(receiver_node.pos, now);
                    if jammer_noise > MIN_DBM {
                        interferers.push(jammer_noise);
                    }
                }
                let sinr = sinr_db(
                    budget.rx_power_dbm,
                    self.scenario.radio.noise_floor_dbm,
                    &interferers,
                );
                if sinr < self.scenario.radio.sinr_threshold_db {
                    continue;
                }
                match best.get(&receiver).copied() {
                    Some((best_sinr, best_index))
                        if best_sinr > sinr
                            || (best_sinr == sinr && best_index <= index) => {}
                    _ => {
                        best.insert(receiver, (sinr, index));
                    }
                }
            }
        }
        let mut delivered: Vec<Vec<NodeId>> = vec![Vec::new(); transmissions.len()];
        for (receiver, (_, index)) in best {
            delivered[index].push(receiver);
        }
        transmissions
            .iter()
            .enumerate()
            .map(|(index, transmission)| {
                let mut receivers = delivered[index].clone();
                receivers.sort_unstable();
                receivers.dedup();
                match transmission.dst() {
                    None => TxOutcome::broadcast(transmission.src, receivers),
                    Some(dst) => {
                        if receivers.contains(&dst) {
                            TxOutcome::unicast(transmission.src, dst)
                        } else {
                            TxOutcome::failed(transmission.src)
                        }
                    }
                }
            })
            .collect()
    }

    fn deliver_transmissions(
        &mut self,
        now: Tick,
        transmissions: &[Transmission],
        outcomes: &[TxOutcome],
        report: &mut StepReport,
    ) {
        for (transmission, outcome) in transmissions.iter().zip(outcomes.iter()) {
            if outcome.delivered.is_empty() {
                continue;
            }
            let packet = match RoutePacket::decode(transmission.payload()) {
                Ok(packet) => packet,
                Err(_) => {
                    self.trace.push(TraceEntry {
                        tick: now,
                        kind: TraceKind::Drop,
                        src: transmission.src,
                        dst: transmission.dst(),
                        detail: "invalid_frame",
                        value: 0,
                    });
                    continue;
                }
            };
            let kind = packet.kind_name();
            for receiver in &outcome.delivered {
                if !self.alive.contains(receiver) {
                    continue;
                }
                let duplicate = self
                    .duplicate_caches
                    .get_mut(receiver)
                    .is_some_and(|cache| {
                        cache.check_and_insert(transmission.src, transmission.frame_id(), now)
                    });
                if duplicate {
                    continue;
                }
                self.trace.push(TraceEntry {
                    tick: now,
                    kind: TraceKind::Rx,
                    src: transmission.src,
                    dst: Some(*receiver),
                    detail: kind,
                    value: transmission.frame.payload_len().min(u32::MAX as usize) as u32,
                });
                let cost = self
                    .radio
                    .link_cost(transmission.src, *receiver)
                    .unwrap_or(100);
                let actions = match self.routes.get_mut(receiver) {
                    Some(node) => node.on_packet(transmission.src, packet.clone(), now, cost),
                    None => continue,
                };
                self.dispatch_actions(*receiver, actions, now, report);
            }
        }
    }

    fn apply_due_events(&mut self, now: Tick, report: &mut StepReport) {
        while let Some(event) = self.events.get(self.next_event).cloned() {
            if event.at_tick > now {
                break;
            }
            self.next_event += 1;
            self.apply_event(event, report);
        }
    }

    fn apply_event(&mut self, event: ScenarioEvent, report: &mut StepReport) {
        match event.action {
            EventAction::CutLink { a, b } => {
                let _ = self.cut_link(a, b);
            }
            EventAction::RestoreLink { a, b } => {
                let _ = self.restore_link(a, b);
            }
            EventAction::FailNode { node } => {
                let _ = self.fail_node(node);
            }
            EventAction::RestoreNode { node } => {
                let _ = self.restore_node(node);
            }
            EventAction::MoveNode { node, x, y } => {
                let _ = self.move_node(node, x, y);
            }
        }
        let _ = report;
    }

    fn notify_link_down(&mut self, a: NodeId, b: NodeId) {
        let now = self.tick;
        let mut dummy = StepReport {
            tick: now,
            ..StepReport::default()
        };
        if let Some(node) = self.routes.get_mut(&a) {
            let actions = node.on_neighbor_down(b, now);
            self.dispatch_actions(a, actions, now, &mut dummy);
        }
        if let Some(node) = self.routes.get_mut(&b) {
            let actions = node.on_neighbor_down(a, now);
            self.dispatch_actions(b, actions, now, &mut dummy);
        }
    }

    fn trace_scenario_event(
        &mut self,
        tick: Tick,
        src: NodeId,
        dst: Option<NodeId>,
        detail: &'static str,
    ) {
        self.trace.push(TraceEntry {
            tick,
            kind: TraceKind::Event,
            src,
            dst,
            detail,
            value: 0,
        });
    }

    fn aggregate_route_stats(&self) -> RouteStats {
        let mut total = RouteStats::default();
        for node in self.routes.values() {
            total.merge(&node.stats());
        }
        total
    }
}

/// Number of nodes in the simulation, capped by the shared limit.
pub const fn max_nodes() -> usize {
    MAX_NODES
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::{FlowSpec, NodeSpec};
    use beacon_radio::RadioConfig;

    fn tiny() -> Scenario {
        let mut radio = RadioConfig::default();
        radio.tx_power_dbm = 20.0;
        Scenario {
            name: "tiny".into(),
            description: "two nodes".into(),
            seed: 11,
            width: 800.0,
            height: 600.0,
            duration_ticks: 400,
            sample_interval: 20,
            radio,
            mac: beacon_mac::MacConfig::default(),
            route: beacon_route::RouteConfig::default(),
            nodes: vec![
                NodeSpec::new(0, "A", 250.0, 300.0),
                NodeSpec::new(1, "B", 430.0, 300.0),
            ],
            obstacles: vec![],
            flows: vec![FlowSpec {
                name: None,
                src: 0,
                dst: 1,
                start_tick: 20,
                end_tick: 350,
                interval_ticks: 40,
                payload_bytes: 32,
            }],
            jammers: vec![],
            events: vec![],
        }
    }

    #[test]
    fn step_is_bounded_and_finishes() {
        let mut sim = Sim::new(tiny()).unwrap();
        for _ in 0..500 {
            if sim.finished() {
                break;
            }
            sim.step();
        }
        assert!(sim.finished());
        assert_eq!(sim.tick(), 400);
        let summary = sim.summary();
        assert!(summary.finished);
        assert!(summary.offered > 0);
        assert_eq!(summary.tick, 400);
        let repeat = sim.step();
        assert!(repeat.finished);
    }

    #[test]
    fn snapshot_has_nodes_links_and_metrics() {
        let mut sim = Sim::new(tiny()).unwrap();
        sim.run_for(100);
        let snapshot = sim.snapshot();
        assert_eq!(snapshot.nodes.len(), 2);
        assert!(!snapshot.links.is_empty());
        assert_eq!(snapshot.scenario.name, "tiny");
        assert!(snapshot.tick >= 100);
        assert!(snapshot.metrics.offered > 0);
        assert!(!snapshot.nodes[0].name.is_empty());
    }

    #[test]
    fn cut_and_restore_are_idempotent() {
        let mut sim = Sim::new(tiny()).unwrap();
        assert!(sim.cut_link(0, 1));
        assert!(!sim.cut_link(0, 1));
        assert!(sim.restore_link(0, 1));
        assert!(!sim.restore_link(0, 1));
        assert!(sim.fail_node(1));
        assert!(!sim.fail_node(1));
        assert!(sim.restore_node(1));
        assert!(!sim.restore_node(1));
        assert!(sim.move_node(0, 100.0, 100.0));
        assert!(!sim.move_node(99, 0.0, 0.0));
    }

    #[test]
    fn invalid_scenarios_are_rejected() {
        let mut scenario = tiny();
        scenario.width = 10.0;
        assert!(matches!(Sim::new(scenario).unwrap_err(), SimError::Scenario(_)));
        let mut scenario = tiny();
        scenario.nodes[0].id = 99;
        assert!(Sim::new(scenario).is_err());
    }

    #[test]
    fn summary_is_deterministic() {
        let mut a = Sim::new(tiny()).unwrap();
        let mut b = Sim::new(tiny()).unwrap();
        a.run_for(150);
        b.run_for(150);
        assert_eq!(a.summary(), b.summary());
        assert_eq!(a.trace_hash(), b.trace_hash());
        let mut scenario = tiny();
        scenario.seed = 12;
        let mut c = Sim::new(scenario).unwrap();
        c.run_for(150);
        assert_ne!(a.trace_hash(), c.trace_hash());
    }
}
