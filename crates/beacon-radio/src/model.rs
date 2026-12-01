//! Propagation model, radio nodes, link budgets and quality mapping.

use super::obstacle::{obstacle_loss_db, Obstacle};
use super::Vec2;
use beacon_core::NodeId;

/// Lowest representable power in dBm.
pub const MIN_DBM: f64 = -200.0;
/// Highest representable power in dBm.
pub const MAX_DBM: f64 = 100.0;

/// Convert dBm to milliwatts, clamping non-finite results.
pub fn dbm_to_mw(dbm: f64) -> f64 {
    if !dbm.is_finite() {
        return 0.0;
    }
    let mw = 10f64.powf(dbm / 10.0);
    if mw.is_finite() {
        mw.clamp(0.0, 1.0e30)
    } else {
        1.0e30
    }
}

/// Convert milliwatts to dBm, clamping the result to the supported range.
pub fn mw_to_dbm(mw: f64) -> f64 {
    if !mw.is_finite() || mw <= 0.0 {
        return MIN_DBM;
    }
    (10.0 * mw.log10()).clamp(MIN_DBM, MAX_DBM)
}

/// Global radio parameters shared by every node (unless a node overrides its
/// transmit power or antenna gain).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioConfig {
    /// Default transmit power in dBm.
    pub tx_power_dbm: f64,
    /// Default antenna gain in dBi, applied at both ends.
    pub antenna_gain_db: f64,
    /// Path-loss exponent. 2.0 is free space, higher is more lossy.
    pub path_loss_exponent: f64,
    /// Reference distance in metres.
    pub ref_distance_m: f64,
    /// Path loss at the reference distance in dB.
    pub ref_loss_db: f64,
    /// Thermal plus receiver noise floor in dBm.
    pub noise_floor_dbm: f64,
    /// Minimum SINR required to decode a frame.
    pub sinr_threshold_db: f64,
    /// Links below this quality are treated as unusable.
    pub min_quality: f64,
    /// Absolute distance cap in metres, a guard against absurd geometry.
    pub max_range_m: f64,
}

impl Default for RadioConfig {
    fn default() -> Self {
        Self {
            tx_power_dbm: 20.0,
            antenna_gain_db: 0.0,
            path_loss_exponent: 3.0,
            ref_distance_m: 1.0,
            ref_loss_db: 40.0,
            noise_floor_dbm: -96.0,
            sinr_threshold_db: 6.0,
            min_quality: 0.05,
            max_range_m: 1200.0,
        }
    }
}

impl RadioConfig {
    /// Validate all parameters into their physically meaningful ranges.
    pub fn validate(&self) -> Result<(), RadioConfigError> {
        let values = [
            self.tx_power_dbm,
            self.antenna_gain_db,
            self.path_loss_exponent,
            self.ref_distance_m,
            self.ref_loss_db,
            self.noise_floor_dbm,
            self.sinr_threshold_db,
            self.min_quality,
            self.max_range_m,
        ];
        if values.iter().any(|v| !v.is_finite()) {
            return Err(RadioConfigError::NonFinite);
        }
        if !(-30.0..=60.0).contains(&self.tx_power_dbm) {
            return Err(RadioConfigError::TxPower);
        }
        if !(-20.0..=40.0).contains(&self.antenna_gain_db) {
            return Err(RadioConfigError::AntennaGain);
        }
        if !(1.5..=6.0).contains(&self.path_loss_exponent) {
            return Err(RadioConfigError::Exponent);
        }
        if !(0.1..=100.0).contains(&self.ref_distance_m) {
            return Err(RadioConfigError::RefDistance);
        }
        if !(0.0..=200.0).contains(&self.ref_loss_db) {
            return Err(RadioConfigError::RefLoss);
        }
        if !(-160.0..=-20.0).contains(&self.noise_floor_dbm) {
            return Err(RadioConfigError::NoiseFloor);
        }
        if !(-20.0..=40.0).contains(&self.sinr_threshold_db) {
            return Err(RadioConfigError::Threshold);
        }
        if !(0.0..=1.0).contains(&self.min_quality) {
            return Err(RadioConfigError::MinQuality);
        }
        if !(1.0..=100_000.0).contains(&self.max_range_m) {
            return Err(RadioConfigError::MaxRange);
        }
        Ok(())
    }

