//! Convergence and saturation properties for the full radio/MAC/route stack.

use beacon_core::rng::Rng;
use beacon_sim::{FlowSpec, NodeSpec, Scenario, Sim};
use std::collections::BTreeSet;

fn chain_scenario(seed: u64, count: u32) -> Scenario {
    let mut rng = Rng::new(seed);
    let spacing = 150.0 + rng.below(40) as f64;
    let mut nodes = Vec::new();
    for id in 0..count {
        let x = 80.0 + spacing * f64::from(id);
        let y = 320.0 + (rng.below(41) as f64) - 20.0;
        nodes.push(NodeSpec::new(id, format!("C{id}"), x, y));
    }
    let last = count - 1;
    Scenario {
        name: format!("random chain {seed}"),
        description: "generated convergence topology".into(),
        seed,
        width: 80.0 + spacing * f64::from(last) + 100.0,
        height: 640.0,
        duration_ticks: 520,
        sample_interval: 40,
        radio: beacon_radio::RadioConfig::default(),
        mac: beacon_mac::MacConfig::default(),
        route: beacon_route::RouteConfig::default(),
        nodes,
        obstacles: Vec::new(),
        flows: vec![FlowSpec {
            name: None,
            src: last,
            dst: 0,
            start_tick: 40,
            end_tick: 460,
            interval_ticks: 35,
            payload_bytes: 48,
        }],
        jammers: Vec::new(),
        events: Vec::new(),
    }
}

#[test]
fn one_thousand_full_sim_topologies_deliver_and_stay_loop_free() {
    for seed in 0..1000u64 {
        let count = 4 + (seed % 5) as u32;
        let scenario = chain_scenario(seed, count);
        let mut sim = Sim::new(scenario).expect("generated scenario valid");
        sim.run_to_end();
        let summary = sim.summary();
        assert!(summary.offered > 0, "seed {seed}: no traffic");
        assert!(
            summary.delivery_ratio >= 0.8,
            "seed {seed}: delivery ratio {} ({summary:?})",
            summary.delivery_ratio
        );
        assert_eq!(summary.duplicates, 0, "seed {seed}: duplicate delivery");
        let target = 0;
        for node in 0..count {
            let first = sim
                .routes_for(node)
                .into_iter()
                .find(|route| route.dst == target)
                .map(|route| route.next_hop);
            let Some(mut current) = first else {
                continue;
            };
            let mut seen = BTreeSet::new();
            let mut jumps = 0;
            while current != target {
                assert!(seen.insert(current), "seed {seed}: loop at node {current}");
                let next = sim
                    .routes_for(current)
                    .into_iter()
                    .find(|route| route.dst == target)
                    .map(|route| route.next_hop);
                current = match next {
                    Some(next) => next,
                    None => break,
                };
                jumps += 1;
                assert!(jumps <= 16, "seed {seed}: route chain too long");
            }
        }
    }
}

#[test]
fn saturated_network_keeps_every_queue_bounded() {
    let mut scenario = Scenario::minimal();
    scenario.name = "saturation".into();
    scenario.width = 800.0;
    scenario.height = 800.0;
    scenario.duration_ticks = 500;
    scenario.sample_interval = 25;
    scenario.nodes = (0..16)
        .map(|id| {
            NodeSpec::new(
                id,
                format!("G{id}"),
                120.0 + f64::from(id % 4) * 170.0,
                120.0 + f64::from(id / 4) * 170.0,
            )
        })
        .collect();
    scenario.flows = (0..12)
        .map(|index| FlowSpec {
            name: None,
            src: index % 16,
            dst: (index * 5 + 7) % 16,
            start_tick: 20,
            end_tick: 480,
            interval_ticks: 4,
            payload_bytes: 96,
        })
        .filter(|flow| flow.src != flow.dst)
        .collect();
    let mut sim = Sim::new(scenario).unwrap();
    while !sim.finished() {
        sim.step();
        let snapshot = sim.snapshot();
        assert!(
            snapshot.metrics.queue_depth <= 16 * 64,
            "aggregate queue exceeded the topology bound at tick {}",
            snapshot.tick
        );
        assert!(
            snapshot.nodes.iter().all(|node| node.queue_depth <= 64),
            "per-node queue exceeded 64 at tick {}",
            snapshot.tick
        );
    }
    let summary = sim.summary();
    assert!(summary.offered > 0);
    assert!(
        summary.mac.max_queue_depth <= 64,
        "max queue {}",
        summary.mac.max_queue_depth
    );
    assert!(
        summary.mac.queue_drops > 0 || summary.mac.retry_drops > 0 || summary.dropped > 0,
        "saturation should produce drops: {summary:?}"
    );
}

#[test]
fn runtime_move_and_jammer_are_bounded() {
    let mut scenario = chain_scenario(7, 5);
    scenario.duration_ticks = 800;
    scenario.sample_interval = 50;
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(120);
    assert!(sim.move_node(2, 50.0, 600.0));
    let mut jammer = beacon_radio::Jammer::new(
        1,
        beacon_radio::Vec2::new(400.0, 320.0),
        120.0,
        -70.0,
    );
    jammer.start_tick = sim.tick();
    jammer.end_tick = sim.tick() + 200;
    sim.add_jammer(jammer).unwrap();
    sim.run_to_end();
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.jammers.len(), 1);
    assert!(snapshot.metrics.queue_depth <= 64);
    assert!(sim.remove_jammer(1));
    assert!(!sim.remove_jammer(1));
}
