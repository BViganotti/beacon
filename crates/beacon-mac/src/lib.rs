//! A deterministic slotted MAC with bounded queues.

#![deny(missing_docs)]

pub mod backoff;
pub mod duplicate;
pub mod frame;
pub mod queue;
pub mod scheduler;

pub use backoff::{Backoff, BackoffConfig, BackoffConfigError};
pub use duplicate::DuplicateCache;
pub use frame::{Frame, FrameError};
pub use queue::{MacQueue, QueueConfig, QueueConfigError, QueueError, QueueStats};
pub use scheduler::{
    MacConfig, MacConfigError, MacError, MacNodeStats, MacScheduler, SlotReport, Transmission,
    TxOutcome,
};
