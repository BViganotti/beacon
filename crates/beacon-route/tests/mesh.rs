//! A routing-only mesh harness with instantaneous links, used to exercise
//! discovery, forwarding, repair, loop freedom and convergence without radio
//! or MAC effects.

use beacon_core::rng::Rng;
use beacon_route::{
    Delivery, DropReason, RouteAction, RouteConfig, RouteDrop, RouteNode, RoutePacket,
};
use std::collections::{BTreeMap, BTreeSet};

struct Mesh {
    nodes: BTreeMap<u32, RouteNode>,
    edges: BTreeSet<(u32, u32)>,
    queued: BTreeMap<u64, Vec<(u32, u32, RoutePacket)>>,
    delivered: Vec<Delivery>,
    drops: Vec<RouteDrop>,
    now: u64,
    cost: u32,
}

impl Mesh {
    fn new(node_count: u32, config: RouteConfig, edges: &[(u32, u32)]) -> Self {
        let mut nodes = BTreeMap::new();
        for id in 0..node_count {
            nodes.insert(id, RouteNode::new(id, config).unwrap());
        }
        let mut mesh = Self {
            nodes,
            edges: BTreeSet::new(),
            queued: BTreeMap::new(),
            delivered: Vec::new(),
            drops: Vec::new(),
            now: 0,
            cost: 100,
        };
        for &(a, b) in edges {
            mesh.add_edge(a, b);
        }
        mesh
    }

    fn add_edge(&mut self, a: u32, b: u32) {
        if a == b {
            return;
        }
        let key = if a < b { (a, b) } else { (b, a) };
        self.edges.insert(key);
    }

    fn remove_edge(&mut self, a: u32, b: u32) {
        let key = if a < b { (a, b) } else { (b, a) };
        self.edges.remove(&key);
    }

    fn neighbors(&self, id: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for &(a, b) in &self.edges {
            if a == id {
                out.push(b);
            } else if b == id {
                out.push(a);
            }
        }
        out.sort_unstable();
        out
    }

    fn submit(&mut self, src: u32, dst: u32, flow: u32, seq: u32, tick: u64) {
        let actions = self
            .nodes
            .get_mut(&src)
            .expect("source exists")
            .submit_data(dst, flow, seq, vec![seq as u8; 8], tick);
        self.dispatch(src, actions, tick + 1);
    }

    fn step(&mut self) {
        self.now += 1;
        let now = self.now;
        let inbound = self.queued.remove(&now).unwrap_or_default();
        for (from, to, packet) in inbound {
            let Some(node) = self.nodes.get_mut(&to) else {
                continue;
            };
            let actions = node.on_packet(from, packet, now, self.cost);
            self.dispatch(to, actions, now + 1);
        }
        let ids: Vec<u32> = self.nodes.keys().copied().collect();
        for id in ids {
            let actions = self.nodes.get_mut(&id).unwrap().tick(now);
            self.dispatch(id, actions, now + 1);
        }
    }

    fn dispatch(&mut self, from: u32, actions: Vec<RouteAction>, at: u64) {
        for action in actions {
            match action {
                RouteAction::Send(send) => {
                    let targets = match send.dst {
                        Some(dst) => {
                            if self.edges.contains(&key(from, dst)) {
                                vec![dst]
                            } else {
                                Vec::new()
                            }
                        }
                        None => self.neighbors(from),
                    };
                    for to in targets {
                        self.queued
                            .entry(at)
                            .or_default()
                            .push((from, to, send.packet.clone()));
                    }
                }
                RouteAction::Deliver(delivery) => self.delivered.push(delivery),
                RouteAction::Drop(drop) => self.drops.push(drop),
                RouteAction::Event(_) => {}
            }
        }
    }

