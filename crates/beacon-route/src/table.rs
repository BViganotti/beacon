//! Per-node route table with sequence freshness and bounded capacity.

use super::codec::{MAX_COST, MAX_WIRE_HOPS};
use beacon_core::limits::MAX_ROUTE_ENTRIES;
use beacon_core::{NodeId, Tick};
use std::collections::BTreeMap;

/// Active or broken route state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteState {
    /// The route may be used for forwarding.
    Active,
    /// The downstream link failed; the entry is awaiting expiry or replacement.
    Broken,
}

/// One route to a destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteEntry {
    /// Destination.
    pub dst: NodeId,
    /// Next hop toward the destination.
    pub next_hop: NodeId,
    /// Number of links to the destination.
    pub hops: u16,
    /// Accumulated link cost.
    pub cost: u32,
    /// Freshness sequence advertised by the destination.
    pub seq: u32,
    /// Absolute tick after which the entry is invalid.
    pub expires_at: Tick,
    /// Last tick the route was used or refreshed.
    pub last_used: Tick,
    /// Whether the route is usable.
    pub state: RouteState,
}

impl RouteEntry {
    /// Whether the entry can forward at a tick.
    pub fn is_active_at(&self, now: Tick) -> bool {
        self.state == RouteState::Active && now < self.expires_at
    }
}

/// Result of inserting a candidate route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteUpdate {
    /// No previous entry existed.
    Inserted,
    /// An existing route was replaced by fresher or cheaper information.
    Replaced,
    /// The same route was observed again and its expiry was refreshed.
    Refreshed,
    /// The candidate was older or worse and was discarded.
    Ignored,
}

/// Route table counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RouteTableStats {
    /// New entries inserted.
    pub inserted: u64,
    /// Entries replaced by better candidates.
    pub replaced: u64,
    /// Entries refreshed in place.
    pub refreshed: u64,
    /// Candidates ignored as stale or worse.
    pub ignored: u64,
    /// Entries removed after expiry.
    pub expired: u64,
    /// Entries removed by link failure.
    pub invalidated: u64,
    /// Entries evicted to honour capacity.
    pub evicted: u64,
}

/// A bounded table keyed by destination.
#[derive(Clone, Debug)]
pub struct RouteTable {
    entries: BTreeMap<NodeId, RouteEntry>,
    capacity: usize,
    stats: RouteTableStats,
}

