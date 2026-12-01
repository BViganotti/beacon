//! Interference arithmetic and jammers.

use super::model::{dbm_to_mw, mw_to_dbm, MIN_DBM};
use super::Vec2;
use beacon_core::Tick;

/// Sum a set of powers in dBm. An empty set yields [`MIN_DBM`].
pub fn sum_powers_dbm(powers: &[f64]) -> f64 {
    let mut total = 0.0f64;
    for &power in powers {
        total += dbm_to_mw(power);
        if total >= 1.0e30 {
            return 100.0;
        }
    }
    mw_to_dbm(total)
}

/// SINR in dB for a signal, a noise floor and a list of interferers.
///
/// The signal is clipped to the representable power range; a non-positive
/// signal or denominator yields [`MIN_DBM`] rather than a NaN.
pub fn sinr_db(signal_dbm: f64, noise_dbm: f64, interferers_dbm: &[f64]) -> f64 {
    let signal = dbm_to_mw(signal_dbm);
    if signal <= 0.0 {
        return MIN_DBM;
    }
    let mut denominator = dbm_to_mw(noise_dbm);
    for &interferer in interferers_dbm {
        denominator += dbm_to_mw(interferer);
    }
    if !denominator.is_finite() || denominator >= 1.0e30 {
        return -100.0;
    }
    if denominator <= 0.0 {
        return 100.0;
    }
    let ratio = signal / denominator;
    if !ratio.is_finite() || ratio <= 0.0 {
        return MIN_DBM;
    }
    (10.0 * ratio.log10()).clamp(-100.0, 100.0)
}

/// A noise source that is active inside a fixed radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jammer {
    /// Stable identifier.
    pub id: u32,
    /// Centre position.
    pub pos: Vec2,
    /// Radius in metres.
    pub radius_m: f64,
    /// Noise power added inside the radius, in dBm.
    pub power_dbm: f64,
    /// First active tick, inclusive.
    pub start_tick: Tick,
    /// Last active tick, exclusive.
    pub end_tick: Tick,
}

impl Jammer {
    /// Construct a jammer.
    pub fn new(id: u32, pos: Vec2, radius_m: f64, power_dbm: f64) -> Self {
        Self {
            id,
            pos,
            radius_m,
            power_dbm,
            start_tick: 0,
            end_tick: u64::MAX,
        }
    }

    /// Set the active interval.
    pub fn with_window(mut self, start_tick: Tick, end_tick: Tick) -> Self {
        self.start_tick = start_tick;
        self.end_tick = end_tick;
        self
    }

    /// Validate geometry, power and window.
    pub fn validate(&self) -> Result<(), JammerError> {
        if !self.pos.is_finite()
            || !self.radius_m.is_finite()
            || !self.power_dbm.is_finite()
        {
            return Err(JammerError::NonFinite);
        }
        if self.radius_m <= 0.0 {
            return Err(JammerError::Radius);
        }
        if !(-160.0..=20.0).contains(&self.power_dbm) {
            return Err(JammerError::Power);
        }
        if self.start_tick > self.end_tick {
            return Err(JammerError::Window);
        }
        Ok(())
    }

    /// Whether the jammer is active at a tick.
    pub fn active_at(&self, tick: Tick) -> bool {
        self.start_tick <= tick && tick < self.end_tick
    }

    /// Noise contribution at a receiver position and tick.
    pub fn noise_dbm_at(&self, receiver: Vec2, tick: Tick) -> f64 {
        if !self.active_at(tick) {
            return MIN_DBM;
        }
        if self.pos.distance(receiver) <= self.radius_m {
            self.power_dbm
        } else {
            MIN_DBM
        }
    }
}

/// Jammer validation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JammerError {
    /// A value was not finite.
    NonFinite,
    /// Radius was not positive.
    Radius,
    /// Power outside the supported range.
    Power,
    /// Start tick after end tick.
    Window,
    /// More jammers than the configured limit.
    TooMany,
}

impl std::fmt::Display for JammerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            JammerError::NonFinite => "jammer has non-finite values",
            JammerError::Radius => "jammer radius must be positive",
            JammerError::Power => "jammer power is out of range",
            JammerError::Window => "jammer window is inverted",
            JammerError::TooMany => "too many jammers",
        })
    }
}

impl std::error::Error for JammerError {}

/// A bounded set of jammers.
#[derive(Clone, Debug, Default)]
pub struct InterferenceEnvironment {
    jammers: Vec<Jammer>,
}

impl InterferenceEnvironment {
    /// Empty environment.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a jammer after validation. Fails if the list would exceed `limit`.
    pub fn add(&mut self, jammer: Jammer, limit: usize) -> Result<(), JammerError> {
        jammer.validate()?;
        if self.jammers.len() >= limit {
            return Err(JammerError::TooMany);
        }
        self.jammers.push(jammer);
        Ok(())
    }

