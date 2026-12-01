//! Geometry, propagation, obstacles, link quality and interference.
//!
//! The radio crate is pure: it never schedules transmissions. It answers
//! questions about path loss, received power, SINR and topology, and the
//! simulator combines those answers at every MAC slot.

#![deny(missing_docs)]

pub mod geometry;
pub mod obstacle;

pub use geometry::{closest_point_on_segment, segment_circle_intersects, segment_rect_intersects, Vec2};
pub use obstacle::{obstacle_loss_db, validate_obstacles, Obstacle, ObstacleError, ObstacleShape};
