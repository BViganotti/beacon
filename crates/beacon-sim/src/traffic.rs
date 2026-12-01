//! Deterministic constant-bit-rate traffic generation.

use crate::scenario::FlowSpec;
use beacon_core::rng::{mix64, Rng};
use beacon_core::{NodeId, Tick};

/// One generated application packet ready for the routing layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrafficPacket {
    /// Index of the flow in the scenario.
    pub flow: usize,
    /// Source node.
    pub src: NodeId,
    /// Destination node.
    pub dst: NodeId,
    /// Per-flow sequence.
    pub seq: u32,
    /// Scheduled creation tick.
    pub created_tick: Tick,
    /// Payload bytes.
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug)]
struct TrafficState {
    spec: FlowSpec,
    next_tick: u64,
    seq: u32,
}

/// Traffic generator for all flows in a scenario.
#[derive(Clone, Debug)]
pub struct TrafficGenerator {
    seed: u64,
    states: Vec<TrafficState>,
    generated: u64,
    generated_bytes: u64,
}

impl TrafficGenerator {
    /// Build generators with deterministic start jitter inside the first
    /// interval, capped at ten ticks.
    pub fn new(seed: u64, flows: &[FlowSpec]) -> Self {
        let mut states = Vec::with_capacity(flows.len());
        for (index, flow) in flows.iter().enumerate() {
            let mut rng = Rng::new(seed ^ mix64(index as u64 + 1));
            let jitter = rng.below(flow.interval_ticks.min(10).max(1));
            let next_tick = flow.start_tick.saturating_add(jitter).min(flow.end_tick);
            states.push(TrafficState {
                spec: flow.clone(),
                next_tick,
                seq: 0,
            });
        }
        Self {
            seed,
            states,
            generated: 0,
            generated_bytes: 0,
        }
    }

    /// Generate every packet due at or before `now`. Packets are appended in
    /// flow order, then sequence order.
    pub fn advance(&mut self, now: Tick, out: &mut Vec<TrafficPacket>) {
        for (index, state) in self.states.iter_mut().enumerate() {
            while state.next_tick <= now && state.next_tick < state.spec.end_tick {
                let created = state.next_tick;
                let payload =
                    payload_for(self.seed, index as u64, state.seq, state.spec.payload_bytes);
                out.push(TrafficPacket {
                    flow: index,
                    src: state.spec.src,
                    dst: state.spec.dst,
                    seq: state.seq,
                    created_tick: created,
                    payload,
                });
                state.seq = state.seq.wrapping_add(1);
                state.next_tick = match state.next_tick.checked_add(state.spec.interval_ticks) {
                    Some(next) => next,
                    None => state.spec.end_tick,
                };
                self.generated = self.generated.saturating_add(1);
                self.generated_bytes = self
                    .generated_bytes
                    .saturating_add(state.spec.payload_bytes as u64);
            }
        }
    }

    /// Number of flows.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Whether there are no flows.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Total packets generated so far.
    pub fn generated(&self) -> u64 {
        self.generated
    }

    /// Total payload bytes generated so far.
    pub fn generated_bytes(&self) -> u64 {
        self.generated_bytes
    }

    /// Flow specifications.
    pub fn flows(&self) -> impl Iterator<Item = &FlowSpec> {
        self.states.iter().map(|state| &state.spec)
    }

    /// Next scheduled tick for a flow, or `None` when exhausted.
    pub fn next_tick(&self, flow: usize) -> Option<u64> {
        let state = self.states.get(flow)?;
        if state.next_tick >= state.spec.end_tick {
            None
        } else {
            Some(state.next_tick)
        }
    }

    /// Number of flows active at a tick.
    pub fn active_flows(&self, now: Tick) -> usize {
        self.states
            .iter()
            .filter(|state| state.spec.start_tick <= now && now < state.spec.end_tick)
            .count()
    }

    /// Whether every flow has passed its end tick.
    pub fn finished(&self, now: Tick) -> bool {
        self.states.iter().all(|state| now >= state.spec.end_tick)
    }

    /// Whether every flow has emitted every scheduled packet.
    pub fn exhausted(&self) -> bool {
        self.states
            .iter()
            .all(|state| state.next_tick >= state.spec.end_tick)
    }
}

