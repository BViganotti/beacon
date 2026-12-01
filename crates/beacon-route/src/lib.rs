//! Mesh route discovery, forwarding, repair and route tables.

#![deny(missing_docs)]

pub mod codec;
pub mod config;
pub mod node;
pub mod table;

pub use codec::{
    CodecError, DataPacket, Hello, Rerr, Rrep, Rreq, RoutePacket, MAX_COST, MAX_PACKET_BYTES,
    MAX_WIRE_HOPS,
};
pub use config::{RouteConfig, RouteConfigError};
pub use node::{
    Delivery, DropReason, NeighborInfo, RouteAction, RouteDrop, RouteError, RouteEvent, RouteNode,
    RouteSend, RouteStats,
};
pub use table::{seq_newer, RouteEntry, RouteState, RouteTable, RouteTableStats, RouteUpdate};
