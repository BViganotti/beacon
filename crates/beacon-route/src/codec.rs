//! Wire codec for route control and data packets.
//!
//! Every packet is encoded in a compact big-endian binary form. The decoder is
//! total: any byte slice either produces a validated packet or a located error,
//! never a panic.

use beacon_core::limits::{MAX_PAYLOAD_BYTES, MAX_RERR_ENTRIES};
use beacon_core::{NodeId, Tick, MAX_NODES};

/// Maximum serialized packet size.
pub const MAX_PACKET_BYTES: usize = 1200;
/// Maximum route cost accepted from the wire.
pub const MAX_COST: u32 = 1_000_000;
/// Maximum route hop count accepted from the wire.
pub const MAX_WIRE_HOPS: u16 = 64;

/// A route request flooded toward a target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rreq {
    /// Discovering node.
    pub origin: NodeId,
    /// Desired destination.
    pub target: NodeId,
    /// Origin's sequence number for the target.
    pub origin_seq: u32,
    /// Unique request id within the origin.
    pub id: u32,
    /// Remaining forwarding budget.
    pub hop_limit: u8,
    /// Accumulated cost from the origin.
    pub cost: u32,
    /// Links traversed so far.
    pub hops: u16,
}

/// Unicast route reply from the target back to the origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rrep {
    /// Node that requested the route.
    pub origin: NodeId,
    /// Target that answered.
    pub target: NodeId,
    /// Freshness of the target's route information.
    pub target_seq: u32,
    /// Request id this reply answers.
    pub id: u32,
    /// Links traversed by the reply so far.
    pub hops: u16,
    /// Accumulated cost from the target.
    pub cost: u32,
}

/// Route error listing unreachable destinations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rerr {
    /// Node that originated the error.
    pub origin: NodeId,
    /// Unique error id within the origin.
    pub id: u32,
    /// Remaining propagation budget.
    pub hop_limit: u8,
    /// Destinations that became unreachable, with their last known sequence.
    pub unreachable: Vec<(NodeId, u32)>,
}

/// Neighbour beacon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// Sending node.
    pub origin: NodeId,
    /// Monotonic beacon sequence.
    pub seq: u32,
}

/// Application data carried hop by hop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataPacket {
    /// Original source.
    pub origin: NodeId,
    /// Final destination.
    pub target: NodeId,
    /// Traffic flow identifier.
    pub flow: u32,
    /// Per-flow sequence number.
    pub seq: u32,
    /// Remaining hop budget.
    pub ttl: u8,
    /// Links traversed so far.
    pub hops: u16,
    /// Creation tick, used for latency.
    pub created_tick: Tick,
    /// Opaque application bytes.
    pub payload: Vec<u8>,
}

/// Any packet understood by the routing layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutePacket {
    /// Route discovery.
    Rreq(Rreq),
    /// Route reply.
    Rrep(Rrep),
    /// Route error.
    Rerr(Rerr),
    /// Neighbour beacon.
    Hello(Hello),
    /// Application data.
    Data(DataPacket),
}

