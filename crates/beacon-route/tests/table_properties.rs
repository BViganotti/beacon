//! Property and edge tests for route tables and error handling.

use beacon_core::rng::Rng;
use beacon_route::{
    Rerr, RouteConfig, RouteEntry, RouteNode, RoutePacket, RouteState, RouteTable, RouteUpdate,
};

fn entry(dst: u32, next: u32, hops: u16, cost: u32, seq: u32, expires: u64) -> RouteEntry {
    RouteEntry {
        dst,
        next_hop: next,
        hops,
        cost,
        seq,
        expires_at: expires,
        last_used: 0,
        state: RouteState::Active,
    }
}

#[test]
fn random_table_operations_keep_invariants() {
    let mut rng = Rng::new(0x7AB1_E);
    let mut table = RouteTable::new(32);
    for tick in 0..5_000u64 {
        let dst = rng.below(40) as u32;
        match rng.below(6) {
            0 | 1 => {
                let next = rng.below(40) as u32;
                let hops = rng.below(16) as u16 + 1;
                let cost = (rng.below(20_000) as u32).max(1);
                let seq = rng.next_u64() as u32;
                let expires = tick + 1 + rng.below(500);
                table.insert(entry(dst, next, hops, cost, seq, expires), tick);
            }
            2 => {
                table.lookup(dst, tick);
            }
            3 => {
                table.invalidate_via(dst);
            }
            4 => {
                table.expire(tick);
            }
            _ => {
                table.invalidate_list(&[(dst, rng.next_u64() as u32)], dst);
            }
        }
        assert!(table.len() <= 32);
        for route in table.entries() {
            assert!(route.cost <= beacon_route::MAX_COST);
            assert!(route.hops <= beacon_route::MAX_WIRE_HOPS);
            assert!(route.expires_at > 0);
        }
        if let Some(route) = table.lookup(dst, tick) {
            assert_eq!(route.dst, dst);
            assert!(route.is_active_at(tick));
        }
    }
}

#[test]
fn invalid_and_expired_candidates_are_ignored() {
    let mut table = RouteTable::new(4);
    assert_eq!(
        table.insert(entry(1, 2, 1, beacon_route::MAX_COST + 1, 1, 100), 0),
        RouteUpdate::Ignored
    );
    assert_eq!(
        table.insert(
            entry(1, 2, beacon_route::MAX_WIRE_HOPS + 1, 100, 1, 100),
            0
        ),
        RouteUpdate::Ignored
    );
    assert_eq!(
        table.insert(entry(1, 2, 1, 100, 1, 0), 0),
        RouteUpdate::Ignored
    );
    let mut broken = entry(1, 2, 1, 100, 1, 100);
    broken.state = RouteState::Broken;
    assert_eq!(table.insert(broken, 0), RouteUpdate::Ignored);
    assert!(table.is_empty());
}

#[test]
fn wildcard_rerr_from_next_hop_clears_a_fresh_route() {
    let mut node = RouteNode::new(0, RouteConfig::default()).unwrap();
    node.on_packet(
        1,
        RoutePacket::Rrep(beacon_route::Rrep {
            origin: 0,
            target: 3,
            target_seq: 7,
            id: 1,
            hops: 0,
            cost: 0,
        }),
        10,
        100,
    );
    assert!(node.has_route(3, 10));
    let actions = node.on_packet(
        1,
        RoutePacket::Rerr(Rerr {
            origin: 2,
            id: 99,
            hop_limit: 3,
            unreachable: vec![(3, 0)],
        }),
        20,
        100,
    );
    assert!(!node.has_route(3, 20), "wildcard RERR must invalidate");
    assert!(actions.iter().any(|action| matches!(
        action,
        beacon_route::RouteAction::Event(beacon_route::RouteEvent::RouteBroken { target: 3, .. })
    )));
}

#[test]
fn newer_rerr_does_not_clear_a_newer_route() {
    let mut node = RouteNode::new(0, RouteConfig::default()).unwrap();
    node.on_packet(
        1,
        RoutePacket::Rrep(beacon_route::Rrep {
            origin: 0,
            target: 3,
            target_seq: 9,
            id: 1,
            hops: 0,
            cost: 0,
        }),
        10,
        100,
    );
    node.on_packet(
        1,
        RoutePacket::Rerr(Rerr {
            origin: 2,
            id: 1,
            hop_limit: 3,
            unreachable: vec![(3, 8)],
        }),
        20,
        100,
    );
    assert!(node.has_route(3, 20), "older error must not clear newer route");
    node.on_packet(
        1,
        RoutePacket::Rerr(Rerr {
            origin: 2,
            id: 2,
            hop_limit: 3,
            unreachable: vec![(3, 9)],
        }),
        30,
        100,
    );
    assert!(!node.has_route(3, 30), "matching sequence clears route");
}

#[test]
fn duplicate_rerr_is_suppressed() {
    let mut node = RouteNode::new(0, RouteConfig::default()).unwrap();
    node.on_packet(
        1,
        RoutePacket::Rrep(beacon_route::Rrep {
            origin: 0,
            target: 3,
            target_seq: 5,
            id: 1,
            hops: 0,
            cost: 0,
        }),
        10,
        100,
    );
    let rerr = Rerr {
        origin: 2,
        id: 7,
        hop_limit: 4,
        unreachable: vec![(3, 5)],
    };
    let first = node.on_packet(1, RoutePacket::Rerr(rerr.clone()), 20, 100);
    assert!(!first.is_empty());
    let second = node.on_packet(1, RoutePacket::Rerr(rerr), 21, 100);
    assert!(second.is_empty(), "duplicate RERR produced actions");
}