impl RouteTable {
    /// Build a table with a positive capacity not exceeding the global limit.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            capacity: capacity.clamp(1, MAX_ROUTE_ENTRIES),
            stats: RouteTableStats::default(),
        }
    }

    /// Configured capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Total entries including broken ones.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Counters.
    pub fn stats(&self) -> RouteTableStats {
        self.stats
    }

    /// All entries, ordered by destination.
    pub fn entries(&self) -> impl Iterator<Item = &RouteEntry> {
        self.entries.values()
    }

    /// One entry regardless of freshness.
    pub fn entry(&self, dst: NodeId) -> Option<&RouteEntry> {
        self.entries.get(&dst)
    }

    /// Active lookup at a tick.
    pub fn lookup(&self, dst: NodeId, now: Tick) -> Option<&RouteEntry> {
        self.entries
            .get(&dst)
            .filter(|entry| entry.is_active_at(now))
    }

    /// Number of active routes at a tick.
    pub fn active_len(&self, now: Tick) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.is_active_at(now))
            .count()
    }

    /// Insert or refresh a candidate. Candidates with an invalid metric are
    /// ignored rather than stored.
    pub fn insert(&mut self, candidate: RouteEntry, now: Tick) -> RouteUpdate {
        if candidate.cost > MAX_COST
            || candidate.hops > MAX_WIRE_HOPS
            || candidate.state != RouteState::Active
            || candidate.expires_at <= now
        {
            self.stats.ignored = self.stats.ignored.saturating_add(1);
            return RouteUpdate::Ignored;
        }
        if let Some(existing) = self.entries.get(&candidate.dst).copied() {
            let existing_active = existing.is_active_at(now);
            let better = !existing_active
                || seq_newer(candidate.seq, existing.seq)
                || (candidate.seq == existing.seq
                    && (candidate.cost < existing.cost
                        || (candidate.cost == existing.cost && candidate.hops < existing.hops)));
            if better {
                self.entries.insert(candidate.dst, candidate);
                self.stats.replaced = self.stats.replaced.saturating_add(1);
                RouteUpdate::Replaced
            } else if candidate.seq == existing.seq
                && candidate.cost == existing.cost
                && candidate.hops == existing.hops
            {
                let entry = self.entries.get_mut(&candidate.dst);
                if let Some(entry) = entry {
                    entry.expires_at = entry.expires_at.max(candidate.expires_at);
                    entry.last_used = candidate.last_used.max(entry.last_used);
                    entry.state = RouteState::Active;
                }
                self.stats.refreshed = self.stats.refreshed.saturating_add(1);
                RouteUpdate::Refreshed
            } else {
                self.stats.ignored = self.stats.ignored.saturating_add(1);
                RouteUpdate::Ignored
            }
        } else {
            if self.entries.len() >= self.capacity {
                if !self.evict_one(now) {
                    self.stats.ignored = self.stats.ignored.saturating_add(1);
                    return RouteUpdate::Ignored;
                }
            }
            self.entries.insert(candidate.dst, candidate);
            self.stats.inserted = self.stats.inserted.saturating_add(1);
            RouteUpdate::Inserted
        }
    }

    /// Extend an active route's lifetime after use.
    pub fn refresh(&mut self, dst: NodeId, now: Tick, lifetime: u64) -> bool {
        match self.entries.get_mut(&dst) {
            Some(entry) if entry.state == RouteState::Active => {
                entry.last_used = now;
                entry.expires_at = now.saturating_add(lifetime);
                true
            }
            _ => false,
        }
    }

    /// Mark a destination broken without removing it.
    pub fn mark_broken(&mut self, dst: NodeId) -> bool {
        match self.entries.get_mut(&dst) {
            Some(entry) if entry.state == RouteState::Active => {
                entry.state = RouteState::Broken;
                true
            }
            _ => false,
        }
    }

    /// Remove every route whose next hop is `next_hop`. Returns removed
    /// `(destination, sequence)` pairs for route error propagation.
    pub fn invalidate_via(&mut self, next_hop: NodeId) -> Vec<(NodeId, u32)> {
        let victims: Vec<NodeId> = self
            .entries
            .values()
            .filter(|entry| entry.next_hop == next_hop)
            .map(|entry| entry.dst)
            .collect();
        let mut removed = Vec::with_capacity(victims.len());
        for dst in victims {
            if let Some(entry) = self.entries.remove(&dst) {
                removed.push((dst, entry.seq));
                self.stats.invalidated = self.stats.invalidated.saturating_add(1);
            }
        }
        removed
    }

    /// Remove listed unreachable destinations only when they currently route
    /// through `via`.
    pub fn invalidate_list(
        &mut self,
        unreachable: &[(NodeId, u32)],
        via: NodeId,
    ) -> Vec<(NodeId, u32)> {
        let mut removed = Vec::new();
        for &(dst, seq) in unreachable {
            let matches = self.entries.get(&dst).is_some_and(|entry| {
                entry.next_hop == via && (seq == 0 || !seq_newer(entry.seq, seq))
            });
            if matches {
                if let Some(entry) = self.entries.remove(&dst) {
                    removed.push((dst, entry.seq));
                    self.stats.invalidated = self.stats.invalidated.saturating_add(1);
                }
            }
        }
        removed
    }

    /// Remove all expired entries and return them.
    pub fn expire(&mut self, now: Tick) -> Vec<(NodeId, u32)> {
        let expired: Vec<(NodeId, u32)> = self
            .entries
            .values()
            .filter(|entry| now >= entry.expires_at)
            .map(|entry| (entry.dst, entry.seq))
            .collect();
        for &(dst, _) in &expired {
            self.entries.remove(&dst);
            self.stats.expired = self.stats.expired.saturating_add(1);
        }
        expired
    }

    /// Remove one entry.
    pub fn remove(&mut self, dst: NodeId) -> Option<RouteEntry> {
        self.entries.remove(&dst)
    }

    /// Remove everything.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn evict_one(&mut self, now: Tick) -> bool {
        let victim = self
            .entries
            .values()
            .filter(|entry| !entry.is_active_at(now))
            .min_by_key(|entry| (entry.last_used, entry.dst))
            .map(|entry| entry.dst)
            .or_else(|| {
                self.entries
                    .values()
                    .min_by_key(|entry| (entry.last_used, entry.dst))
                    .map(|entry| entry.dst)
            });
        if let Some(dst) = victim {
            self.entries.remove(&dst);
            self.stats.evicted = self.stats.evicted.saturating_add(1);
            true
        } else {
            false
        }
    }
}

