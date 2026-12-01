//! The per-node AODV-style routing state machine.
//!
//! A node reacts to packets, timers and link failures by returning a list of
//! [`RouteAction`] values. It never touches sockets, radios or sockets; the
//! simulator executes the actions. This boundary keeps routing testable in a
//! mesh harness as well as inside the full simulation.

use super::codec::{DataPacket, Hello, Rerr, RoutePacket, Rrep, Rreq, MAX_COST, MAX_WIRE_HOPS};
use super::config::{RouteConfig, RouteConfigError};
use super::table::{RouteEntry, RouteState, RouteTable, RouteUpdate};
use beacon_core::limits::{MAX_PAYLOAD_BYTES, MAX_ROUTE_ENTRIES};
use beacon_core::{NodeId, PacketClass, Tick, MAX_NODES};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A packet the node wants the MAC to send. `dst == None` is a broadcast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSend {
    /// Next hop, or `None` for a broadcast.
    pub dst: Option<NodeId>,
    /// MAC priority class.
    pub class: PacketClass,
    /// Encodable packet.
    pub packet: RoutePacket,
}

/// Application data that reached its destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// Original source.
    pub origin: NodeId,
    /// Final destination.
    pub target: NodeId,
    /// Flow identifier.
    pub flow: u32,
    /// Flow sequence.
    pub seq: u32,
    /// Hops actually traversed.
    pub hops: u16,
    /// Creation tick at the origin.
    pub created_tick: Tick,
    /// Application bytes.
    pub payload: Vec<u8>,
}

/// Why a data packet was dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropReason {
    /// No route exists and discovery failed or is exhausted.
    NoRoute,
    /// The pending buffer is full.
    PendingFull,
    /// Discovery attempts were exhausted.
    DiscoveryFailed,
    /// The hop budget reached zero.
    HopLimit,
    /// The destination had already seen this flow sequence.
    Duplicate,
    /// The packet was addressed to the sender or otherwise invalid.
    Invalid,
    /// The next hop would send the packet back where it came from.
    Loop,
}

impl DropReason {
    /// Stable lower-case name for traces.
    pub fn as_str(self) -> &'static str {
        match self {
            DropReason::NoRoute => "no_route",
            DropReason::PendingFull => "pending_full",
            DropReason::DiscoveryFailed => "discovery_failed",
            DropReason::HopLimit => "hop_limit",
            DropReason::Duplicate => "duplicate",
            DropReason::Invalid => "invalid",
            DropReason::Loop => "loop",
        }
    }
}

/// A dropped application packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteDrop {
    /// Original source.
    pub origin: NodeId,
    /// Intended destination.
    pub target: NodeId,
    /// Flow identifier.
    pub flow: u32,
    /// Flow sequence.
    pub seq: u32,
    /// Reason.
    pub reason: DropReason,
}

/// Observable routing events suitable for traces and the Studio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteEvent {
    /// A neighbour was heard for the first time.
    NeighborUp {
        /// Neighbour.
        node: NodeId,
    },
    /// A neighbour was declared down.
    NeighborDown {
        /// Neighbour.
        node: NodeId,
    },
    /// The origin learned a route to a target.
    RouteDiscovered {
        /// Destination.
        target: NodeId,
        /// Next hop.
        next_hop: NodeId,
        /// Hops.
        hops: u16,
        /// Cost.
        cost: u32,
    },
    /// A route was invalidated by a failure.
    RouteBroken {
        /// Destination.
        target: NodeId,
        /// Failed next hop.
        next_hop: NodeId,
    },
    /// A route entry expired.
    RouteExpired {
        /// Destination.
        target: NodeId,
    },
    /// A route request was originated.
    DiscoverySent {
        /// Destination.
        target: NodeId,
    },
    /// A route reply was sent by this node as the target.
    ReplySent {
        /// Requesting node.
        origin: NodeId,
    },
    /// A route error was originated.
    ErrorSent {
        /// Number of unreachable destinations listed.
        count: usize,
    },
    /// Pending packets were discarded.
    PendingDropped {
        /// Destination.
        target: NodeId,
        /// Number discarded.
        count: usize,
        /// Reason.
        reason: DropReason,
    },
}

/// Side effect requested by a routing node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteAction {
    /// Send a packet.
    Send(RouteSend),
    /// Deliver application data locally.
    Deliver(Delivery),
    /// Report a dropped application packet.
    Drop(RouteDrop),
    /// Observable routing event.
    Event(RouteEvent),
}

