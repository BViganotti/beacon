# Beacon

**A local browser workbench for wireless mesh networks.**

Beacon simulates radios, interference, a bounded slotted MAC, AODV-style mesh
routing, failures, metrics and deterministic traces, then renders the running
network as a live map. It is one process, one loopback port and one browser tab.

![Beacon Studio showing a cut link and route repair](docs/screenshot.png)

```bash
cargo run --release -p beacon-app
```

The launcher starts the Studio on `127.0.0.1`, prints its tokenized URL and
opens your browser. There is no terminal prompt and no remote connection.

## What you can do

- Place up to 64 radio nodes, walls, circular blockers and jammers in JSON.
- Watch path loss, obstacle attenuation, concurrent interference and capture
  decide which frames decode.
- Inspect bounded control/data queues, retries, backoff and duplicate
  suppression.
- Run AODV-style discovery and repair; cut a link or fail a node and watch the
  mesh converge around it.
- Generate constant-bit-rate flows and measure delivery, loss by cause, latency
  percentiles, throughput, queue depth and route repairs.
- Pause, step, reset, change speed, load a built-in scenario, upload your own,
  and export the current scenario.
- Select a node to inspect its live route table and neighbours.
- Replay a seed and get the same packet trace, metrics and digest.

## The Studio

The UI is original HTML/CSS/JavaScript compiled into the binary. It has no
framework, CDN, external font or remote asset. The canvas map draws obstacles,
jammers, links coloured by quality, animated packets, failed nodes and selected
routes. The sidebar contains a metric board, three charts, a node/link inspector,
topology lists, a live event trace and failure controls.

The server is a small standard-library HTTP/1.1 and SSE implementation bound to
`127.0.0.1`. It uses a random token, a restrictive Content Security Policy,
loopback Host validation, bounded request sizes, connection limits and no CORS.
See [`docs/SECURITY.md`](docs/SECURITY.md) for the exact threat model.

## Architecture in one minute

```
radio geometry ──► link budgets ──┐
                                  ├─► per-slot SINR ──► MAC success/failure
traffic ──► routing ──► MAC queues ┘                         │
    ▲                    ▲                                   │
    │                    └──────── decoded packets ◄─────────┘
    └── metrics, samples, trace digest, Studio snapshot
```

- `beacon-core` — identifiers, hard limits, seeded RNG, ring buffer, stats.
- `beacon-json` — strict bounded JSON with deterministic output.
- `beacon-radio` — geometry, obstacles, propagation, interference, topology.
- `beacon-mac` — queues, backoff, retries, duplicate cache, slot scheduler.
- `beacon-route` — codec, route tables, discovery, forwarding, repair.
- `beacon-sim` — scenario, traffic, tick engine, metrics, traces, snapshots.
- `beacon-studio` — HTTP/SSE server, auth, API, embedded assets.
- `beacon-app` — launcher.

Rust standard library only. No external crates, vendored code, database or
external simulator. See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the
tick pipeline, bounds and threading.

## Scenarios

The eight built-ins are in [`examples/`](examples/) and compiled into the binary:

| Key | Description |
|---|---|
| `crossroads` | 12 nodes, two walls, crossing flows, cut/restore and node failure |
| `line` | four-node ideal-delivery baseline |
| `partition-repair` | disjoint paths, mid-run cut, alternate-path repair |
| `obstacle-course` | walls force long multi-hop routes |
| `dense-grid` | 16 nodes and eight flows under queue pressure |
| `jammer` | a time-windowed noise source over a line |
| `star` | a hub with six spokes and crossing flows under contention |
| `moving-relay` | a relay moves and returns, rebuilding links without restart |

```bash
cargo run --release -p beacon-app -- --scenario partition-repair
```

Scenario JSON is documented in [`docs/SCENARIOS.md`](docs/SCENARIOS.md). The
parser is strict and bounded; malformed documents fail cleanly and never reach
the simulation.

## Verify it

```bash
cargo build --release
cargo test
cargo test --release
cargo run --release -p beacon-fuzz -- --iterations 20000
cargo run --release -p beacon-bench
python3 tests/e2e/studio.py   # after cargo build --release -p beacon-app
```

Current tests cover unit/property invariants, a 1,000-topology routing mesh,
1,000 full-stack convergences, malformed-input corpora, deterministic replay,
bounded queues, link cuts, node failures, loopback HTTP/SSE and a Playwright
browser flow that cuts a link through the UI and observes repair. The current
workspace runs 317 test functions in both debug and release. The measured
benchmark table, coverage and validation log are linked below.

## Documentation

- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — crates, tick pipeline, bounds
- [`docs/PROTOCOL.md`](docs/PROTOCOL.md) — radio, MAC and routing rules
- [`docs/SCENARIOS.md`](docs/SCENARIOS.md) — JSON schema and examples
- [`docs/API.md`](docs/API.md) — Studio endpoints, commands, SSE and trace
- [`docs/TESTING.md`](docs/TESTING.md) — test matrix, fuzz, coverage, benchmarks
- [`docs/INVARIANTS.md`](docs/INVARIANTS.md) — protocol invariants and their tests
- [`docs/COOKBOOK.md`](docs/COOKBOOK.md) — experiment recipes
- [`docs/TROUBLESHOOTING.md`](docs/TROUBLESHOOTING.md) — common problems
- [`docs/SECURITY.md`](docs/SECURITY.md) — local threat model and token limits
- [`docs/GLOSSARY.md`](docs/GLOSSARY.md) — terminology
- [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) — measured benchmark table
- [`docs/COVERAGE.md`](docs/COVERAGE.md) — measured coverage and method
- [`docs/VALIDATION.md`](docs/VALIDATION.md) — final validation log
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — contribution and release rules
- [`LIMITATIONS.md`](LIMITATIONS.md) — what is deliberately simplified
- [`CHANGELOG.md`](CHANGELOG.md) — release history
- [`FINAL_REPORT.md`](FINAL_REPORT.md) — LOC, commits, tests, coverage, benchmarks, gaps

## Not this

Beacon is not a database, a CRDT, a crash analyzer, an observability platform,
a real 802.11 stack, a production router or a CLI product. It does not use a
real radio, external network simulator or network test oracle. It is a
protocol/simulation workbench with a browser UI.

## License

MIT. See [`LICENSE`](LICENSE).
