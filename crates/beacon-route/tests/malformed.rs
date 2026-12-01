//! Malformed route-codec hardening.

use beacon_core::rng::Rng;
use beacon_route::{DataPacket, Hello, Rerr, RoutePacket, Rrep, Rreq};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn corpus() -> Vec<Vec<u8>> {
    [
        RoutePacket::Rreq(Rreq {
            origin: 1,
            target: 2,
            origin_seq: 3,
            id: 4,
            hop_limit: 5,
            cost: 600,
            hops: 1,
        }),
        RoutePacket::Rrep(Rrep {
            origin: 1,
            target: 2,
            target_seq: 3,
            id: 4,
            hops: 1,
            cost: 600,
        }),
        RoutePacket::Rerr(Rerr {
            origin: 1,
            id: 2,
            hop_limit: 3,
            unreachable: vec![(2, 4), (3, 9)],
        }),
        RoutePacket::Hello(Hello { origin: 1, seq: 2 }),
        RoutePacket::Data(DataPacket {
            origin: 1,
            target: 2,
            flow: 3,
            seq: 4,
            ttl: 5,
            hops: 0,
            created_tick: 6,
            payload: vec![7, 8, 9],
        }),
    ]
    .iter()
    .map(|packet| packet.to_bytes().unwrap())
    .collect()
}

#[test]
fn one_thousand_mutated_route_packets_never_panic() {
    let base = corpus();
    let mut rng = Rng::new(0xBAD5_EED);
    let mut accepted = 0u32;
    for _ in 0..1000 {
        let mut bytes = base[rng.below(base.len() as u64) as usize].clone();
        for _ in 0..(1 + rng.below(6)) {
            if bytes.is_empty() {
                break;
            }
            let index = rng.below(bytes.len() as u64) as usize;
            match rng.below(4) {
                0 => {
                    bytes[index] = rng.below(256) as u8;
                }
                1 => {
                    bytes.remove(index);
                }
                2 => {
                    bytes.insert(index, rng.below(256) as u8);
                }
                _ => {
                    bytes.truncate(index.max(1));
                }
            }
        }
        match catch_unwind(AssertUnwindSafe(|| RoutePacket::decode(&bytes))) {
            Ok(Ok(packet)) => {
                accepted += 1;
                packet.validate().expect("decoded packet is valid");
                let encoded = packet.to_bytes().expect("decoded packet re-encodes");
                assert_eq!(RoutePacket::decode(&encoded).unwrap(), packet);
            }
            Ok(Err(error)) => assert!(!error.message().is_empty()),
            Err(_) => panic!("route codec panicked"),
        }
    }
    assert!(accepted < 1000);
}

#[test]
fn one_thousand_random_route_packets_never_panic() {
    let mut rng = Rng::new(0xC0DE_DEAD);
    for _ in 0..1000 {
        let length = rng.below(512) as usize;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            bytes.push(rng.below(256) as u8);
        }
        match catch_unwind(AssertUnwindSafe(|| RoutePacket::decode(&bytes))) {
            Ok(Ok(packet)) => {
                let encoded = packet.to_bytes().unwrap();
                assert_eq!(RoutePacket::decode(&encoded).unwrap(), packet);
            }
            Ok(Err(_)) => {}
            Err(_) => panic!("route codec panicked on random bytes"),
        }
    }
}

#[test]
fn every_truncation_of_every_kind_is_rejected() {
    for bytes in corpus() {
        for length in 0..bytes.len() {
            assert!(RoutePacket::decode(&bytes[..length]).is_err());
        }
        assert!(RoutePacket::decode(&bytes).is_ok());
    }
}

#[test]
fn oversized_and_trailing_bytes_are_rejected() {
    let mut packet = corpus()[0].clone();
    packet.push(0);
    assert!(RoutePacket::decode(&packet).is_err());
    assert!(RoutePacket::decode(&vec![0u8; beacon_route::MAX_PACKET_BYTES + 1]).is_err());
}