/// Aggregate counters for one routing node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteStats {
    /// Route requests originated.
    pub rreq_sent: u64,
    /// Route requests forwarded.
    pub rreq_forwarded: u64,
    /// Route replies originated as a target.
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
    /// Data packets delivered locally.
    pub data_delivered: u64,
    /// Data packets dropped locally or in transit.
    pub data_dropped: u64,
    /// Duplicate data packets suppressed at the destination.
    pub duplicates: u64,
    /// Successful route discoveries at the origin.
    pub route_discoveries: u64,
    /// Route entries invalidated by failures.
    pub route_repairs: u64,
    /// Route entries removed by expiry.
    pub route_expirations: u64,
    /// Neighbours lost to silence.
    pub neighbor_timeouts: u64,
    /// Route candidates ignored as stale.
    pub table_ignores: u64,
    /// Application packets buffered awaiting routes.
    pub pending_queued: u64,
    /// Buffered packets released after a route appeared.
    pub pending_flushed: u64,
    /// Pending packets abandoned after discovery attempts.
    pub discovery_failures: u64,
}

impl RouteStats {
    /// Saturating field-wise accumulation.
    pub fn merge(&mut self, other: &RouteStats) {
        self.rreq_sent = self.rreq_sent.saturating_add(other.rreq_sent);
        self.rreq_forwarded = self.rreq_forwarded.saturating_add(other.rreq_forwarded);
        self.rrep_sent = self.rrep_sent.saturating_add(other.rrep_sent);
        self.rrep_forwarded = self.rrep_forwarded.saturating_add(other.rrep_forwarded);
        self.rerr_sent = self.rerr_sent.saturating_add(other.rerr_sent);
        self.rerr_forwarded = self.rerr_forwarded.saturating_add(other.rerr_forwarded);
        self.data_sent = self.data_sent.saturating_add(other.data_sent);
        self.data_forwarded = self.data_forwarded.saturating_add(other.data_forwarded);
        self.data_delivered = self.data_delivered.saturating_add(other.data_delivered);
        self.data_dropped = self.data_dropped.saturating_add(other.data_dropped);
        self.duplicates = self.duplicates.saturating_add(other.duplicates);
        self.route_discoveries = self
            .route_discoveries
            .saturating_add(other.route_discoveries);
        self.route_repairs = self.route_repairs.saturating_add(other.route_repairs);
        self.route_expirations = self
            .route_expirations
            .saturating_add(other.route_expirations);
        self.neighbor_timeouts = self
            .neighbor_timeouts
            .saturating_add(other.neighbor_timeouts);
        self.table_ignores = self.table_ignores.saturating_add(other.table_ignores);
        self.pending_queued = self.pending_queued.saturating_add(other.pending_queued);
        self.pending_flushed = self.pending_flushed.saturating_add(other.pending_flushed);
        self.discovery_failures = self
            .discovery_failures
            .saturating_add(other.discovery_failures);
    }
}

/// Neighbour information exposed for diagnostics and the Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeighborInfo {
    /// Neighbour id.
    pub id: NodeId,
    /// Last known link cost.
    pub cost: u32,
    /// Last tick a packet was heard.
    pub last_heard: Tick,
}

#[derive(Clone, Debug)]
struct Neighbor {
    last_heard: Tick,
    cost: u32,
}

#[derive(Clone, Debug)]
struct PendingData {
    target: NodeId,
    flow: u32,
    seq: u32,
    payload: Vec<u8>,
    created_tick: Tick,
    attempts: u8,
}

/// One routing node.
#[derive(Clone, Debug)]
pub struct RouteNode {
    id: NodeId,
    config: RouteConfig,
    seq: u32,
    hello_seq: u32,
    next_rreq_id: u32,
    next_rerr_id: u32,
    next_hello: Tick,
    table: RouteTable,
    neighbors: BTreeMap<NodeId, Neighbor>,
    pending: VecDeque<PendingData>,
    seen_rreq: BTreeMap<(NodeId, u32), Tick>,
    seen_rerr: BTreeMap<(NodeId, u32), Tick>,
    delivered: BTreeMap<(NodeId, u32, u32), Tick>,
    last_discovery: BTreeMap<NodeId, Tick>,
    stats: RouteStats,
}

impl RouteNode {
    /// Create a node. The hello timer is staggered deterministically by id.
    pub fn new(id: NodeId, config: RouteConfig) -> Result<Self, RouteError> {
        if id as usize >= MAX_NODES {
            return Err(RouteError::InvalidNode(id));
        }
        config.validate().map_err(RouteError::InvalidConfig)?;
        let mut node = Self {
            id,
            config,
            seq: 1,
            hello_seq: 1,
            next_rreq_id: 1,
            next_rerr_id: 1,
            next_hello: 0,
            table: RouteTable::new(MAX_ROUTE_ENTRIES),
            neighbors: BTreeMap::new(),
            pending: VecDeque::new(),
            seen_rreq: BTreeMap::new(),
            seen_rerr: BTreeMap::new(),
            delivered: BTreeMap::new(),
            last_discovery: BTreeMap::new(),
            stats: RouteStats::default(),
        };
        node.next_hello = 1 + (u64::from(id) * 7) % node.hello_period();
        Ok(node)
    }

