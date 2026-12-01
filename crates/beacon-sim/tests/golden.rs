//! Golden behavior and replay checks for the simulation engine.

use beacon_sim::{builtin_scenario, Sim};

#[test]
fn line_scenario_matches_golden_counters() {
    let scenario = builtin_scenario("line").expect("line builtin");
    let mut sim = Sim::new(scenario).expect("line starts");
    sim.run_to_end();
    let summary = sim.summary();
    println!("{summary:?}");
    assert_eq!(summary.tick, 1600);
    assert_eq!(summary.offered, 49);
    assert_eq!(summary.delivered, 49);
    assert_eq!(summary.dropped, 0);
    assert_eq!(summary.duplicates, 0);
    assert!((summary.delivery_ratio - 1.0).abs() < 1e-12);
    assert!((summary.mean_latency_ms - 50.0).abs() < 1e-9);
    assert!((summary.p50_latency_ms - 20.0).abs() < 1e-9);
    assert!((summary.p95_latency_ms - 110.0).abs() < 1e-9);
    assert!((summary.p99_latency_ms - 560.0).abs() < 1e-9);
    assert!((summary.throughput_per_sec - 3.0625).abs() < 1e-12);
    assert_eq!(summary.mac.attempts, 304);
    assert_eq!(summary.mac.successes, 291);
    assert_eq!(summary.mac.failed_attempts, 13);
    assert_eq!(summary.mac.retry_drops, 0);
    assert_eq!(summary.route.rreq_sent, 2);
    assert_eq!(summary.route.rrep_sent, 1);
    assert_eq!(summary.route.data_sent, 49);
    assert_eq!(summary.route.data_forwarded, 98);
    assert_eq!(summary.route.repairs, 0);
    assert_eq!(summary.trace_hash, 9_157_791_001_604_393_663);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.nodes.len(), 4);
    assert_eq!(snapshot.flows.len(), 1);
    assert!(!snapshot.history.is_empty());
    assert_eq!(snapshot.trace_hash, sim.trace_hash());
}

#[test]
fn replay_is_byte_identical_for_same_seed() {
    let scenario = builtin_scenario("line").unwrap();
    let mut first = Sim::new(scenario.clone()).unwrap();
    let mut second = Sim::new(scenario).unwrap();
    first.run_to_end();
    second.run_to_end();
    assert_eq!(first.summary(), second.summary());
    assert_eq!(first.trace_hash(), second.trace_hash());
    let a = first.snapshot();
    let b = second.snapshot();
    assert_eq!(a.trace, b.trace);
    assert_eq!(a.recent, b.recent);
    assert_eq!(a.transmissions, b.transmissions);
    assert_eq!(a.history, b.history);
}

#[test]
fn different_seed_changes_the_replay() {
    let mut scenario = builtin_scenario("line").unwrap();
    scenario.seed = 100;
    let mut first = Sim::new(scenario.clone()).unwrap();
    scenario.seed = 101;
    let mut second = Sim::new(scenario).unwrap();
    first.run_to_end();
    second.run_to_end();
    assert_ne!(first.trace_hash(), second.trace_hash());
}

#[test]
fn every_sample_is_monotonic_in_cumulative_counters() {
    let scenario = builtin_scenario("crossroads").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_to_end();
    let samples = sim.metrics().samples.to_vec();
    assert!(!samples.is_empty());
    let mut offered = 0;
    let mut delivered = 0;
    for sample in samples {
        assert!(sample.offered_total >= offered);
        assert!(sample.delivered_total >= delivered);
        assert!(sample.queue_depth <= 64 * 12);
        assert!(sample.active_links <= 12 * 11 / 2);
        assert!(sample.throughput_per_sec >= 0.0);
        offered = sample.offered_total;
        delivered = sample.delivered_total;
    }
}
