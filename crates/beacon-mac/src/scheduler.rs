//! Deterministic per-slot MAC scheduler.
//!
//! The scheduler owns queues, backoff state and retry bookkeeping. The
//! simulator owns the radio: it receives the candidate transmissions from
//! [`MacScheduler::begin_slot`] and reports which receivers decoded each frame
//! to [`MacScheduler::complete_slot`]. This keeps the MAC independent of the
//! propagation crate and makes slot outcomes easy to test.

use super::backoff::{Backoff, BackoffConfig, BackoffConfigError};
use super::frame::{Frame, FrameError};
use super::queue::{MacQueue, QueueConfig, QueueConfigError};
use beacon_core::rng::Rng;
use beacon_core::{NodeId, PacketClass, Tick, MAX_NODES};
use std::collections::{BTreeMap, BTreeSet};

/// MAC configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacConfig {
    /// Per-node queue capacities.
    pub queue: QueueConfig,
    /// Backoff bounds.
    pub backoff: BackoffConfig,
    /// Maximum transmission attempts per frame, including the first.
    pub max_retries: u8,
    /// Frame lifetime in ticks.
    pub frame_ttl_ticks: u64,
}

impl Default for MacConfig {
    fn default() -> Self {
        Self {
            queue: QueueConfig::default(),
            backoff: BackoffConfig::default(),
            max_retries: 5,
            frame_ttl_ticks: 200,
        }
    }
}

impl MacConfig {
    /// Validate every MAC parameter.
    pub fn validate(&self) -> Result<(), MacConfigError> {
        self.queue.validate().map_err(MacConfigError::Queue)?;
        self.backoff
            .validate()
            .map_err(MacConfigError::Backoff)?;
        if self.max_retries == 0 || self.max_retries > 16 {
            return Err(MacConfigError::Retries);
        }
        if self.frame_ttl_ticks == 0 || self.frame_ttl_ticks > 100_000 {
            return Err(MacConfigError::Lifetime);
        }
        Ok(())
    }
}

/// MAC configuration error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacConfigError {
    /// Queue configuration invalid.
    Queue(QueueConfigError),
    /// Backoff configuration invalid.
    Backoff(BackoffConfigError),
    /// Retry count outside `1..=16`.
    Retries,
    /// Frame lifetime outside `1..=100000`.
    Lifetime,
}

impl std::fmt::Display for MacConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MacConfigError::Queue(error) => write!(f, "mac queue config: {error}"),
            MacConfigError::Backoff(error) => write!(f, "mac backoff config: {error}"),
            MacConfigError::Retries => f.write_str("mac retry count is out of range"),
            MacConfigError::Lifetime => f.write_str("mac frame lifetime is out of range"),
        }
    }
}

impl std::error::Error for MacConfigError {}

/// Per-node MAC counters and gauges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MacNodeStats {
    /// Transmission attempts made.
    pub attempts: u64,
    /// Attempts that were acknowledged or accepted as broadcasts.
    pub successes: u64,
    /// Attempts that failed and were retried or dropped.
    pub failed_attempts: u64,
    /// Frames dropped after exhausting retries or because requeue failed.
    pub retry_drops: u64,
    /// Frames dropped because their lifetime elapsed.
    pub expired_drops: u64,
    /// Frames rejected because a queue was full.
    pub full_drops: u64,
    /// Frames discarded when the node was disabled.
    pub disabled_drops: u64,
    /// Successful unicast attempts.
    pub unicasts: u64,
    /// Successful broadcast attempts.
    pub broadcasts: u64,
    /// Successful receiver copies, summed across attempts.
    pub delivered_copies: u64,
    /// Current combined queue depth.
    pub queue_depth: usize,
    /// Highest combined queue depth observed.
    pub max_queue_depth: usize,
    /// Whether a frame is currently in flight.
    pub in_flight: bool,
}

/// A candidate transmission emitted at the start of a slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transmission {
    /// Transmitting node.
    pub src: NodeId,
    /// Frame being attempted.
    pub frame: Frame,
}