    /// Node identifier.
    pub fn id(&self) -> NodeId {
        self.id
    }

    /// Configuration.
    pub fn config(&self) -> RouteConfig {
        self.config
    }

    /// Current origin sequence number.
    pub fn seq(&self) -> u32 {
        self.seq
    }

    /// Counters.
    pub fn stats(&self) -> RouteStats {
        self.stats
    }

    /// Route table.
    pub fn table(&self) -> &RouteTable {
        &self.table
    }

    /// Active route to a destination.
    pub fn has_route(&self, target: NodeId, now: Tick) -> bool {
        self.table.lookup(target, now).is_some()
    }

    /// Next hop toward a destination.
    pub fn next_hop(&self, target: NodeId, now: Tick) -> Option<NodeId> {
        self.table.lookup(target, now).map(|entry| entry.next_hop)
    }

    /// Sorted route entries, including expired ones awaiting cleanup.
    pub fn routes(&self) -> Vec<RouteEntry> {
        self.table.entries().copied().collect()
    }

    /// Buffered packets awaiting routes.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Neighbour info in id order.
    pub fn neighbors(&self) -> Vec<NeighborInfo> {
        self.neighbors
            .iter()
            .map(|(&id, neighbor)| NeighborInfo {
                id,
                cost: neighbor.cost,
                last_heard: neighbor.last_heard,
            })
            .collect()
    }

    /// Number of live neighbours.
    pub fn neighbor_count(&self) -> usize {
        self.neighbors.len()
    }

    /// Clear runtime topology state while preserving counters and sequence
    /// numbers. Used when a node is failed or restarted.
    pub fn reset_state(&mut self) {
        self.table.clear();
        self.neighbors.clear();
        self.pending.clear();
        self.seen_rreq.clear();
        self.seen_rerr.clear();
        self.delivered.clear();
        self.last_discovery.clear();
        self.next_hello = 0;
    }

    /// Submit an application packet. The caller supplies a per-flow sequence.
    pub fn submit_data(
        &mut self,
        target: NodeId,
        flow: u32,
        seq: u32,
        payload: Vec<u8>,
        now: Tick,
    ) -> Vec<RouteAction> {
        let mut actions = Vec::new();
        if target == self.id || target as usize >= MAX_NODES || payload.len() > MAX_PAYLOAD_BYTES {
            self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
            actions.push(RouteAction::Drop(RouteDrop {
                origin: self.id,
                target,
                flow,
                seq,
                reason: DropReason::Invalid,
            }));
            return actions;
        }
        if let Some(route) = self.table.lookup(target, now).copied() {
            self.send_data(
                target,
                route.next_hop,
                flow,
                seq,
                now,
                now,
                payload,
                &mut actions,
            );
            return actions;
        }
        if self.pending.len() >= self.config.pending_capacity {
            self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
            actions.push(RouteAction::Drop(RouteDrop {
                origin: self.id,
                target,
                flow,
                seq,
                reason: DropReason::PendingFull,
            }));
            return actions;
        }
        self.pending.push_back(PendingData {
            target,
            flow,
            seq,
            payload,
            created_tick: now,
            attempts: 0,
        });
        self.stats.pending_queued = self.stats.pending_queued.saturating_add(1);
        if self.can_discover(target, now) {
            self.send_rreq(target, now, &mut actions);
            if let Some(entry) = self.pending.back_mut() {
                entry.attempts = 1;
            }
        }
        actions
    }

    /// Run timers: expiry, neighbour timeout, pending discovery and hello.
    pub fn tick(&mut self, now: Tick) -> Vec<RouteAction> {
        let mut actions = Vec::new();
        self.expire_table(now, &mut actions);
        self.expire_neighbors(now, &mut actions);
        self.prune_caches(now);
        self.flush_pending(now, &mut actions);
        self.advance_pending(now, &mut actions);
        if now >= self.next_hello {
            self.hello_seq = bump32(self.hello_seq);
            actions.push(RouteAction::Send(RouteSend {
                dst: None,
                class: PacketClass::Control,
                packet: RoutePacket::Hello(Hello {
                    origin: self.id,
                    seq: self.hello_seq,
                }),
            }));
            self.next_hello = now
                .saturating_add(self.hello_period())
                .saturating_add(u64::from(self.hello_seq % 5).saturating_mul(3));
        }
        actions
    }