    fn cut(&mut self, a: u32, b: u32) {
        self.remove_edge(a, b);
        let actions = self
            .nodes
            .get_mut(&a)
            .unwrap()
            .on_neighbor_down(b, self.now);
        self.dispatch(a, actions, self.now + 1);
        let actions = self
            .nodes
            .get_mut(&b)
            .unwrap()
            .on_neighbor_down(a, self.now);
        self.dispatch(b, actions, self.now + 1);
    }

    fn aggregate_stats(&self) -> beacon_route::RouteStats {
        let mut total = beacon_route::RouteStats::default();
        for node in self.nodes.values() {
            let stats = node.stats();
            total.rreq_sent += stats.rreq_sent;
            total.rreq_forwarded += stats.rreq_forwarded;
            total.rrep_sent += stats.rrep_sent;
            total.rrep_forwarded += stats.rrep_forwarded;
            total.rerr_sent += stats.rerr_sent;
            total.rerr_forwarded += stats.rerr_forwarded;
            total.data_sent += stats.data_sent;
            total.data_forwarded += stats.data_forwarded;
            total.data_delivered += stats.data_delivered;
            total.data_dropped += stats.data_dropped;
            total.duplicates += stats.duplicates;
            total.route_discoveries += stats.route_discoveries;
            total.route_repairs += stats.route_repairs;
            total.route_expirations += stats.route_expirations;
            total.neighbor_timeouts += stats.neighbor_timeouts;
            total.pending_queued += stats.pending_queued;
            total.pending_flushed += stats.pending_flushed;
            total.discovery_failures += stats.discovery_failures;
        }
        total
    }

    fn assert_loop_free(&self, target: u32) {
        for (&id, node) in &self.nodes {
            if node.next_hop(target, self.now).is_none() {
                continue;
            }
            let mut current = id;
            let mut seen = BTreeSet::new();
            for _ in 0..32 {
                if current == target {
                    break;
                }
                let Some(next) = self.nodes[&current].next_hop(target, self.now) else {
                    break;
                };
                assert!(
                    seen.insert(current),
                    "loop through node {current} toward {target}"
                );
                assert_ne!(next, current, "self next hop at {current}");
                current = next;
            }
            assert_eq!(current, target, "route from {id} did not end at {target}");
        }
    }
}

fn key(a: u32, b: u32) -> (u32, u32) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

fn line(count: u32) -> Vec<(u32, u32)> {
    (0..count.saturating_sub(1))
        .map(|id| (id, id + 1))
        .collect()
}

#[test]
fn chain_discovery_delivers_one_packet_without_duplicates() {
    let mut mesh = Mesh::new(4, RouteConfig::default(), &line(4));
    mesh.submit(3, 0, 1, 1, 0);
    for _ in 0..100 {
        mesh.step();
        if !mesh.delivered.is_empty() {
            break;
        }
    }
    assert_eq!(mesh.delivered.len(), 1);
    let delivery = &mesh.delivered[0];
    assert_eq!(delivery.origin, 3);
    assert_eq!(delivery.target, 0);
    assert_eq!(delivery.hops, 3);
    assert!(!delivery.payload.is_empty());
    assert_eq!(mesh.aggregate_stats().duplicates, 0);
    mesh.assert_loop_free(0);
}

#[test]
fn pending_packets_flush_after_discovery() {
    let mut mesh = Mesh::new(5, RouteConfig::default(), &line(5));
    for seq in 0..5 {
        mesh.submit(4, 0, 7, seq, 0);
    }
    for _ in 0..120 {
        mesh.step();
        if mesh.delivered.len() == 5 {
            break;
        }
    }
    assert_eq!(mesh.delivered.len(), 5);
    let mut seqs: Vec<u32> = mesh.delivered.iter().map(|d| d.seq).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, vec![0, 1, 2, 3, 4]);
    assert_eq!(mesh.aggregate_stats().duplicates, 0);
    assert!(mesh.drops.is_empty());
}

