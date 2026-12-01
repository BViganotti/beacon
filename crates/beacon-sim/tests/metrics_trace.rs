//! Metrics, trace and snapshot projection invariants.

use beacon_sim::{builtin_scenario, DropCause, Metrics, Sim, TraceKind};

#[test]
fn trace_entries_are_recent_and_ordered() {
    let scenario = builtin_scenario("line").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(500);
    let total = sim.trace().total();
    assert!(total > 20);
    let entries = sim.trace_entries(25);
    assert_eq!(entries.len(), 25);
    assert!(entries.windows(2).all(|pair| pair[0].tick <= pair[1].tick));
    assert!(entries.last().unwrap().tick <= sim.tick());
    assert!(entries.last().unwrap().tick + 50 >= sim.tick());
    assert_ne!(sim.trace_hash(), 0);
    let larger = sim.trace_entries(1000);
    assert!(larger.len() <= sim.trace().len());
    assert!(larger.len() >= entries.len());
    assert!(entries.iter().any(|entry| entry.kind == TraceKind::Traffic));
    assert!(entries.iter().any(|entry| entry.kind == TraceKind::Deliver));
}

#[test]
fn metric_drop_causes_map_without_losing_reasons() {
    use beacon_route::DropReason;
    let cases = [
        (DropReason::NoRoute, Some(DropCause::NoRoute)),
        (DropReason::PendingFull, Some(DropCause::PendingFull)),
        (
            DropReason::DiscoveryFailed,
            Some(DropCause::DiscoveryFailed),
        ),
        (DropReason::HopLimit, Some(DropCause::HopLimit)),
        (DropReason::Loop, Some(DropCause::Loop)),
        (DropReason::Invalid, Some(DropCause::Invalid)),
        (DropReason::Duplicate, None),
    ];
    for (reason, expected) in cases {
        assert_eq!(Metrics::map_route_drop(reason), expected);
    }
}

#[test]
fn snapshot_history_is_bounded_and_chronological() {
    let scenario = builtin_scenario("line").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_to_end();
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.tick, 1600);
    assert!(!snapshot.history.is_empty());
    assert!(snapshot.history.len() <= 240);
    assert!(snapshot
        .history
        .windows(2)
        .all(|pair| pair[0].tick < pair[1].tick));
    assert!(snapshot.history.last().unwrap().tick <= snapshot.tick);
    assert_eq!(snapshot.trace_hash, sim.trace_hash());
    assert!(snapshot.trace_total >= snapshot.trace.len() as u64);
}

#[test]
fn snapshots_do_not_expose_payloads_or_tokens() {
    let scenario = builtin_scenario("line").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(300);
    let snapshot = sim.snapshot();
    let debug = format!("{snapshot:?}");
    assert!(!debug.contains("token"));
    assert!(snapshot.nodes.iter().all(|node| !node.name.is_empty()));
}
