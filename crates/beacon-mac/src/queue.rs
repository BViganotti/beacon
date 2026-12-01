//! Bounded per-node MAC queues with control priority.

use super::Frame;
use beacon_core::limits::{MAX_CONTROL_QUEUE, MAX_DATA_QUEUE, MAX_QUEUE_FRAMES};
use beacon_core::{NodeId, PacketClass, Tick};
use std::collections::VecDeque;

/// Queue capacities for one node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueConfig {
    /// Maximum control frames retained.
    pub control_capacity: usize,
    /// Maximum data frames retained.
    pub data_capacity: usize,
}

impl Default for QueueConfig {
    fn default() -> Self {
        Self {
            control_capacity: MAX_CONTROL_QUEUE,
            data_capacity: MAX_DATA_QUEUE,
        }
    }
}

impl QueueConfig {
    /// Validate capacities against global limits.
    pub fn validate(&self) -> Result<(), QueueConfigError> {
        if self.control_capacity == 0 || self.data_capacity == 0 {
            return Err(QueueConfigError::Zero);
        }
        if self.control_capacity > MAX_QUEUE_FRAMES || self.data_capacity > MAX_QUEUE_FRAMES {
            return Err(QueueConfigError::TooLarge);
        }
        if self.control_capacity + self.data_capacity > MAX_QUEUE_FRAMES {
            return Err(QueueConfigError::TooLarge);
        }
        Ok(())
    }

    /// Total capacity across both queues.
    pub fn total(&self) -> usize {
        self.control_capacity + self.data_capacity
    }
}

/// Queue configuration error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueConfigError {
    /// A capacity was zero.
    Zero,
    /// A capacity or the combined capacity exceeded limits.
    TooLarge,
}

impl std::fmt::Display for QueueConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            QueueConfigError::Zero => "queue capacity must be positive",
            QueueConfigError::TooLarge => "queue capacity exceeds the global limit",
        })
    }
}

impl std::error::Error for QueueConfigError {}

/// Counters tracked by a queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueueStats {
    /// Frames accepted into a queue.
    pub enqueued: u64,
    /// Frames removed for transmission.
    pub dequeued: u64,
    /// Frames discarded because a queue was full.
    pub full_drops: u64,
    /// Frames discarded after their lifetime elapsed.
    pub expired_drops: u64,
    /// Highest combined queue depth observed.
    pub max_depth: usize,
}

/// A bounded control queue and data queue. Control frames are always dequeued
/// before data frames.
#[derive(Clone, Debug)]
pub struct MacQueue {
    control: VecDeque<Frame>,
    data: VecDeque<Frame>,
    config: QueueConfig,
    stats: QueueStats,
}

impl MacQueue {
    /// Build an empty queue.
    pub fn new(config: QueueConfig) -> Result<Self, QueueConfigError> {
        config.validate()?;
        Ok(Self {
            control: VecDeque::new(),
            data: VecDeque::new(),
            config,
            stats: QueueStats::default(),
        })
    }

    /// Queue capacities.
    pub fn config(&self) -> QueueConfig {
        self.config
    }

    /// Counters.
    pub fn stats(&self) -> QueueStats {
        self.stats
    }

    /// Add a frame to the matching queue. Full queues reject the frame and
    /// increment `full_drops`.
    pub fn enqueue(&mut self, frame: Frame) -> Result<(), QueueError> {
        match frame.class {
            PacketClass::Control => {
                if self.control.len() >= self.config.control_capacity {
                    self.stats.full_drops = self.stats.full_drops.saturating_add(1);
                    return Err(QueueError::Full);
                }
                self.control.push_back(frame);
            }
            PacketClass::Data => {
                if self.data.len() >= self.config.data_capacity {
                    self.stats.full_drops = self.stats.full_drops.saturating_add(1);
                    return Err(QueueError::Full);
                }
                self.data.push_back(frame);
            }
        }
        self.stats.enqueued = self.stats.enqueued.saturating_add(1);
        self.stats.max_depth = self.stats.max_depth.max(self.len());
        Ok(())
    }

    /// Put a frame back at the front of its queue after a failed transmission.
    /// Returns an error only if the queue is full.
    pub fn requeue_front(&mut self, frame: Frame) -> Result<(), QueueError> {
        match frame.class {
            PacketClass::Control => {
                if self.control.len() >= self.config.control_capacity {
                    self.stats.full_drops = self.stats.full_drops.saturating_add(1);
                    return Err(QueueError::Full);
                }
                self.control.push_front(frame);
            }
            PacketClass::Data => {
                if self.data.len() >= self.config.data_capacity {
                    self.stats.full_drops = self.stats.full_drops.saturating_add(1);
                    return Err(QueueError::Full);
                }
                self.data.push_front(frame);
            }
        }
        self.stats.max_depth = self.stats.max_depth.max(self.len());
        Ok(())
    }

    /// Drop every expired frame and return how many were removed.
    pub fn expire(&mut self, now: Tick) -> usize {
        let before = self.len();
        self.control.retain(|frame| !frame.is_expired(now));
        self.data.retain(|frame| !frame.is_expired(now));
        let removed = before - self.len();
        self.stats.expired_drops = self.stats.expired_drops.saturating_add(removed as u64);
        removed
    }

    /// Remove and return the next frame, control before data. Expired frames at
    /// the head are discarded before selection.
    pub fn take_next(&mut self, now: Tick) -> Option<Frame> {
        loop {
            let candidate = match self.control.front() {
                Some(frame) => frame,
                None => self.data.front()?,
            };
            if candidate.is_expired(now) {
                let frame = self.control.pop_front().or_else(|| self.data.pop_front());
                if let Some(frame) = frame {
                    self.stats.expired_drops = self.stats.expired_drops.saturating_add(1);
                    debug_assert!(frame.is_expired(now));
                }
                continue;
            }
            let frame = self.control.pop_front().or_else(|| self.data.pop_front())?;
            self.stats.dequeued = self.stats.dequeued.saturating_add(1);
            return Some(frame);
        }
    }

