//! Strict, bounded JSON support used by scenarios and the Studio API.
//!
//! The crate intentionally ships one complete value model rather than a tree of
//! traits. Parsing has fixed limits on document size, string length, nesting and
//! total value count; serialization is deterministic.

#![deny(missing_docs)]

pub mod parser;
pub mod value;
pub mod writer;

pub use parser::{parse, parse_str, JsonError};
pub use value::Value;
pub use writer::{to_string, to_string_pretty, try_to_string, WriteError};
