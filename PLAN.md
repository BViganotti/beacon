# Beacon — Implementation Plan

Status: ready for one-shot implementation.

## Mission

Beacon is a local browser wireless-mesh network simulator: place nodes, model
radio links and interference, schedule packets, route around failures, and watch
the network converge. It is a protocol/simulation workbench, not a game.

No database, no CRDT, no crash analysis, no observability, no CLI product.

## Product shape

- `beacon-radio`: distance/obstacle attenuation, link quality, interference.
- `beacon-mac`: frame scheduling, queues, retries, duplicate suppression.
- `beacon-route`: route discovery, repair, loop freedom, metrics.
- `beacon-sim`: deterministic event loop, topology, traffic, traces.
- `beacon-studio`: local loopback HTTP/SSE Studio with embedded assets.
- `examples/`: topologies and traffic scenarios.
- `tests/`, `fuzz/`, `bench/`.

The user-facing product is the Studio and the library. A CLI may exist only for
tests, benchmarks and batch runs.

## Scope

### In v1
- Node placement, obstacles, radio range/attenuation.
- Link quality and interference model.
- MAC scheduling, bounded queues, retries, duplicate suppression.
- Mesh routing with discovery, repair, loop freedom.
- Traffic generators and metrics: delivery, latency, throughput, drops.
- Deterministic event-driven simulation and replay.
- Browser map: nodes, links, animated packets, routes, metrics.
- Link-cut and node-failure scenarios (simulated, not crash analysis).

### Out of v1
- Real radios, 802.11 PHY/MAC fidelity, TCP/IP stack, security.
- External network simulators.
- Databases, CRDTs, crash analysis, observability.

## Architecture

```
beacon/
  Cargo.toml
  crates/
    beacon-radio/
      src/model.rs
      src/interference.rs
    beacon-mac/
      src/scheduler.rs
      src/queue.rs
    beacon-route/
      src/discovery.rs
      src/repair.rs
      src/table.rs
    beacon-sim/
      src/event.rs
      src/topology.rs
      src/traffic.rs
      src/metrics.rs
    beacon-studio/
      src/server.rs
      src/json.rs
      src/assets.rs
  assets/
  examples/
  tests/ fuzz/ bench/
```

Rust std only. Own JSON, HTTP/SSE and UI assets.

## LOC budget (target 15–17k)

| Module | LOC |
|---|---:|
| Radio/interference | 1,600 |
| MAC/queues | 2,000 |
| Routing/discovery/repair | 2,400 |
| Simulation/event loop | 1,800 |
| Metrics/traces | 1,200 |
| Studio server/API | 1,200 |
| UI/map/animation | 2,200 |
| Tests/fuzz/bench | 1,600 |

## Milestones and commit ranges

### P0 Scaffold (commits 1–8)
Cargo workspace, test harness, README, LICENSE, Makefile, no CI, no crates.

### P1 Radio and topology (commits 9–20)
Nodes/obstacles → attenuation → link quality → interference → topology tests.

### P2 MAC and queues (commits 21–34)
Frames → scheduling → queues → retries → duplicate suppression → bounded-queue
tests.

### P3 Routing (commits 35–50)
Discovery → tables → forwarding → repair → loop freedom → convergence tests.

### P4 Simulation and metrics (commits 51–64)
Event loop → traffic → delivery/latency/throughput → deterministic traces →
scenario scripts.

### P5 Studio (commits 65–78)
HTTP/JSON/SSE → embedded assets → map → link colors → packet animation → route
tables → charts.

### P6 Hardening (commits 79–94)
1,000 topologies → link cuts → queue saturation → malformed scenarios → docs →
FINAL_REPORT.

## Testing

- Ideal links deliver 100%, no loops, no duplicates.
- 1,000 random topologies converge to loop-free routes.
- Link cuts trigger repair; no permanent partition unless disconnected.
- Queues bounded under saturation; no packet storms.
- Deterministic seeds reproduce identical packet traces.
- 1,000 malformed scenarios fail cleanly.
- Studio Playwright: cut a link, observe route change.

## Acceptance criteria

- Build zero warnings; tests pass.
- Delivery/loop/duplicate invariants pass.
- Convergence and repair pass.
- Deterministic traces.
- Studio runs the full flow.
- No external crates; no external simulator; no CI; no CLI-only product.

## Risks and fallbacks

- Routing convergence can oscillate: use sequence numbers/metrics and test loops.
- MAC fidelity: document the simplified model; invariants still hold.
- UI animation at low FPS: step-through mode is acceptable.
