//! End-to-end simulation acceptance tests.

use beacon_sim::{builtin_scenario, FlowSpec, NodeSpec, Scenario, Sim};

fn line_scenario() -> Scenario {
    let mut scenario = Scenario::minimal();
    scenario.name = "line acceptance".into();
    scenario.description = "four nodes".into();
    scenario.width = 900.0;
    scenario.height = 500.0;
    scenario.duration_ticks = 1800;
    scenario.sample_interval = 20;
    scenario.nodes = vec![
        NodeSpec::new(0, "A", 100.0, 250.0),
        NodeSpec::new(1, "B", 280.0, 250.0),
        NodeSpec::new(2, "C", 460.0, 250.0),
        NodeSpec::new(3, "D", 640.0, 250.0),
    ];
    scenario.flows = vec![FlowSpec {
        name: Some("through".into()),
        src: 0,
        dst: 3,
        start_tick: 80,
        end_tick: 1600,
        interval_ticks: 40,
        payload_bytes: 64,
    }];
    scenario
}

#[test]
fn line_delivers_every_packet_without_duplicates() {
    let mut sim = Sim::new(line_scenario()).unwrap();
    sim.run_to_end();
    let summary = sim.summary();
    assert!(summary.offered > 0);
    assert!(summary.delivered > 0);
    assert_eq!(
        summary.delivered, summary.offered,
        "ideal line must deliver every offered packet"
    );
    assert_eq!(summary.duplicates, 0);
    assert_eq!(summary.dropped, 0);
    assert!(summary.mean_latency_ms > 0.0);
    assert_eq!(summary.route.repairs, 0);
}

#[test]
fn builtin_scenarios_run_and_produce_metrics() {
    for key in [
        "crossroads",
        "line",
        "partition-repair",
        "obstacle-course",
        "dense-grid",
        "jammer",
        "star",
        "moving-relay",
    ] {
        let scenario = builtin_scenario(key).unwrap();
        let mut sim = Sim::new(scenario).unwrap();
        sim.run_to_end();
        let summary = sim.summary();
        assert!(summary.finished, "{key} did not finish");
        assert!(summary.offered > 0, "{key} offered nothing");
        assert!(summary.delivered > 0, "{key} delivered nothing");
        assert!(
            summary.delivery_ratio > 0.5,
            "{key} delivery ratio too low: {summary:?}"
        );
        assert!(summary.trace_hash != 0);
    }
}

#[test]
fn deterministic_runs_match_exactly() {
    let scenario = builtin_scenario("crossroads").unwrap();
    let mut first = Sim::new(scenario.clone()).unwrap();
    let mut second = Sim::new(scenario).unwrap();
    first.run_to_end();
    second.run_to_end();
    assert_eq!(first.summary(), second.summary());
    assert_eq!(first.snapshot().trace, second.snapshot().trace);
    assert_eq!(first.trace_hash(), second.trace_hash());
}

#[test]
fn different_seeds_produce_different_traces() {
    let mut scenario = builtin_scenario("crossroads").unwrap();
    scenario.seed = 1;
    let mut first = Sim::new(scenario.clone()).unwrap();
    first.run_to_end();
    scenario.seed = 2;
    let mut second = Sim::new(scenario).unwrap();
    second.run_to_end();
    assert_ne!(first.trace_hash(), second.trace_hash());
}

#[test]
fn partition_repair_event_keeps_traffic_flowing() {
    let scenario = builtin_scenario("partition-repair").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(950);
    let before = sim.summary();
    sim.run_for(1000);
    let after = sim.summary();
    assert!(after.delivered > before.delivered);
    assert!(after.route.repairs > 0, "a link cut must trigger repair");
    assert!(
        after.delivery_ratio > 0.5,
        "alternate path should carry most traffic: {after:?}"
    );
}

#[test]
fn runtime_cut_causes_route_change() {
    let scenario = builtin_scenario("partition-repair").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(500);
    assert!(sim.cut_link(1, 2));
    let mut delivered_before = sim.summary().delivered;
    sim.run_for(500);
    let delivered_after = sim.summary().delivered;
    assert!(delivered_after > delivered_before);
    delivered_before = delivered_after;
    assert!(sim.restore_link(1, 2));
    sim.run_for(500);
    assert!(sim.summary().delivered > delivered_before);
}

#[test]
fn failed_node_and_restore_are_bounded() {
    let scenario = builtin_scenario("crossroads").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(500);
    assert!(sim.fail_node(6));
    sim.run_for(500);
    let snapshot = sim.snapshot();
    assert!(!snapshot.nodes[6].alive);
    assert_eq!(snapshot.nodes[6].queue_depth, 0);
    assert!(sim.restore_node(6));
    sim.run_for(500);
    assert!(sim.node_alive(6));
    assert!(sim.summary().delivered > 0);
}

#[test]
fn queues_stay_bounded_under_dense_traffic() {
    let scenario = builtin_scenario("dense-grid").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    let mut max_queue = 0;
    while !sim.finished() {
        sim.step();
        let snapshot = sim.snapshot();
        max_queue = max_queue.max(snapshot.metrics.queue_depth);
    }
    assert!(max_queue <= 64, "queue grew to {max_queue}");
    let summary = sim.summary();
    assert!(summary.mac.max_queue_depth <= 64);
    assert!(summary.mac.queue_drops > 0 || summary.mac.retry_drops > 0);
}