    /// Path loss in dB at a distance, before obstacles.
    pub fn path_loss_db(&self, distance_m: f64) -> f64 {
        if !distance_m.is_finite() {
            return 200.0;
        }
        let distance = distance_m.max(self.ref_distance_m);
        let loss = self.ref_loss_db
            + 10.0 * self.path_loss_exponent * (distance / self.ref_distance_m).log10();
        if loss.is_finite() {
            loss.clamp(0.0, 300.0)
        } else {
            300.0
        }
    }

    /// Received power in dBm from a transmitter with a given power and gain.
    pub fn received_power_dbm(&self, tx_power_dbm: f64, gain_db: f64, path_loss_db: f64) -> f64 {
        let power = tx_power_dbm + 2.0 * gain_db - path_loss_db;
        if power.is_finite() {
            power.clamp(MIN_DBM, MAX_DBM)
        } else {
            MIN_DBM
        }
    }

    /// Signal-to-noise ratio for a received power and this noise floor.
    pub fn snr_db(&self, rx_power_dbm: f64) -> f64 {
        let snr = rx_power_dbm - self.noise_floor_dbm;
        if snr.is_finite() {
            snr.clamp(-100.0, 200.0)
        } else {
            -100.0
        }
    }

    /// SNR margin above the decoding threshold. Non-negative means decodable.
    pub fn margin_db(&self, rx_power_dbm: f64) -> f64 {
        self.snr_db(rx_power_dbm) - self.sinr_threshold_db
    }

    /// Map a margin in dB to a quality in `[0, 1]`, 0.5 at the decode edge.
    pub fn quality_from_margin(margin_db: f64) -> f64 {
        if !margin_db.is_finite() {
            return 0.0;
        }
        let q = 1.0 / (1.0 + (-margin_db / 4.0).exp());
        if q.is_finite() {
            q.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Configuration validation error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioConfigError {
    /// A parameter was NaN or infinite.
    NonFinite,
    /// Transmit power outside the supported range.
    TxPower,
    /// Antenna gain outside the supported range.
    AntennaGain,
    /// Path-loss exponent outside the supported range.
    Exponent,
    /// Reference distance outside the supported range.
    RefDistance,
    /// Reference loss outside the supported range.
    RefLoss,
    /// Noise floor outside the supported range.
    NoiseFloor,
    /// SINR threshold outside the supported range.
    Threshold,
    /// Minimum quality outside `[0, 1]`.
    MinQuality,
    /// Maximum range outside the supported range.
    MaxRange,
}

impl std::fmt::Display for RadioConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RadioConfigError::NonFinite => "radio parameter is not finite",
            RadioConfigError::TxPower => "transmit power is out of range",
            RadioConfigError::AntennaGain => "antenna gain is out of range",
            RadioConfigError::Exponent => "path loss exponent is out of range",
            RadioConfigError::RefDistance => "reference distance is out of range",
            RadioConfigError::RefLoss => "reference loss is out of range",
            RadioConfigError::NoiseFloor => "noise floor is out of range",
            RadioConfigError::Threshold => "SINR threshold is out of range",
            RadioConfigError::MinQuality => "minimum quality is out of range",
            RadioConfigError::MaxRange => "maximum radio range is out of range",
        })
    }
}

impl std::error::Error for RadioConfigError {}

/// One radio-equipped node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeRadio {
    /// Identifier.
    pub id: NodeId,
    /// Position in metres.
    pub pos: Vec2,
    /// Transmit power in dBm.
    pub tx_power_dbm: f64,
    /// Antenna gain in dBi.
    pub antenna_gain_db: f64,
    /// Whether the node is powered on.
    pub enabled: bool,
}

impl NodeRadio {
    /// Construct a powered node with the default radio settings.
    pub fn new(id: NodeId, pos: Vec2) -> Self {
        let config = RadioConfig::default();
        Self {
            id,
            pos,
            tx_power_dbm: config.tx_power_dbm,
            antenna_gain_db: config.antenna_gain_db,
            enabled: true,
        }
    }

