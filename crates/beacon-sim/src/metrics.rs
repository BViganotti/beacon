//! Counters, latency histograms, windowed samples and throughput metrics.

use beacon_core::limits::MAX_METRIC_SAMPLES;
use beacon_core::ring::Ring;
use beacon_core::stats::{ratio, Histogram};
use beacon_core::{NodeId, Tick, TICK_MS};
use beacon_mac::MacNodeStats;
use beacon_route::RouteStats;
use std::collections::BTreeMap;

/// Reasons an application packet or frame was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DropCause {
    /// No route and no pending capacity.
    NoRoute,
    /// Pending buffer full at the origin.
    PendingFull,
    /// Discovery attempts exhausted.
    DiscoveryFailed,
    /// Data hop budget expired.
    HopLimit,
    /// A forwarding loop was detected.
    Loop,
    /// Invalid application packet.
    Invalid,
    /// MAC queue overflow.
    QueueFull,
    /// MAC retries exhausted.
    RetryExceeded,
    /// MAC frame lifetime expired.
    FrameExpired,
    /// Frames discarded when a node failed.
    NodeFailed,
    /// Packet delayed beyond the scenario end.
    ScenarioEnd,
}

impl DropCause {
    /// Stable lower-case label.
    pub fn as_str(self) -> &'static str {
        match self {
            DropCause::NoRoute => "no_route",
            DropCause::PendingFull => "pending_full",
            DropCause::DiscoveryFailed => "discovery_failed",
            DropCause::HopLimit => "hop_limit",
            DropCause::Loop => "loop",
            DropCause::Invalid => "invalid",
            DropCause::QueueFull => "queue_full",
            DropCause::RetryExceeded => "retry_exceeded",
            DropCause::FrameExpired => "frame_expired",
            DropCause::NodeFailed => "node_failed",
            DropCause::ScenarioEnd => "scenario_end",
        }
    }
}

/// Cumulative routing counters mirrored from the routing nodes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteTotals {
    /// Route requests originated.
    pub rreq_sent: u64,
    /// Route requests forwarded.
    pub rreq_forwarded: u64,
    /// Route replies originated.
    pub rrep_sent: u64,
    /// Route replies forwarded.
    pub rrep_forwarded: u64,
    /// Route errors originated.
    pub rerr_sent: u64,
    /// Route errors forwarded.
    pub rerr_forwarded: u64,
    /// Data packets originated.
    pub data_sent: u64,
    /// Data packets forwarded.
    pub data_forwarded: u64,
    /// Data packets delivered by routing.
    pub data_delivered: u64,
    /// Data packets dropped by routing.
    pub data_dropped: u64,
    /// Duplicates suppressed.
    pub duplicates: u64,
    /// Successful discoveries.
    pub discoveries: u64,
    /// Routes invalidated by failures.
    pub repairs: u64,
    /// Routes removed after expiry.
    pub expirations: u64,
    /// Pending packets released after discovery.
    pub pending_flushed: u64,
    /// Pending packets abandoned after discovery attempts.
    pub discovery_failures: u64,
}

/// Cumulative MAC counters mirrored from the scheduler.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MacTotals {
    /// Transmission attempts.
    pub attempts: u64,
    /// Successful attempts.
    pub successes: u64,
    /// Failed attempts (collisions or missing acknowledgements).
    pub failed_attempts: u64,
    /// Frames dropped after retries.
    pub retry_drops: u64,
    /// Frames dropped after expiry.
    pub expired_drops: u64,
    /// Frames rejected by full queues.
    pub queue_drops: u64,
    /// Frames discarded when a node was disabled.
    pub disabled_drops: u64,
    /// Highest queue depth observed.
    pub max_queue_depth: usize,
    /// Current combined queue depth.
    pub queue_depth: usize,
}

/// One chart sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MetricSample {
    /// Tick at which the sample was taken.
    pub tick: Tick,
    /// Packets offered during the window.
    pub window_offered: u64,
    /// Packets delivered during the window.
    pub window_delivered: u64,
    /// Packets dropped during the window.
    pub window_dropped: u64,
    /// Cumulative delivered count.
    pub delivered_total: u64,
    /// Cumulative offered count.
    pub offered_total: u64,
    /// Delivered throughput in packets per second.
    pub throughput_per_sec: f64,
    /// Mean latency in milliseconds during the window.
    pub latency_mean_ms: f64,
    /// 95th percentile latency in milliseconds during the window.
    pub latency_p95_ms: f64,
    /// Combined MAC queue depth gauge.
    pub queue_depth: usize,
    /// Number of usable radio links.
    pub active_links: usize,
    /// Mean usable link quality.
    pub avg_quality: f64,
}

