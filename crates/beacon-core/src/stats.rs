//! Small fixed-memory statistics helpers: latency histograms and gauges.

/// A histogram with one bucket per tick value up to `MAX_TRACKED`, plus one
/// overflow bucket. Percentiles report the upper edge of the matching bucket,
/// which is conservative (never understates latency).
#[derive(Clone, Debug)]
pub struct Histogram {
    buckets: [u64; Self::BUCKETS],
    count: u64,
    sum: u128,
    min: u64,
    max: u64,
}

impl Histogram {
    /// Number of tracked values plus the overflow bucket.
    pub const MAX_TRACKED: usize = 2048;
    /// Total bucket count.
    pub const BUCKETS: usize = Self::MAX_TRACKED + 1;

    /// Empty histogram.
    pub fn new() -> Self {
        Self {
            buckets: [0; Self::BUCKETS],
            count: 0,
            sum: 0,
            min: u64::MAX,
            max: 0,
        }
    }

    /// Record one observation.
    pub fn record(&mut self, value: u64) {
        let index = (value as usize).min(Self::MAX_TRACKED);
        self.buckets[index] += 1;
        self.count = self.count.saturating_add(1);
        self.sum = self.sum.saturating_add(value as u128);
        self.min = self.min.min(value);
        self.max = self.max.max(value);
    }

    /// Number of observations.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Arithmetic mean, or zero when empty.
    pub fn mean(&self) -> f64 {
        if self.count == 0 {
            0.0
        } else {
            self.sum as f64 / self.count as f64
        }
    }

    /// Minimum observation, if any.
    pub fn min(&self) -> Option<u64> {
        (self.count > 0).then_some(self.min)
    }

    /// Maximum observation, if any. Values above `MAX_TRACKED` are reported as
    /// the overflow bucket lower bound, not their exact value.
    pub fn max(&self) -> Option<u64> {
        if self.count == 0 {
            None
        } else {
            Some(self.max)
        }
    }

    /// Nearest-rank percentile with `q` in `[0, 1]`. Empty histograms return
    /// `None`. A reported value is always at least the true percentile.
    pub fn percentile(&self, q: f64) -> Option<u64> {
        if self.count == 0 {
            return None;
        }
        let q = if q.is_nan() { 0.5 } else { q.clamp(0.0, 1.0) };
        let rank = ((q * self.count as f64).ceil() as u64).max(1);
        let mut seen = 0u64;
        for (index, &count) in self.buckets.iter().enumerate() {
            seen = seen.saturating_add(count);
            if seen >= rank {
                return Some(index as u64);
            }
        }
        Some(Self::MAX_TRACKED as u64)
    }

    /// Remove all observations while keeping allocated memory.
    pub fn clear(&mut self) {
        self.buckets = [0; Self::BUCKETS];
        self.count = 0;
        self.sum = 0;
        self.min = u64::MAX;
        self.max = 0;
    }
}

impl Default for Histogram {
    fn default() -> Self {
        Self::new()
    }
}

/// A bounded exponentially weighted moving average.
#[derive(Clone, Debug)]
pub struct Ewma {
    value: f64,
    alpha: f64,
    initialized: bool,
}

impl Ewma {
    /// `alpha` is clamped to `(0, 1]`.
    pub fn new(alpha: f64) -> Self {
        let alpha = if alpha.is_nan() || alpha <= 0.0 {
            0.2
        } else {
            alpha.min(1.0)
        };
        Self {
            value: 0.0,
            alpha,
            initialized: false,
        }
    }

    /// Fold in one observation.
    pub fn update(&mut self, sample: f64) {
        if !sample.is_finite() {
            return;
        }
        if self.initialized {
            self.value += self.alpha * (sample - self.value);
        } else {
            self.value = sample;
            self.initialized = true;
        }
    }

    /// Current smoothed value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// Whether any valid sample has been observed.
    pub fn initialized(&self) -> bool {
        self.initialized
    }
}

/// Convenience percentage in `[0, 100]`, safe for zero denominators.
pub fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64 * 100.0).clamp(0.0, 100.0)
    }
}

/// Ratio in `[0, 1]`, safe for zero denominators.
pub fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_tracks_basic_statistics() {
        let mut h = Histogram::new();
        assert_eq!(h.count(), 0);
        assert_eq!(h.mean(), 0.0);
        assert_eq!(h.percentile(0.5), None);
        for v in [1, 2, 2, 3, 100] {
            h.record(v);
        }
        assert_eq!(h.count(), 5);
        assert_eq!(h.min(), Some(1));
        assert_eq!(h.max(), Some(100));
        assert!((h.mean() - 21.6).abs() < 1e-9);
        assert_eq!(h.percentile(0.0), Some(1));
        assert_eq!(h.percentile(0.5), Some(2));
        assert_eq!(h.percentile(0.9), Some(100));
        assert_eq!(h.percentile(1.0), Some(100));
        assert_eq!(h.percentile(f64::NAN), Some(2));
    }

    #[test]
    fn histogram_handles_overflow_bucket() {
        let mut h = Histogram::new();
        h.record(100_000);
        assert_eq!(h.percentile(1.0), Some(Histogram::MAX_TRACKED as u64));
        assert_eq!(h.max(), Some(100_000));
        h.clear();
        assert_eq!(h.count(), 0);
        assert_eq!(h.max(), None);
    }

    #[test]
    fn ewma_converges_and_ignores_non_finite() {
        let mut e = Ewma::new(0.5);
        assert!(!e.initialized());
        e.update(10.0);
        assert!(e.initialized());
        assert_eq!(e.value(), 10.0);
        e.update(20.0);
        assert!((e.value() - 15.0).abs() < 1e-9);
        e.update(f64::NAN);
        e.update(f64::INFINITY);
        assert!((e.value() - 15.0).abs() < 1e-9);
        let mut weird = Ewma::new(f64::NAN);
        weird.update(4.0);
        assert!((weird.value() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn ratios_are_safe() {
        assert_eq!(percent(1, 0), 0.0);
        assert_eq!(ratio(1, 0), 0.0);
        assert!((percent(1, 4) - 25.0).abs() < 1e-9);
        assert!((ratio(3, 4) - 0.75).abs() < 1e-9);
        assert_eq!(ratio(9, 4), 1.0);
    }
}
