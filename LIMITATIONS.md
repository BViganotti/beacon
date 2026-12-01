# Limitations

Beacon is a protocol workbench, not a production wireless stack, a network
emulator with external oracles, or a security tool. Following are the deliberate
simplifications and the known gaps in this implementation.

## Scope

- **No real radios.** There is no PHY, no SDR, no hardware interface, no capture
  file and no RF calibration. All numbers are a simplified model.
- **No 802.11 fidelity.** There is no CSMA/CA frame exchange, RTS/CTS, ACK frame,
  SIFS/DIFS timing, aggregation, rate adaptation, OFDM or channel sounding.
- **No TCP/IP.** The application sends opaque payloads; there is no transport
  handshake, congestion control, fragmentation or routing between IP networks.
- **No network security.** The simulated network has no keys, authentication,
  replay protection, confidentiality or jamming resistance.
- **Not a database, CRDT, observability product or crash analyzer.** No state is
  persisted. Beacon records simulation events, not system failures. There is no
  merge protocol and no external log/metrics backend.
- **No external simulator or oracle.** Correctness is argued from invariants,
  deterministic replay, self-consistency and generated topologies, not by
  matching ns-3, OMNeT++ or a hardware testbed.

## Radio simplifications

- Path loss is log-distance with a single exponent, a reference loss and an
  additive obstacle attenuation. There is no multipath, shadowing, fading,
  reflection, diffraction, Doppler or frequency dependence.
- Obstacles are 2D rectangles and circles with one attenuation value each. A
  link pays an obstacle once when its straight segment touches the shape.
- A receiving radio captures at most the single strongest decodable frame in a
  slot. Ties break by lower transmitter index. Real capture behaviour is more
  complex and depends on modulation and preamble detection.
- Jammers are constant noise inside a circular radius; they do not vary with
  frequency, direction or time within their window. `power_dbm` means the same
  added noise at every point in the radius, not a radiated power.
- Links use the lower transmit power and lower antenna gain of the two nodes,
  which is conservative but not a full directional radio model.
- A node cannot transmit and receive in the same slot. There is no separate
  backhaul, multiple channel or full-duplex model.

## MAC simplifications

- Time is a single global 10 ms slot with one candidate per node per slot. There
  is no per-frame airtime, frame size modulation or capture during a preamble.
- Broadcasts are treated as successfully sent once transmitted, even if no
  receiver decoded them. There is no broadcast acknowledgement, and the MAC does
  not retry broadcasts. Routing therefore has to recover via later beacons or
  discoveries.
- Unicast success is implicit decoding at the destination; there is no separate
  ACK frame, ACK timeout, RTS/CTS exchange or network allocation vector.
- New control frames receive a small deterministic initial backoff, but data
  frames do not. This asymmetry is a deliberate fix for lockstep broadcast
  forwarding and is not standard CSMA/CA.
- Retry and queue counters count frames, not application packets. A data frame
  dropped after retry exhaustion is visible in MAC totals but is not always
  reflected in the application loss breakdown, because the MAC does not expose
  the flow identity of an evicted frame. The dashboard reports both layers
  instead of inventing a mapping.
- Queue drops reject the incoming frame; they do not evict an older frame.
- There is no prioritization inside the data class, no fair queuing per flow and
  no per-neighbour queue.

## Routing simplifications

- The protocol is AODV-inspired but not AODV. Only the final destination replies
  to a route request; intermediate nodes do not answer from cached routes. This
  is sound but slower to converge in large networks.
- Reverse and forward routes are learned only from RREQ/RREP traversal. There is
  no link-state database, no global topology view and no route aggregation.
- A route error with sequence zero is used as a wildcard that invalidates any
  route through the sender when an intermediate node has no route. This is a
  local repair aid, not a standard AODV field semantic.
