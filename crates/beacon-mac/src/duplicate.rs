//! Bounded duplicate suppression for delivered frames.

use beacon_core::{NodeId, Tick};
use std::collections::BTreeMap;

/// Remembers recent `(source, frame id)` pairs and expires them after a fixed
/// number of ticks. Memory is capped; the oldest entry is evicted first.
#[derive(Clone, Debug)]
pub struct DuplicateCache {
    entries: BTreeMap<(NodeId, u64), Tick>,
    capacity: usize,
    ttl_ticks: Tick,
    hits: u64,
    inserts: u64,
    evictions: u64,
}

impl DuplicateCache {
    /// Build a cache with a positive capacity and TTL.
    pub fn new(capacity: usize, ttl_ticks: Tick) -> Self {
        Self {
            entries: BTreeMap::new(),
            capacity: capacity.max(1),
            ttl_ticks: ttl_ticks.max(1),
            hits: 0,
            inserts: 0,
            evictions: 0,
        }
    }

    /// Check whether a frame was seen recently. A new frame is inserted and
    /// returns `false`; a live duplicate returns `true` and refreshes its
    /// retention time.
    pub fn check_and_insert(&mut self, src: NodeId, frame_id: u64, now: Tick) -> bool {
        self.prune(now);
        let key = (src, frame_id);
        if let Some(seen_at) = self.entries.get(&key).copied() {
            if now.saturating_sub(seen_at) < self.ttl_ticks {
                self.entries.insert(key, now);
                self.hits = self.hits.saturating_add(1);
                return true;
            }
            self.entries.remove(&key);
        }
        if self.entries.len() >= self.capacity {
            self.evict_one();
        }
        self.entries.insert(key, now);
        self.inserts = self.inserts.saturating_add(1);
        false
    }

    /// Drop all entries that are at least `ttl_ticks` old.
    pub fn prune(&mut self, now: Tick) -> usize {
        let ttl = self.ttl_ticks;
        let before = self.entries.len();
        self.entries
            .retain(|_, &mut seen_at| now.saturating_sub(seen_at) < ttl);
        before - self.entries.len()
    }

    /// Remove all entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Number of live remembered frames.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no frames are remembered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Duplicate checks that returned true.
    pub fn hits(&self) -> u64 {
        self.hits
    }

    /// New entries inserted.
    pub fn inserts(&self) -> u64 {
        self.inserts
    }

    /// Capacity evictions.
    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    fn evict_one(&mut self) {
        // Evict the entry with the oldest timestamp; ties break on the key so
        // the choice is deterministic.
        let victim = self
            .entries
            .iter()
            .min_by_key(|(key, seen_at)| (**seen_at, **key))
            .map(|(key, _)| *key);
        if let Some(key) = victim {
            self.entries.remove(&key);
            self.evictions = self.evictions.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_duplicates_and_expires() {
        let mut cache = DuplicateCache::new(8, 10);
        assert!(!cache.check_and_insert(1, 100, 0));
        assert!(cache.check_and_insert(1, 100, 5));
        assert!(!cache.check_and_insert(1, 101, 5));
        assert!(!cache.check_and_insert(2, 100, 5));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.hits(), 1);
        // Duplicate at tick 5 refreshed the entry; tick 14 is still inside TTL.
        assert!(cache.check_and_insert(1, 100, 14));
        assert_eq!(cache.len(), 3);
        assert!(!cache.check_and_insert(1, 100, 24));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn capacity_is_enforced_and_oldest_evicted() {
        let mut cache = DuplicateCache::new(4, 100);
        for id in 0..10 {
            assert!(!cache.check_and_insert(1, id, id));
            assert!(cache.len() <= 4);
        }
        assert_eq!(cache.evictions(), 6);
        assert_eq!(cache.inserts(), 10);
        // The oldest identifiers are gone; the newest are retained.
        assert!(cache.check_and_insert(1, 9, 10));
        assert!(!cache.check_and_insert(1, 0, 10));
    }

    #[test]
    fn prune_and_clear() {
        let mut cache = DuplicateCache::new(8, 4);
        cache.check_and_insert(1, 1, 0);
        cache.check_and_insert(1, 2, 2);
        assert_eq!(cache.prune(4), 1);
        assert_eq!(cache.len(), 1);
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.capacity(), 8);
    }

    #[test]
    fn zero_capacity_and_ttl_are_safe() {
        let mut cache = DuplicateCache::new(0, 0);
        assert_eq!(cache.capacity(), 1);
        assert!(!cache.check_and_insert(1, 1, 0));
        assert!(cache.check_and_insert(1, 1, 0));
        assert!(!cache.check_and_insert(1, 2, 1));
        assert_eq!(cache.len(), 1);
    }
}
