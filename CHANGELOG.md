# Changelog

All notable changes to Beacon are documented here. The project follows semantic
versioning once it leaves the 0.1 line.

## [0.1.0] - 2026-12-01

First complete workbench release.

### Added

**Workspace and core**
- Eight-crate Cargo workspace with no external dependencies.
- Hard limits for nodes, flows, obstacles, events, jammers, queues, caches,
  traces, metric history, JSON and HTTP.
- Deterministic xoshiro256** RNG with splitmix64 seeding, stable hashing,
  bounded ring, latency histogram, EWMA and ratio helpers.

**JSON**
- Strict JSON value model with sorted deterministic objects.
- Bounded parser with depth, string, value-count and size limits; duplicate-key
  rejection; Unicode escapes and surrogate validation; finite-number checks.
- Compact and pretty deterministic writers with non-finite fallback.

**Radio and topology**
- 2D geometry, segment/rectangle and segment/circle intersection.
- Axis-aligned rectangle and circle obstacles with attenuation.
- Log-distance path loss, received power, SNR, margin, quality and link cost.
- Concurrent-transmission SINR with strongest-frame capture.
- Time-windowed jammers with bounded noise radii.
- Validated link graph with node enable state, manual cuts, neighbour queries,
  connectivity and deterministic rebuilds.

**MAC**
- Validated frames with bounded payloads and lifetimes.
- Bounded control/data FIFO queues with priority.
- Deterministic binary exponential backoff with initial control deferral.
- Bounded duplicate suppression with TTL and capacity eviction.
- Slot scheduler with retries, expiry, disable/restore, per-node and aggregate
  counters.

**Routing**
- Binary RREQ/RREP/RERR/HELLO/DATA codec with located errors and strict limits.
- Sequence-fresh route table with cost/hop tie-breaking, refresh, expiry,
  invalidation and capacity eviction.
- AODV-style discovery, destination-only replies, reverse/forward routes,
  pending buffers, rate limiting, duplicate suppression and RERR propagation.
- Hop-budgeted data forwarding, immediate-loop rejection, beacon liveness and
  immediate repair after cuts or node failures.
- Route statistics merging and node state reset for failure/restart.

**Simulation**
- Strict scenario model and JSON loader with eight built-in examples.
- Deterministic tick engine integrating traffic, routing, MAC, radio,
  interference, scheduled events and runtime topology operations.
- CBR traffic with deterministic jitter and payload patterns.
- Application/route/MAC metrics, latency windows, chart samples and loss causes.
- Bounded trace ring with a full-sequence digest.
- Snapshot projection for nodes, links, obstacles, jammers, flows, metrics,
  history, transmissions, recent packets and trace.
- Runtime cut/restore, fail/restore, move, jammer add/remove and speed controls.
- Golden replay, same-seed determinism and different-seed divergence.

**Studio**
- Loopback standard-library HTTP/1.1 server with bounded request parsing.
- Random 256-bit token auth, loopback Host validation, CSP and security headers.
- Deterministic JSON API, SSE state stream, health, scenario list/export/upload,
  command endpoint, route-table endpoint and trace endpoint.
- Embedded original HTML/CSS/JavaScript; no frameworks, CDNs or remote assets.
- Canvas topology map, link-quality colours, obstacles, jammers, packet
  animations, delivery pulses, selected routes, queue arcs and failed nodes.
- Metric board, throughput/latency/loss charts, node/link/flow lists, inspector
  with route table and neighbours, live event trace and failure controls.
- Pause, resume, step, reset, speed, scenario load, JSON upload, link cut/restore,
  node fail/restore, keyboard shortcuts and responsive layout.

**Launcher**
- Starts the Studio, prints a tokenized URL, automatically opens the platform
  browser and never reads terminal input.
- `--port`, `--no-open`, `--scenario` and `--speed` for tests and batch use.

**Delivery**
- README with screenshot and feature tour.
- MIT license, changelog, limitations, architecture, protocol, scenario, API,
  security, testing, cookbook and benchmark documentation.
- Eight runnable examples, fuzz harness, benchmark harness and Playwright E2E.

### Fixed during development

- Prevented false neighbour timeouts by lengthening the default timeout and
  rotating beacon offsets.
- Broke lockstep broadcast forwarding with a small deterministic initial MAC
  backoff for control frames.
- Made RERR with a zero sequence clear stale routes through the sender, stopping
  persistent no-route loops after a cut.
- Corrected data hop accounting at the origin.
- Made scenario/route/HTTP parsers total on malformed input instead of relying on
  caller discipline.
- Fixed initial queue statistics not reflecting rejected submissions.
- Fixed Studio state updates silently swallowing client errors.
- Made the UI fail visibly rather than freeze when a state projection errors.

### Security

- Bind only to `127.0.0.1`, reject non-loopback Host headers, constant-time token
  comparison, restrictive CSP, no CORS, no remote assets, bounded requests,
  connection and SSE limits.
- Scenario strings are rendered with `textContent`, never as markup.

### Verification

- Unit and property tests across every crate.
- 1,000 random routing topologies, 1,000 full-stack convergences and 1,000
  malformed cases per parser family.
- Fuzz harness across JSON, scenario, route, HTTP and MAC.
- Loopback HTTP/SSE integration tests.
- Playwright flow that cuts a link and observes repair.
- Measured release benchmarks; see `FINAL_REPORT.md`.

### Known limitations

See `LIMITATIONS.md`. Notably: slotted simplified MAC without RTS/CTS or frame
ACKs, destination-only route replies, no end-to-end retransmission, no
persistence, no real radio or IP stack, and a local single-user security model.
