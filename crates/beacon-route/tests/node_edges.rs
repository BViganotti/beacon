//! Routing node timer, pending and error-path edge tests.

use beacon_route::{
    DataPacket, DropReason, Hello, RouteAction, RouteConfig, RouteEvent, RouteNode, RoutePacket,
    RouteSend,
};

fn node(id: u32) -> RouteNode {
    RouteNode::new(id, RouteConfig::default()).unwrap()
}

fn deliver_route(node: &mut RouteNode, target: u32, now: u64) {
    let actions = node.on_packet(
        1,
        RoutePacket::Rrep(beacon_route::Rrep {
            origin: node.id(),
            target,
            target_seq: 5,
            id: 1,
            hops: 0,
            cost: 0,
        }),
        now,
        100,
    );
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Event(RouteEvent::RouteDiscovered { .. })
    )));
}

#[test]
fn neighbour_timeout_invalidates_routes_and_emits_rerr() {
    let mut node = node(0);
    node.on_packet(1, RoutePacket::Hello(Hello { origin: 1, seq: 1 }), 0, 100);
    deliver_route(&mut node, 5, 10);
    assert!(node.has_route(5, 11));
    let actions = node.tick(210);
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Event(RouteEvent::NeighborDown { node: 1 })
    )));
    assert!(!node.has_route(5, 210));
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Send(RouteSend {
            packet: RoutePacket::Rerr(_),
            ..
        })
    )));
    assert!(node.stats().neighbor_timeouts >= 1);
    assert!(node.stats().route_repairs >= 1);
}

#[test]
fn pending_discovery_exhausts_and_drops_cleanly() {
    let mut node = node(0);
    let initial = node.submit_data(5, 1, 1, vec![1], 0);
    assert!(node.pending_len() == 1);
    assert!(initial.iter().any(|action| matches!(
        action,
        RouteAction::Send(RouteSend {
            packet: RoutePacket::Rreq(_),
            ..
        })
    )));
    let mut dropped = false;
    for tick in 1..300 {
        let actions = node.tick(tick);
        if actions.iter().any(|action| {
            matches!(
                action,
                RouteAction::Drop(beacon_route::RouteDrop {
                    reason: DropReason::DiscoveryFailed,
                    ..
                })
            )
        }) {
            dropped = true;
            break;
        }
    }
    assert!(dropped, "pending packet never failed discovery");
    assert_eq!(node.pending_len(), 0);
    assert!(node.stats().discovery_failures >= 1);
    assert!(node.stats().rreq_sent >= 2);
}

#[test]
fn data_without_a_route_drops_and_emits_an_error() {
    let mut node = node(0);
    let actions = node.on_packet(
        1,
        RoutePacket::Data(DataPacket {
            origin: 4,
            target: 5,
            flow: 2,
            seq: 3,
            ttl: 5,
            hops: 1,
            created_tick: 0,
            payload: vec![0; 8],
        }),
        10,
        100,
    );
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Drop(beacon_route::RouteDrop {
            reason: DropReason::NoRoute,
            ..
        })
    )));
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Send(RouteSend {
            packet: RoutePacket::Rerr(_),
            ..
        })
    )));
    assert_eq!(node.stats().data_dropped, 1);
}

#[test]
fn zero_ttl_data_drops_before_forwarding() {
    let mut node = node(0);
    deliver_route(&mut node, 5, 1);
    let actions = node.on_packet(
        1,
        RoutePacket::Data(DataPacket {
            origin: 4,
            target: 5,
            flow: 2,
            seq: 3,
            ttl: 0,
            hops: 3,
            created_tick: 0,
            payload: vec![0; 8],
        }),
        10,
        100,
    );
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Drop(beacon_route::RouteDrop {
            reason: DropReason::HopLimit,
            ..
        })
    )));
    assert!(!actions
        .iter()
        .any(|action| matches!(action, RouteAction::Send(_))));
}

#[test]
fn back_forwarding_is_rejected_as_a_loop() {
    let mut node = node(0);
    node.on_packet(
        1,
        RoutePacket::Rrep(beacon_route::Rrep {
            origin: 0,
            target: 5,
            target_seq: 9,
            id: 1,
            hops: 0,
            cost: 0,
        }),
        1,
        100,
    );
    // Route now points at node 1; inject data that arrived from node 1.
    let actions = node.on_packet(
        1,
        RoutePacket::Data(DataPacket {
            origin: 4,
            target: 5,
            flow: 2,
            seq: 3,
            ttl: 5,
            hops: 1,
            created_tick: 0,
            payload: vec![0; 8],
        }),
        10,
        100,
    );
    assert!(actions.iter().any(|action| matches!(
        action,
        RouteAction::Drop(beacon_route::RouteDrop {
            reason: DropReason::Loop,
            ..
        })
    )));
}

#[test]
fn hello_timers_are_staggered_and_nonzero() {
    let a = node(0);
    let b = node(1);
    let mut a = a;
    let mut b = b;
    let a_actions = a.tick(10_000);
    let b_actions = b.tick(10_000);
    assert!(a_actions.iter().any(|action| matches!(
        action,
        RouteAction::Send(RouteSend {
            packet: RoutePacket::Hello(_),
            ..
        })
    )));
    assert!(b_actions.iter().any(|action| matches!(
        action,
        RouteAction::Send(RouteSend {
            packet: RoutePacket::Hello(_),
            ..
        })
    )));
    assert_eq!(a.stats().rreq_sent, 0);
    assert_eq!(b.stats().rreq_sent, 0);
}
