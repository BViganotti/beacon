//! Assets compiled into the Beacon binary.

/// One embedded static file.
#[derive(Clone, Copy, Debug)]
pub struct Asset {
    /// URL path.
    pub path: &'static str,
    /// MIME type.
    pub content_type: &'static str,
    /// File bytes.
    pub body: &'static [u8],
}

macro_rules! asset {
    ($path:literal, $content_type:literal) => {
        Asset {
            path: $path,
            content_type: $content_type,
            body: include_bytes!(concat!("../../../assets/", $path)),
        }
    };
}

/// All embedded static assets.
pub const ASSETS: &[Asset] = &[
    asset!("app.js", "text/javascript; charset=utf-8"),
    asset!("style.css", "text/css; charset=utf-8"),
    asset!("favicon.svg", "image/svg+xml"),
];

/// HTML shell; served only to authenticated requests and with a CSP that
/// forbids any origin other than this server.
pub const INDEX_HTML: &str = include_str!("../../../assets/index.html");

/// Look up a static asset by its path below `/assets/`.
pub fn find(path: &str) -> Option<&'static Asset> {
    ASSETS.iter().find(|asset| asset.path == path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_embedded_and_typed() {
        assert_eq!(ASSETS.len(), 3);
        for asset in ASSETS {
            assert!(!asset.body.is_empty());
            assert!(!asset.path.starts_with('/'));
            assert!(!asset.content_type.is_empty());
        }
        assert!(find("app.js").is_some());
        assert!(find("missing.js").is_none());
        assert!(INDEX_HTML.contains("Beacon"));
    }
}