impl Transmission {
    /// Destination, `None` for broadcast.
    pub fn dst(&self) -> Option<NodeId> {
        self.frame.dst
    }

    /// Packet class.
    pub fn class(&self) -> PacketClass {
        self.frame.class
    }

    /// Frame identifier.
    pub fn frame_id(&self) -> u64 {
        self.frame.id
    }

    /// Payload bytes.
    pub fn payload(&self) -> &[u8] {
        &self.frame.payload
    }
}

/// Result of one candidate transmission after radio evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxOutcome {
    /// Transmitting node.
    pub src: NodeId,
    /// Whether the frame is considered successfully sent. For unicast this
    /// means the destination decoded it; broadcasts are always accepted once
    /// transmitted.
    pub success: bool,
    /// Receivers that decoded a copy, in increasing order.
    pub delivered: Vec<NodeId>,
}

impl TxOutcome {
    /// Successful unicast to one destination.
    pub fn unicast(src: NodeId, dst: NodeId) -> Self {
        Self {
            src,
            success: true,
            delivered: vec![dst],
        }
    }

    /// Failed unicast.
    pub fn failed(src: NodeId) -> Self {
        Self {
            src,
            success: false,
            delivered: Vec::new(),
        }
    }

    /// Accepted broadcast with a delivered receiver list.
    pub fn broadcast(src: NodeId, delivered: Vec<NodeId>) -> Self {
        let mut delivered = delivered;
        delivered.sort_unstable();
        delivered.dedup();
        Self {
            src,
            success: true,
            delivered,
        }
    }
}

/// Summary of a completed slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotReport {
    /// Frames whose transmission succeeded.
    pub successes: usize,
    /// Frames that failed and will retry.
    pub retries: usize,
    /// Frames dropped because retries were exhausted or requeue failed.
    pub retry_drops: usize,
    /// Frames dropped because they expired before completion.
    pub expired_drops: usize,
    /// Frames that failed and will not retry for any other reason.
    pub failures: usize,
}

#[derive(Debug)]
struct MacNode {
    enabled: bool,
    queue: MacQueue,
    backoff: Backoff,
    in_flight: Option<Frame>,
    next_frame_id: u64,
    stats: MacNodeStats,
    own_expired: u64,
    own_disabled: u64,
}

impl MacNode {
    fn new(id: NodeId, config: MacConfig) -> Result<Self, MacConfigError> {
        let queue = MacQueue::new(config.queue).map_err(MacConfigError::Queue)?;
        Ok(Self {
            enabled: true,
            queue,
            backoff: Backoff::new(config.backoff),
            in_flight: None,
            next_frame_id: ((id as u64) << 32) | 1,
            stats: MacNodeStats::default(),
            own_expired: 0,
            own_disabled: 0,
        })
    }

    fn sync_stats(&mut self) {
        let queue_stats = self.queue.stats();
        self.stats.queue_depth = self.queue.len();
        self.stats.max_queue_depth = self.stats.max_queue_depth.max(queue_stats.max_depth);
        self.stats.full_drops = queue_stats.full_drops;
        self.stats.expired_drops = self
            .own_expired
            .saturating_add(queue_stats.expired_drops);
        self.stats.disabled_drops = self.own_disabled;
        self.stats.in_flight = self.in_flight.is_some();
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_frame_id;
        let high = id & 0xFFFF_FFFF_0000_0000;
        let low = (id as u32).wrapping_add(1);
        self.next_frame_id = high | u64::from(if low == 0 { 1 } else { low });
        id
    }
}

/// The set of per-node MAC state machines driven one slot at a time.
#[derive(Debug)]
pub struct MacScheduler {
    config: MacConfig,
    nodes: BTreeMap<NodeId, MacNode>,
    rng: Rng,
}