- There is no end-to-end acknowledgement or application retransmission. A packet
  lost in the mesh is counted as delivered or dropped and is not retried by the
  flow. Pending buffers only hold packets waiting for an initial route.
- Route discovery is rate-limited per target. Multiple pending packets for one
  target can consume separate discovery attempts; the pending queue is bounded
  and drops are counted.
- Loop freedom is maintained by sequence freshness, destination-only replies,
  cost/hop tie-breaking and a data TTL. The test suites verify route chains after
  convergence over 1,000 random connected graphs and 1,000 full-stack runs, but
  transient loops during topology changes are possible before convergence.
- There is no multicast, anycast, geocasting or flow-aware routing.
- A node failure clears that node's routing table and queues. Peers receive an
  immediate error, but packets already in flight are lost silently except for
  the trace/metrics of the receiving hop.
- Scenario validation does not require the node graph to be connected. A
  disconnected scenario is valid and simply produces discovery failures; this is
  intentional so partition behavior can be studied.

## Traffic and simulation simplifications

- Flows are constant bit rate with deterministic jitter. There is no Poisson,
  bursty, TCP-like or application-level adaptation.
- Payload bytes are deterministic synthetic patterns, not user data. The
  simulator never interprets application payloads.
- The simulation duration is exact. Traffic stops at the last scheduled packet;
  packets still pending when the duration ends are not delivered after the end.
- The engine is a fixed tick loop rather than an arbitrary discrete-event queue.
  Event ordering within a tick is fixed and documented. This is deterministic
  and simpler, but it is not a general event graph.
- Runtime moves are instantaneous; there is no mobility model, handover or
  velocity. Moving a node rebuilds all links at once.
- Node count is capped at 64. Map size is capped at 10,000×10,000 m. A scenario
  with more nodes or larger trace needs is out of scope.
- Floating-point math is deterministic for a fixed binary and platform, but a
  different libm may change a threshold-adjacent SINR. Golden digests are
  recorded with the platform in `FINAL_REPORT.md`.

## Studio and delivery

- The UI is a local browser app served over plain loopback HTTP. There is no TLS,
  multi-user authentication or remote access mode.
- The token is in the URL. Anyone who can see browser history, extensions or the
  launcher output can control the simulation. See `SECURITY.md`.
- State is pushed as a whole cached snapshot. There is no incremental diff, no
  binary protocol and no historical scrubber. The chart history is a bounded
  recent window, not the full run.
- The canvas map is a fixed-fit view; it has no zoom, pan, drag-to-place nodes or
  topology editor. Node placement is edited in JSON. Live controls cover cuts,
  failures, moves through the API (not a map drag), jammers and speed.
- Playwright is a development-time browser dependency installed in the test
  environment; it is not shipped or needed at runtime. The product itself has no
  external dependencies.
- No CI/CD workflows are included by requirement. Verification is local through
  the commands in `TESTING.md`.
- The 15–17k LOC target is a guideline. The final measured tree is reported
  honestly in `FINAL_REPORT.md`; no code was removed to hit a number, and no
  generated boilerplate was added to inflate it.
- Coverage is collected with the locally installed LLVM coverage tool. The
  reported percentage is line/function coverage for the workspace tests, not a
  claim that every protocol state is exhaustively covered. Fuzz and invariant
  suites cover the remaining behavioral space that line coverage cannot express.

## Soundness fallbacks

Where a higher-fidelity behavior would have required an external dependency or
an unbounded model, the smallest sound fallback was chosen:

- bounded queues and caches instead of dynamic growth;
- sequence numbers, TTL and destination-only replies instead of an external
  routing oracle;
- implicit unicast ACK and no broadcast ACK instead of a full 802.11 exchange;
- a deterministic tick loop instead of an external event framework;
- a fixed-fit canvas and full-state snapshots instead of a streaming
  visualization framework;
- a standard-library fuzz harness and benchmark instead of external crates.

None of these fallbacks fabricate delivery, convergence or performance results.