/// Aggregated metrics for one simulation.
#[derive(Clone, Debug)]
pub struct Metrics {
    /// Application packets offered for routing.
    pub offered: u64,
    /// Application bytes offered.
    pub offered_bytes: u64,
    /// Application packets delivered.
    pub delivered: u64,
    /// Application bytes delivered.
    pub delivered_bytes: u64,
    /// Duplicate data packets suppressed at destinations.
    pub duplicates: u64,
    /// Application losses by cause.
    pub drops: BTreeMap<DropCause, u64>,
    /// Cumulative route counters.
    pub route: RouteTotals,
    /// Cumulative MAC counters.
    pub mac: MacTotals,
    /// Cumulative latency histogram in ticks.
    pub latency: Histogram,
    /// Most recent retained samples.
    pub samples: Ring<MetricSample>,
    window_offered: u64,
    window_delivered: u64,
    window_dropped: u64,
    window_bytes: u64,
    window_latency: Histogram,
    last_sample_tick: Tick,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    /// Empty metrics retaining up to [`MAX_METRIC_SAMPLES`] chart samples.
    pub fn new() -> Self {
        Self {
            offered: 0,
            offered_bytes: 0,
            delivered: 0,
            delivered_bytes: 0,
            duplicates: 0,
            drops: BTreeMap::new(),
            route: RouteTotals::default(),
            mac: MacTotals::default(),
            latency: Histogram::new(),
            samples: Ring::new(MAX_METRIC_SAMPLES),
            window_offered: 0,
            window_delivered: 0,
            window_dropped: 0,
            window_bytes: 0,
            window_latency: Histogram::new(),
            last_sample_tick: 0,
        }
    }

    /// Record application packets injected by traffic.
    pub fn record_generated(&mut self, packets: u64, bytes: u64) {
        self.offered = self.offered.saturating_add(packets);
        self.offered_bytes = self.offered_bytes.saturating_add(bytes);
        self.window_offered = self.window_offered.saturating_add(packets);
    }

    /// Record a delivery and its end-to-end latency in ticks.
    pub fn record_delivered(&mut self, created_tick: Tick, now: Tick, bytes: u64) {
        let latency = now.saturating_sub(created_tick);
        self.latency.record(latency);
        self.window_latency.record(latency);
        self.delivered = self.delivered.saturating_add(1);
        self.delivered_bytes = self.delivered_bytes.saturating_add(bytes);
        self.window_delivered = self.window_delivered.saturating_add(1);
        self.window_bytes = self.window_bytes.saturating_add(bytes);
    }

    /// Record a duplicate suppression.
    pub fn record_duplicate(&mut self) {
        self.duplicates = self.duplicates.saturating_add(1);
    }

    /// Record an application loss.
    pub fn record_drop(&mut self, cause: DropCause, count: u64) {
        let entry = self.drops.entry(cause).or_insert(0);
        *entry = entry.saturating_add(count);
        self.window_dropped = self.window_dropped.saturating_add(count);
    }

    /// Mirror cumulative route counters.
    pub fn update_route(&mut self, stats: &RouteStats) {
        self.route = RouteTotals {
            rreq_sent: stats.rreq_sent,
            rreq_forwarded: stats.rreq_forwarded,
            rrep_sent: stats.rrep_sent,
            rrep_forwarded: stats.rrep_forwarded,
            rerr_sent: stats.rerr_sent,
            rerr_forwarded: stats.rerr_forwarded,
            data_sent: stats.data_sent,
            data_forwarded: stats.data_forwarded,
            data_delivered: stats.data_delivered,
            data_dropped: stats.data_dropped,
            duplicates: stats.duplicates,
            discoveries: stats.route_discoveries,
            repairs: stats.route_repairs,
            expirations: stats.route_expirations,
            pending_flushed: stats.pending_flushed,
            discovery_failures: stats.discovery_failures,
        };
    }

    /// Mirror cumulative MAC counters from an aggregate node snapshot.
    pub fn update_mac(&mut self, stats: &MacNodeStats) {
        self.mac = MacTotals {
            attempts: stats.attempts,
            successes: stats.successes,
            failed_attempts: stats.failed_attempts,
            retry_drops: stats.retry_drops,
            expired_drops: stats.expired_drops,
            queue_drops: stats.full_drops,
            disabled_drops: stats.disabled_drops,
            max_queue_depth: stats.max_queue_depth,
            queue_depth: stats.queue_depth,
        };
    }

    /// Total application losses, excluding suppressed duplicates.
    pub fn dropped_total(&self) -> u64 {
        self.drops.values().sum()
    }