impl MacScheduler {
    /// Build schedulers for the given nodes with a deterministic seed.
    pub fn new(config: MacConfig, node_ids: &[NodeId], seed: u64) -> Result<Self, MacError> {
        config.validate().map_err(MacError::InvalidConfig)?;
        if node_ids.is_empty() {
            return Err(MacError::NoNodes);
        }
        if node_ids.len() > MAX_NODES {
            return Err(MacError::TooManyNodes);
        }
        let mut unique = BTreeSet::new();
        let mut nodes = BTreeMap::new();
        for &id in node_ids {
            if id as usize >= MAX_NODES {
                return Err(MacError::InvalidNode(id));
            }
            if !unique.insert(id) {
                return Err(MacError::DuplicateNode(id));
            }
            nodes.insert(id, MacNode::new(id, config).map_err(MacError::InvalidConfig)?);
        }
        Ok(Self {
            config,
            nodes,
            rng: Rng::new(seed),
        })
    }

    /// Configuration.
    pub fn config(&self) -> MacConfig {
        self.config
    }

    /// Node identifiers in increasing order.
    pub fn node_ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes.keys().copied()
    }

    /// Submit an upper-layer payload. Returns the allocated frame id.
    pub fn submit(
        &mut self,
        src: NodeId,
        dst: Option<NodeId>,
        class: PacketClass,
        payload: Vec<u8>,
        now: Tick,
    ) -> Result<u64, MacError> {
        let config = self.config;
        let node = self.nodes.get_mut(&src).ok_or(MacError::UnknownNode(src))?;
        if !node.enabled {
            return Err(MacError::Disabled(src));
        }
        let id = node.allocate_id();
        let frame = Frame::new(
            id,
            src,
            dst,
            class,
            now,
            config.frame_ttl_ticks,
            payload,
        )
        .map_err(MacError::Frame)?;
        let queued = node.queue.enqueue(frame);
        node.sync_stats();
        queued.map_err(|_| MacError::QueueFull(src))?;
        if class == PacketClass::Control && node.in_flight.is_none() && node.backoff.ready() {
            let config_backoff = config.backoff;
            let mut rng = std::mem::replace(&mut self.rng, Rng::new(0));
            node.backoff.defer_initial(config_backoff, &mut rng);
            self.rng = rng;
        }
        Ok(id)
    }

    /// Whether a node is powered on.
    pub fn enabled(&self, id: NodeId) -> bool {
        self.nodes.get(&id).is_some_and(|node| node.enabled)
    }

    /// Power a node on or off. Disabling discards its queued and in-flight
    /// frames and counts them as disabled drops.
    pub fn set_enabled(&mut self, id: NodeId, enabled: bool) -> bool {
        let config = self.config;
        match self.nodes.get_mut(&id) {
            Some(node) => {
                if node.enabled == enabled {
                    return true;
                }
                node.enabled = enabled;
                if !enabled {
                    let queued = node.queue.clear() as u64;
                    let in_flight = u64::from(node.in_flight.take().is_some());
                    node.own_disabled = node.own_disabled.saturating_add(queued + in_flight);
                }
                node.backoff = Backoff::new(config.backoff);
                node.sync_stats();
                true
            }
            None => false,
        }
    }

    /// Begin a slot: expire old frames, advance backoff and move at most one
    /// frame per ready node into flight. The returned transmissions are radio
    /// candidates, not yet successful transmissions.
    pub fn begin_slot(&mut self, now: Tick) -> Vec<Transmission> {
        let mut transmissions = Vec::new();
        for (&id, node) in self.nodes.iter_mut() {
            if let Some(frame) = node.in_flight.take() {
                if frame.is_expired(now) {
                    node.own_expired = node.own_expired.saturating_add(1);
                } else {
                    // A caller that skipped complete_slot: keep the frame
                    // reserved rather than duplicating it.
                    node.in_flight = Some(frame);
                }
                node.sync_stats();
                continue;
            }
            let _ = node.queue.expire(now);
            if !node.enabled {
                node.sync_stats();
                continue;
            }
            if !node.backoff.ready() {
                node.backoff.tick();
                node.sync_stats();
                continue;
            }
            if let Some(mut frame) = node.queue.take_next(now) {
                frame.attempts = frame.attempts.saturating_add(1);
                node.stats.attempts = node.stats.attempts.saturating_add(1);
                transmissions.push(Transmission {
                    src: id,
                    frame: frame.clone(),
                });
                node.in_flight = Some(frame);
            }
            node.sync_stats();
        }
        transmissions
    }

    /// Complete a slot with radio outcomes. Any in-flight frame without a
    /// matching successful outcome is treated as failed.
    pub fn complete_slot(&mut self, now: Tick, outcomes: &[TxOutcome]) -> SlotReport {
        let mut report = SlotReport::default();
        let mut by_src: BTreeMap<NodeId, &TxOutcome> = BTreeMap::new();
        for outcome in outcomes {
            by_src.insert(outcome.src, outcome);
        }
        let config = self.config;
        let mut rng = std::mem::replace(&mut self.rng, Rng::new(0));
        for (&id, node) in self.nodes.iter_mut() {
            let Some(frame) = node.in_flight.take() else {
                node.sync_stats();
                continue;
            };
            let outcome = by_src.get(&id).copied();
            let success = outcome.is_some_and(|o| o.success);
            if success {
                let delivered = outcome.map_or(0, |o| o.delivered.len() as u64);
                node.stats.successes = node.stats.successes.saturating_add(1);
                node.stats.delivered_copies =
                    node.stats.delivered_copies.saturating_add(delivered);
                if frame.is_broadcast() {
                    node.stats.broadcasts = node.stats.broadcasts.saturating_add(1);
                } else {
                    node.stats.unicasts = node.stats.unicasts.saturating_add(1);
                }
                node.backoff.on_success(config.backoff);
                report.successes += 1;
            } else {
                node.stats.failed_attempts = node.stats.failed_attempts.saturating_add(1);
                report.failures += 1;
                let expired = frame.is_expired(now);
                let exhausted = frame.attempts >= config.max_retries;
                if expired {
                    node.own_expired = node.own_expired.saturating_add(1);
                    node.backoff.on_success(config.backoff);
                    report.expired_drops += 1;
                } else if exhausted {
                    node.stats.retry_drops = node.stats.retry_drops.saturating_add(1);
                    node.backoff.on_success(config.backoff);
                    report.retry_drops += 1;
                } else if node.queue.requeue_front(frame).is_ok() {
                    node.backoff.on_failure(config.backoff, &mut rng);
                    report.retries += 1;
                } else {
                    node.stats.retry_drops = node.stats.retry_drops.saturating_add(1);
                    node.backoff.on_success(config.backoff);
                    report.retry_drops += 1;
                }
            }
            node.sync_stats();
        }
        self.rng = rng;
        report
    }

    /// Counters for one node.
    pub fn stats(&self, id: NodeId) -> Option<MacNodeStats> {
        self.nodes.get(&id).map(|node| node.stats)
    }

    /// Queue depth for one node.
    pub fn queue_len(&self, id: NodeId) -> usize {
        self.nodes.get(&id).map_or(0, |node| node.queue.len())
    }

    /// Combined queue depth across nodes.
    pub fn total_queued(&self) -> usize {
        self.nodes.values().map(|node| node.queue.len()).sum()
    }

    /// Number of frames currently in flight.
    pub fn in_flight(&self) -> usize {
        self.nodes
            .values()
            .filter(|node| node.in_flight.is_some())
            .count()
    }

    /// Backoff window of one node, for diagnostics and tests.
    pub fn backoff_window(&self, id: NodeId) -> Option<u32> {
        self.nodes.get(&id).map(|node| node.backoff.window())
    }

    /// Whether a node currently has a frame in flight.
    pub fn is_in_flight(&self, id: NodeId) -> bool {
        self.nodes.get(&id).is_some_and(|node| node.in_flight.is_some())
    }

    /// Remaining backoff slots for a node.
    pub fn backoff_remaining(&self, id: NodeId) -> Option<u32> {
        self.nodes.get(&id).map(|node| node.backoff.remaining())
    }

    /// Total frames queued or in flight across all nodes.
    pub fn total_pending(&self) -> usize {
        self.total_queued() + self.in_flight()
    }

    /// Sum of all node counters, useful for scenario summaries.
    pub fn aggregate_stats(&self) -> MacNodeStats {
        let mut total = MacNodeStats::default();
        for node in self.nodes.values() {
            total.attempts = total.attempts.saturating_add(node.stats.attempts);
            total.successes = total.successes.saturating_add(node.stats.successes);
            total.failed_attempts = total
                .failed_attempts
                .saturating_add(node.stats.failed_attempts);
            total.retry_drops = total.retry_drops.saturating_add(node.stats.retry_drops);
            total.expired_drops = total
                .expired_drops
                .saturating_add(node.stats.expired_drops);
            total.full_drops = total.full_drops.saturating_add(node.stats.full_drops);
            total.disabled_drops = total
                .disabled_drops
                .saturating_add(node.stats.disabled_drops);
            total.unicasts = total.unicasts.saturating_add(node.stats.unicasts);
            total.broadcasts = total.broadcasts.saturating_add(node.stats.broadcasts);
            total.delivered_copies = total
                .delivered_copies
                .saturating_add(node.stats.delivered_copies);
            total.queue_depth += node.stats.queue_depth;
            total.max_queue_depth = total.max_queue_depth.max(node.stats.max_queue_depth);
            total.in_flight |= node.stats.in_flight;
        }
        total
    }
}