impl RoutePacket {
    /// Stable lower-case name.
    pub fn kind_name(&self) -> &'static str {
        match self {
            RoutePacket::Rreq(_) => "rreq",
            RoutePacket::Rrep(_) => "rrep",
            RoutePacket::Rerr(_) => "rerr",
            RoutePacket::Hello(_) => "hello",
            RoutePacket::Data(_) => "data",
        }
    }

    /// Whether this is a routing control packet.
    pub fn is_control(&self) -> bool {
        !matches!(self, RoutePacket::Data(_))
    }

    /// Validate all fields before encoding.
    pub fn validate(&self) -> Result<(), CodecError> {
        match self {
            RoutePacket::Rreq(rreq) => {
                validate_pair(rreq.origin, rreq.target)?;
                if rreq.hop_limit == 0 || rreq.hop_limit > 32 {
                    return Err(CodecError::new(0, "invalid hop limit"));
                }
                if rreq.hops > MAX_WIRE_HOPS || rreq.cost > MAX_COST {
                    return Err(CodecError::new(0, "route metric out of range"));
                }
                Ok(())
            }
            RoutePacket::Rrep(rrep) => {
                validate_pair(rrep.origin, rrep.target)?;
                if rrep.hops > MAX_WIRE_HOPS || rrep.cost > MAX_COST {
                    return Err(CodecError::new(0, "route metric out of range"));
                }
                Ok(())
            }
            RoutePacket::Rerr(rerr) => {
                validate_node(rerr.origin)?;
                if rerr.hop_limit == 0 || rerr.hop_limit > 32 {
                    return Err(CodecError::new(0, "invalid hop limit"));
                }
                if rerr.unreachable.len() > MAX_RERR_ENTRIES {
                    return Err(CodecError::new(0, "too many unreachable entries"));
                }
                let mut seen = Vec::new();
                for &(node, _) in &rerr.unreachable {
                    validate_node(node)?;
                    if node == rerr.origin {
                        return Err(CodecError::new(0, "route error names its origin"));
                    }
                    if seen.contains(&node) {
                        return Err(CodecError::new(0, "duplicate unreachable entry"));
                    }
                    seen.push(node);
                }
                Ok(())
            }
            RoutePacket::Hello(hello) => validate_node(hello.origin),
            RoutePacket::Data(data) => {
                validate_pair(data.origin, data.target)?;
                if data.ttl > 64 || data.hops > MAX_WIRE_HOPS {
                    return Err(CodecError::new(0, "data hop budget out of range"));
                }
                if data.payload.len() > MAX_PAYLOAD_BYTES {
                    return Err(CodecError::new(0, "data payload is too large"));
                }
                Ok(())
            }
        }
    }

    /// Encode to bytes, validating first.
    pub fn to_bytes(&self) -> Result<Vec<u8>, CodecError> {
        self.validate()?;
        let mut out = Vec::with_capacity(64);
        match self {
            RoutePacket::Rreq(rreq) => {
                out.push(1);
                put_u32(&mut out, rreq.origin);
                put_u32(&mut out, rreq.target);
                put_u32(&mut out, rreq.origin_seq);
                put_u32(&mut out, rreq.id);
                out.push(rreq.hop_limit);
                put_u32(&mut out, rreq.cost);
                put_u16(&mut out, rreq.hops);
            }
            RoutePacket::Rrep(rrep) => {
                out.push(2);
                put_u32(&mut out, rrep.origin);
                put_u32(&mut out, rrep.target);
                put_u32(&mut out, rrep.target_seq);
                put_u32(&mut out, rrep.id);
                put_u16(&mut out, rrep.hops);
                put_u32(&mut out, rrep.cost);
            }
            RoutePacket::Rerr(rerr) => {
                out.push(3);
                put_u32(&mut out, rerr.origin);
                put_u32(&mut out, rerr.id);
                out.push(rerr.hop_limit);
                out.push(rerr.unreachable.len() as u8);
                for &(node, seq) in &rerr.unreachable {
                    put_u32(&mut out, node);
                    put_u32(&mut out, seq);
                }
            }
            RoutePacket::Hello(hello) => {
                out.push(4);
                put_u32(&mut out, hello.origin);
                put_u32(&mut out, hello.seq);
            }
            RoutePacket::Data(data) => {
                out.push(5);
                put_u32(&mut out, data.origin);
                put_u32(&mut out, data.target);
                put_u32(&mut out, data.flow);
                put_u32(&mut out, data.seq);
                out.push(data.ttl);
                put_u16(&mut out, data.hops);
                put_u64(&mut out, data.created_tick);
                put_u16(&mut out, data.payload.len() as u16);
                out.extend_from_slice(&data.payload);
            }
        }
        Ok(out)
    }

    /// Decode and validate a packet.
    pub fn decode(bytes: &[u8]) -> Result<RoutePacket, CodecError> {
        if bytes.len() > MAX_PACKET_BYTES {
            return Err(CodecError::new(0, "packet exceeds size limit"));
        }
        let mut reader = Reader {
            data: bytes,
            pos: 0,
        };
        let kind = reader.byte()?;
        let packet = match kind {
            1 => RoutePacket::Rreq(Rreq {
                origin: reader.u32()?,
                target: reader.u32()?,
                origin_seq: reader.u32()?,
                id: reader.u32()?,
                hop_limit: reader.byte()?,
                cost: reader.u32()?,
                hops: reader.u16()?,
            }),
            2 => RoutePacket::Rrep(Rrep {
                origin: reader.u32()?,
                target: reader.u32()?,
                target_seq: reader.u32()?,
                id: reader.u32()?,
                hops: reader.u16()?,
                cost: reader.u32()?,
            }),
            3 => {
                let origin = reader.u32()?;
                let id = reader.u32()?;
                let hop_limit = reader.byte()?;
                let count = reader.byte()? as usize;
                if count > MAX_RERR_ENTRIES {
                    return Err(CodecError::new(reader.pos, "too many unreachable entries"));
                }
                let mut unreachable = Vec::with_capacity(count);
                for _ in 0..count {
                    unreachable.push((reader.u32()?, reader.u32()?));
                }
                RoutePacket::Rerr(Rerr {
                    origin,
                    id,
                    hop_limit,
                    unreachable,
                })
            }
            4 => RoutePacket::Hello(Hello {
                origin: reader.u32()?,
                seq: reader.u32()?,
            }),
            5 => {
                let origin = reader.u32()?;
                let target = reader.u32()?;
                let flow = reader.u32()?;
                let seq = reader.u32()?;
                let ttl = reader.byte()?;
                let hops = reader.u16()?;
                let created_tick = reader.u64()?;
                let length = reader.u16()? as usize;
                if length > MAX_PAYLOAD_BYTES {
                    return Err(CodecError::new(reader.pos, "data payload is too large"));
                }
                let payload = reader.take(length)?.to_vec();
                RoutePacket::Data(DataPacket {
                    origin,
                    target,
                    flow,
                    seq,
                    ttl,
                    hops,
                    created_tick,
                    payload,
                })
            }
            _ => return Err(CodecError::new(0, "unknown packet kind")),
        };
        if reader.pos != bytes.len() {
            return Err(CodecError::new(reader.pos, "trailing bytes"));
        }
        packet.validate()?;
        Ok(packet)
    }
}