    /// Remove a jammer by identifier, returning whether it existed.
    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.jammers.len();
        self.jammers.retain(|jammer| jammer.id != id);
        self.jammers.len() != before
    }

    /// All configured jammers.
    pub fn jammers(&self) -> &[Jammer] {
        &self.jammers
    }

    /// Total jammer noise at a receiver for one tick.
    pub fn noise_dbm_at(&self, receiver: Vec2, tick: Tick) -> f64 {
        let mut total = 0.0f64;
        for jammer in &self.jammers {
            if jammer.active_at(tick) && jammer.pos.distance(receiver) <= jammer.radius_m {
                total += dbm_to_mw(jammer.power_dbm);
            }
        }
        if total <= 0.0 {
            MIN_DBM
        } else {
            mw_to_dbm(total)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_summing_is_additive_in_milliwatts() {
        assert_eq!(sum_powers_dbm(&[]), MIN_DBM);
        let sum = sum_powers_dbm(&[0.0, 0.0]);
        assert!((sum - 3.0103).abs() < 0.001);
        assert!(sum_powers_dbm(&[100.0, 100.0]) <= 100.0);
        assert_eq!(sum_powers_dbm(&[f64::NAN]), MIN_DBM);
    }

    #[test]
    fn sinr_decreases_with_interference() {
        let clean = sinr_db(-70.0, -96.0, &[]);
        assert!((clean - 26.0).abs() < 1e-9);
        let interfered = sinr_db(-70.0, -96.0, &[-70.0]);
        assert!((interfered - -0.01099).abs() < 0.001);
        assert!(interfered < clean);
        assert_eq!(sinr_db(MIN_DBM, -96.0, &[]), -100.0);
        assert!(sinr_db(-70.0, -96.0, &[20.0]) < -80.0);
    }

    #[test]
    fn jammer_window_and_radius() {
        let jammer = Jammer::new(1, Vec2::new(10.0, 10.0), 30.0, -60.0).with_window(5, 10);
        assert!(jammer.validate().is_ok());
        assert!(!jammer.active_at(4));
        assert!(jammer.active_at(5));
        assert!(jammer.active_at(9));
        assert!(!jammer.active_at(10));
        assert_eq!(jammer.noise_dbm_at(Vec2::new(11.0, 11.0), 6), -60.0);
        assert_eq!(jammer.noise_dbm_at(Vec2::new(80.0, 80.0), 6), MIN_DBM);
        assert_eq!(jammer.noise_dbm_at(Vec2::new(11.0, 11.0), 100), MIN_DBM);
    }

    #[test]
    fn jammer_validation_rejects_bad_values() {
        let mut jammer = Jammer::new(1, Vec2::new(0.0, 0.0), 10.0, -50.0);
        assert!(jammer.validate().is_ok());
        jammer.radius_m = 0.0;
        assert_eq!(jammer.validate(), Err(JammerError::Radius));
        jammer = Jammer::new(1, Vec2::new(0.0, 0.0), 10.0, -500.0);
        assert_eq!(jammer.validate(), Err(JammerError::Power));
        jammer = Jammer::new(1, Vec2::new(f64::NAN, 0.0), 10.0, -50.0);
        assert_eq!(jammer.validate(), Err(JammerError::NonFinite));
        jammer = Jammer::new(1, Vec2::new(0.0, 0.0), 10.0, -50.0).with_window(9, 2);
        assert_eq!(jammer.validate(), Err(JammerError::Window));
        assert!(JammerError::Radius.to_string().contains("radius"));
    }

    #[test]
    fn environment_aggregates_and_removes() {
        let mut env = InterferenceEnvironment::new();
        assert_eq!(env.noise_dbm_at(Vec2::new(0.0, 0.0), 0), MIN_DBM);
        env.add(Jammer::new(1, Vec2::new(0.0, 0.0), 50.0, -70.0), 4)
            .unwrap();
        env.add(Jammer::new(2, Vec2::new(10.0, 0.0), 50.0, -70.0), 4)
            .unwrap();
        let noise = env.noise_dbm_at(Vec2::new(5.0, 0.0), 0);
        assert!((noise - (-66.9897)).abs() < 0.001);
        assert_eq!(env.jammers().len(), 2);
        assert!(env.remove(1));
        assert!(!env.remove(1));
        assert_eq!(env.jammers().len(), 1);
        assert_eq!(
            env.add(Jammer::new(3, Vec2::new(0.0, 0.0), 50.0, -70.0), 1),
            Err(JammerError::TooMany)
        );
    }
}