/// Deterministic payload pattern for a flow and sequence. The first four bytes
/// encode the sequence; the rest is a stable hash stream.
pub fn payload_for(seed: u64, flow: u64, seq: u32, length: usize) -> Vec<u8> {
    let length = length.min(beacon_core::limits::MAX_PAYLOAD_BYTES);
    let mut payload = Vec::with_capacity(length);
    if length >= 4 {
        payload.extend_from_slice(&seq.to_le_bytes());
    }
    let mut block = mix64(seed ^ flow.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(seq));
    while payload.len() < length {
        for byte in block.to_le_bytes() {
            if payload.len() >= length {
                break;
            }
            payload.push(byte);
        }
        block = mix64(block);
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(src: u32, dst: u32, start: u64, end: u64, interval: u64, payload: usize) -> FlowSpec {
        FlowSpec {
            name: None,
            src,
            dst,
            start_tick: start,
            end_tick: end,
            interval_ticks: interval,
            payload_bytes: payload,
        }
    }

    #[test]
    fn schedules_packets_at_intervals_within_window() {
        let flow = flow(0, 1, 10, 100, 10, 32);
        let mut traffic = TrafficGenerator::new(5, &[flow]);
        let mut packets = Vec::new();
        for now in 0..=110 {
            traffic.advance(now, &mut packets);
        }
        // Jitter is below 10, so nine or ten packets fit before tick 100.
        assert!(
            packets.len() == 9 || packets.len() == 10,
            "{} packets",
            packets.len()
        );
        assert!(packets
            .iter()
            .all(|p| p.created_tick >= 10 && p.created_tick < 100));
        assert!(packets.iter().all(|p| p.payload.len() == 32));
        let seqs: Vec<u32> = packets.iter().map(|p| p.seq).collect();
        assert_eq!(seqs, (0..seqs.len() as u32).collect::<Vec<_>>());
        assert_eq!(traffic.generated(), packets.len() as u64);
        assert!(traffic.finished(100));
    }

    #[test]
    fn windows_are_respected() {
        let mut traffic = TrafficGenerator::new(1, &[flow(0, 1, 20, 25, 1, 8)]);
        let mut packets = Vec::new();
        for now in 0..50 {
            traffic.advance(now, &mut packets);
        }
        assert_eq!(packets.len(), 5);
        assert!(packets.iter().all(|p| (20..25).contains(&p.created_tick)));
        assert_eq!(traffic.active_flows(20), 1);
        assert_eq!(traffic.active_flows(25), 0);
        assert!(traffic.exhausted());
    }

    #[test]
    fn jitter_is_deterministic_and_bounded() {
        fn run(seed: u64) -> Vec<u64> {
            let flows = vec![flow(0, 1, 100, 200, 20, 4), flow(1, 2, 100, 200, 20, 4)];
            let mut traffic = TrafficGenerator::new(seed, &flows);
            let mut packets = Vec::new();
            for now in 0..=200 {
                traffic.advance(now, &mut packets);
            }
            packets.iter().map(|p| p.created_tick).collect()
        }
        assert_eq!(run(99), run(99));
        assert_ne!(run(99), run(100));
        let ticks = run(7);
        assert!(ticks.iter().all(|&t| (100..200).contains(&t)));
    }

    #[test]
    fn payloads_are_stable_and_bounded() {
        let a = payload_for(1, 2, 3, 64);
        let b = payload_for(1, 2, 3, 64);
        let c = payload_for(1, 2, 4, 64);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(&a[..4], &3u32.to_le_bytes());
        assert_eq!(payload_for(1, 2, 3, 0).len(), 0);
        assert_eq!(payload_for(1, 2, 3, 2).len(), 2);
        assert_eq!(
            payload_for(1, 2, 3, beacon_core::limits::MAX_PAYLOAD_BYTES + 100).len(),
            beacon_core::limits::MAX_PAYLOAD_BYTES
        );
    }

    #[test]
    fn empty_traffic_is_supported() {
        let mut traffic = TrafficGenerator::new(0, &[]);
        let mut packets = Vec::new();
        traffic.advance(100, &mut packets);
        assert!(packets.is_empty());
        assert!(traffic.is_empty());
        assert!(traffic.finished(0));
        assert!(traffic.exhausted());
        assert_eq!(traffic.next_tick(0), None);
    }

    #[test]
    fn multiple_flows_advance_independently() {
        let flows = vec![flow(0, 1, 0, 50, 5, 8), flow(2, 3, 10, 30, 7, 16)];
        let mut traffic = TrafficGenerator::new(4, &flows);
        let mut packets = Vec::new();
        for now in 0..=60 {
            traffic.advance(now, &mut packets);
        }
        assert_eq!(packets.iter().filter(|p| p.flow == 0).count(), 10);
        assert!((2..=3).contains(&packets.iter().filter(|p| p.flow == 1).count()));
        assert!(packets
            .iter()
            .filter(|p| p.flow == 1)
            .all(|p| p.payload.len() == 16));
        assert_eq!(traffic.len(), 2);
        assert_eq!(traffic.flows().count(), 2);
    }

    #[test]
    fn next_tick_exposes_schedule() {
        let traffic = TrafficGenerator::new(2, &[flow(0, 1, 100, 200, 10, 4)]);
        let next = traffic.next_tick(0).unwrap();
        assert!((100..110).contains(&next));
        assert_eq!(traffic.next_tick(99), None);
    }
}