    /// Combined queue depth.
    pub fn len(&self) -> usize {
        self.control.len() + self.data.len()
    }

    /// Whether both queues are empty.
    pub fn is_empty(&self) -> bool {
        self.control.is_empty() && self.data.is_empty()
    }

    /// Control queue depth.
    pub fn control_len(&self) -> usize {
        self.control.len()
    }

    /// Data queue depth.
    pub fn data_len(&self) -> usize {
        self.data.len()
    }

    /// Remove all frames without counting them as expiry drops.
    pub fn clear(&mut self) -> usize {
        let removed = self.len();
        self.control.clear();
        self.data.clear();
        removed
    }

    /// Whether any queued frame belongs to `src`.
    pub fn contains_src(&self, src: NodeId) -> bool {
        self.control
            .iter()
            .chain(self.data.iter())
            .any(|f| f.src == src)
    }
}

/// Queue operation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueError {
    /// The target queue is full.
    Full,
}

impl std::fmt::Display for QueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("mac queue is full")
    }
}

impl std::error::Error for QueueError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: u64, class: PacketClass, created: Tick, ttl: u64) -> Frame {
        Frame::new(id, 1, None, class, created, ttl, vec![0; 4]).unwrap()
    }

    fn queue(control: usize, data: usize) -> MacQueue {
        MacQueue::new(QueueConfig {
            control_capacity: control,
            data_capacity: data,
        })
        .unwrap()
    }

    #[test]
    fn control_has_priority_and_fifo_order() {
        let mut q = queue(4, 4);
        q.enqueue(frame(1, PacketClass::Data, 0, 100)).unwrap();
        q.enqueue(frame(2, PacketClass::Data, 0, 100)).unwrap();
        q.enqueue(frame(3, PacketClass::Control, 0, 100)).unwrap();
        assert_eq!(q.len(), 3);
        assert_eq!(q.take_next(0).unwrap().id, 3);
        assert_eq!(q.take_next(0).unwrap().id, 1);
        assert_eq!(q.take_next(0).unwrap().id, 2);
        assert!(q.take_next(0).is_none());
    }

    #[test]
    fn queues_are_bounded() {
        let mut q = queue(2, 2);
        for id in 0..2 {
            q.enqueue(frame(id, PacketClass::Control, 0, 100)).unwrap();
        }
        assert_eq!(
            q.enqueue(frame(9, PacketClass::Control, 0, 100)),
            Err(QueueError::Full)
        );
        for id in 0..2 {
            q.enqueue(frame(id + 10, PacketClass::Data, 0, 100))
                .unwrap();
        }
        assert_eq!(
            q.enqueue(frame(19, PacketClass::Data, 0, 100)),
            Err(QueueError::Full)
        );
        assert_eq!(q.stats().full_drops, 2);
        assert_eq!(q.stats().max_depth, 4);
        assert_eq!(q.len(), 4);
    }

    #[test]
    fn expiry_removes_frames_everywhere() {
        let mut q = queue(4, 4);
        q.enqueue(frame(1, PacketClass::Control, 0, 5)).unwrap();
        q.enqueue(frame(2, PacketClass::Data, 0, 50)).unwrap();
        assert_eq!(q.expire(4), 0);
        assert_eq!(q.expire(5), 1);
        assert_eq!(q.len(), 1);
        assert_eq!(q.stats().expired_drops, 1);
        assert_eq!(q.take_next(100), None);
        assert_eq!(q.stats().expired_drops, 2);
    }

    #[test]
    fn requeue_front_restores_order() {
        let mut q = queue(2, 2);
        q.enqueue(frame(1, PacketClass::Data, 0, 100)).unwrap();
        q.enqueue(frame(2, PacketClass::Data, 0, 100)).unwrap();
        let first = q.take_next(0).unwrap();
        q.requeue_front(first).unwrap();
        assert_eq!(q.take_next(0).unwrap().id, 1);
        assert_eq!(q.take_next(0).unwrap().id, 2);
    }

    #[test]
    fn requeue_respects_capacity() {
        let mut q = queue(1, 1);
        q.enqueue(frame(1, PacketClass::Control, 0, 100)).unwrap();
        let extra = frame(2, PacketClass::Control, 0, 100);
        assert_eq!(q.requeue_front(extra), Err(QueueError::Full));
        assert_eq!(q.stats().full_drops, 1);
    }

    #[test]
    fn clear_and_contains() {
        let mut q = queue(2, 2);
        q.enqueue(frame(1, PacketClass::Data, 0, 100)).unwrap();
        assert!(q.contains_src(1));
        assert!(!q.contains_src(2));
        assert_eq!(q.clear(), 1);
        assert!(q.is_empty());
    }

    #[test]
    fn config_validation() {
        assert_eq!(
            QueueConfig {
                control_capacity: 0,
                data_capacity: 1
            }
            .validate(),
            Err(QueueConfigError::Zero)
        );
        assert_eq!(
            QueueConfig {
                control_capacity: 60,
                data_capacity: 60
            }
            .validate(),
            Err(QueueConfigError::TooLarge)
        );
        assert_eq!(QueueConfig::default().total(), 64);
        assert!(QueueConfigError::Zero.to_string().contains("positive"));
    }

    #[test]
    fn zero_ttl_is_rejected_before_queueing() {
        assert!(Frame::new(1, 1, None, PacketClass::Data, 0, 0, vec![]).is_err());
    }
}
