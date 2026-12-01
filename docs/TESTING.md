# Testing

Beacon uses only internal oracles: protocol invariants, deterministic replay,
property generation, golden counters and independent reference calculations
inside the tests. No external network simulator or service is consulted.

## Commands

```bash
cargo test --workspace
cargo test --workspace --release
cargo run --release -p beacon-fuzz -- --iterations 20000
cargo run --release -p beacon-bench
python3 tests/e2e/studio.py          # after cargo build --release -p beacon-app
cargo llvm-cov --workspace --summary-only
```

`make test`, `make test-release`, `make fuzz`, `make bench`, `make e2e` and
`make coverage` wrap the same commands. There is no CI configuration by design.

## Test layers

### Core (`beacon-core`)

- RNG reproducibility, zero seed, range bounds, shuffle permutation, forks,
  rough distribution, stable hashes;
- ring eviction and zero capacity;
- histogram percentiles, overflow bucket, EWMA non-finite handling;
- limits consistency and finite clamping.

### JSON (`beacon-json`)

- primitives, escapes, surrogate pairs, raw UTF-8, duplicate keys;
- depth, string, value-count and document-size limits;
- every truncation of a valid document;
- 1,000 random documents and 1,000 byte mutations that either fail cleanly or
  round-trip;
- deterministic sorted output and pretty output.

### Radio (`beacon-radio`)

- geometry crossings and degenerate segments;
- obstacle counts, attenuation accumulation and caps;
- path-loss monotonicity, received power, quality and link cost;
- jammers and SINR arithmetic;
- 1,000 random topologies asserting symmetric budgets, quality bounds,
  neighbour symmetry and cut monotonicity;
- topology determinism and obstacle symmetry.

### MAC (`beacon-mac`)

- queue priority, FIFO, capacity, expiry and requeue boundaries;
- exponential backoff ranges and caps;
- duplicate-cache TTL, capacity and deterministic eviction;
- scheduler success, failure, retry exhaustion, broadcast completion, disabled
  nodes, expiry and queue saturation;
- 3,000 ticks of saturated 32-node traffic asserting per-node queue bounds and
  attempt accounting;
- deterministic equal-seed runs across random outcomes.

### Routing (`beacon-route`)

- binary codec round-trips, golden bytes, every truncation, 5,000 random
  packets, 2,000 mutations;
- sequence serial arithmetic, freshness, equal-sequence cost preference,
  capacity eviction, invalidation and expiry;
- per-node discovery, hello, pending, forwarding, repair and duplicate paths;
- routing mesh harness with instantaneous links:
  - chain delivery and hop accounting,
  - pending flush,
  - alternate-path repair after a cut,
  - disconnected discovery failure,
  - 1,000 random connected graphs delivered once, loop-free and within hop
    limits;
- 1,000 mutated and 1,000 random route packets in the hardening suite.

### Simulation (`beacon-sim`)

- scenario parse/validate/round-trip for all built-ins;
- 1,000 malformed scenarios and 1,000 malformed JSON documents, run under
  `catch_unwind` and required to fail cleanly or validate;
- ideal four-node line delivers every offered packet with no duplicates, drops
  or repairs;
- all six built-ins finish, offer traffic and deliver more than half;
- deterministic same-seed summaries, traces, packets, transmissions and chart
  history; different seeds differ;
- partition-repair cut produces repairs and continued delivery;
- runtime cut/restore and node failure/restore;
- dense traffic keeps every per-node queue at or below 64 and produces drops;
- 1,000 full-stack random chains deliver at least 80% and have no duplicate
  delivery or route loops;
- golden line counters and a stable trace digest;
- metric sample monotonicity and bounds.

### Studio (`beacon-studio`)

- HTTP parser unit tests, truncation, percent decoding, header and body limits,
  2,000 random byte requests;
- 1,000 random and 1,000 structured malformed HTTP requests with panic capture;
- loopback integration over real TCP:
  - health/auth, token query and header, wrong tokens,
  - index CSP and all embedded assets,
  - pause/resume/step/speed/reset,
  - link cut/restore, node fail/restore, move, jammer add/remove,
  - scenario list, export and upload,
  - route table API,
  - SSE initial event and JSON payload,
  - malformed requests, oversized bodies, wrong methods,
  - random HTTP paths without breaking the server;
- API JSON projection tests.

### Browser (Playwright)

`tests/e2e/studio.py` launches the real release binary on an ephemeral loopback
port and drives Chrome headless:

1. open the tokenized URL, wait for live SSE and a delivered packet;
2. assert node/link/trace lists are populated;
3. pause and prove the tick freezes;
4. step and prove exactly one tick advances;
5. click **Cut** on a UI link, resume, and wait for a route repair in the
   metrics and trace;
6. select a node and wait for its route table in the inspector;
7. assert no JavaScript console/page errors;
8. save `docs/screenshot.png`.

The browser test uses the UI, not a shortcut API, for the cut.

## Fuzzing

`fuzz/src/main.rs` is deterministic and dependency-free. It mutates corpora for
JSON, scenarios, route packets, HTTP requests and the MAC scheduler. Every case
runs in `catch_unwind`; a panic is reported with its seed and iteration and the
process exits nonzero. Successful route decodes must re-encode to an identical
packet, successful JSON must round-trip, and accepted scenarios must validate.

```bash
cargo run --release -p beacon-fuzz -- --iterations 20000
cargo run --release -p beacon-fuzz -- --iterations 5000 --target scenario
```

## Benchmarks

`bench/src/main.rs` measures semantic operations with `Instant`, after warm-up,
in a release build. It reports ns/unit, units/second and total time. It does not
use external benchmarks or hardcoded claims.

```bash
cargo run --release -p beacon-bench
```

The current measured table is recorded in `FINAL_REPORT.md`.

## Coverage

Coverage is collected with the installed `cargo-llvm-cov` tool:

```bash
cargo llvm-cov --workspace --summary-only
```

The final line and function coverage from the release run are recorded in
`FINAL_REPORT.md`. Coverage is a diagnostic, not a correctness argument; the
invariant and fuzz suites carry the correctness burden.

## Golden-test portability

The golden trace digest is produced by the same floating-point path used by the
simulator. It is stable on the recorded macOS arm64 machine. On a platform whose
libm rounds a threshold-adjacent SINR differently, the digest may change; the
replay equality, invariants and fuzz tests remain valid. `FINAL_REPORT.md`
records the platform used for the published digest.