/// MAC operation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacError {
    /// Configuration failed validation.
    InvalidConfig(MacConfigError),
    /// Frame construction failed.
    Frame(FrameError),
    /// No nodes were supplied.
    NoNodes,
    /// More than [`MAX_NODES`] nodes were supplied.
    TooManyNodes,
    /// A node id is outside the supported range.
    InvalidNode(NodeId),
    /// A node id was repeated.
    DuplicateNode(NodeId),
    /// The source node is unknown.
    UnknownNode(NodeId),
    /// The source node is disabled.
    Disabled(NodeId),
    /// The source node's queue is full.
    QueueFull(NodeId),
}

impl std::fmt::Display for MacError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MacError::InvalidConfig(error) => write!(f, "invalid mac config: {error}"),
            MacError::Frame(error) => write!(f, "invalid frame: {error}"),
            MacError::NoNodes => f.write_str("mac requires at least one node"),
            MacError::TooManyNodes => f.write_str("mac has too many nodes"),
            MacError::InvalidNode(id) => write!(f, "invalid mac node {id}"),
            MacError::DuplicateNode(id) => write!(f, "duplicate mac node {id}"),
            MacError::UnknownNode(id) => write!(f, "unknown mac node {id}"),
            MacError::Disabled(id) => write!(f, "mac node {id} is disabled"),
            MacError::QueueFull(id) => write!(f, "mac queue full on node {id}"),
        }
    }
}

