//! Geometry, propagation, obstacles, link quality and interference.
//!
//! The radio crate is pure: it never schedules transmissions. It answers
//! questions about path loss, received power, SINR and topology, and the
//! simulator combines those answers at every MAC slot.

#![deny(missing_docs)]

pub mod geometry;
pub mod interference;
pub mod model;
pub mod obstacle;
pub mod topology;

pub use geometry::{
    closest_point_on_segment, segment_circle_intersects, segment_rect_intersects, Vec2,
};
pub use interference::{sinr_db, sum_powers_dbm, InterferenceEnvironment, Jammer, JammerError};
pub use model::{
    compute_link, dbm_to_mw, link_cost, mw_to_dbm, LinkBudget, NodeRadio, RadioConfig,
    RadioConfigError, MIN_DBM,
};
pub use obstacle::{obstacle_loss_db, validate_obstacles, Obstacle, ObstacleError, ObstacleShape};
pub use topology::{LinkGraph, TopologyError};