    /// Validate position and radio parameters.
    pub fn validate(&self) -> Result<(), RadioConfigError> {
        if !self.pos.is_finite()
            || !self.tx_power_dbm.is_finite()
            || !self.antenna_gain_db.is_finite()
        {
            return Err(RadioConfigError::NonFinite);
        }
        if !(-30.0..=60.0).contains(&self.tx_power_dbm) {
            return Err(RadioConfigError::TxPower);
        }
        if !(-20.0..=40.0).contains(&self.antenna_gain_db) {
            return Err(RadioConfigError::AntennaGain);
        }
        Ok(())
    }
}

/// Static quality of one radio link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkBudget {
    /// Lower node identifier.
    pub a: NodeId,
    /// Higher node identifier.
    pub b: NodeId,
    /// Distance in metres.
    pub distance_m: f64,
    /// Path loss including obstacles, in dB.
    pub path_loss_db: f64,
    /// Obstacle portion of the path loss, in dB.
    pub obstacle_loss_db: f64,
    /// Received power in dBm under a single-transmitter assumption.
    pub rx_power_dbm: f64,
    /// Signal-to-noise ratio in dB under a single-transmitter assumption.
    pub snr_db: f64,
    /// SNR margin above the threshold; non-negative means decodable.
    pub margin_db: f64,
    /// Quality in `[0, 1]`.
    pub quality: f64,
    /// Whether the link supports successful delivery absent interference.
    pub usable: bool,
}

/// Compute a link budget between two nodes using the given obstacle set.
pub fn compute_link(
    config: &RadioConfig,
    a: &NodeRadio,
    b: &NodeRadio,
    obstacles: &[Obstacle],
) -> LinkBudget {
    let (low, high) = if a.id <= b.id { (a, b) } else { (b, a) };
    let distance = low.pos.distance(high.pos);
    let obstacle_loss = obstacle_loss_db(obstacles, low.pos, high.pos);
    let path_loss = config.path_loss_db(distance) + obstacle_loss;
    let tx_power = low.tx_power_dbm.min(high.tx_power_dbm);
    let gain = low.antenna_gain_db.min(high.antenna_gain_db);
    let rx_power = config.received_power_dbm(tx_power, gain, path_loss);
    let snr = config.snr_db(rx_power);
    let margin = snr - config.sinr_threshold_db;
    let quality = RadioConfig::quality_from_margin(margin);
    let usable = low.enabled
        && high.enabled
        && margin >= 0.0
        && quality >= config.min_quality
        && distance <= config.max_range_m;
    LinkBudget {
        a: low.id,
        b: high.id,
        distance_m: distance,
        path_loss_db: path_loss,
        obstacle_loss_db: obstacle_loss,
        rx_power_dbm: rx_power,
        snr_db: snr,
        margin_db: margin,
        quality,
        usable,
    }
}

