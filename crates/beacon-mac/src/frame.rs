//! MAC frames and linkage to upper-layer payloads.

use beacon_core::limits::MAX_FRAME_BYTES;
use beacon_core::{NodeId, PacketClass, Tick, MAX_NODES};

/// A frame waiting for or occupying a MAC slot. `dst == None` is a broadcast.
///
/// The MAC does not interpret `payload`; routing control messages and
/// application data are opaque byte strings checked only for size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Unique frame identifier allocated by the scheduler.
    pub id: u64,
    /// Transmitting node.
    pub src: NodeId,
    /// Destination node, or `None` for a broadcast.
    pub dst: Option<NodeId>,
    /// Scheduling class.
    pub class: PacketClass,
    /// Tick at which the frame was created.
    pub created_tick: Tick,
    /// Tick at which the frame becomes invalid.
    pub expires_at: Tick,
    /// Number of transmission attempts already made.
    pub attempts: u8,
    /// Opaque upper-layer bytes.
    pub payload: Vec<u8>,
}

impl Frame {
    /// Construct a frame after validating addressing, payload size and TTL.
    pub fn new(
        id: u64,
        src: NodeId,
        dst: Option<NodeId>,
        class: PacketClass,
        created_tick: Tick,
        ttl_ticks: u64,
        payload: Vec<u8>,
    ) -> Result<Self, FrameError> {
        if dst == Some(src) {
            return Err(FrameError::SelfAddressed);
        }
        if payload.len() > MAX_FRAME_BYTES {
            return Err(FrameError::PayloadTooLarge);
        }
        if src as usize >= MAX_NODES {
            return Err(FrameError::InvalidNode);
        }
        if let Some(dst) = dst {
            if dst as usize >= MAX_NODES {
                return Err(FrameError::InvalidNode);
            }
        }
        if ttl_ticks == 0 {
            return Err(FrameError::InvalidLifetime);
        }
        let expires_at = created_tick.saturating_add(ttl_ticks);
        if expires_at <= created_tick {
            return Err(FrameError::InvalidLifetime);
        }
        Ok(Self {
            id,
            src,
            dst,
            class,
            created_tick,
            expires_at,
            attempts: 0,
            payload,
        })
    }

    /// Whether the frame is a broadcast.
    pub fn is_broadcast(&self) -> bool {
        self.dst.is_none()
    }

    /// Payload length in bytes.
    pub fn payload_len(&self) -> usize {
        self.payload.len()
    }

    /// Whether the frame has expired at a tick.
    pub fn is_expired(&self, now: Tick) -> bool {
        now >= self.expires_at
    }
}

/// Frame construction error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Source and destination are identical.
    SelfAddressed,
    /// Payload exceeds [`MAX_FRAME_BYTES`].
    PayloadTooLarge,
    /// A node id exceeds the supported range.
    InvalidNode,
    /// TTL was zero or overflowed the tick range.
    InvalidLifetime,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            FrameError::SelfAddressed => "frame source and destination are equal",
            FrameError::PayloadTooLarge => "frame payload is too large",
            FrameError::InvalidNode => "frame node id is out of range",
            FrameError::InvalidLifetime => "frame lifetime is invalid",
        })
    }
}

impl std::error::Error for FrameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructs_valid_frames() {
        let frame = Frame::new(
            7,
            1,
            Some(2),
            PacketClass::Data,
            10,
            50,
            vec![1, 2, 3],
        )
        .unwrap();
        assert_eq!(frame.id, 7);
        assert_eq!(frame.src, 1);
        assert_eq!(frame.dst, Some(2));
        assert!(!frame.is_broadcast());
        assert_eq!(frame.payload_len(), 3);
        assert!(!frame.is_expired(59));
        assert!(frame.is_expired(60));
        assert!(frame.is_expired(1000));
        let broadcast = Frame::new(8, 1, None, PacketClass::Control, 0, 10, vec![]).unwrap();
        assert!(broadcast.is_broadcast());
    }

    #[test]
    fn rejects_invalid_frames() {
        assert_eq!(
            Frame::new(1, 2, Some(2), PacketClass::Data, 0, 10, vec![]).unwrap_err(),
            FrameError::SelfAddressed
        );
        assert_eq!(
            Frame::new(
                1,
                1,
                Some(2),
                PacketClass::Data,
                0,
                10,
                vec![0; MAX_FRAME_BYTES + 1]
            )
            .unwrap_err(),
            FrameError::PayloadTooLarge
        );
        assert_eq!(
            Frame::new(1, 1, None, PacketClass::Data, 0, 0, vec![]).unwrap_err(),
            FrameError::InvalidLifetime
        );
        assert_eq!(
            Frame::new(1, u32::MAX, None, PacketClass::Data, 0, 1, vec![]).unwrap_err(),
            FrameError::InvalidNode
        );
        assert!(FrameError::PayloadTooLarge
            .to_string()
            .contains("payload"));
    }

    #[test]
    fn maximum_payload_is_accepted() {
        let frame = Frame::new(
            1,
            1,
            None,
            PacketClass::Data,
            0,
            1,
            vec![7; MAX_FRAME_BYTES],
        );
        assert!(frame.is_ok());
    }
}
