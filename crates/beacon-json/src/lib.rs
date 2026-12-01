//! Strict, bounded JSON support used by scenarios and the Studio API.
//!
//! The crate intentionally ships one complete value model rather than a tree of
//! traits. Parsing has fixed limits on document size, string length, nesting and
//! total value count; serialization is deterministic.

#![deny(missing_docs)]

pub mod value;

pub use value::Value;
