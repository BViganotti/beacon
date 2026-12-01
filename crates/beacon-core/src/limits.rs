//! Hard limits used across Beacon.
//!
//! Every parser and every queue in the project draws its bound from this
//! module. Limits are intentionally conservative: the product is a workbench
//! for networks that fit on a screen, not a bulk data processor.

/// Maximum accepted scenario document size.
pub const MAX_SCENARIO_BYTES: usize = 1024 * 1024;
/// Maximum accepted JSON document size for any API body.
pub const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;
/// Maximum JSON nesting depth.
pub const MAX_JSON_DEPTH: usize = 64;
/// Maximum number of JSON values in one document.
pub const MAX_JSON_VALUES: usize = 200_000;
/// Maximum length of a single JSON string, in bytes.
pub const MAX_STRING_BYTES: usize = 64 * 1024;
/// Maximum obstacles in a scenario.
pub const MAX_OBSTACLES: usize = 64;
/// Maximum traffic flows in a scenario.
pub const MAX_FLOWS: usize = 64;
/// Maximum scheduled scenario events.
pub const MAX_EVENTS: usize = 256;
/// Maximum jammers in a scenario.
pub const MAX_JAMMERS: usize = 16;
/// Maximum MAC frame payload in bytes.
pub const MAX_FRAME_BYTES: usize = 1500;
/// Maximum application payload in bytes.
pub const MAX_PAYLOAD_BYTES: usize = 1024;
/// Maximum frames in one node's MAC queue.
pub const MAX_QUEUE_FRAMES: usize = 64;
/// Maximum control frames in one node's MAC queue.
pub const MAX_CONTROL_QUEUE: usize = 16;
/// Maximum data frames in one node's MAC queue.
pub const MAX_DATA_QUEUE: usize = 48;
/// Maximum destination entries awaiting a route at one node.
pub const MAX_PENDING_ROUTES: usize = 32;
/// Maximum trace entries retained in memory.
pub const MAX_TRACE_ENTRIES: usize = 4096;
/// Maximum metric samples retained for charts.
pub const MAX_METRIC_SAMPLES: usize = 600;
/// Maximum recent packets retained for animation.
pub const MAX_RECENT_PACKETS: usize = 128;
/// Maximum unreachable destinations in one route error.
pub const MAX_RERR_ENTRIES: usize = 64;
/// Maximum entries in one route table.
pub const MAX_ROUTE_ENTRIES: usize = 128;
/// Maximum HTTP request header block.
pub const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
/// Maximum HTTP request body.
pub const MAX_HTTP_BODY_BYTES: usize = 1024 * 1024;
/// Maximum simultaneous SSE stream clients.
pub const MAX_SSE_CLIENTS: usize = 16;
/// Maximum simultaneous HTTP connections accepted.
pub const MAX_CONNECTIONS: usize = 32;
/// Maximum simulation ticks in one scenario.
pub const MAX_DURATION_TICKS: u64 = 1_000_000;
/// Maximum rate of a single traffic flow, in packets per second.
pub const MAX_FLOW_RATE: u32 = 100;
/// Maximum name or label length in bytes.
pub const MAX_LABEL_BYTES: usize = 80;

/// Clamp an arbitrary float into a closed range, mapping NaN to the low bound.
pub fn clamp_finite(value: f64, low: f64, high: f64) -> f64 {
    if value.is_nan() {
        low
    } else {
        value.clamp(low, high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_nan_and_infinities() {
        assert_eq!(clamp_finite(f64::NAN, 1.0, 2.0), 1.0);
        assert_eq!(clamp_finite(f64::INFINITY, 1.0, 2.0), 2.0);
        assert_eq!(clamp_finite(f64::NEG_INFINITY, 1.0, 2.0), 1.0);
        assert_eq!(clamp_finite(1.5, 1.0, 2.0), 1.5);
    }

    #[test]
    fn queue_limits_are_consistent() {
        assert!(MAX_CONTROL_QUEUE + MAX_DATA_QUEUE <= MAX_QUEUE_FRAMES);
        assert!(MAX_PAYLOAD_BYTES < MAX_FRAME_BYTES);
    }
}
