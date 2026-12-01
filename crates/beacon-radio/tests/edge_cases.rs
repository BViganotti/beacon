//! Boundary tests for propagation, obstacles, jammers and topology state.

use beacon_core::rng::Rng;
use beacon_radio::{
    compute_link, obstacle_loss_db, sinr_db, LinkGraph, NodeRadio, Obstacle, ObstacleShape,
    RadioConfig, Vec2,
};

#[test]
fn zero_distance_and_non_finite_inputs_do_not_panic() {
    let config = RadioConfig::default();
    let a = NodeRadio::new(1, Vec2::new(10.0, 10.0));
    let b = NodeRadio::new(2, Vec2::new(10.0, 10.0));
    let link = compute_link(&config, &a, &b, &[]);
    assert_eq!(link.distance_m, 0.0);
    assert!(link.usable);
    assert!(config.path_loss_db(f64::NAN).is_finite());
    assert!(config.path_loss_db(f64::INFINITY).is_finite());
    assert!(config.path_loss_db(-100.0).is_finite());
    assert!(sinr_db(f64::NAN, -96.0, &[]).is_finite());
    assert!(sinr_db(20.0, f64::NAN, &[]).is_finite());
    assert!(sinr_db(-80.0, -96.0, &[f64::NAN, f64::INFINITY]).is_finite());
}

#[test]
fn tangent_and_inside_obstacle_links_are_attenuated() {
    let wall = Obstacle::new(
        1,
        ObstacleShape::Rect {
            x: 50.0,
            y: 0.0,
            w: 10.0,
            h: 100.0,
        },
        20.0,
    );
    let tangent = wall.loss_db(Vec2::new(0.0, 100.0), Vec2::new(100.0, 100.0));
    assert_eq!(tangent, 20.0);
    let inside = wall.loss_db(Vec2::new(52.0, 50.0), Vec2::new(60.0, 50.0));
    assert_eq!(inside, 20.0);
    let almost = wall.loss_db(Vec2::new(0.0, 100.1), Vec2::new(100.0, 100.1));
    assert_eq!(almost, 0.0);
    let circle = Obstacle::new(
        2,
        ObstacleShape::Circle {
            x: 50.0,
            y: 50.0,
            r: 10.0,
        },
        7.5,
    );
    assert_eq!(
        circle.loss_db(Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0)),
        7.5
    );
    assert_eq!(
        obstacle_loss_db(
            &[wall, circle],
            Vec2::new(0.0, 50.0),
            Vec2::new(100.0, 50.0)
        ),
        27.5
    );
}

#[test]
fn jammer_window_boundaries_and_radius_are_exact() {
    use beacon_radio::Jammer;
    let jammer = Jammer::new(1, Vec2::new(100.0, 100.0), 50.0, -70.0).with_window(10, 20);
    assert!(!jammer.active_at(9));
    assert!(jammer.active_at(10));
    assert!(jammer.active_at(19));
    assert!(!jammer.active_at(20));
    assert_eq!(jammer.noise_dbm_at(Vec2::new(150.0, 100.0), 15), -70.0);
    assert_eq!(
        jammer.noise_dbm_at(Vec2::new(150.1, 100.0), 15),
        beacon_radio::MIN_DBM
    );
    let mut env = beacon_radio::InterferenceEnvironment::new();
    env.add(jammer, 4).unwrap();
    let noise = env.noise_dbm_at(Vec2::new(100.0, 100.0), 15);
    assert!((noise - -70.0).abs() < 1e-9);
    assert_eq!(
        env.noise_dbm_at(Vec2::new(100.0, 100.0), 20),
        beacon_radio::MIN_DBM
    );
}

#[test]
fn cuts_and_disables_are_idempotent_and_bounded() {
    let nodes = vec![
        NodeRadio::new(0, Vec2::new(0.0, 0.0)),
        NodeRadio::new(1, Vec2::new(150.0, 0.0)),
        NodeRadio::new(2, Vec2::new(300.0, 0.0)),
    ];
    let mut graph = LinkGraph::new(RadioConfig::default(), nodes, Vec::new()).unwrap();
    assert!(graph.connected(0, 2));
    assert!(graph.cut(0, 1));
    assert!(!graph.cut(1, 0));
    assert!(!graph.connected(0, 2));
    assert!(graph.restore(1, 0));
    assert!(graph.connected(0, 2));
    assert!(graph.set_enabled(1, false));
    assert!(!graph.connected(0, 2));
    assert!(graph.set_enabled(1, true));
    assert!(graph.connected(0, 2));
    assert!(!graph.set_enabled(99, true));
    assert!(!graph.cut(99, 1));
    assert!(!graph.restore(99, 1));
}

#[test]
fn random_jammer_sums_stay_finite() {
    let mut rng = Rng::new(0xB0B);
    let mut env = beacon_radio::InterferenceEnvironment::new();
    for id in 0..8 {
        let jammer = beacon_radio::Jammer::new(
            id,
            Vec2::new(rng.below(1000) as f64, rng.below(1000) as f64),
            1.0 + rng.below(500) as f64,
            -160.0 + rng.below(180) as f64,
        );
        env.add(jammer, 16).unwrap();
    }
    for _ in 0..1000 {
        let noise = env.noise_dbm_at(
            Vec2::new(rng.below(1200) as f64, rng.below(1200) as f64),
            rng.below(1000),
        );
        assert!(noise.is_finite());
        assert!((-200.0..=100.0).contains(&noise));
    }
}