    /// Delivery ratio in `[0, 1]`.
    pub fn delivery_ratio(&self) -> f64 {
        ratio(self.delivered, self.offered)
    }

    /// Cumulative mean latency in milliseconds.
    pub fn mean_latency_ms(&self) -> f64 {
        self.latency.mean() * TICK_MS as f64
    }

    /// Cumulative p95 latency in milliseconds.
    pub fn p95_latency_ms(&self) -> f64 {
        self.latency.percentile(0.95).unwrap_or(0) as f64 * TICK_MS as f64
    }

    /// Cumulative p50 latency in milliseconds.
    pub fn p50_latency_ms(&self) -> f64 {
        self.latency.percentile(0.5).unwrap_or(0) as f64 * TICK_MS as f64
    }

    /// Cumulative p99 latency in milliseconds.
    pub fn p99_latency_ms(&self) -> f64 {
        self.latency.percentile(0.99).unwrap_or(0) as f64 * TICK_MS as f64
    }

    /// Current window delivered throughput in packets per second, computed
    /// against the elapsed ticks since the previous sample.
    pub fn instantaneous_throughput(&self, now: Tick) -> f64 {
        let ticks = now.saturating_sub(self.last_sample_tick).max(1);
        self.window_delivered as f64 / (ticks as f64 * TICK_MS as f64 / 1000.0)
    }

    /// Take a chart sample and reset the windowed counters. The gauge values
    /// are supplied by the simulator.
    pub fn sample(
        &mut self,
        now: Tick,
        queue_depth: usize,
        active_links: usize,
        avg_quality: f64,
    ) -> MetricSample {
        let ticks = now.saturating_sub(self.last_sample_tick).max(1);
        let latency_mean = self.window_latency.mean() * TICK_MS as f64;
        let latency_p95 = self.window_latency.percentile(0.95).unwrap_or(0) as f64 * TICK_MS as f64;
        let throughput = self.window_delivered as f64 / (ticks as f64 * TICK_MS as f64 / 1000.0);
        let sample = MetricSample {
            tick: now,
            window_offered: self.window_offered,
            window_delivered: self.window_delivered,
            window_dropped: self.window_dropped,
            delivered_total: self.delivered,
            offered_total: self.offered,
            throughput_per_sec: throughput,
            latency_mean_ms: latency_mean,
            latency_p95_ms: latency_p95,
            queue_depth,
            active_links,
            avg_quality,
        };
        self.samples.push(sample);
        self.last_sample_tick = now;
        self.window_offered = 0;
        self.window_delivered = 0;
        self.window_dropped = 0;
        self.window_bytes = 0;
        self.window_latency.clear();
        sample
    }

    /// Bytes delivered in the last window.
    pub fn window_bytes(&self) -> u64 {
        self.window_bytes
    }

    /// Drop count for one cause.
    pub fn drop_count(&self, cause: DropCause) -> u64 {
        self.drops.get(&cause).copied().unwrap_or(0)
    }

    /// Node-level label for a data drop, for trace detail.
    pub fn drop_label(cause: DropCause) -> &'static str {
        cause.as_str()
    }

    /// Convenience mapping from a routing drop reason.
    pub fn map_route_drop(reason: beacon_route::DropReason) -> Option<DropCause> {
        use beacon_route::DropReason;
        match reason {
            DropReason::NoRoute => Some(DropCause::NoRoute),
            DropReason::PendingFull => Some(DropCause::PendingFull),
            DropReason::DiscoveryFailed => Some(DropCause::DiscoveryFailed),
            DropReason::HopLimit => Some(DropCause::HopLimit),
            DropReason::Loop => Some(DropCause::Loop),
            DropReason::Invalid => Some(DropCause::Invalid),
            DropReason::Duplicate => None,
        }
    }
}

/// Availability of a node in a metrics snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeHealth {
    /// Delivering and forwarding.
    Up,
    /// Failed by scenario event or UI action.
    Down,
}