    /// Handle a packet delivered by the radio. `link_cost` is the cost of the
    /// incoming link, computed by the simulator from radio quality.
    pub fn on_packet(
        &mut self,
        from: NodeId,
        packet: RoutePacket,
        now: Tick,
        link_cost: u32,
    ) -> Vec<RouteAction> {
        let mut actions = Vec::new();
        if from == self.id || from as usize >= MAX_NODES || packet.validate().is_err() {
            return actions;
        }
        let link_cost = link_cost.clamp(1, MAX_COST);
        self.note_neighbor(from, now, link_cost, &mut actions);
        match packet {
            RoutePacket::Rreq(rreq) => self.on_rreq(from, rreq, now, link_cost, &mut actions),
            RoutePacket::Rrep(rrep) => self.on_rrep(from, rrep, now, link_cost, &mut actions),
            RoutePacket::Rerr(rerr) => self.on_rerr(from, rerr, now, &mut actions),
            RoutePacket::Hello(_) => {}
            RoutePacket::Data(data) => self.on_data(from, data, now, &mut actions),
        }
        actions
    }

    /// Handle immediate link loss reported by the simulator.
    pub fn on_neighbor_down(&mut self, neighbor: NodeId, _now: Tick) -> Vec<RouteAction> {
        let mut actions = Vec::new();
        if neighbor == self.id || from_unknown(neighbor) {
            return actions;
        }
        let existed = self.neighbors.remove(&neighbor).is_some();
        if existed {
            actions.push(RouteAction::Event(RouteEvent::NeighborDown {
                node: neighbor,
            }));
        }
        let removed = self.table.invalidate_via(neighbor);
        self.note_broken(removed.clone(), neighbor, &mut actions);
        self.broadcast_rerr(removed, &mut actions);
        actions
    }

    fn hello_period(&self) -> u64 {
        let jitter = if self.config.hello_jitter == 0 {
            0
        } else {
            u64::from(self.id) % (self.config.hello_jitter + 1)
        };
        (self.config.hello_interval + jitter).max(1)
    }

    fn can_discover(&self, target: NodeId, now: Tick) -> bool {
        match self.last_discovery.get(&target) {
            Some(&last) => now.saturating_sub(last) >= self.config.discovery_interval,
            None => true,
        }
    }

