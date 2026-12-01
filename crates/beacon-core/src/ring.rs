//! Fixed-capacity ring buffer used for traces and charts.

use std::collections::VecDeque;

/// A bounded FIFO that silently evicts the oldest item when full.
#[derive(Clone, Debug)]
pub struct Ring<T> {
    items: VecDeque<T>,
    capacity: usize,
}

impl<T> Ring<T> {
    /// Create a ring with at least one slot.
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            items: VecDeque::with_capacity(capacity.min(4096)),
            capacity,
        }
    }

    /// Append one item, evicting the oldest if the ring is full.
    pub fn push(&mut self, value: T) {
        if self.items.len() == self.capacity {
            self.items.pop_front();
        }
        self.items.push_back(value);
    }

    /// Number of retained items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True when no item is retained.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Configured capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Remove all retained items.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Oldest retained item.
    pub fn front(&self) -> Option<&T> {
        self.items.front()
    }

    /// Newest retained item.
    pub fn back(&self) -> Option<&T> {
        self.items.back()
    }

    /// Iterate oldest to newest.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }

    /// Copy the retained items into a vector, oldest first.
    pub fn to_vec(&self) -> Vec<T>
    where
        T: Clone,
    {
        self.items.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newest_items() {
        let mut ring = Ring::new(3);
        for i in 0..5 {
            ring.push(i);
        }
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.to_vec(), vec![2, 3, 4]);
        assert_eq!(ring.front(), Some(&2));
        assert_eq!(ring.back(), Some(&4));
    }

    #[test]
    fn zero_capacity_is_safe() {
        let mut ring: Ring<u8> = Ring::new(0);
        assert_eq!(ring.capacity(), 1);
        ring.push(1);
        ring.push(2);
        assert_eq!(ring.to_vec(), vec![2]);
    }

    #[test]
    fn clear_and_empty_work() {
        let mut ring = Ring::new(8);
        assert!(ring.is_empty());
        ring.push("a");
        ring.push("b");
        assert_eq!(ring.len(), 2);
        ring.clear();
        assert!(ring.is_empty());
        assert_eq!(ring.front(), None);
        assert_eq!(ring.back(), None);
    }
}
