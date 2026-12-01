//! Routing timers, limits and validation.

use beacon_core::limits::{MAX_PENDING_ROUTES, MAX_ROUTE_ENTRIES};

/// Configuration for one routing node. All nodes in a scenario share it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteConfig {
    /// Base interval between neighbour beacons, in ticks.
    pub hello_interval: u64,
    /// Maximum per-node deterministic beacon staggering.
    pub hello_jitter: u64,
    /// Neighbour silence after which a link is considered down.
    pub neighbor_timeout: u64,
    /// Lifetime of an active route entry.
    pub route_lifetime: u64,
    /// Maximum forwarding hops for discovery.
    pub max_hops: u8,
    /// Maximum buffered destinations awaiting routes.
    pub pending_capacity: usize,
    /// Maximum remembered route requests.
    pub rreq_cache_capacity: usize,
    /// Minimum ticks between route requests for one target.
    pub discovery_interval: u64,
    /// Route requests sent before a pending packet is dropped.
    pub max_discovery_attempts: u8,
    /// Initial hop budget for data packets.
    pub data_ttl: u8,
    /// Maximum pending packets released per tick after a route appears.
    pub pending_burst: usize,
}

impl Default for RouteConfig {
    fn default() -> Self {
        Self {
            hello_interval: 40,
            hello_jitter: 8,
            neighbor_timeout: 200,
            route_lifetime: 1000,
            max_hops: 12,
            pending_capacity: MAX_PENDING_ROUTES,
            rreq_cache_capacity: 256,
            discovery_interval: 20,
            max_discovery_attempts: 3,
            data_ttl: 12,
            pending_burst: 8,
        }
    }
}

impl RouteConfig {
    /// Validate timers, limits and metric ranges.
    pub fn validate(&self) -> Result<(), RouteConfigError> {
        if self.hello_interval < 5 || self.hello_interval > 1000 {
            return Err(RouteConfigError::HelloInterval);
        }
        if self.hello_jitter > self.hello_interval {
            return Err(RouteConfigError::Jitter);
        }
        if self.neighbor_timeout < self.hello_interval.saturating_mul(2)
            || self.neighbor_timeout > 100_000
        {
            return Err(RouteConfigError::NeighborTimeout);
        }
        if self.route_lifetime < self.neighbor_timeout || self.route_lifetime > 1_000_000 {
            return Err(RouteConfigError::Lifetime);
        }
        if self.max_hops == 0 || self.max_hops > 32 {
            return Err(RouteConfigError::Hops);
        }
        if self.pending_capacity == 0 || self.pending_capacity > MAX_PENDING_ROUTES {
            return Err(RouteConfigError::Pending);
        }
        if self.rreq_cache_capacity < 16 || self.rreq_cache_capacity > 4096 {
            return Err(RouteConfigError::Cache);
        }
        if self.discovery_interval == 0 || self.discovery_interval > 1000 {
            return Err(RouteConfigError::DiscoveryInterval);
        }
        if self.max_discovery_attempts == 0 || self.max_discovery_attempts > 10 {
            return Err(RouteConfigError::Attempts);
        }
        if self.data_ttl == 0 || self.data_ttl > 64 {
            return Err(RouteConfigError::DataTtl);
        }
        if self.pending_burst == 0 || self.pending_burst > MAX_ROUTE_ENTRIES {
            return Err(RouteConfigError::Burst);
        }
        Ok(())
    }
}

/// Route configuration error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteConfigError {
    /// Hello interval outside `5..=1000`.
    HelloInterval,
    /// Jitter above the hello interval.
    Jitter,
    /// Neighbour timeout below two hello intervals.
    NeighborTimeout,
    /// Route lifetime below the neighbour timeout.
    Lifetime,
    /// Hop limit outside `1..=32`.
    Hops,
    /// Pending capacity outside `1..=MAX_PENDING_ROUTES`.
    Pending,
    /// Request cache capacity outside `16..=4096`.
    Cache,
    /// Discovery interval outside `1..=1000`.
    DiscoveryInterval,
    /// Attempt count outside `1..=10`.
    Attempts,
    /// Data TTL outside `1..=64`.
    DataTtl,
    /// Pending burst outside `1..=MAX_ROUTE_ENTRIES`.
    Burst,
}

impl std::fmt::Display for RouteConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RouteConfigError::HelloInterval => "hello interval is out of range",
            RouteConfigError::Jitter => "hello jitter exceeds the interval",
            RouteConfigError::NeighborTimeout => "neighbor timeout is too short",
            RouteConfigError::Lifetime => "route lifetime is out of range",
            RouteConfigError::Hops => "route hop limit is out of range",
            RouteConfigError::Pending => "pending capacity is out of range",
            RouteConfigError::Cache => "route request cache is out of range",
            RouteConfigError::DiscoveryInterval => "discovery interval is out of range",
            RouteConfigError::Attempts => "discovery attempt count is out of range",
            RouteConfigError::DataTtl => "data TTL is out of range",
            RouteConfigError::Burst => "pending burst is out of range",
        })
    }
}

impl std::error::Error for RouteConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_validate() {
        assert!(RouteConfig::default().validate().is_ok());
    }

    #[test]
    fn rejects_each_invalid_field() {
        let mut config = RouteConfig::default();
        config.hello_interval = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::HelloInterval));
        config = RouteConfig::default();
        config.hello_jitter = 1000;
        assert_eq!(config.validate(), Err(RouteConfigError::Jitter));
        config = RouteConfig::default();
        config.neighbor_timeout = 10;
        assert_eq!(config.validate(), Err(RouteConfigError::NeighborTimeout));
        config = RouteConfig::default();
        config.route_lifetime = 10;
        assert_eq!(config.validate(), Err(RouteConfigError::Lifetime));
        config = RouteConfig::default();
        config.max_hops = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::Hops));
        config = RouteConfig::default();
        config.pending_capacity = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::Pending));
        config = RouteConfig::default();
        config.rreq_cache_capacity = 1;
        assert_eq!(config.validate(), Err(RouteConfigError::Cache));
        config = RouteConfig::default();
        config.discovery_interval = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::DiscoveryInterval));
        config = RouteConfig::default();
        config.max_discovery_attempts = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::Attempts));
        config = RouteConfig::default();
        config.data_ttl = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::DataTtl));
        config = RouteConfig::default();
        config.pending_burst = 0;
        assert_eq!(config.validate(), Err(RouteConfigError::Burst));
        assert!(RouteConfigError::Hops.to_string().contains("hop"));
    }
}
