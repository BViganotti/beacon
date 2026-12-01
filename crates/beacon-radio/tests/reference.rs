//! Independent formula checks for the propagation model.

use beacon_core::rng::Rng;
use beacon_radio::{link_cost, sinr_db, RadioConfig};

fn reference_path_loss(distance: f64, exponent: f64, reference: f64, loss0: f64) -> f64 {
    let d = distance.max(reference);
    loss0 + 10.0 * exponent * (d / reference).log10()
}

fn reference_dbm_to_mw(dbm: f64) -> f64 {
    10f64.powf(dbm / 10.0)
}

#[test]
fn path_loss_matches_independent_formula() {
    let config = RadioConfig::default();
    let mut rng = Rng::new(0xACE);
    for _ in 0..5_000 {
        let distance = rng.next_f64() * 2_000.0;
        let expected = reference_path_loss(
            distance,
            config.path_loss_exponent,
            config.ref_distance_m,
            config.ref_loss_db,
        );
        let actual = config.path_loss_db(distance);
        assert!(
            (actual - expected).abs() < 1e-9,
            "{distance}: {actual} vs {expected}"
        );
    }
}

#[test]
fn dbm_and_milliwatt_reference_math() {
    let mut rng = Rng::new(0xDB);
    for _ in 0..2_000 {
        let dbm = -150.0 + rng.next_f64() * 180.0;
        let mw = beacon_radio::dbm_to_mw(dbm);
        assert!((mw - reference_dbm_to_mw(dbm)).abs() < mw.max(1.0) * 1e-12);
        let back = beacon_radio::mw_to_dbm(mw);
        assert!((back - dbm).abs() < 1e-9);
    }
}

#[test]
fn quality_is_the_documented_logistic() {
    let config = RadioConfig::default();
    for &margin in &[-40.0f64, -10.0, -1.0, 0.0, 1.0, 10.0, 40.0] {
        let expected = 1.0 / (1.0 + (-margin / 4.0).exp());
        let actual = RadioConfig::quality_from_margin(margin);
        assert!((actual - expected).abs() < 1e-12);
        let rx = config.noise_floor_dbm + config.sinr_threshold_db + margin;
        let via_margin = RadioConfig::quality_from_margin(config.margin_db(rx));
        assert!((via_margin - expected).abs() < 1e-12);
    }
}

#[test]
fn sinr_matches_independent_watt_sum() {
    let mut rng = Rng::new(0x51A);
    for _ in 0..2_000 {
        let signal = -100.0 + rng.next_f64() * 70.0;
        let noise = -110.0 + rng.next_f64() * 20.0;
        let first = -120.0 + rng.next_f64() * 80.0;
        let second = -120.0 + rng.next_f64() * 80.0;
        let expected = 10.0
            * (reference_dbm_to_mw(signal)
                / (reference_dbm_to_mw(noise)
                    + reference_dbm_to_mw(first)
                    + reference_dbm_to_mw(second)))
            .log10();
        let actual = sinr_db(signal, noise, &[first, second]);
        assert!((actual - expected).abs() < 1e-9, "{actual} vs {expected}");
    }
}

#[test]
fn link_cost_matches_independent_ceiling() {
    for &quality in &[0.0f64, 0.01, 0.05, 0.333, 0.5, 0.75, 0.999, 1.0] {
        let clamped = quality.clamp(0.05, 1.0);
        let expected = ((100.0 / clamped).ceil() as u32).clamp(100, 2000);
        assert_eq!(link_cost(quality), expected);
    }
}