/// Cost of traversing a link with the given quality. Lower is better; a
/// perfect link costs 100 and the cost is capped at 2000.
pub fn link_cost(quality: f64) -> u32 {
    let q = if quality.is_finite() {
        quality.clamp(0.05, 1.0)
    } else {
        0.05
    };
    ((100.0 / q).ceil() as u32).clamp(100, 2000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbm_milliwatt_roundtrip() {
        assert_eq!(mw_to_dbm(1.0), 0.0);
        assert!((mw_to_dbm(10.0) - 10.0).abs() < 1e-12);
        assert!((dbm_to_mw(0.0) - 1.0).abs() < 1e-12);
        assert!((dbm_to_mw(mw_to_dbm(2.5)) - 2.5).abs() < 1e-9);
        assert_eq!(dbm_to_mw(f64::NAN), 0.0);
        assert_eq!(dbm_to_mw(f64::INFINITY), 0.0);
        assert_eq!(mw_to_dbm(0.0), MIN_DBM);
        assert_eq!(mw_to_dbm(f64::NAN), MIN_DBM);
    }

    #[test]
    fn default_config_is_valid() {
        let config = RadioConfig::default();
        assert!(config.validate().is_ok());
        assert_eq!(config.path_loss_db(1.0), config.ref_loss_db);
        assert_eq!(config.path_loss_db(-5.0), config.ref_loss_db);
        assert_eq!(config.path_loss_db(f64::NAN), 200.0);
    }

    #[test]
    fn path_loss_is_monotonic() {
        let config = RadioConfig::default();
        let mut previous = 0.0;
        for distance in [1.0, 5.0, 10.0, 100.0, 1000.0] {
            let loss = config.path_loss_db(distance);
            assert!(loss > previous);
            previous = loss;
        }
        assert!(config.path_loss_db(1.0e9) <= 300.0);
    }

    #[test]
    fn received_power_matches_budget() {
        let config = RadioConfig::default();
        let node_a = NodeRadio::new(1, Vec2::new(0.0, 0.0));
        let node_b = NodeRadio::new(2, Vec2::new(100.0, 0.0));
        let link = compute_link(&config, &node_a, &node_b, &[]);
        assert_eq!(link.a, 1);
        assert_eq!(link.b, 2);
        assert!((link.distance_m - 100.0).abs() < 1e-9);
        assert!((link.rx_power_dbm - (20.0 - link.path_loss_db)).abs() < 1e-9);
        assert!((link.snr_db - (link.rx_power_dbm - config.noise_floor_dbm)).abs() < 1e-9);
        assert!(link.usable);
        assert!(link.quality > 0.5);
        assert_eq!(link.obstacle_loss_db, 0.0);
    }

    #[test]
    fn obstacles_can_break_a_link() {
        let config = RadioConfig::default();
        let a = NodeRadio::new(1, Vec2::new(0.0, 0.0));
        let b = NodeRadio::new(2, Vec2::new(150.0, 0.0));
        let clear = compute_link(&config, &a, &b, &[]);
        assert!(clear.usable);
        let wall = Obstacle::new(
            1,
            super::super::ObstacleShape::Rect {
                x: 70.0,
                y: -20.0,
                w: 10.0,
                h: 40.0,
            },
            80.0,
        );
        let blocked = compute_link(&config, &a, &b, &[wall]);
        assert!(!blocked.usable);
        assert_eq!(blocked.obstacle_loss_db, 80.0);
        assert!(blocked.quality < clear.quality);
    }

    #[test]
    fn disabled_nodes_make_links_unusable() {
        let config = RadioConfig::default();
        let mut a = NodeRadio::new(1, Vec2::new(0.0, 0.0));
        let b = NodeRadio::new(2, Vec2::new(50.0, 0.0));
        assert!(compute_link(&config, &a, &b, &[]).usable);
        a.enabled = false;
        assert!(!compute_link(&config, &a, &b, &[]).usable);
    }

    #[test]
    fn quality_and_cost_are_bounded() {
        assert!((RadioConfig::quality_from_margin(0.0) - 0.5).abs() < 1e-12);
        assert!(RadioConfig::quality_from_margin(-100.0) < 0.01);
        assert!(RadioConfig::quality_from_margin(100.0) > 0.99);
        assert_eq!(RadioConfig::quality_from_margin(f64::NAN), 0.0);
        assert_eq!(link_cost(1.0), 100);
        assert_eq!(link_cost(0.5), 200);
        assert_eq!(link_cost(0.0), 2000);
        assert_eq!(link_cost(f64::NAN), 2000);
    }

    #[test]
    fn config_validation_rejects_bad_values() {
        let mut config = RadioConfig::default();
        config.tx_power_dbm = f64::NAN;
        assert_eq!(config.validate(), Err(RadioConfigError::NonFinite));
        config = RadioConfig::default();
        config.path_loss_exponent = 1.0;
        assert_eq!(config.validate(), Err(RadioConfigError::Exponent));
        config = RadioConfig::default();
        config.noise_floor_dbm = 0.0;
        assert_eq!(config.validate(), Err(RadioConfigError::NoiseFloor));
        config = RadioConfig::default();
        config.min_quality = 2.0;
        assert_eq!(config.validate(), Err(RadioConfigError::MinQuality));
        assert!(RadioConfigError::TxPower.to_string().contains("power"));
    }

    #[test]
    fn node_validation() {
        let node = NodeRadio::new(1, Vec2::new(1.0, 2.0));
        assert!(node.validate().is_ok());
        let mut bad = node;
        bad.pos = Vec2::new(f64::NAN, 0.0);
        assert_eq!(bad.validate(), Err(RadioConfigError::NonFinite));
        bad = node;
        bad.tx_power_dbm = 100.0;
        assert_eq!(bad.validate(), Err(RadioConfigError::TxPower));
    }
}