/// Serial-number comparison: is `a` newer than `b`, accounting for wrap?
pub fn seq_newer(a: u32, b: u32) -> bool {
    a != b && (a.wrapping_sub(b) as i32) > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        dst: NodeId,
        next: NodeId,
        hops: u16,
        cost: u32,
        seq: u32,
        expires: Tick,
    ) -> RouteEntry {
        RouteEntry {
            dst,
            next_hop: next,
            hops,
            cost,
            seq,
            expires_at: expires,
            last_used: 0,
            state: RouteState::Active,
        }
    }

    #[test]
    fn insert_lookup_and_expiry() {
        let mut table = RouteTable::new(8);
        assert!(table.is_empty());
        assert_eq!(
            table.insert(entry(2, 2, 1, 100, 1, 100), 0),
            RouteUpdate::Inserted
        );
        assert!(table.lookup(2, 50).is_some());
        assert_eq!(table.lookup(2, 100), None);
        assert_eq!(table.active_len(99), 1);
        let expired = table.expire(100);
        assert_eq!(expired, vec![(2, 1)]);
        assert!(table.lookup(2, 100).is_none());
        assert_eq!(table.stats().expired, 1);
    }

    #[test]
    fn fresher_sequence_wins_even_with_worse_cost() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 2, 1, 100, 5, 100), 0);
        assert_eq!(
            table.insert(entry(2, 3, 3, 900, 6, 100), 0),
            RouteUpdate::Replaced
        );
        assert_eq!(table.lookup(2, 1).unwrap().next_hop, 3);
        assert_eq!(
            table.insert(entry(2, 4, 1, 50, 5, 100), 0),
            RouteUpdate::Ignored
        );
        assert_eq!(table.lookup(2, 1).unwrap().next_hop, 3);
    }

    #[test]
    fn equal_sequence_prefers_lower_cost_then_hops() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 2, 3, 500, 5, 100), 0);
        assert_eq!(
            table.insert(entry(2, 3, 2, 500, 5, 100), 0),
            RouteUpdate::Replaced
        );
        assert_eq!(
            table.insert(entry(2, 4, 2, 400, 5, 100), 0),
            RouteUpdate::Replaced
        );
        assert_eq!(
            table.insert(entry(2, 5, 1, 600, 5, 100), 0),
            RouteUpdate::Ignored
        );
        assert_eq!(table.lookup(2, 0).unwrap().next_hop, 4);
    }

    #[test]
    fn exact_duplicate_refreshes() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 2, 1, 100, 5, 100), 0);
        let mut again = entry(2, 2, 1, 100, 5, 200);
        again.last_used = 5;
        assert_eq!(table.insert(again, 1), RouteUpdate::Refreshed);
        let stored = table.lookup(2, 150).unwrap();
        assert_eq!(stored.expires_at, 200);
        assert_eq!(stored.last_used, 5);
        assert_eq!(table.stats().refreshed, 1);
    }

    #[test]
    fn expired_entry_can_be_replaced_by_older_sequence() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 2, 1, 100, 50, 10), 0);
        assert_eq!(
            table.insert(entry(2, 3, 1, 100, 4, 100), 20),
            RouteUpdate::Replaced
        );
        assert_eq!(table.lookup(2, 20).unwrap().next_hop, 3);
    }

    #[test]
    fn invalid_metrics_are_ignored() {
        let mut table = RouteTable::new(8);
        assert_eq!(
            table.insert(entry(2, 2, 1, MAX_COST + 1, 1, 100), 0),
            RouteUpdate::Ignored
        );
        assert_eq!(
            table.insert(entry(2, 2, MAX_WIRE_HOPS + 1, 1, 1, 100), 0),
            RouteUpdate::Ignored
        );
        assert_eq!(
            table.insert(entry(2, 2, 1, 1, 1, 0), 0),
            RouteUpdate::Ignored
        );
        let mut broken = entry(2, 2, 1, 1, 1, 100);
        broken.state = RouteState::Broken;
        assert_eq!(table.insert(broken, 0), RouteUpdate::Ignored);
        assert!(table.is_empty());
    }

    #[test]
    fn invalidate_via_removes_dependent_routes() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 3, 1, 100, 1, 100), 0);
        table.insert(entry(4, 3, 1, 100, 1, 100), 0);
        table.insert(entry(5, 6, 1, 100, 1, 100), 0);
        let mut removed = table.invalidate_via(3);
        removed.sort_unstable();
        assert_eq!(removed, vec![(2, 1), (4, 1)]);
        assert!(table.lookup(5, 0).is_some());
        assert_eq!(table.stats().invalidated, 2);
    }

    #[test]
    fn invalidate_list_checks_via_and_sequence() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 3, 1, 100, 7, 100), 0);
        table.insert(entry(4, 5, 1, 100, 9, 100), 0);
        let removed = table.invalidate_list(&[(2, 7), (4, 1)], 3);
        assert_eq!(removed, vec![(2, 7)]);
        assert!(table.lookup(2, 0).is_none());
        assert!(table.lookup(4, 0).is_some());
        // A zero sequence means the sender has no freshness information and
        // asks the receiver to drop any route through it.
        table.insert(entry(6, 3, 1, 100, 12, 100), 0);
        let removed = table.invalidate_list(&[(6, 0)], 3);
        assert_eq!(removed, vec![(6, 12)]);
        assert!(table.lookup(6, 0).is_none());
    }

    #[test]
    fn refresh_and_break() {
        let mut table = RouteTable::new(8);
        table.insert(entry(2, 2, 1, 100, 1, 50), 0);
        assert!(table.refresh(2, 40, 100));
        assert_eq!(table.lookup(2, 139).unwrap().expires_at, 140);
        assert!(table.mark_broken(2));
        assert!(!table.mark_broken(2));
        assert!(table.lookup(2, 41).is_none());
        assert!(!table.refresh(99, 0, 10));
    }

    #[test]
    fn capacity_evicts_deterministically() {
        let mut table = RouteTable::new(2);
        table.insert(entry(2, 2, 1, 100, 1, 100), 0);
        table.insert(entry(3, 3, 1, 100, 1, 100), 0);
        assert_eq!(table.len(), 2);
        table.insert(entry(4, 4, 1, 100, 1, 100), 0);
        assert_eq!(table.len(), 2);
        assert!(table.entry(2).is_none());
        assert!(table.entry(4).is_some());
        assert_eq!(table.stats().evicted, 1);
        table.clear();
        assert!(table.is_empty());
        assert_eq!(table.capacity(), 2);
    }

    #[test]
    fn serial_sequence_comparison_wraps() {
        assert!(seq_newer(1, 0));
        assert!(!seq_newer(0, 1));
        assert!(!seq_newer(5, 5));
        assert!(seq_newer(0, u32::MAX));
        assert!(seq_newer(2, u32::MAX - 1));
        assert!(!seq_newer(u32::MAX, 0));
    }

    #[test]
    fn removal_and_broken_state() {
        let mut table = RouteTable::new(4);
        let mut broken = entry(2, 2, 1, 100, 1, 100);
        broken.state = RouteState::Broken;
        table.insert(entry(3, 3, 1, 100, 1, 100), 0);
        assert!(table.remove(3).is_some());
        assert!(table.remove(3).is_none());
        assert!(!broken.is_active_at(0));
        assert!(!RouteEntry {
            expires_at: 5,
            ..entry(2, 2, 1, 1, 1, 5)
        }
        .is_active_at(5));
    }
}
