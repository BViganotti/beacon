//! Beacon benchmarks using only the standard library clock.
//!
//! Every number printed here is measured at runtime on the current machine.
//! Run with `cargo run --release -p beacon-bench`. `--quick` reduces the
//! iteration counts for a smoke run; the printed methodology is unchanged.

use beacon_core::rng::Rng;
use beacon_json::{parse, to_string};
use beacon_mac::{MacConfig, MacScheduler, TxOutcome};
use beacon_radio::{sinr_db, LinkGraph, NodeRadio, RadioConfig, Vec2};
use beacon_route::{DataPacket, RouteEntry, RoutePacket, RouteState, RouteTable};
use beacon_sim::{builtin_scenario, Sim};
use beacon_studio::http::read_request;
use std::hint::black_box;
use std::io::Cursor;
use std::time::Instant;

struct Measurement {
    name: &'static str,
    unit: &'static str,
    ns_per_unit: f64,
    units_per_second: f64,
    total_ms: f64,
}

fn main() {
    let quick = std::env::args().any(|arg| arg == "--quick");
    let scale = if quick { 0.2 } else { 1.0 };
    println!("Beacon benchmark · release profile");
    println!("machine: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    println!();
    let mut results: Vec<Measurement> = Vec::new();

    results.push(measure(
        "radio path loss",
        "call",
        scaled(2_000_000, scale),
        1,
        || {
            let config = RadioConfig::default();
            black_box(config.path_loss_db(black_box(137.0)));
        },
    ));
    results.push(measure(
        "radio sinr",
        "call",
        scaled(1_000_000, scale),
        1,
        || {
            black_box(sinr_db(
                black_box(-82.0),
                black_box(-96.0),
                &[-88.0, -91.0, -94.0],
            ));
        },
    ));
    results.push(measure(
        "64-node link graph",
        "build",
        scaled(100, scale),
        1,
        || {
            let nodes: Vec<NodeRadio> = (0..64)
                .map(|id| {
                    NodeRadio::new(
                        id,
                        Vec2::new((id % 8) as f64 * 45.0, (id / 8) as f64 * 45.0),
                    )
                })
                .collect();
            black_box(LinkGraph::new(RadioConfig::default(), nodes, Vec::new()).unwrap());
        },
    ));

    let scenario = builtin_scenario("crossroads").unwrap();
    let scenario_json = scenario.to_json_string();
    results.push(measure(
        "json parse crossroads",
        "document",
        scaled(5_000, scale),
        1,
        || {
            black_box(parse(black_box(scenario_json.as_bytes())).unwrap());
        },
    ));
    results.push(measure(
        "json write crossroads",
        "document",
        scaled(5_000, scale),
        1,
        || {
            black_box(to_string(black_box(&scenario.to_json())));
        },
    ));
    results.push(measure(
        "scenario parse + validate",
        "document",
        scaled(2_000, scale),
        1,
        || {
            black_box(
                beacon_sim::Scenario::from_json_str(black_box(&scenario_json)).unwrap(),
            );
        },
    ));

    let data_packet = RoutePacket::Data(DataPacket {
        origin: 1,
        target: 11,
        flow: 3,
        seq: 42,
        ttl: 12,
        hops: 2,
        created_tick: 500,
        payload: vec![0xab; 96],
    });
    let encoded = data_packet.to_bytes().unwrap();
    results.push(measure(
        "route packet encode",
        "packet",
        scaled(1_000_000, scale),
        1,
        || {
            black_box(black_box(&data_packet).to_bytes().unwrap());
        },
    ));
    results.push(measure(
        "route packet decode",
        "packet",
        scaled(1_000_000, scale),
        1,
        || {
            black_box(RoutePacket::decode(black_box(&encoded)).unwrap());
        },
    ));
    results.push(measure(
        "route table insert",
        "insert",
        scaled(500_000, scale),
        1,
        || {
            let mut table = RouteTable::new(64);
            black_box(table.insert(
                RouteEntry {
                    dst: 7,
                    next_hop: 3,
                    hops: 2,
                    cost: 240,
                    seq: 9,
                    expires_at: 10_000,
                    last_used: 0,
                    state: RouteState::Active,
                },
                0,
            ));
        },
    ));
    let mut route_table = RouteTable::new(64);
    route_table.insert(
        RouteEntry {
            dst: 7,
            next_hop: 3,
            hops: 2,
            cost: 240,
            seq: 9,
            expires_at: 1_000_000,
            last_used: 0,
            state: RouteState::Active,
        },
        0,
    );
    results.push(measure(
        "route table lookup",
        "lookup",
        scaled(2_000_000, scale),
        1,
        || {
            black_box(route_table.lookup(black_box(7), black_box(100)));
        },
    ));

    let request = b"GET /api/state?token=0123456789abcdef HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n";
    results.push(measure(
        "http request parse",
        "request",
        scaled(500_000, scale),
        1,
        || {
            black_box(read_request(&mut Cursor::new(request)).unwrap());
        },
    ));

    let node_ids: Vec<u32> = (0..64).collect();
    results.push(measure(
        "mac slot (64 nodes)",
        "slot",
        scaled(2_000, scale),
        64,
        || {
            let mut scheduler =
                MacScheduler::new(MacConfig::default(), &node_ids, 0xBEA0).unwrap();
            let mut rng = Rng::new(7);
            for tick in 0..64u64 {
                for &src in &node_ids {
                    let _ = scheduler.submit(
                        src,
                        Some((src + 1) % 64),
                        beacon_core::PacketClass::Data,
                        vec![0; 32],
                        tick,
                    );
                }
                let tx = scheduler.begin_slot(tick);
                let outcomes: Vec<TxOutcome> = tx
                    .iter()
                    .map(|candidate| {
                        if rng.chance(0.8) {
                            TxOutcome::unicast(candidate.src, candidate.dst().unwrap_or(0))
                        } else {
                            TxOutcome::failed(candidate.src)
                        }
                    })
                    .collect();
                scheduler.complete_slot(tick, &outcomes);
            }
        },
    ));

    let line = builtin_scenario("line").unwrap();
    let line_ticks = line.duration_ticks;
    results.push(measure(
        "sim engine (4-node line)",
        "tick",
        scaled(20, scale),
        line_ticks,
        || {
            let mut sim = Sim::new(black_box(line.clone())).unwrap();
            sim.run_to_end();
            black_box(sim.summary());
        },
    ));
    let crossroads_ticks = scenario.duration_ticks;
    results.push(measure(
        "sim engine (12-node crossroads)",
        "tick",
        scaled(3, scale),
        crossroads_ticks,
        || {
            let mut sim = Sim::new(black_box(scenario.clone())).unwrap();
            sim.run_to_end();
            black_box(sim.summary());
        },
    ));

    println!();
    println!(
        "{:<30} {:>9} {:>13} {:>14} {:>10}",
        "benchmark", "unit", "ns / unit", "units / s", "total ms"
    );
    println!("{}", "-".repeat(82));
    for result in &results {
        println!(
            "{:<30} {:>9} {:>13.1} {:>14.0} {:>10.1}",
            result.name,
            result.unit,
            result.ns_per_unit,
            result.units_per_second,
            result.total_ms
        );
    }
    println!();
    println!(
        "Method: warm-up then one timed loop per row; single process, single thread, release profile."
    );
    println!("Units are semantic operations (one parse, one tick, one slot, ...), not loop iterations.");
}

fn scaled(count: u64, scale: f64) -> u64 {
    ((count as f64 * scale).round() as u64).max(1)
}

fn measure(
    name: &'static str,
    unit: &'static str,
    iterations: u64,
    units_per_iteration: u64,
    mut operation: impl FnMut(),
) -> Measurement {
    let warmups = (iterations / 20).clamp(1, 2_000);
    for _ in 0..warmups {
        operation();
    }
    let start = Instant::now();
    for _ in 0..iterations {
        operation();
    }
    let elapsed = start.elapsed();
    let total_ns = elapsed.as_nanos() as f64;
    let units = (iterations as f64) * (units_per_iteration as f64);
    let ns_per_unit = total_ns / units.max(1.0);
    Measurement {
        name,
        unit,
        ns_per_unit,
        units_per_second: 1_000_000_000.0 / ns_per_unit.max(0.000_001),
        total_ms: total_ns / 1_000_000.0,
    }
}
