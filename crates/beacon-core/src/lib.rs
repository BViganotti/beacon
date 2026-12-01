//! Shared vocabulary for Beacon.
//!
//! Every other crate depends on this one, so it stays deliberately small:
//! identifiers, global safety limits, packet classes and measured time.

#![deny(missing_docs)]

pub mod limits;
pub mod rng;
pub mod ring;
pub mod stats;

/// A node identifier. Beacon supports at most [`MAX_NODES`] nodes.
pub type NodeId = u32;

/// Simulation time, measured in discrete slots. One slot is [`TICK_MS`] ms.
pub type Tick = u64;

/// Number of nodes in one scenario.
pub const MAX_NODES: usize = 64;

/// Milliseconds represented by one simulation tick.
pub const TICK_MS: u64 = 10;

/// Traffic class carried through MAC and routing layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PacketClass {
    /// Route discovery, replies, errors and neighbour beacons.
    Control,
    /// Application data.
    Data,
}

impl PacketClass {
    /// Stable lower-case name used in traces and JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            PacketClass::Control => "control",
            PacketClass::Data => "data",
        }
    }
}

/// Convert ticks to whole milliseconds, saturating on overflow.
pub fn tick_to_ms(ticks: Tick) -> u64 {
    ticks.saturating_mul(TICK_MS)
}

/// Convert ticks to seconds as a float.
pub fn tick_to_secs(ticks: Tick) -> f64 {
    ticks as f64 * TICK_MS as f64 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_conversion_is_saturating() {
        assert_eq!(tick_to_ms(10), 100);
        assert_eq!(tick_to_ms(u64::MAX), u64::MAX);
        assert!((tick_to_secs(100) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn packet_class_names_are_stable() {
        assert_eq!(PacketClass::Control.as_str(), "control");
        assert_eq!(PacketClass::Data.as_str(), "data");
    }
}
