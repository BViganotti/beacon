//! Binary exponential backoff.

use beacon_core::rng::Rng;

/// Contention-window bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackoffConfig {
    /// Smallest contention window in slots.
    pub cw_min: u32,
    /// Largest contention window in slots.
    pub cw_max: u32,
}

impl Default for BackoffConfig {
    fn default() -> Self {
        Self {
            cw_min: 4,
            cw_max: 64,
        }
    }
}

impl BackoffConfig {
    /// Validate window bounds.
    pub fn validate(&self) -> Result<(), BackoffConfigError> {
        if self.cw_min == 0 {
            return Err(BackoffConfigError::Zero);
        }
        if self.cw_max < self.cw_min {
            return Err(BackoffConfigError::Inverted);
        }
        if self.cw_max > 4096 {
            return Err(BackoffConfigError::TooLarge);
        }
        Ok(())
    }
}

/// Backoff validation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackoffConfigError {
    /// Minimum window was zero.
    Zero,
    /// Maximum window was below the minimum.
    Inverted,
    /// Maximum window exceeded 4096 slots.
    TooLarge,
}

impl std::fmt::Display for BackoffConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            BackoffConfigError::Zero => "backoff window must be positive",
            BackoffConfigError::Inverted => "backoff maximum is below the minimum",
            BackoffConfigError::TooLarge => "backoff window is too large",
        })
    }
}

impl std::error::Error for BackoffConfigError {}

/// Per-node backoff state. `remaining == 0` means the node may contend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backoff {
    window: u32,
    remaining: u32,
    total_deferrals: u64,
}

impl Backoff {
    /// Start at the minimum window with no deferral.
    pub fn new(config: BackoffConfig) -> Self {
        Self {
            window: config.cw_min.max(1),
            remaining: 0,
            total_deferrals: 0,
        }
    }

    /// Number of slots still to wait.
    pub fn remaining(&self) -> u32 {
        self.remaining
    }

    /// Current contention window.
    pub fn window(&self) -> u32 {
        self.window
    }

    /// Total slots spent deferring, for diagnostics.
    pub fn total_deferrals(&self) -> u64 {
        self.total_deferrals
    }

    /// Whether the node may attempt a transmission this slot.
    pub fn ready(&self) -> bool {
        self.remaining == 0
    }

    /// Count down one slot.
    pub fn tick(&mut self) {
        if self.remaining > 0 {
            self.remaining -= 1;
            self.total_deferrals = self.total_deferrals.saturating_add(1);
        }
    }

    /// Choose a small random deferral for a newly queued frame. This breaks
    /// the lockstep that otherwise makes simultaneous broadcast forwarding
    /// collide forever.
    pub fn defer_initial(&mut self, config: BackoffConfig, rng: &mut Rng) {
        let window = config.cw_min.max(1);
        self.remaining = rng.below(u64::from(window)) as u32;
    }

    /// Double the window (up to the cap) and choose a new deferral in
    /// `[1, window]`.
    pub fn on_failure(&mut self, config: BackoffConfig, rng: &mut Rng) {
        self.window = self
            .window
            .max(config.cw_min)
            .saturating_mul(2)
            .min(config.cw_max);
        self.remaining = 1 + rng.below(self.window as u64) as u32;
    }

    /// Reset to the minimum window and contend immediately.
    pub fn on_success(&mut self, config: BackoffConfig) {
        self.window = config.cw_min.max(1);
        self.remaining = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_ready_and_resets_on_success() {
        let config = BackoffConfig::default();
        let mut backoff = Backoff::new(config);
        assert!(backoff.ready());
        assert_eq!(backoff.window(), config.cw_min);
        let mut rng = Rng::new(1);
        backoff.on_failure(config, &mut rng);
        assert!(!backoff.ready());
        assert_eq!(backoff.window(), config.cw_min * 2);
        for _ in 0..1000 {
            if backoff.ready() {
                break;
            }
            backoff.tick();
        }
        assert!(backoff.ready());
        backoff.on_failure(config, &mut rng);
        backoff.on_success(config);
        assert!(backoff.ready());
        assert_eq!(backoff.window(), config.cw_min);
    }

    #[test]
    fn window_caps_and_deferrals_are_bounded() {
        let config = BackoffConfig {
            cw_min: 2,
            cw_max: 8,
        };
        let mut rng = Rng::new(5);
        let mut backoff = Backoff::new(config);
        for _ in 0..20 {
            backoff.on_failure(config, &mut rng);
            assert!(backoff.window() <= config.cw_max);
            assert!(backoff.remaining() >= 1);
            assert!(backoff.remaining() <= backoff.window());
        }
        assert_eq!(backoff.window(), 8);
        assert!(backoff.total_deferrals() == 0);
        backoff.tick();
        assert!(backoff.total_deferrals() >= 1);
    }

    #[test]
    fn validation() {
        assert!(BackoffConfig::default().validate().is_ok());
        assert_eq!(
            BackoffConfig {
                cw_min: 0,
                cw_max: 4
            }
            .validate(),
            Err(BackoffConfigError::Zero)
        );
        assert_eq!(
            BackoffConfig {
                cw_min: 9,
                cw_max: 4
            }
            .validate(),
            Err(BackoffConfigError::Inverted)
        );
        assert_eq!(
            BackoffConfig {
                cw_min: 4,
                cw_max: 5000
            }
            .validate(),
            Err(BackoffConfigError::TooLarge)
        );
        assert!(BackoffConfigError::Inverted.to_string().contains("below"));
    }

    #[test]
    fn zero_window_is_defended() {
        // Construction only assumes validated configuration, but a bad value
        // must not panic or divide by zero.
        let config = BackoffConfig {
            cw_min: 0,
            cw_max: 0,
        };
        let mut backoff = Backoff::new(config);
        assert_eq!(backoff.window(), 1);
        let mut rng = Rng::new(0);
        backoff.on_failure(config, &mut rng);
        assert_eq!(backoff.remaining(), 1);
    }
}
