//! Beacon fuzz harness.
//!
//! A dependency-free, deterministic mutation fuzzer for every parser and
//! decoder in the project. Each case runs under `catch_unwind`, so a panic is
//! reported as a failure with its seed instead of terminating the run.
//!
//! Usage:
//!   cargo run --release -p beacon-fuzz -- --iterations 20000

use beacon_core::rng::Rng;
use beacon_json::{parse, to_string};
use beacon_mac::{MacConfig, MacScheduler};
use beacon_route::RoutePacket;
use beacon_sim::scenario::BUILTIN_DOCS;
use beacon_sim::Scenario;
use beacon_studio::http::read_request;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Json,
    Scenario,
    Route,
    Http,
    Mac,
    All,
}

struct Options {
    iterations: usize,
    seed: u64,
    target: Target,
}

fn main() {
    let options = match parse_args() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("beacon-fuzz: {message}");
            std::process::exit(2);
        }
    };
    println!(
        "beacon-fuzz: {} iterations, seed {}, target {:?}",
        options.iterations, options.seed, options.target
    );
    let mut failures = 0usize;
    let mut successes = 0usize;
    let base = BUILTIN_DOCS[0].1.as_bytes().to_vec();
    let route_base = valid_route_packets();
    for index in 0..options.iterations {
        let seed = options.seed.wrapping_add(index as u64);
        let mut rng = Rng::new(seed);
        let target = match options.target {
            Target::All => match index % 5 {
                0 => Target::Json,
                1 => Target::Scenario,
                2 => Target::Route,
                3 => Target::Http,
                _ => Target::Mac,
            },
            other => other,
        };
        let result = catch_unwind(AssertUnwindSafe(|| match target {
            Target::Json => fuzz_json(&mut rng, &base),
            Target::Scenario => fuzz_scenario(&mut rng, &base),
            Target::Route => fuzz_route(&mut rng, &route_base),
            Target::Http => fuzz_http(&mut rng),
            Target::Mac => fuzz_mac(&mut rng),
            Target::All => unreachable!(),
        }));
        match result {
            Ok(()) => successes += 1,
            Err(_) => {
                failures += 1;
                eprintln!("FUZZ FAILURE: target {target:?} seed {seed} iteration {index}");
                if failures >= 5 {
                    eprintln!("stopping after 5 failures");
                    break;
                }
            }
        }
    }
    println!("beacon-fuzz: {successes} cases completed, {failures} panics");
    if failures > 0 {
        std::process::exit(1);
    }
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        iterations: 20_000,
        seed: 0xBEA0_C0DE,
        target: Target::All,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--iterations" => {
                options.iterations = args
                    .next()
                    .ok_or("--iterations needs a value")?
                    .parse()
                    .map_err(|_| "invalid iterations")?;
            }
            "--seed" => {
                options.seed = args
                    .next()
                    .ok_or("--seed needs a value")?
                    .parse()
                    .map_err(|_| "invalid seed")?;
            }
            "--target" => {
                options.target = match args.next().ok_or("--target needs a value")?.as_str() {
                    "json" => Target::Json,
                    "scenario" => Target::Scenario,
                    "route" => Target::Route,
                    "http" => Target::Http,
                    "mac" => Target::Mac,
                    "all" => Target::All,
                    _ => return Err("unknown target".to_string()),
                };
            }
            "--help" | "-h" => {
                println!("beacon-fuzz [--iterations N] [--seed N] [--target json|scenario|route|http|mac|all]");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if options.iterations == 0 || options.iterations > 2_000_000 {
        return Err("iterations must be between 1 and 2,000,000".to_string());
    }
    Ok(options)
}

fn fuzz_json(rng: &mut Rng, base: &[u8]) {
    let cases = [
        mutate(rng, base),
        random_bytes(rng, 256),
        mutate(rng, b"{\"a\":[1,2,3],\"b\":\"text\"}"),
        mutate(rng, b"[[[[[[[[[[0]]]]]]]]]]"),
    ];
    for case in cases {
        match parse(&case) {
            Ok(value) => {
                let text = to_string(&value);
                let reparsed = parse(text.as_bytes()).expect("serialized JSON must parse");
                assert_eq!(reparsed, value);
            }
            Err(error) => assert!(!error.message().is_empty()),
        }
    }
}

