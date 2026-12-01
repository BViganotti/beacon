//! Embedded Studio server and static assets.

#![deny(missing_docs)]

pub mod api;
pub mod assets;
pub mod http;
pub mod server;

pub use assets::{find as find_asset, Asset, ASSETS, INDEX_HTML};
pub use server::{
    generate_token, start, StudioConfig, StudioError, StudioHandle,
};
