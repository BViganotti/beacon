# Design decisions

This is the short record of choices that shaped Beacon and the alternatives that
were rejected. It is not a second protocol spec; see `PROTOCOL.md` for normative
behavior.

## Standard library only

**Decision.** No external crates, no framework, no vendored code.

**Why.** The product is a local workbench and a demonstration that radio,
scheduling, routing, HTTP/SSE, JSON, parsing, fuzzing and benchmarking can be
built and verified with the standard library. It also removes supply-chain and
runtime-download concerns.

**Cost.** More code for JSON, HTTP and test utilities; a whole UI without a
framework; fewer conveniences. The extra code is covered by tests.

## Fixed tick loop instead of an arbitrary event queue

**Decision.** One 10 ms tick with a fixed phase order: events, traffic, routing,
MAC begin, radio, MAC completion, delivery, metrics.

**Why.** MAC contention is naturally slotted. A fixed order makes replays and
trace digests exact and avoids priority ties between events at the same
timestamp. It also bounds same-tick cascades.

**Rejected.** A general priority-queue event loop would allow finer timing but
would make simultaneous transmissions, routing replies and scheduled events
order-sensitive and harder to explain.

## Destination-only AODV-style replies

**Decision.** Only the target answers a route request. Intermediates install
reverse routes but do not answer from cache.

**Why.** Cached intermediate replies are a classic source of stale routes and
loops after topology change. A destination reply always carries the target's
fresh sequence. The cost is slower discovery on long paths, which is acceptable
for the 64-node screen-sized networks Beacon targets.

## Sequence + cost + hop ordering

**Decision.** Accept a route only if it is fresher by serial-number comparison,
or equal-sequence and lower cost, then lower hops.

**Why.** Prevents two paths from oscillating on quality noise. Cost reflects
static link quality; hops break ties. Exact duplicates refresh expiry rather
than replacing the entry.

## Zero-sequence RERR wildcard

**Decision.** When an intermediate has no route for a data packet, it emits a
RERR with sequence zero. Receivers invalidate any route through that sender; a
nonzero sequence only invalidates routes no newer than the error.

**Why.** Without this, a source could keep using a stale route that no
intermediate can forward, creating persistent no-route losses until route
expiry. The wildcard is bounded to the path through the reporter. It is a local
repair aid, not standard AODV.

## Small initial control deferral

**Decision.** New control frames get a deterministic random deferral in
`[0, cw_min)`; data frames do not. Broadcasts are not acknowledged.

**Why.** Symmetric RREQ floods otherwise forward in lockstep, causing repeated
collisions at intermediate nodes. The deferral breaks the lockstep. Data frames
use normal retry backoff only on unicast failure.

**Cost.** Slightly higher control latency and nonstandard MAC behavior; documented
as a simplification.

## Strongest-frame capture

**Decision.** A receiver decodes at most the strongest decodable transmission in
a slot. Other concurrent transmissions contribute interference.

**Why.** Modeling multiple simultaneous successful receptions is physically
misleading. Capture-by-SINR is a compact deterministic approximation of a real
preamble capture effect.

**Rejected.** Delivering all frames above threshold would inflate delivery under
contention; a full PHY simulation is out of scope.

## Bounded everything

**Decision.** Hard limits on nodes, queues, pending routes, tables, caches,
events, jammers, JSON, HTTP, trace and history.

**Why.** Soundness over speed. Saturation must produce counted drops, not growth.
Every parser failure is an error, never a panic or an unbounded allocation.

## Whole-snapshot SSE

**Decision.** Publish a complete bounded state document at roughly 10 Hz; SSE
clients receive the same cached string.

**Why.** Simple, deterministic, easy to inspect and test. No incremental diff
protocol or client-side model merge. At 64 nodes and bounded history it is small
enough for loopback.

**Rejected.** Per-field events or a binary stream would reduce bytes but add
client complexity and failure modes for a local single-user tool.

## Canvas UI without a framework

**Decision.** Original HTML/CSS/JS and a 2D canvas, embedded into the binary.

**Why.** No CDN or build step, total control over the visual language, and the
map is naturally canvas work. Lists, charts and the inspector are plain DOM with
`textContent` for untrusted strings.

**Cost.** Hand-written rendering, hit-testing and animation; tested through
Playwright rather than a component test framework.

## Loopback token in the URL

**Decision.** Random 64-hex token, query parameter or header, UI URL contains it.

**Why.** A browser page can be opened directly and assets can load without a
custom header. Bind loopback, validate Host, reject CORS, never log or expose the
token in state JSON. See `SECURITY.md` for the limits.

## Verification strategy

**Decision.** Invariants, deterministic replay, independent reference formulas,
generated topologies, malformed corpora, a fuzz harness, a benchmark harness and
a real browser test.

**Why.** There is no external packet oracle. Correctness is demonstrated by
properties that must hold across many generated networks, plus exact replay and
independent arithmetic. Golden counters are used sparingly and documented as
platform-sensitive.

## Failure policy

When a higher-fidelity option would require an external dependency or an
unbounded model, Beacon ships the smallest sound fallback, records it in
`LIMITATIONS.md`, and keeps the verification honest. For example, unicast success
is implicit decoding rather than a full ACK frame, and MAC frame drops are
reported separately from application loss rather than guessed into flow causes.

## Scope discipline

Beacon deliberately does not become a database, CRDT, observability backend,
crash analyzer, packet capture tool or real 802.11 stack. Those directions would
add scope without strengthening the mesh workbench. The Studio is the product;
the library and CLI-adjacent launcher exist to run and test it.