impl std::error::Error for MacError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn scheduler(seed: u64) -> MacScheduler {
        MacScheduler::new(MacConfig::default(), &[1, 2, 3], seed).unwrap()
    }

    fn submit(sched: &mut MacScheduler, src: NodeId, dst: Option<NodeId>, now: Tick) {
        sched
            .submit(src, dst, PacketClass::Data, vec![1, 2, 3], now)
            .unwrap();
    }

    #[test]
    fn construction_validates_config_and_nodes() {
        let config = MacConfig::default();
        assert!(MacScheduler::new(config, &[1, 2], 0).is_ok());
        assert_eq!(
            MacScheduler::new(config, &[], 0).unwrap_err(),
            MacError::NoNodes
        );
        assert_eq!(
            MacScheduler::new(config, &[1, 1], 0).unwrap_err(),
            MacError::DuplicateNode(1)
        );
        assert_eq!(
            MacScheduler::new(config, &[99], 0).unwrap_err(),
            MacError::InvalidNode(99)
        );
        let mut bad = config;
        bad.max_retries = 0;
        assert!(matches!(
            MacScheduler::new(bad, &[1], 0).unwrap_err(),
            MacError::InvalidConfig(MacConfigError::Retries)
        ));
        let many: Vec<u32> = (0..(MAX_NODES as u32 + 1)).collect();
        assert_eq!(
            MacScheduler::new(config, &many, 0).unwrap_err(),
            MacError::TooManyNodes
        );
    }

    #[test]
    fn submit_allocates_ids_and_enforces_address_checks() {
        let mut sched = scheduler(1);
        let id1 = sched
            .submit(1, Some(2), PacketClass::Data, vec![0; 3], 0)
            .unwrap();
        let id2 = sched
            .submit(1, None, PacketClass::Control, vec![], 0)
            .unwrap();
        assert_ne!(id1, id2);
        assert_eq!(sched.queue_len(1), 2);
        assert_eq!(
            sched
                .submit(1, Some(1), PacketClass::Data, vec![], 0)
                .unwrap_err(),
            MacError::Frame(FrameError::SelfAddressed)
        );
        assert_eq!(
            sched
                .submit(9, Some(2), PacketClass::Data, vec![], 0)
                .unwrap_err(),
            MacError::UnknownNode(9)
        );
        assert_eq!(
            sched
                .submit(
                    1,
                    None,
                    PacketClass::Data,
                    vec![0; beacon_core::limits::MAX_FRAME_BYTES + 1],
                    0
                )
                .unwrap_err(),
            MacError::Frame(FrameError::PayloadTooLarge)
        );
    }

    #[test]
    fn slot_success_drains_queue() {
        let mut sched = scheduler(2);
        submit(&mut sched, 1, Some(2), 0);
        let tx = sched.begin_slot(0);
        assert_eq!(tx.len(), 1);
        assert_eq!(tx[0].src, 1);
        assert_eq!(tx[0].dst(), Some(2));
        assert!(sched.is_in_flight(1));
        let report = sched.complete_slot(0, &[TxOutcome::unicast(1, 2)]);
        assert_eq!(report.successes, 1);
        assert_eq!(report.failures, 0);
        assert_eq!(sched.queue_len(1), 0);
        let stats = sched.stats(1).unwrap();
        assert_eq!(stats.successes, 1);
        assert_eq!(stats.attempts, 1);
        assert_eq!(stats.unicasts, 1);
        assert_eq!(stats.delivered_copies, 1);
    }

    #[test]
    fn missing_outcome_counts_as_failure_and_retries() {
        let mut sched = scheduler(3);
        submit(&mut sched, 1, Some(2), 0);
        assert_eq!(sched.begin_slot(0).len(), 1);
        let report = sched.complete_slot(0, &[]);
        assert_eq!(report.failures, 1);
        assert_eq!(report.retries, 1);
        assert_eq!(sched.queue_len(1), 1);
        assert!(sched.backoff_remaining(1).is_some());
    }

    #[test]
    fn retries_are_bounded() {
        let mut config = MacConfig::default();
        config.max_retries = 3;
        let mut sched = MacScheduler::new(config, &[1, 2], 4).unwrap();
        submit(&mut sched, 1, Some(2), 0);
        let mut now = 0;
        let mut attempts = 0;
        for _ in 0..200 {
            let tx = sched.begin_slot(now);
            if tx.is_empty() {
                now += 1;
                continue;
            }
            if tx[0].src == 1 {
                attempts += 1;
            }
            sched.complete_slot(now, &[TxOutcome::failed(1)]);
            now += 1;
            if sched.queue_len(1) == 0 && !sched.is_in_flight(1) {
                break;
            }
        }
        assert_eq!(attempts, 3);
        let stats = sched.stats(1).unwrap();
        assert_eq!(stats.retry_drops, 1);
        assert_eq!(stats.failed_attempts, 3);
        assert_eq!(stats.queue_depth, 0);
    }

    #[test]
    fn broadcast_success_without_receivers_is_complete() {
        let mut config = MacConfig::default();
        config.backoff.cw_min = 1;
        let mut sched = MacScheduler::new(config, &[1, 2, 3], 5).unwrap();
        sched
            .submit(1, None, PacketClass::Control, vec![0], 0)
            .unwrap();
        let tx = sched.begin_slot(0);
        assert!(tx[0].frame.is_broadcast());
        let report = sched.complete_slot(0, &[TxOutcome::broadcast(1, vec![])]);
        assert_eq!(report.successes, 1);
        let stats = sched.stats(1).unwrap();
        assert_eq!(stats.broadcasts, 1);
        assert_eq!(stats.delivered_copies, 0);
    }

    #[test]
    fn expiry_drops_stale_frames() {
        let mut sched = scheduler(6);
        sched
            .submit(1, Some(2), PacketClass::Data, vec![0], 0)
            .unwrap();
        let _ = sched.begin_slot(0);
        sched.complete_slot(0, &[TxOutcome::failed(1)]);
        // Move far enough that the requeued frame expires before its retry.
        let tx = sched.begin_slot(10_000);
        assert!(tx.is_empty());
        let stats = sched.stats(1).unwrap();
        assert!(stats.expired_drops >= 1);
        assert_eq!(stats.queue_depth, 0);
    }

    #[test]
    fn disabling_discards_queues_and_blocks_submission() {
        let mut sched = scheduler(7);
        submit(&mut sched, 1, Some(2), 0);
        submit(&mut sched, 1, Some(3), 0);
        assert!(sched.set_enabled(1, false));
        assert!(!sched.enabled(1));
        assert_eq!(sched.queue_len(1), 0);
        assert_eq!(sched.stats(1).unwrap().disabled_drops, 2);
        assert_eq!(
            sched
                .submit(1, Some(2), PacketClass::Data, vec![], 0)
                .unwrap_err(),
            MacError::Disabled(1)
        );
        assert!(sched.set_enabled(1, true));
        assert!(sched.enabled(1));
        assert!(!sched.set_enabled(99, false));
    }

    #[test]
    fn queue_saturation_is_bounded() {
        let mut sched = scheduler(8);
        for i in 0..10_000 {
            let _ = sched.submit(1, Some(2), PacketClass::Data, vec![0], i as u64);
        }
        assert!(sched.queue_len(1) <= 64);
        assert_eq!(sched.stats(1).unwrap().full_drops > 0, true);
        for tick in 0..100 {
            let tx = sched.begin_slot(tick);
            let outcomes: Vec<_> = tx.iter().map(|t| TxOutcome::failed(t.src)).collect();
            sched.complete_slot(tick, &outcomes);
        }
        assert!(sched.total_pending() <= 64);
    }

    #[test]
    fn deterministic_with_equal_seed_and_inputs() {
        let mut first = scheduler(9);
        let mut second = scheduler(9);
        for tick in 0..100 {
            for node in 1..=3 {
                let _ = first.submit(node, Some(node % 3 + 1), PacketClass::Data, vec![1], tick);
                let _ = second.submit(node, Some(node % 3 + 1), PacketClass::Data, vec![1], tick);
            }
            let a = first.begin_slot(tick);
            let b = second.begin_slot(tick);
            assert_eq!(a, b);
            let outcomes: Vec<_> = a
                .iter()
                .map(|tx| {
                    if tick % 2 == 0 {
                        TxOutcome::failed(tx.src)
                    } else {
                        TxOutcome::broadcast(tx.src, vec![])
                    }
                })
                .collect();
            assert_eq!(first.complete_slot(tick, &outcomes), second.complete_slot(tick, &outcomes));
        }
        assert_eq!(first.aggregate_stats(), second.aggregate_stats());
    }

    #[test]
    fn multiple_nodes_transmit_in_one_slot() {
        let mut sched = scheduler(10);
        submit(&mut sched, 1, Some(2), 0);
        submit(&mut sched, 2, Some(3), 0);
        let tx = sched.begin_slot(0);
        assert_eq!(tx.len(), 2);
        assert_eq!(sched.in_flight(), 2);
        let report = sched.complete_slot(
            0,
            &[TxOutcome::unicast(1, 2), TxOutcome::unicast(2, 3)],
        );
        assert_eq!(report.successes, 2);
        assert_eq!(sched.total_pending(), 0);
    }

    #[test]
    fn errors_display() {
        assert!(MacError::NoNodes.to_string().contains("one node"));
        assert!(MacError::QueueFull(2).to_string().contains("node 2"));
        assert!(MacConfigError::Retries.to_string().contains("retry"));
    }
}