    fn send_rreq(&mut self, target: NodeId, now: Tick, actions: &mut Vec<RouteAction>) {
        self.seq = bump32(self.seq);
        let id = self.next_rreq_id;
        self.next_rreq_id = bump32(self.next_rreq_id);
        self.last_discovery.insert(target, now);
        self.stats.rreq_sent = self.stats.rreq_sent.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: None,
            class: PacketClass::Control,
            packet: RoutePacket::Rreq(Rreq {
                origin: self.id,
                target,
                origin_seq: self.seq,
                id,
                hop_limit: self.config.max_hops,
                cost: 0,
                hops: 0,
            }),
        }));
        actions.push(RouteAction::Event(RouteEvent::DiscoverySent { target }));
    }

    fn expire_table(&mut self, now: Tick, actions: &mut Vec<RouteAction>) {
        for (target, _) in self.table.expire(now) {
            self.stats.route_expirations = self.stats.route_expirations.saturating_add(1);
            actions.push(RouteAction::Event(RouteEvent::RouteExpired { target }));
        }
    }

    fn expire_neighbors(&mut self, now: Tick, actions: &mut Vec<RouteAction>) {
        let timed_out: Vec<NodeId> = self
            .neighbors
            .iter()
            .filter(|(_, neighbor)| {
                now.saturating_sub(neighbor.last_heard) >= self.config.neighbor_timeout
            })
            .map(|(&id, _)| id)
            .collect();
        let mut unreachable = Vec::new();
        for neighbor in timed_out {
            self.neighbors.remove(&neighbor);
            self.stats.neighbor_timeouts = self.stats.neighbor_timeouts.saturating_add(1);
            actions.push(RouteAction::Event(RouteEvent::NeighborDown {
                node: neighbor,
            }));
            let removed = self.table.invalidate_via(neighbor);
            self.note_broken(removed.clone(), neighbor, actions);
            unreachable.extend(removed);
        }
        if !unreachable.is_empty() {
            unreachable.sort_unstable();
            unreachable.dedup_by_key(|entry| entry.0);
            self.broadcast_rerr(unreachable, actions);
        }
    }

    fn note_broken(
        &mut self,
        removed: Vec<(NodeId, u32)>,
        neighbor: NodeId,
        actions: &mut Vec<RouteAction>,
    ) {
        for (target, _) in removed {
            self.stats.route_repairs = self.stats.route_repairs.saturating_add(1);
            actions.push(RouteAction::Event(RouteEvent::RouteBroken {
                target,
                next_hop: neighbor,
            }));
        }
    }

    fn prune_caches(&mut self, now: Tick) {
        let ttl = self.config.route_lifetime;
        self.seen_rreq
            .retain(|_, &mut seen| now.saturating_sub(seen) < ttl);
        self.seen_rerr
            .retain(|_, &mut seen| now.saturating_sub(seen) < ttl);
        self.delivered
            .retain(|_, &mut seen| now.saturating_sub(seen) < ttl);
    }

    fn flush_pending(&mut self, now: Tick, actions: &mut Vec<RouteAction>) {
        if self.pending.is_empty() {
            return;
        }
        let mut remaining = VecDeque::with_capacity(self.pending.len());
        let mut flushed = 0;
        while let Some(pending) = self.pending.pop_front() {
            let route = self.table.lookup(pending.target, now).copied();
            if let Some(route) = route {
                if flushed >= self.config.pending_burst {
                    remaining.push_back(pending);
                    continue;
                }
                let target = pending.target;
                let flow = pending.flow;
                let seq = pending.seq;
                let payload = pending.payload;
                let created = pending.created_tick;
                self.send_data(
                    target,
                    route.next_hop,
                    flow,
                    seq,
                    created,
                    now,
                    payload,
                    actions,
                );
                flushed += 1;
                self.stats.pending_flushed = self.stats.pending_flushed.saturating_add(1);
            } else {
                remaining.push_back(pending);
            }
        }
        self.pending = remaining;
    }

    fn advance_pending(&mut self, now: Tick, actions: &mut Vec<RouteAction>) {
        if self.pending.is_empty() {
            return;
        }
        let mut attempted = BTreeSet::new();
        let mut remaining = VecDeque::with_capacity(self.pending.len());
        let mut dropped: BTreeMap<NodeId, usize> = BTreeMap::new();
        while let Some(mut pending) = self.pending.pop_front() {
            if self.table.lookup(pending.target, now).is_some() {
                remaining.push_back(pending);
                continue;
            }
            let exhausted = pending.attempts >= self.config.max_discovery_attempts;
            if exhausted {
                *dropped.entry(pending.target).or_insert(0) += 1;
                self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
                self.stats.discovery_failures = self.stats.discovery_failures.saturating_add(1);
                actions.push(RouteAction::Drop(RouteDrop {
                    origin: self.id,
                    target: pending.target,
                    flow: pending.flow,
                    seq: pending.seq,
                    reason: DropReason::DiscoveryFailed,
                }));
                continue;
            }
            if !attempted.contains(&pending.target) && self.can_discover(pending.target, now) {
                self.send_rreq(pending.target, now, actions);
                pending.attempts = pending.attempts.saturating_add(1);
                attempted.insert(pending.target);
            }
            remaining.push_back(pending);
        }
        self.pending = remaining;
        for (target, count) in dropped {
            actions.push(RouteAction::Event(RouteEvent::PendingDropped {
                target,
                count,
                reason: DropReason::DiscoveryFailed,
            }));
        }
    }

    fn note_neighbor(
        &mut self,
        from: NodeId,
        now: Tick,
        cost: u32,
        actions: &mut Vec<RouteAction>,
    ) {
        let is_new = !self.neighbors.contains_key(&from);
        self.neighbors.insert(
            from,
            Neighbor {
                last_heard: now,
                cost,
            },
        );
        if is_new {
            actions.push(RouteAction::Event(RouteEvent::NeighborUp { node: from }));
        }
    }

    fn on_rreq(
        &mut self,
        from: NodeId,
        rreq: Rreq,
        now: Tick,
        link_cost: u32,
        actions: &mut Vec<RouteAction>,
    ) {
        if seen_before(
            &mut self.seen_rreq,
            (rreq.origin, rreq.id),
            now,
            self.config.rreq_cache_capacity,
            self.config.route_lifetime,
        ) {
            return;
        }
        let reverse = self.reverse_route(from, &rreq, now, link_cost);
        self.install(reverse, now);
        if rreq.target == self.id {
            self.seq = bump32(self.seq);
            let reply = Rrep {
                origin: rreq.origin,
                target: self.id,
                target_seq: self.seq,
                id: rreq.id,
                hops: 0,
                cost: 0,
            };
            self.stats.rrep_sent = self.stats.rrep_sent.saturating_add(1);
            actions.push(RouteAction::Send(RouteSend {
                dst: Some(from),
                class: PacketClass::Control,
                packet: RoutePacket::Rrep(reply),
            }));
            actions.push(RouteAction::Event(RouteEvent::ReplySent {
                origin: rreq.origin,
            }));
            return;
        }
        if rreq.hop_limit <= 1 {
            return;
        }
        let next = Rreq {
            origin: rreq.origin,
            target: rreq.target,
            origin_seq: rreq.origin_seq,
            id: rreq.id,
            hop_limit: rreq.hop_limit - 1,
            cost: rreq.cost.saturating_add(link_cost).min(MAX_COST),
            hops: rreq.hops.saturating_add(1),
        };
        if next.hops > MAX_WIRE_HOPS {
            return;
        }
        self.stats.rreq_forwarded = self.stats.rreq_forwarded.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: None,
            class: PacketClass::Control,
            packet: RoutePacket::Rreq(next),
        }));
    }

    fn reverse_route(&self, from: NodeId, rreq: &Rreq, now: Tick, link_cost: u32) -> RouteEntry {
        RouteEntry {
            dst: rreq.origin,
            next_hop: from,
            hops: rreq.hops.saturating_add(1),
            cost: rreq.cost.saturating_add(link_cost).min(MAX_COST),
            seq: rreq.origin_seq,
            expires_at: now.saturating_add(self.config.route_lifetime),
            last_used: now,
            state: RouteState::Active,
        }
    }

    fn on_rrep(
        &mut self,
        from: NodeId,
        rrep: Rrep,
        now: Tick,
        link_cost: u32,
        actions: &mut Vec<RouteAction>,
    ) {
        if rrep.target == self.id {
            return;
        }
        let entry = RouteEntry {
            dst: rrep.target,
            next_hop: from,
            hops: rrep.hops.saturating_add(1),
            cost: rrep.cost.saturating_add(link_cost).min(MAX_COST),
            seq: rrep.target_seq,
            expires_at: now.saturating_add(self.config.route_lifetime),
            last_used: now,
            state: RouteState::Active,
        };
        if entry.hops > MAX_WIRE_HOPS {
            return;
        }
        let update = self.table.insert(entry, now);
        if update == RouteUpdate::Ignored {
            self.stats.table_ignores = self.stats.table_ignores.saturating_add(1);
        }
        if rrep.origin == self.id {
            self.stats.route_discoveries = self.stats.route_discoveries.saturating_add(1);
            actions.push(RouteAction::Event(RouteEvent::RouteDiscovered {
                target: rrep.target,
                next_hop: from,
                hops: entry.hops,
                cost: entry.cost,
            }));
            self.flush_pending(now, actions);
            return;
        }
        let toward_origin = self
            .table
            .lookup(rrep.origin, now)
            .map(|route| route.next_hop);
        let Some(next_hop) = toward_origin else {
            return;
        };
        if next_hop == self.id || next_hop == rrep.target {
            return;
        }
        let forwarded = Rrep {
            origin: rrep.origin,
            target: rrep.target,
            target_seq: rrep.target_seq,
            id: rrep.id,
            hops: rrep.hops.saturating_add(1),
            cost: rrep.cost.saturating_add(link_cost).min(MAX_COST),
        };
        self.stats.rrep_forwarded = self.stats.rrep_forwarded.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: Some(next_hop),
            class: PacketClass::Control,
            packet: RoutePacket::Rrep(forwarded),
        }));
    }

    fn on_rerr(&mut self, from: NodeId, rerr: Rerr, now: Tick, actions: &mut Vec<RouteAction>) {
        if seen_before(
            &mut self.seen_rerr,
            (rerr.origin, rerr.id),
            now,
            self.config.rreq_cache_capacity,
            self.config.route_lifetime,
        ) {
            return;
        }
        let removed = self.table.invalidate_list(&rerr.unreachable, from);
        self.note_broken(removed, from, actions);
        if rerr.hop_limit <= 1 || rerr.unreachable.is_empty() {
            return;
        }
        let forwarded = Rerr {
            origin: rerr.origin,
            id: rerr.id,
            hop_limit: rerr.hop_limit - 1,
            unreachable: rerr.unreachable,
        };
        self.stats.rerr_forwarded = self.stats.rerr_forwarded.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: None,
            class: PacketClass::Control,
            packet: RoutePacket::Rerr(forwarded),
        }));
    }

    fn on_data(
        &mut self,
        from: NodeId,
        data: DataPacket,
        now: Tick,
        actions: &mut Vec<RouteAction>,
    ) {
        if data.target == self.id {
            let duplicate = seen_before(
                &mut self.delivered,
                (data.origin, data.flow, data.seq),
                now,
                self.config.rreq_cache_capacity,
                self.config.route_lifetime,
            );
            if duplicate {
                self.stats.duplicates = self.stats.duplicates.saturating_add(1);
                actions.push(RouteAction::Drop(RouteDrop {
                    origin: data.origin,
                    target: data.target,
                    flow: data.flow,
                    seq: data.seq,
                    reason: DropReason::Duplicate,
                }));
            } else {
                self.stats.data_delivered = self.stats.data_delivered.saturating_add(1);
                actions.push(RouteAction::Deliver(Delivery {
                    origin: data.origin,
                    target: data.target,
                    flow: data.flow,
                    seq: data.seq,
                    hops: data.hops,
                    created_tick: data.created_tick,
                    payload: data.payload,
                }));
            }
            return;
        }
        if data.ttl == 0 {
            self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
            actions.push(RouteAction::Drop(RouteDrop {
                origin: data.origin,
                target: data.target,
                flow: data.flow,
                seq: data.seq,
                reason: DropReason::HopLimit,
            }));
            return;
        }
        let route = self.table.lookup(data.target, now).copied();
        match route {
            Some(route) if route.next_hop != from => {
                self.table
                    .refresh(data.target, now, self.config.route_lifetime);
                let forwarded = DataPacket {
                    origin: data.origin,
                    target: data.target,
                    flow: data.flow,
                    seq: data.seq,
                    ttl: data.ttl - 1,
                    hops: data.hops.saturating_add(1),
                    created_tick: data.created_tick,
                    payload: data.payload,
                };
                self.stats.data_forwarded = self.stats.data_forwarded.saturating_add(1);
                actions.push(RouteAction::Send(RouteSend {
                    dst: Some(route.next_hop),
                    class: PacketClass::Data,
                    packet: RoutePacket::Data(forwarded),
                }));
            }
            Some(_) => {
                self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
                actions.push(RouteAction::Drop(RouteDrop {
                    origin: data.origin,
                    target: data.target,
                    flow: data.flow,
                    seq: data.seq,
                    reason: DropReason::Loop,
                }));
                let seq = self.table.entry(data.target).map_or(0, |entry| entry.seq);
                self.broadcast_rerr(vec![(data.target, seq)], actions);
            }
            None => {
                self.stats.data_dropped = self.stats.data_dropped.saturating_add(1);
                actions.push(RouteAction::Drop(RouteDrop {
                    origin: data.origin,
                    target: data.target,
                    flow: data.flow,
                    seq: data.seq,
                    reason: DropReason::NoRoute,
                }));
                let seq = self.table.entry(data.target).map_or(0, |entry| entry.seq);
                self.broadcast_rerr(vec![(data.target, seq)], actions);
            }
        }
    }

    fn send_data(
        &mut self,
        target: NodeId,
        next_hop: NodeId,
        flow: u32,
        seq: u32,
        created_tick: Tick,
        now: Tick,
        payload: Vec<u8>,
        actions: &mut Vec<RouteAction>,
    ) {
        self.table.refresh(target, now, self.config.route_lifetime);
        self.stats.data_sent = self.stats.data_sent.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: Some(next_hop),
            class: PacketClass::Data,
            packet: RoutePacket::Data(DataPacket {
                origin: self.id,
                target,
                flow,
                seq,
                ttl: self.config.data_ttl,
                hops: 1,
                created_tick,
                payload,
            }),
        }));
    }

    fn install(&mut self, entry: RouteEntry, now: Tick) {
        if let RouteUpdate::Ignored = self.table.insert(entry, now) {
            self.stats.table_ignores = self.stats.table_ignores.saturating_add(1);
        }
    }

    fn broadcast_rerr(&mut self, unreachable: Vec<(NodeId, u32)>, actions: &mut Vec<RouteAction>) {
        if unreachable.is_empty() {
            return;
        }
        let count = unreachable.len();
        let id = self.next_rerr_id;
        self.next_rerr_id = bump32(self.next_rerr_id);
        self.stats.rerr_sent = self.stats.rerr_sent.saturating_add(1);
        actions.push(RouteAction::Send(RouteSend {
            dst: None,
            class: PacketClass::Control,
            packet: RoutePacket::Rerr(Rerr {
                origin: self.id,
                id,
                hop_limit: self.config.max_hops,
                unreachable,
            }),
        }));
        actions.push(RouteAction::Event(RouteEvent::ErrorSent { count }));
    }
}

