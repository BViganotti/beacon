//! Mesh route discovery, forwarding, repair and route tables.

#![deny(missing_docs)]

pub mod codec;

pub use codec::{
    CodecError, DataPacket, Hello, Rerr, Rrep, Rreq, RoutePacket, MAX_COST, MAX_PACKET_BYTES,
    MAX_WIRE_HOPS,
};