/// Per-node gauges copied for the Studio snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeGauge {
    /// Node id.
    pub id: NodeId,
    /// Queue depth.
    pub queue_depth: usize,
    /// Active routes.
    pub route_count: usize,
    /// Live neighbours.
    pub neighbor_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_and_ratios() {
        let mut metrics = Metrics::new();
        metrics.record_generated(10, 1000);
        metrics.record_delivered(10, 30, 80);
        metrics.record_delivered(20, 30, 80);
        metrics.record_drop(DropCause::NoRoute, 1);
        metrics.record_drop(DropCause::NoRoute, 2);
        metrics.record_drop(DropCause::QueueFull, 1);
        metrics.record_duplicate();
        assert_eq!(metrics.offered, 10);
        assert_eq!(metrics.delivered, 2);
        assert_eq!(metrics.delivered_bytes, 160);
        assert_eq!(metrics.dropped_total(), 4);
        assert_eq!(metrics.drop_count(DropCause::NoRoute), 3);
        assert!((metrics.delivery_ratio() - 0.2).abs() < 1e-9);
        assert!((metrics.mean_latency_ms() - 150.0).abs() < 1e-9);
        assert_eq!(metrics.duplicates, 1);
    }

    #[test]
    fn samples_reset_windows_and_track_gauges() {
        let mut metrics = Metrics::new();
        metrics.record_generated(5, 100);
        metrics.record_delivered(0, 25, 64);
        let sample = metrics.sample(100, 7, 12, 0.8);
        assert_eq!(sample.tick, 100);
        assert_eq!(sample.window_offered, 5);
        assert_eq!(sample.window_delivered, 1);
        assert_eq!(sample.delivered_total, 1);
        assert_eq!(sample.offered_total, 5);
        assert_eq!(sample.queue_depth, 7);
        assert_eq!(sample.active_links, 12);
        assert!((sample.avg_quality - 0.8).abs() < 1e-9);
        // 1 packet over 1 second (100 ticks * 10 ms) = 1 pkt/s.
        assert!((sample.throughput_per_sec - 1.0).abs() < 1e-9);
        assert!((sample.latency_mean_ms - 250.0).abs() < 1e-9);
        let next = metrics.sample(200, 3, 10, 0.5);
        assert_eq!(next.window_offered, 0);
        assert_eq!(next.window_delivered, 0);
        assert_eq!(metrics.samples.len(), 2);
    }

    #[test]
    fn history_is_bounded() {
        let mut metrics = Metrics::new();
        for tick in 0..(MAX_METRIC_SAMPLES as u64 + 200) {
            metrics.sample(tick, 0, 0, 0.0);
        }
        assert_eq!(metrics.samples.len(), MAX_METRIC_SAMPLES);
        assert_eq!(
            metrics.samples.back().map(|s| s.tick),
            Some(MAX_METRIC_SAMPLES as u64 + 199)
        );
    }

    #[test]
    fn update_counters_from_layers() {
        let mut metrics = Metrics::new();
        let route = RouteStats {
            rreq_sent: 3,
            rreq_forwarded: 4,
            rrep_sent: 1,
            rrep_forwarded: 2,
            rerr_sent: 5,
            rerr_forwarded: 6,
            data_sent: 7,
            data_forwarded: 8,
            data_delivered: 9,
            data_dropped: 2,
            duplicates: 1,
            route_discoveries: 3,
            route_repairs: 2,
            route_expirations: 1,
            neighbor_timeouts: 4,
            table_ignores: 2,
            pending_queued: 6,
            pending_flushed: 5,
            discovery_failures: 1,
        };
        metrics.update_route(&route);
        assert_eq!(metrics.route.rreq_sent, 3);
        assert_eq!(metrics.route.repairs, 2);
        let mac = MacNodeStats {
            attempts: 20,
            successes: 15,
            failed_attempts: 5,
            retry_drops: 2,
            expired_drops: 1,
            full_drops: 4,
            disabled_drops: 1,
            queue_depth: 3,
            max_queue_depth: 9,
            ..MacNodeStats::default()
        };
        metrics.update_mac(&mac);
        assert_eq!(metrics.mac.attempts, 20);
        assert_eq!(metrics.mac.queue_drops, 4);
        assert_eq!(metrics.mac.max_queue_depth, 9);
    }

    #[test]
    fn drop_causes_map_and_label() {
        assert_eq!(
            Metrics::map_route_drop(beacon_route::DropReason::NoRoute),
            Some(DropCause::NoRoute)
        );
        assert_eq!(
            Metrics::map_route_drop(beacon_route::DropReason::Duplicate),
            None
        );
        assert_eq!(DropCause::RetryExceeded.as_str(), "retry_exceeded");
        assert!(Metrics::drop_label(DropCause::NoRoute).contains("route"));
    }

    #[test]
    fn latency_percentiles_are_ms() {
        let mut metrics = Metrics::new();
        for _ in 0..100 {
            metrics.record_delivered(0, 10, 1);
        }
        assert!((metrics.mean_latency_ms() - 100.0).abs() < 1e-9);
        assert!((metrics.p50_latency_ms() - 100.0).abs() < 1e-9);
        assert!((metrics.p95_latency_ms() - 100.0).abs() < 1e-9);
        assert!((metrics.p99_latency_ms() - 100.0).abs() < 1e-9);
        assert!(metrics.instantaneous_throughput(10) > 0.0);
    }
}