fn from_unknown(id: NodeId) -> bool {
    id as usize >= MAX_NODES
}

fn bump32(value: u32) -> u32 {
    let next = value.wrapping_add(1);
    if next == 0 {
        1
    } else {
        next
    }
}

fn seen_before<K: Ord + Copy>(
    map: &mut BTreeMap<K, Tick>,
    key: K,
    now: Tick,
    capacity: usize,
    ttl: Tick,
) -> bool {
    let capacity = capacity.max(1);
    if let Some(&seen) = map.get(&key) {
        if now.saturating_sub(seen) < ttl {
            map.insert(key, now);
            return true;
        }
        map.remove(&key);
    }
    if map.len() >= capacity {
        let victim = map
            .iter()
            .min_by_key(|(candidate, seen)| (**seen, **candidate))
            .map(|(candidate, _)| *candidate);
        if let Some(victim) = victim {
            map.remove(&victim);
        }
    }
    map.insert(key, now);
    false
}

/// Route node construction error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteError {
    /// Node id is outside the supported range.
    InvalidNode(NodeId),
    /// Configuration failed validation.
    InvalidConfig(RouteConfigError),
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RouteError::InvalidNode(id) => write!(f, "invalid route node {id}"),
            RouteError::InvalidConfig(error) => write!(f, "invalid route config: {error}"),
        }
    }
}

