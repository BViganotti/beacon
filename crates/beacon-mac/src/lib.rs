//! A deterministic slotted MAC with bounded queues.

#![deny(missing_docs)]

pub mod frame;
pub mod queue;

pub use frame::{Frame, FrameError};
pub use queue::{MacQueue, QueueConfig, QueueConfigError, QueueError, QueueStats};