#[test]
fn link_cut_triggers_repair_over_an_alternate_path() {
    // Two disjoint paths from 4 to 0: 4-3-2-0 and 4-5-0.
    let edges = [(0, 1), (1, 2), (2, 3), (3, 4), (0, 5), (5, 4)];
    let mut mesh = Mesh::new(6, RouteConfig::default(), &edges);
    for _ in 0..100 {
        mesh.step();
    }
    mesh.submit(4, 0, 1, 1, mesh.now);
    for _ in 0..100 {
        mesh.step();
        if !mesh.delivered.is_empty() {
            break;
        }
    }
    assert_eq!(mesh.delivered.len(), 1);
    let first_hop = mesh.nodes[&4].next_hop(0, mesh.now).unwrap();
    assert!(first_hop == 3 || first_hop == 5);
    // Cut the link the first route used, whichever path discovery selected.
    let victim = first_hop;
    mesh.cut(4, victim);
    let before_repairs = mesh.aggregate_stats().route_repairs;
    mesh.submit(4, 0, 1, 2, mesh.now);
    for _ in 0..200 {
        mesh.step();
        if mesh.delivered.len() >= 2 {
            break;
        }
    }
    assert_eq!(mesh.delivered.len(), 2, "alternate path must repair");
    assert!(
        mesh.delivered[1].hops == 2 || mesh.delivered[1].hops == 4,
        "unexpected repaired hop count {}",
        mesh.delivered[1].hops
    );
    assert!(mesh.aggregate_stats().route_repairs > before_repairs);
    let new_hop = mesh.nodes[&4].next_hop(0, mesh.now).unwrap();
    assert_ne!(new_hop, victim);
}

#[test]
fn disconnected_target_fails_cleanly() {
    let mut mesh = Mesh::new(3, RouteConfig::default(), &[(0, 1)]);
    mesh.submit(0, 2, 1, 1, 0);
    for _ in 0..200 {
        mesh.step();
    }
    assert!(mesh.delivered.is_empty());
    assert!(!mesh.drops.is_empty());
    assert!(mesh
        .drops
        .iter()
        .all(|drop| drop.reason == DropReason::DiscoveryFailed));
    let stats = mesh.aggregate_stats();
    assert!(stats.discovery_failures >= 1);
    assert!(stats.rreq_sent <= 4);
}

fn random_connected_graph(rng: &mut Rng, count: u32) -> Vec<(u32, u32)> {
    let mut edges = Vec::new();
    // A heap-shaped spanning tree guarantees connectivity.
    for id in 1..count {
        edges.push((id, (id - 1) / 2));
    }
    let extra = rng.below(count as u64 * 2) as usize;
    for _ in 0..extra {
        let a = rng.below(count as u64) as u32;
        let b = rng.below(count as u64) as u32;
        if a != b {
            edges.push((a, b));
        }
    }
    edges
}

#[test]
fn one_thousand_random_topologies_converge_to_loop_free_routes() {
    for seed in 0..1000u64 {
        let mut rng = Rng::new(seed ^ 0xC0DE);
        let count = 4 + rng.below(7) as u32;
        let edges = random_connected_graph(&mut rng, count);
        let mut mesh = Mesh::new(count, RouteConfig::default(), &edges);
        let source = count - 1;
        let target = 0;
        mesh.submit(source, target, seed as u32, 1, 0);
        let mut delivered = false;
        for _ in 0..240 {
            mesh.step();
            if !mesh.delivered.is_empty() {
                delivered = true;
                break;
            }
        }
        assert!(delivered, "seed {seed}: no delivery in connected topology");
        assert_eq!(mesh.delivered.len(), 1, "seed {seed}: duplicate delivery");
        assert!(
            mesh.delivered[0].hops <= 12,
            "seed {seed}: hop limit exceeded"
        );
        assert_eq!(mesh.aggregate_stats().duplicates, 0, "seed {seed}");
        mesh.assert_loop_free(target);
    }
}