impl std::error::Error for RouteError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: NodeId) -> RouteNode {
        RouteNode::new(id, RouteConfig::default()).unwrap()
    }

    #[test]
    fn construction_validates_inputs() {
        assert_eq!(
            RouteNode::new(99, RouteConfig::default()).unwrap_err(),
            RouteError::InvalidNode(99)
        );
        let mut config = RouteConfig::default();
        config.max_hops = 0;
        assert!(matches!(
            RouteNode::new(1, config).unwrap_err(),
            RouteError::InvalidConfig(_)
        ));
        let n = node(5);
        assert_eq!(n.id(), 5);
        assert_eq!(n.pending_len(), 0);
        assert_eq!(n.neighbor_count(), 0);
        assert!(n.table().is_empty());
    }

    #[test]
    fn submit_without_route_starts_discovery() {
        let mut n = node(1);
        let actions = n.submit_data(2, 1, 1, vec![1, 2], 0);
        assert!(actions.iter().any(|a| matches!(
            a,
            RouteAction::Send(RouteSend {
                dst: None,
                packet: RoutePacket::Rreq(_),
                ..
            })
        )));
        assert_eq!(n.pending_len(), 1);
        assert_eq!(n.stats().rreq_sent, 1);
    }

    #[test]
    fn invalid_submissions_are_rejected() {
        let mut n = node(1);
        let actions = n.submit_data(1, 1, 1, vec![], 0);
        assert!(matches!(
            actions.as_slice(),
            [RouteAction::Drop(RouteDrop {
                reason: DropReason::Invalid,
                ..
            })]
        ));
        assert_eq!(n.stats().data_dropped, 1);
    }

    #[test]
    fn hello_timer_fires() {
        let mut n = node(1);
        let actions = n.tick(1000);
        assert!(actions.iter().any(|a| matches!(
            a,
            RouteAction::Send(RouteSend {
                packet: RoutePacket::Hello(_),
                ..
            })
        )));
    }

    #[test]
    fn route_error_broadcast_is_sound() {
        let mut n = node(1);
        let reply = Rrep {
            origin: 1,
            target: 3,
            target_seq: 9,
            id: 1,
            hops: 0,
            cost: 0,
        };
        let learned = n.on_packet(2, RoutePacket::Rrep(reply), 1, 100);
        assert!(learned.iter().any(|a| matches!(
            a,
            RouteAction::Event(RouteEvent::RouteDiscovered { target: 3, .. })
        )));
        assert!(n.has_route(3, 2));
        let actions = n.on_neighbor_down(2, 5);
        assert!(actions
            .iter()
            .any(|a| matches!(a, RouteAction::Event(RouteEvent::NeighborDown { node: 2 }))));
        assert!(actions.iter().any(|a| matches!(
            a,
            RouteAction::Send(RouteSend {
                packet: RoutePacket::Rerr(_),
                ..
            })
        )));
        assert!(!n
            .on_neighbor_down(99, 6)
            .iter()
            .any(|a| matches!(a, RouteAction::Send(_))));
    }

    #[test]
    fn duplicate_delivery_is_suppressed() {
        let mut n = node(2);
        let data = DataPacket {
            origin: 1,
            target: 2,
            flow: 7,
            seq: 3,
            ttl: 5,
            hops: 1,
            created_tick: 0,
            payload: vec![9],
        };
        let first = n.on_packet(1, RoutePacket::Data(data.clone()), 10, 100);
        assert!(first.iter().any(|a| matches!(a, RouteAction::Deliver(_))));
        let second = n.on_packet(1, RoutePacket::Data(data), 11, 100);
        assert!(second.iter().any(|a| matches!(
            a,
            RouteAction::Drop(RouteDrop {
                reason: DropReason::Duplicate,
                ..
            })
        )));
        assert_eq!(n.stats().duplicates, 1);
    }

    #[test]
    fn route_stats_merge_saturates() {
        let mut a = RouteStats {
            rreq_sent: 1,
            data_delivered: 2,
            ..RouteStats::default()
        };
        let b = RouteStats {
            rreq_sent: 3,
            rerr_sent: 4,
            data_delivered: u64::MAX,
            ..RouteStats::default()
        };
        a.merge(&b);
        assert_eq!(a.rreq_sent, 4);
        assert_eq!(a.rerr_sent, 4);
        assert_eq!(a.data_delivered, u64::MAX);
    }

    #[test]
    fn reset_state_preserves_stats_and_sequence() {
        let mut n = node(1);
        let reply = Rrep {
            origin: 1,
            target: 3,
            target_seq: 4,
            id: 1,
            hops: 0,
            cost: 0,
        };
        let _ = n.on_packet(2, RoutePacket::Rrep(reply), 1, 100);
        let stats = n.stats();
        let seq = n.seq();
        assert!(n.has_route(3, 2));
        n.reset_state();
        assert!(!n.has_route(3, 2));
        assert_eq!(n.pending_len(), 0);
        assert_eq!(n.neighbor_count(), 0);
        assert_eq!(n.stats(), stats);
        assert_eq!(n.seq(), seq);
    }
}