fn validate_node(node: NodeId) -> Result<(), CodecError> {
    if node as usize >= MAX_NODES {
        Err(CodecError::new(0, "node id out of range"))
    } else {
        Ok(())
    }
}

fn validate_pair(origin: NodeId, target: NodeId) -> Result<(), CodecError> {
    validate_node(origin)?;
    validate_node(target)?;
    if origin == target {
        return Err(CodecError::new(0, "origin and target are equal"));
    }
    Ok(())
}

/// A located codec error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError {
    offset: usize,
    message: &'static str,
}

impl CodecError {
    fn new(offset: usize, message: &'static str) -> Self {
        Self { offset, message }
    }

    /// Byte offset at which decoding failed.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Reason text.
    pub fn message(&self) -> &'static str {
        self.message
    }
}

impl std::fmt::Display for CodecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "route codec error at byte {}: {}",
            self.offset, self.message
        )
    }
}

impl std::error::Error for CodecError {}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_be_bytes());
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], CodecError> {
        let end = self
            .pos
            .checked_add(count)
            .ok_or_else(|| CodecError::new(self.pos, "length overflow"))?;
        if end > self.data.len() {
            return Err(CodecError::new(self.pos, "truncated packet"));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, CodecError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, CodecError> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn u64(&mut self) -> Result<u64, CodecError> {
        let bytes = self.take(8)?;
        Ok(u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use beacon_core::rng::Rng;

    fn samples() -> Vec<RoutePacket> {
        vec![
            RoutePacket::Rreq(Rreq {
                origin: 1,
                target: 5,
                origin_seq: 9,
                id: 3,
                hop_limit: 12,
                cost: 400,
                hops: 2,
            }),
            RoutePacket::Rrep(Rrep {
                origin: 1,
                target: 5,
                target_seq: 11,
                id: 3,
                hops: 2,
                cost: 300,
            }),
            RoutePacket::Rerr(Rerr {
                origin: 2,
                id: 8,
                hop_limit: 5,
                unreachable: vec![(3, 1), (5, 9)],
            }),
            RoutePacket::Hello(Hello { origin: 7, seq: 42 }),
            RoutePacket::Data(DataPacket {
                origin: 1,
                target: 5,
                flow: 2,
                seq: 77,
                ttl: 10,
                hops: 1,
                created_tick: 1234,
                payload: vec![1, 2, 3, 4],
            }),
            RoutePacket::Data(DataPacket {
                origin: 1,
                target: 5,
                flow: 2,
                seq: 78,
                ttl: 10,
                hops: 0,
                created_tick: 0,
                payload: Vec::new(),
            }),
        ]
    }

    #[test]
    fn roundtrips_all_kinds() {
        for packet in samples() {
            let bytes = packet.to_bytes().unwrap();
            assert!(!bytes.is_empty());
            assert_eq!(RoutePacket::decode(&bytes).unwrap(), packet);
        }
    }

    #[test]
    fn golden_encoding_is_stable() {
        let hello = RoutePacket::Hello(Hello { origin: 3, seq: 9 });
        assert_eq!(hello.to_bytes().unwrap(), vec![4, 0, 0, 0, 3, 0, 0, 0, 9]);
        let rrep = RoutePacket::Rrep(Rrep {
            origin: 1,
            target: 2,
            target_seq: 3,
            id: 4,
            hops: 5,
            cost: 600,
        });
        assert_eq!(
            rrep.to_bytes().unwrap(),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 5, 0, 0, 2, 88]
        );
        assert_eq!(rrep.kind_name(), "rrep");
        assert!(rrep.is_control());
    }

    #[test]
    fn every_truncation_is_a_clean_error() {
        for packet in samples() {
            let bytes = packet.to_bytes().unwrap();
            for length in 0..bytes.len() {
                assert!(
                    RoutePacket::decode(&bytes[..length]).is_err(),
                    "truncation {length} of {bytes:?} decoded"
                );
            }
        }
    }

    #[test]
    fn trailing_bytes_are_rejected() {
        for packet in samples() {
            let mut bytes = packet.to_bytes().unwrap();
            bytes.push(0);
            assert!(RoutePacket::decode(&bytes).is_err());
        }
    }

    #[test]
    fn invalid_fields_are_rejected_on_encode_and_decode() {
        let bad = RoutePacket::Rreq(Rreq {
            origin: 1,
            target: 1,
            origin_seq: 1,
            id: 1,
            hop_limit: 4,
            cost: 0,
            hops: 0,
        });
        assert!(bad.to_bytes().is_err());
        let bad = RoutePacket::Rreq(Rreq {
            origin: 1,
            target: 2,
            origin_seq: 1,
            id: 1,
            hop_limit: 0,
            cost: 0,
            hops: 0,
        });
        assert!(bad.to_bytes().is_err());
        let bad = RoutePacket::Data(DataPacket {
            origin: 1,
            target: 2,
            flow: 1,
            seq: 1,
            ttl: 1,
            hops: 0,
            created_tick: 0,
            payload: vec![0; MAX_PAYLOAD_BYTES + 1],
        });
        assert!(bad.to_bytes().is_err());
        let bad = RoutePacket::Rerr(Rerr {
            origin: 1,
            id: 1,
            hop_limit: 2,
            unreachable: vec![(1, 0)],
        });
        assert!(bad.to_bytes().is_err());
        let bad = RoutePacket::Rerr(Rerr {
            origin: 1,
            id: 1,
            hop_limit: 2,
            unreachable: vec![(2, 1), (2, 2)],
        });
        assert!(bad.to_bytes().is_err());
    }

    #[test]
    fn decoder_enforces_size_limits() {
        assert!(RoutePacket::decode(&vec![4; MAX_PACKET_BYTES + 1]).is_err());
        // RERR count above the limit, with a tiny body, must fail before reads.
        let bytes = [3, 0, 0, 0, 1, 0, 0, 0, 1, 4, 255];
        assert!(RoutePacket::decode(&bytes).is_err());
        // Data length field larger than the remaining bytes.
        let mut bytes = vec![5];
        bytes.extend_from_slice(&[
            0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 10,
        ]);
        bytes.push(1);
        assert!(RoutePacket::decode(&bytes).is_err());
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut rng = Rng::new(0xC0DE);
        for _ in 0..5000 {
            let length = rng.below(400) as usize;
            let mut bytes = vec![0u8; length];
            for byte in &mut bytes {
                *byte = rng.below(256) as u8;
            }
            if let Ok(packet) = RoutePacket::decode(&bytes) {
                let encoded = packet.to_bytes().unwrap();
                assert_eq!(RoutePacket::decode(&encoded).unwrap(), packet);
            }
        }
    }

    #[test]
    fn mutated_valid_packets_never_panic() {
        let mut rng = Rng::new(0xFEED);
        let base = samples();
        for _ in 0..2000 {
            let mut packet = base[rng.below(base.len() as u64) as usize].clone();
            if let RoutePacket::Data(data) = &mut packet {
                if !data.payload.is_empty() {
                    let index = rng.below(data.payload.len() as u64) as usize;
                    data.payload[index] = rng.below(256) as u8;
                }
            }
            let mut bytes = packet.to_bytes().unwrap();
            if !bytes.is_empty() {
                let index = rng.below(bytes.len() as u64) as usize;
                bytes[index] = rng.below(256) as u8;
            }
            let _ = RoutePacket::decode(&bytes);
        }
    }

    #[test]
    fn error_display_contains_location() {
        let error = RoutePacket::decode(&[]).unwrap_err();
        assert!(error.to_string().contains("byte 0"));
        assert!(!error.message().is_empty());
        assert_eq!(error.offset(), 0);
    }
}
