# Beacon

Beacon is a local browser workbench for wireless mesh networks. It simulates
radio propagation, interference, a bounded slotted MAC, AODV-style mesh routing,
traffic and failures, then renders the running network as a live map.

Everything is local. The Studio is served by a small HTTP/SSE server bound to
`127.0.0.1`, the UI assets are compiled into the binary, and the whole simulation
is written with the Rust standard library only. There are no external crates,
no CDNs, no fonts fetched from the network, and no runtime downloads.

```
cargo run --release -p beacon-app
```

The launcher starts the server, prints its loopback URL, and opens your browser.
Build and test with `cargo build --release` and `cargo test`.

## What it models

- **Radio** — free-space path loss with an adjustable exponent, rectangular and
  circular obstacles, per-link SNR, and concurrent-transmission SINR.
- **MAC** — bounded control/data queues, priority scheduling, binary exponential
  backoff, retries, frame expiry and duplicate suppression.
- **Routing** — AODV-style route discovery, sequence-number freshness, repair
  after link or node failure, loop-free forwarding with TTL safety, and per-node
  route tables.
- **Simulation** — deterministic slotted event loop, seeded traffic generators,
  obstacles, jammers, link cuts, node failures, metrics, and a replayable trace.
- **Studio** — live topology map, link quality colors, packet animation, node and
  link inspection, route tables, metric charts, scenario loading and failure
  injection.

Beacon is a protocol workbench, not a production wireless stack. See
`LIMITATIONS.md` for an explicit list of simplifications.

## Documentation

- `docs/ARCHITECTURE.md` — crates, layering and data flow
- `docs/PROTOCOL.md` — radio, MAC and routing rules
- `docs/SCENARIOS.md` — scenario format and example topologies
- `docs/TESTING.md` — invariants, fuzzing, coverage and benchmarks
- `LIMITATIONS.md` — deliberate simplifications and fallbacks
- `FINAL_REPORT.md` — measured project results

## License

MIT. See `LICENSE`.
