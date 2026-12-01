//! Read-only snapshots handed to the Studio.

use crate::metrics::{DropCause, MacTotals, MetricSample, RouteTotals};
use crate::trace::TraceEntry;
use beacon_core::{NodeId, Tick};
use beacon_radio::{Jammer, Obstacle};
use std::collections::BTreeMap;

/// Scenario identity and dimensions.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioInfo {
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Seed.
    pub seed: u64,
    /// Map width.
    pub width: f64,
    /// Map height.
    pub height: f64,
    /// Duration in ticks.
    pub duration_ticks: u64,
    /// Metric sample interval.
    pub sample_interval: u64,
}

/// Node state for the map and side panels.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeSnapshot {
    /// Node id.
    pub id: NodeId,
    /// Display name.
    pub name: String,
    /// X position.
    pub x: f64,
    /// Y position.
    pub y: f64,
    /// Transmit power.
    pub tx_power_dbm: f64,
    /// Whether the node is powered.
    pub alive: bool,
    /// Combined MAC queue depth.
    pub queue_depth: usize,
    /// Active route entries.
    pub route_count: usize,
    /// Live neighbours.
    pub neighbor_count: usize,
}

/// One radio link.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkSnapshot {
    /// Lower node id.
    pub a: NodeId,
    /// Higher node id.
    pub b: NodeId,
    /// Static quality in `[0, 1]`.
    pub quality: f64,
    /// Single-transmitter SNR in dB.
    pub snr_db: f64,
    /// Path loss including obstacles.
    pub path_loss_db: f64,
    /// Whether the link can currently carry frames.
    pub active: bool,
    /// Whether a manual cut is applied.
    pub cut: bool,
    /// Whether the static radio budget supports the link.
    pub usable: bool,
}

/// Traffic flow state.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowSnapshot {
    /// Flow index.
    pub index: usize,
    /// Optional name.
    pub name: Option<String>,
    /// Source.
    pub src: NodeId,
    /// Destination.
    pub dst: NodeId,
    /// Start tick.
    pub start_tick: u64,
    /// End tick.
    pub end_tick: u64,
    /// Interval.
    pub interval_ticks: u64,
    /// Payload size.
    pub payload_bytes: usize,
    /// Active at the snapshot tick.
    pub active: bool,
    /// Next scheduled packet, if any.
    pub next_tick: Option<u64>,
}

/// A transmission from the most recent slots, used for packet animation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransmissionSnapshot {
    /// Tick of the attempt.
    pub tick: Tick,
    /// Transmitter.
    pub src: NodeId,
    /// Intended destination, `None` for broadcast.
    pub dst: Option<NodeId>,
    /// Whether the MAC considered the attempt successful.
    pub success: bool,
    /// Receivers that decoded the frame.
    pub receivers: Vec<NodeId>,
    /// Packet kind.
    pub kind: &'static str,
    /// Frame identifier.
    pub frame_id: u64,
}

/// A recently delivered or dropped application packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentPacket {
    /// Tick.
    pub tick: Tick,
    /// Source.
    pub src: NodeId,
    /// Destination.
    pub dst: NodeId,
    /// Flow index, if data.
    pub flow: Option<u32>,
    /// Flow sequence, if data.
    pub seq: Option<u32>,
    /// Hops traversed, if delivered.
    pub hops: Option<u16>,
    /// Packet kind label.
    pub kind: &'static str,
    /// Whether it was delivered.
    pub delivered: bool,
    /// Static reason/detail.
    pub detail: &'static str,
}

/// Metrics copy for the dashboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetricsSnapshot {
    /// Offered packets.
    pub offered: u64,
    /// Offered bytes.
    pub offered_bytes: u64,
    /// Delivered packets.
    pub delivered: u64,
    /// Delivered bytes.
    pub delivered_bytes: u64,
    /// Suppressed duplicates.
    pub duplicates: u64,
    /// Total application losses.
    pub dropped_total: u64,
    /// Delivery ratio.
    pub delivery_ratio: f64,
    /// Mean latency.
    pub mean_latency_ms: f64,
    /// p50 latency.
    pub p50_latency_ms: f64,
    /// p95 latency.
    pub p95_latency_ms: f64,
    /// p99 latency.
    pub p99_latency_ms: f64,
    /// Last window throughput.
    pub throughput_per_sec: f64,
    /// MAC queue depth.
    pub queue_depth: usize,
    /// Active link count.
    pub active_links: usize,
    /// Mean usable link quality.
    pub avg_quality: f64,
    /// Application drops by cause.
    pub drops: BTreeMap<DropCause, u64>,
    /// Route counters.
    pub route: RouteTotals,
    /// MAC counters.
    pub mac: MacTotals,
}

/// Full Studio snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Simulation tick.
    pub tick: Tick,
    /// Whether the run ended.
    pub finished: bool,
    /// Scenario info.
    pub scenario: ScenarioInfo,
    /// Nodes.
    pub nodes: Vec<NodeSnapshot>,
    /// Links.
    pub links: Vec<LinkSnapshot>,
    /// Obstacles.
    pub obstacles: Vec<Obstacle>,
    /// Jammers.
    pub jammers: Vec<Jammer>,
    /// Flows.
    pub flows: Vec<FlowSnapshot>,
    /// Metrics.
    pub metrics: MetricsSnapshot,
    /// Recent chart samples.
    pub history: Vec<MetricSample>,
    /// Recent transmissions.
    pub transmissions: Vec<TransmissionSnapshot>,
    /// Recent application packets.
    pub recent: Vec<RecentPacket>,
    /// Recent trace records.
    pub trace: Vec<TraceEntry>,
    /// Digest of the full trace sequence.
    pub trace_hash: u64,
    /// Total trace records produced.
    pub trace_total: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_are_cloneable_and_comparable() {
        let snapshot = Snapshot {
            tick: 5,
            finished: false,
            scenario: ScenarioInfo {
                name: "x".into(),
                description: "y".into(),
                seed: 1,
                width: 10.0,
                height: 10.0,
                duration_ticks: 100,
                sample_interval: 10,
            },
            nodes: vec![],
            links: vec![],
            obstacles: vec![],
            jammers: vec![],
            flows: vec![],
            metrics: MetricsSnapshot::default(),
            history: vec![],
            transmissions: vec![],
            recent: vec![],
            trace: vec![],
            trace_hash: 7,
            trace_total: 0,
        };
        assert_eq!(snapshot.clone(), snapshot);
        assert_eq!(snapshot.metrics.delivered, 0);
    }
}
