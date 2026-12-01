# Architecture

Beacon is a Cargo workspace of small, dependency-free crates plus one browser
Studio. The simulation core is usable and testable without the UI; the Studio is
a thin server around the same public simulation API.

```
beacon/
  crates/
    beacon-core/      ids, hard limits, deterministic RNG, ring, statistics
    beacon-json/      strict bounded JSON value, parser and writer
    beacon-radio/     geometry, obstacles, propagation, SINR, jammers, topology
    beacon-mac/       frames, queues, backoff, duplicate cache, slot scheduler
    beacon-route/     packet codec, route table, AODV-style node state machine
    beacon-sim/       scenario, traffic, engine, metrics, traces, snapshots
    beacon-studio/    HTTP, SSE, auth, JSON API, embedded assets
    beacon-app/       launcher: start Studio, print URL, open browser
  assets/             original HTML/CSS/JS compiled into beacon-studio
  examples/           runnable JSON scenarios (also embedded as built-ins)
  fuzz/               deterministic mutation fuzz harness
  bench/              measured benchmark harness
  tests/e2e/          Playwright browser acceptance test
  docs/               protocol, scenario, API, testing and security docs
```

## Dependency direction

```
beacon-core
  ├── beacon-json
  ├── beacon-radio
  ├── beacon-mac
  └── beacon-route
        └── beacon-sim  (depends on core, json, radio, mac, route)
              └── beacon-studio
                    └── beacon-app
```

There are no external crates. `beacon-radio` and `beacon-route` do not know the
simulator; `beacon-mac` does not know the radio. The simulator wires them by
passing packet bytes and per-slot outcomes across those seams.

## Tick pipeline

One tick is 10 ms of simulated time. `Sim::step` performs these phases in order,
entirely on one thread:

1. **Scheduled events.** Apply any scenario events due at this tick: link cuts,
   restores, node failures, restores and moves. Lost links immediately notify
   routing nodes.
2. **Traffic.** Deterministic CBR generators emit application packets whose
   scheduled tick has arrived. Packets are submitted to routing.
3. **Routing timers.** Every live node sends beacons, expires routes, retries
   pending discoveries and buffers packets without routes. Route actions are
   encoded and submitted to MAC queues.
4. **MAC begin slot.** Every ready node moves at most one frame into flight;
   control frames have queue priority and retries use bounded backoff.
5. **Radio evaluation.** All in-flight transmissions are evaluated together:
   path loss plus obstacles set signal strength; concurrent transmitters and
   jammers set interference; SINR decides whether a receiver decodes. A receiver
   captures at most the strongest decodable frame in the slot.
6. **MAC completion.** Success or failure updates retries, backoff and drop
   counters. Frames without an outcome count as failures.
7. **Delivery.** Decoded frames pass MAC duplicate suppression, are decoded and
   handed to the receiver's routing node. Routing may deliver application data
   or produce more control actions for the next slot.
8. **Metrics and trace.** Aggregate route/MAC counters are mirrored, chart
   samples are taken every `sample_interval`, and the trace digest advances.

Packets received in phase 7 enqueue for the next slot. This one-slot pipeline is
deliberate: it prevents unbounded same-tick cascades and makes the trace easy to
replay.

## Determinism

Every random choice comes from `beacon_core::rng::Rng`, seeded from the scenario:

- traffic start jitter and payload bytes derive from the scenario seed;
- MAC initial deferrals and retry backoff derive from the seed mixed with a
  constant;
- routing itself is deterministic and uses bounded sequence-number caches;
- iteration is over `BTreeMap`/`BTreeSet` or sorted `Vec`s, never `HashMap`.

The trace log keeps an FNV-1a digest of every record ever produced, including
records evicted from the bounded display ring. Tests compare summaries, recent
trace records, delivered packets, transmissions and the digest across two runs
of the same scenario.

## Bounded memory

Every dynamic structure has a hard limit from `beacon_core::limits`:

| Structure | Bound |
|---|---|
| nodes | 64 |
| obstacles | 64 |
| jammers | 16 |
| flows | 64 |
| events | 256 |
| MAC queues | 64 frames per node (16 control + 48 data) |
| pending routes | 32 packets per node |
| route table | 128 entries per node |
| request caches | 256 entries per node |
| JSON | 2 MiB, depth 64, 200k values, 64 KiB strings |
| scenario | 1 MiB |
| HTTP headers | 16 KiB |
| HTTP body | 1 MiB |
| trace | 4,096 display records, bounded digest |
| metric samples | 600 |
| recent packets | 128 |

## Radio model

`beacon-radio` represents positions, axis-aligned rectangles, circles and a
log-distance path loss. Each pair gets a `LinkBudget` with distance, obstacle
loss, received power, SNR, margin, quality and usability. The simulator adds
concurrent transmissions and jammers at delivery time; the static budget is
only a baseline. See `PROTOCOL.md` for equations.

## MAC model

`beacon-mac` owns bounded per-node control/data queues, a deterministic
binary-exponential backoff, retry limits, frame expiry and a duplicate cache.
`begin_slot` yields candidate transmissions and `complete_slot` consumes the
radio's outcomes. Broadcasts have no acknowledgements; a broadcast attempt is
accepted once transmitted. Unicast retries until success, expiry or the retry
limit. This is a simplified slotted MAC, not 802.11. See `LIMITATIONS.md`.

## Routing model

`beacon-route` implements a destination-only AODV-style protocol:

- RREQ floods with an origin sequence and a per-request id; duplicates are
  suppressed and reverse routes are installed;
- only the target replies, with a fresh target sequence; RREP travels back over
  reverse routes and installs forward routes;
- RERR reports unreachable destinations when a next hop disappears or a packet
  reaches a node without a route;
- entries are chosen by sequence freshness, then cost, then hop count;
- data carries a hop budget, and immediate back-forwarding is rejected.

The mesh harness and full simulation both assert that route chains terminate at
the destination without cycles after convergence.

## Studio

`beacon-studio` starts two threads:

- the simulation host thread steps `Sim` toward the requested tick rate and
  publishes a cached JSON snapshot at most ten times per second;
- the HTTP accept thread spawns one bounded connection thread per request and
  serves the API, static assets and SSE streams.

The server binds only `127.0.0.1`, requires a random token for the UI and API,
sets a restrictive CSP and never fetches remote resources. The launcher prints
the tokenized URL and opens the browser; there are no terminal prompts.

`assets/` is original HTML, CSS and JavaScript compiled into the binary via
`include_bytes!`/`include_str!`. The canvas map, animations, charts, inspector
and event log are hand-written with no frameworks.

## Failure injection

Scenario events and UI commands share the same simulator operations:

- cut/restore a link;
- fail/restore a node (clears its routing and MAC state);
- move a node (rebuilds links and notifies lost neighbours);
- add/remove a jammer at runtime.

All operations are local, bounded and immediate. Routing is informed about lost
adjacencies so repair starts without waiting for a beacon timeout.

## Testing layers

1. Unit and property tests in every crate.
2. A routing-only mesh harness for 1,000 random connected graphs.
3. Full-stack acceptance scenarios: ideal delivery, built-ins, determinism,
   repair, failure and saturation.
4. Parser hardening with 1,000 malformed documents per parser.
5. Deterministic fuzz harness over JSON, scenario, route, HTTP and MAC.
6. Loopback HTTP/SSE integration tests.
7. Playwright browser test that cuts a link through the UI and observes repair.
8. Benchmarks measured with the standard clock.

See `TESTING.md` for commands and current counts.