fn fuzz_scenario(rng: &mut Rng, base: &[u8]) {
    let cases = [
        mutate(rng, base),
        random_bytes(rng, 512),
        mutate(rng, b"{\"nodes\":[{\"id\":0,\"x\":1,\"y\":2}],\"flows\":[]}"),
        mutate(
            rng,
            b"{\"nodes\":[{\"id\":0,\"x\":1,\"y\":2}],\"events\":[{\"at\":1,\"action\":\"cut_link\",\"a\":0,\"b\":0}]}",
        ),
    ];
    for case in cases {
        if let Ok(scenario) = Scenario::from_json(&case) {
            scenario.validate().expect("accepted scenario validates");
        }
    }
}

fn valid_route_packets() -> Vec<Vec<u8>> {
    use beacon_route::{DataPacket, Hello, Rerr, RoutePacket, Rrep, Rreq};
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
            unreachable: vec![(2, 4)],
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

fn fuzz_route(rng: &mut Rng, base: &[Vec<u8>]) {
    for _ in 0..4 {
        let choice = rng.below(base.len() as u64) as usize;
        let bytes = mutate(rng, &base[choice]);
        match RoutePacket::decode(&bytes) {
            Ok(packet) => {
                let encoded = packet.to_bytes().expect("decoded packet re-encodes");
                assert_eq!(RoutePacket::decode(&encoded).unwrap(), packet);
            }
            Err(error) => assert!(!error.message().is_empty()),
        }
    }
    let random = random_bytes(rng, 400);
    let _ = RoutePacket::decode(&random);
}

fn fuzz_http(rng: &mut Rng) {
    let cases = [
        random_bytes(rng, 300),
        mutate(
            rng,
            b"POST /api/command?token=x HTTP/1.1\r\nContent-Length: 7\r\n\r\n{\"a\":1}",
        ),
        mutate(rng, b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"),
        mutate(rng, b"GET /api/state?token=a&token=b HTTP/1.1\r\n\r\n"),
    ];
    for case in cases {
        let _ = read_request(&mut Cursor::new(case));
    }
}

fn fuzz_mac(rng: &mut Rng) {
    let ids: Vec<u32> = (0..8).collect();
    let mut scheduler = match MacScheduler::new(MacConfig::default(), &ids, rng.next_u64()) {
        Ok(scheduler) => scheduler,
        Err(_) => return,
    };
    for tick in 0..50 {
        for &src in &ids {
            let _ = scheduler.submit(
                src,
                Some((src + 1) % 8),
                beacon_core::PacketClass::Data,
                vec![0; rng.below(32) as usize],
                tick,
            );
        }
        let transmissions = scheduler.begin_slot(tick);
        let outcomes: Vec<beacon_mac::TxOutcome> = transmissions
            .iter()
            .map(|transmission| {
                if rng.chance(0.7) {
                    beacon_mac::TxOutcome::unicast(
                        transmission.src,
                        transmission.dst().unwrap_or(0),
                    )
                } else {
                    beacon_mac::TxOutcome::failed(transmission.src)
                }
            })
            .collect();
        scheduler.complete_slot(tick, &outcomes);
        assert!(scheduler.total_pending() <= 64 * 8);
    }
}

fn random_bytes(rng: &mut Rng, max: usize) -> Vec<u8> {
    let length = rng.below(max as u64 + 1) as usize;
    let mut bytes = Vec::with_capacity(length);
    for _ in 0..length {
        bytes.push(rng.below(256) as u8);
    }
    bytes
}

fn mutate(rng: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut bytes = base.to_vec();
    let edits = 1 + rng.below(8);
    for _ in 0..edits {
        if bytes.is_empty() {
            bytes.push(rng.below(256) as u8);
            continue;
        }
        let index = rng.below(bytes.len() as u64) as usize;
        match rng.below(6) {
            0 => bytes[index] = rng.below(256) as u8,
            1 => bytes[index] ^= 1 << rng.below(8),
            2 => {
                bytes.remove(index);
            }
            3 => bytes.insert(index, rng.below(256) as u8),
            4 => {
                let end = (index + 1 + rng.below(16) as usize).min(bytes.len());
                bytes.drain(index..end);
            }
            _ => {
                bytes.truncate(index.max(1));
            }
        }
    }
    bytes
}
