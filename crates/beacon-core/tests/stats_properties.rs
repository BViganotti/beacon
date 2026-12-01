//! Property tests for the bounded statistics helpers.

use beacon_core::ring::Ring;
use beacon_core::rng::Rng;
use beacon_core::stats::{percent, ratio, Ewma, Histogram};

#[test]
fn histogram_percentiles_are_monotonic_and_bounded() {
    let mut rng = Rng::new(0x5157);
    let mut histogram = Histogram::new();
    let values: Vec<u64> = (0..10_000).map(|_| rng.below(5_000)).collect();
    for &value in &values {
        histogram.record(value);
    }
    assert_eq!(histogram.count(), values.len() as u64);
    let min = values.iter().copied().min().unwrap();
    let max = values.iter().copied().max().unwrap();
    assert_eq!(histogram.min(), Some(min));
    assert_eq!(histogram.max(), Some(max));
    let mut previous = 0;
    for index in 0..=100 {
        let percentile = histogram.percentile(index as f64 / 100.0).unwrap();
        assert!(percentile >= previous);
        assert!(percentile <= max.min(Histogram::MAX_TRACKED as u64));
        previous = percentile;
    }
    let mean = histogram.mean();
    let reference = values.iter().map(|&value| value as f64).sum::<f64>() / values.len() as f64;
    assert!((mean - reference).abs() < 1e-9);
}

#[test]
fn histogram_overflow_is_bounded() {
    let mut histogram = Histogram::new();
    for _ in 0..100 {
        histogram.record(u64::MAX);
    }
    assert_eq!(histogram.count(), 100);
    assert_eq!(
        histogram.percentile(0.5),
        Some(Histogram::MAX_TRACKED as u64)
    );
    assert_eq!(histogram.max(), Some(u64::MAX));
}

#[test]
fn ring_keeps_the_newest_values_for_random_capacities() {
    let mut rng = Rng::new(0x41A6);
    for capacity in 1..100usize {
        let mut ring = Ring::new(capacity);
        let mut pushed = 0usize;
        for value in 0..(rng.below(300) as usize + 1) {
            ring.push(value);
            pushed += 1;
        }
        assert!(ring.len() <= capacity);
        assert_eq!(ring.len(), capacity.min(pushed));
        if let Some(last) = ring.back() {
            assert_eq!(*last, pushed - 1);
        }
    }
}

#[test]
fn ewma_stays_inside_the_observed_range() {
    let mut rng = Rng::new(0xE3);
    let mut ewma = Ewma::new(0.2);
    let mut minimum = f64::INFINITY;
    let mut maximum = f64::NEG_INFINITY;
    for _ in 0..2_000 {
        let sample = rng.next_f64() * 100.0;
        minimum = minimum.min(sample);
        maximum = maximum.max(sample);
        ewma.update(sample);
        assert!(ewma.value() >= minimum - 1e-9);
        assert!(ewma.value() <= maximum + 1e-9);
    }
    ewma.update(f64::NAN);
    ewma.update(f64::INFINITY);
    assert!(ewma.value().is_finite());
}

#[test]
fn ratios_are_clamped_and_safe() {
    assert_eq!(ratio(0, 0), 0.0);
    assert_eq!(percent(0, 0), 0.0);
    assert_eq!(ratio(100, 1), 1.0);
    assert_eq!(percent(2, 1), 100.0);
    let mut rng = Rng::new(0xC1);
    for _ in 0..1_000 {
        let part = rng.below(10_000);
        let whole = rng.below(10_000);
        let value = ratio(part, whole);
        assert!((0.0..=1.0).contains(&value));
    }
}
