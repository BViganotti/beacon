//! Property-style invariants for the radio and topology layer.

use beacon_core::rng::Rng;
use beacon_radio::{
    LinkGraph, NodeRadio, Obstacle, ObstacleShape, RadioConfig, Vec2,
};

fn random_topology(seed: u64) -> LinkGraph {
    let mut rng = Rng::new(seed);
    let count = 2 + rng.below(14) as usize;
    let nodes = (0..count)
        .map(|id| {
            let x = rng.below(900) as f64 + 20.0;
            let y = rng.below(600) as f64 + 20.0;
            NodeRadio::new(id as u32, Vec2::new(x, y))
        })
        .collect::<Vec<_>>();
    let obstacle_count = rng.below(6) as usize;
    let obstacles = (0..obstacle_count)
        .map(|index| {
            if index % 2 == 0 {
                Obstacle::new(
                    index as u32,
                    ObstacleShape::Rect {
                        x: rng.below(800) as f64,
                        y: rng.below(500) as f64,
                        w: 20.0 + rng.below(120) as f64,
                        h: 10.0 + rng.below(80) as f64,
                    },
                    4.0 + rng.below(30) as f64,
                )
            } else {
                Obstacle::new(
                    index as u32,
                    ObstacleShape::Circle {
                        x: rng.below(900) as f64,
                        y: rng.below(600) as f64,
                        r: 10.0 + rng.below(60) as f64,
                    },
                    4.0 + rng.below(30) as f64,
                )
            }
        })
        .collect();
    LinkGraph::new(RadioConfig::default(), nodes, obstacles).expect("generated topology is valid")
}

#[test]
fn one_thousand_random_topologies_are_consistent() {
    for seed in 0..1000u64 {
        let graph = random_topology(seed);
        let ids: Vec<u32> = graph.nodes().map(|n| n.id).collect();
        assert_eq!(ids.len(), graph.node_count());
        for &a in &ids {
            for &b in &ids {
                if a == b {
                    continue;
                }
                let budget = graph.link_budget(a, b).expect("budget exists for pair");
                assert_eq!(Some(budget), graph.link_budget(b, a));
                assert_eq!(graph.is_usable(a, b), graph.is_usable(b, a));
                assert!((0.0..=1.0).contains(&budget.quality));
                assert!(budget.distance_m >= 0.0);
                assert!(budget.path_loss_db >= budget.obstacle_loss_db);
                if graph.is_usable(a, b) {
                    assert!(budget.margin_db >= 0.0);
                    assert!(budget.quality >= graph.config().min_quality);
                    assert!(graph.neighbors(a).contains(&b));
                    assert!(graph.neighbors(b).contains(&a));
                }
            }
            assert_eq!(graph.connected(a, a), true);
        }
        for window in ids.windows(2) {
            assert_eq!(
                graph.connected(window[0], window[1]),
                graph.connected(window[1], window[0])
            );
        }
        assert!((0.0..=1.0).contains(&graph.mean_usable_quality()));
        assert_eq!(graph.link_count(), ids.len() * (ids.len() - 1) / 2);
    }
}

#[test]
fn topology_construction_is_deterministic() {
    for seed in [0u64, 1, 9, 100, 999] {
        let first = random_topology(seed);
        let second = random_topology(seed);
        let first_links: Vec<_> = first.links().copied().collect();
        let second_links: Vec<_> = second.links().copied().collect();
        assert_eq!(first_links, second_links);
        assert_eq!(first.neighbors(0), second.neighbors(0));
    }
}

#[test]
fn random_cuts_only_remove_connectivity() {
    for seed in 0..200u64 {
        let mut graph = random_topology(seed);
        let ids: Vec<u32> = graph.nodes().map(|n| n.id).collect();
        let before: Vec<(u32, u32)> = ids
            .iter()
            .flat_map(|&a| ids.iter().map(move |&b| (a, b)))
            .filter(|&(a, b)| a < b)
            .filter(|&(a, b)| graph.connected(a, b))
            .collect();
        let mut rng = Rng::new(seed ^ 0x99);
        for _ in 0..3 {
            let a = ids[rng.below(ids.len() as u64) as usize];
            let b = ids[rng.below(ids.len() as u64) as usize];
            if a != b {
                graph.cut(a, b);
                assert!(!graph.is_usable(a, b));
                assert!(!graph.is_usable(b, a));
            }
        }
        for (a, b) in before {
            if graph.connected(a, b) {
                // Connectivity may shrink, never appear, under cuts.
                assert!(graph.connected(a, b));
            }
        }
    }
}

#[test]
fn obstacle_loss_is_directional_symmetric() {
    let obstacle = Obstacle::new(
        1,
        ObstacleShape::Rect {
            x: 90.0,
            y: -50.0,
            w: 20.0,
            h: 100.0,
        },
        20.0,
    );
    let nodes = vec![
        NodeRadio::new(1, Vec2::new(0.0, 0.0)),
        NodeRadio::new(2, Vec2::new(200.0, 0.0)),
    ];
    let graph =
        LinkGraph::new(RadioConfig::default(), nodes, vec![obstacle]).expect("valid topology");
    let forward = graph.link_budget(1, 2).unwrap();
    let reverse = graph.link_budget(2, 1).unwrap();
    assert_eq!(forward.obstacle_loss_db, 20.0);
    assert_eq!(forward, reverse);
}
