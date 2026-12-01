//! Scheduled scenario events and runtime topology operations.

use beacon_sim::{builtin_scenario, Sim};

fn link_cut(snapshot: &beacon_sim::Snapshot, a: u32, b: u32) -> Option<bool> {
    snapshot
        .links
        .iter()
        .find(|link| (link.a == a && link.b == b) || (link.a == b && link.b == a))
        .map(|link| link.cut)
}

#[test]
fn cut_and_restore_events_change_links() {
    let scenario = builtin_scenario("crossroads").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(1001);
    let snapshot = sim.snapshot();
    assert_eq!(link_cut(&snapshot, 0, 1), Some(true));
    sim.run_for(800);
    let snapshot = sim.snapshot();
    assert_eq!(link_cut(&snapshot, 0, 1), Some(false));
}

#[test]
fn fail_and_restore_events_clear_state() {
    let scenario = builtin_scenario("crossroads").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(1200);
    sim.run_for(1001);
    let snapshot = sim.snapshot();
    let node = snapshot.nodes.iter().find(|node| node.id == 6).unwrap();
    assert!(!node.alive);
    assert_eq!(node.queue_depth, 0);
    sim.run_for(401);
    let snapshot = sim.snapshot();
    assert!(
        snapshot
            .nodes
            .iter()
            .find(|node| node.id == 6)
            .unwrap()
            .alive
    );
}

#[test]
fn move_event_changes_position_and_returns() {
    let scenario = builtin_scenario("moving-relay").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(750);
    let moved = sim.snapshot();
    let node = moved.nodes.iter().find(|node| node.id == 2).unwrap();
    assert!((node.x - 500.0).abs() < 1e-9);
    assert!((node.y - 380.0).abs() < 1e-9);
    sim.run_for(800);
    let returned = sim.snapshot();
    let node = returned.nodes.iter().find(|node| node.id == 2).unwrap();
    assert!((node.x - 420.0).abs() < 1e-9);
    assert!((node.y - 300.0).abs() < 1e-9);
}

#[test]
fn jammer_window_is_visible_in_the_snapshot() {
    let scenario = builtin_scenario("jammer").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(710);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.jammers.len(), 1);
    let jammer = &snapshot.jammers[0];
    assert!(jammer.active_at(snapshot.tick));
    sim.run_for(800);
    let snapshot = sim.snapshot();
    assert!(!snapshot.jammers[0].active_at(snapshot.tick));
}

#[test]
fn runtime_operations_are_immediate_and_idempotent() {
    let scenario = builtin_scenario("line").unwrap();
    let mut sim = Sim::new(scenario).unwrap();
    sim.run_for(100);
    assert!(sim.cut_link(0, 1));
    let snapshot = sim.snapshot();
    assert_eq!(link_cut(&snapshot, 0, 1), Some(true));
    assert!(!sim.cut_link(0, 1));
    assert!(sim.restore_link(0, 1));
    assert!(!sim.restore_link(0, 1));
    assert!(sim.fail_node(1));
    assert!(!sim.fail_node(1));
    assert!(sim.restore_node(1));
    assert!(!sim.restore_node(1));
    assert!(sim.move_node(0, 50.0, 100.0));
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.nodes[0].x, 50.0);
    assert!(!sim.move_node(0, f64::NAN, 100.0));
}
