# Protocol

This document describes the simplified radio, MAC and routing rules Beacon
actually executes. It is normative for the simulator, not a claim of 802.11 or
AODV conformance. `LIMITATIONS.md` lists the deliberate gaps.

## Time and units

- One tick is 10 ms of simulated time.
- Positions and distances are metres.
- Powers are dBm, gains dBi, losses dB.
- The simulation is slotted: every tick is one candidate transmission slot.

## Radio

### Path loss

At distance `d` and reference distance `d0`, with exponent `n`:

```
loss(d) = ref_loss + 10 * n * log10(max(d, d0) / d0) + obstacle_loss
```

Defaults: `ref_loss = 40 dB` at `d0 = 1 m`, `n = 3.0`, noise floor
`-96 dBm`, SINR threshold `6 dB`, transmit power `20 dBm`, antenna gain `0 dBi`.
Clear-line range is therefore about 215 m; scenarios may raise power or lower
loss.

Received power is:

```
rx = tx_power + 2 * antenna_gain - loss
snr = rx - noise_floor
margin = snr - sinr_threshold
```

A link is statically usable when `margin >= 0`, quality is at least the
configured minimum, distance is below `max_range_m`, both nodes are powered and
the link is not manually cut.

Quality maps margin with a logistic curve centred on the decode edge:

```
quality = 1 / (1 + exp(-margin / 4))
```

Quality is used for link colouring and routing cost, never as a substitute for
the per-slot SINR test.

### Obstacles

Obstacles are axis-aligned rectangles or circles with a fixed attenuation in
`0..=200 dB`. A link pays an obstacle's attenuation once if the straight segment
between endpoints touches the shape. Multiple obstacles accumulate, capped at
200 dB. Obstacles are static for the life of a scenario.

### Interference and capture

For one slot, transmitters are the nodes whose MAC moved a frame into flight.
For a receiver `r` and intended transmitter `s`:

```
signal = rx_power(s -> r)
interference = sum(mW(rx_power(other -> r))) + sum(jammer mW)
sinr_db = 10 * log10(signal_mW / (noise_mW + interference_mW))
```

A transmission is decodable at `r` when the link is usable, `r` is not itself
transmitting, and `sinr_db >= sinr_threshold`. A receiver captures at most the
single strongest decodable transmission in a slot; ties break by lower
transmitter index. Jammers add a constant noise power inside their radius while
their active window contains the tick. Jammer power is not frequency selective.

This model exposes hidden terminals naturally: a distant transmitter below the
decode threshold still contributes interference to a nearer link.

### Link cost

Routing cost for a usable link is:

```
cost = clamp(ceil(100 / clamp(quality, 0.05, 1.0)), 100, 2000)
```

A perfect link costs 100; a marginal link costs up to 2,000. The simulator uses
the static quality. Interference can still drop a packet during a specific slot.

## MAC

Each node has two FIFO queues:

- control capacity 16 (RREQ, RREP, RERR, hello),
- data capacity 48.

Control frames are always selected before data. Frames have a 200-tick lifetime.
A new control frame gets a deterministic initial deferral in
`[0, cw_min)` to break lockstep broadcast forwarding. On a failed unicast the
node doubles its contention window from `cw_min = 4` to `cw_max = 64` and waits
`1..=window` slots. On success the window resets. A frame is attempted at most
`max_retries = 5` times, then dropped.

At `begin_slot`, each powered node that is not deferring and has no frame in
flight moves one frame to flight. All in-flight transmissions are evaluated
together. Broadcasts are accepted as soon as transmitted and are never retried;
this avoids an acknowledgement storm and is a deliberate simplification.
Unicast is acknowledged implicitly by decoding at the destination.

Each receiver keeps a bounded duplicate cache keyed by `(source, frame id)` with
a 300-tick lifetime. A duplicate is ignored before routing sees it.

## Routing

Beacon uses a destination-only variant of AODV. Nodes maintain:

- a route table: destination, next hop, hops, cost, sequence, expiry, state;
- neighbours learned from any decoded packet (normally hellos);
- pending application packets awaiting a route;
- bounded seen-request, seen-error and delivered-sequence caches;
- monotonic origin, hello, request and error sequence counters.

### Messages

| Message | Purpose | Addressing |
|---|---|---|
| `RREQ` | find a target | broadcast, bounded hop limit |
| `RREP` | answer an RREQ | unicast along reverse routes |
| `RERR` | report unreachable destinations | broadcast, bounded propagation |
| `HELLO` | prove a neighbour is alive | broadcast |
| `DATA` | application packet | unicast next hop |

All fields are big-endian. Packet and payload lengths are checked before any
read; a decoded packet is validated and must re-encode cleanly. RERR carries at
most 64 destinations.

### Route discovery

Origin `S` wants target `D` and has no route:

1. `S` increments its origin sequence, allocates a request id, and broadcasts
   `RREQ {origin:S, target:D, origin_seq, id, hop_limit:12, hops:0, cost:0}`.
2. Each receiver suppresses `(origin,id)` duplicates, installs/refreshes a
   reverse route to `S` through the previous hop, and forwards with
   `hop_limit-1`, `hops+1`, `cost+link_cost`.
3. Only `D` replies. `D` clears duplicate state as usual, increments its own
   sequence, installs a reverse route to `S`, and unicasts
   `RREP {origin:S, target:D, target_seq, id, hops:0, cost:0}` to the previous
   hop.
4. Every forwarder installs a route to `D` through the previous hop, then
   forwards toward `S` using its reverse route. Hop count and cost increase by
   one link.
5. `S` installs the route, releases pending packets for `D` (up to eight per
   tick), and records a discovery event.

Destination-only replies keep route information trustworthy at the cost of
slower discovery in very large networks.

### Route selection

A candidate replaces an existing entry when one of these holds:

1. the existing entry is expired or broken;
2. the candidate sequence is newer in serial-number arithmetic;
3. the sequence is equal and the cost, then hop count, is lower.

Exact duplicates refresh expiry. Older or worse candidates are ignored. This
prevents two-path oscillation and stale routes from winning. A route whose next
hop is the destination itself is valid and common.

Routes refresh on use and expire after `route_lifetime = 1000` ticks. Hellos are
sent every 40 ticks plus a small deterministic per-node jitter and a rotating
offset. A neighbour missing for 200 ticks is declared down.

### Repair

A link or node failure immediately notifies both routing endpoints. The node
removes every route whose next hop is the failed neighbour and broadcasts an
`RERR` listing `(destination, last sequence)`. Receivers invalidate routes
through the sender when their sequence is not newer than the error. A sequence
of zero means "no freshness information" and invalidates any route through the
sender; this is how a packet that reaches a node without a route teaches the
upstream path to rediscover. Errors propagate once, bounded by hop limit.

Pending packets retry discovery every 20 ticks, at most three attempts, then
fail with a counted reason. A source never pretends a lost packet was delivered.

### Data forwarding

Data carries origin, destination, flow index, sequence, TTL, hop count, creation
tick and payload. The origin sets TTL to 12 and hop count to 1. Each forwarding
step decrements TTL and increments hops. A node that is not the target and has no
route drops the packet, emits a RERR for the target and records `no_route`.
Immediate back-forwarding is rejected as `loop`. The destination suppresses
`(origin, flow, sequence)` duplicates and records delivery latency from the
creation tick.

Delivery reliability is not end-to-end retransmission. A packet lost inside the
mesh is visible in metrics and the trace, but the application flow does not
retransmit it.

## Metrics

Application metrics count offered packets, delivered packets, bytes, duplicates
and losses by cause. Latency is measured in ticks from origin creation to
destination delivery and reported in milliseconds. Chart samples include:

- window offered/delivered/dropped counts;
- throughput in packets per second, based on actual elapsed ticks;
- window mean and p95 latency;
- total queue depth, active links and mean link quality.

MAC and routing counters are reported separately: attempts, successes, failures,
retry/expiry/queue drops, RREQ/RREP/RERR counts, discoveries, repairs, expirations
and pending releases. No counter is inferred from a model; each is incremented
where the event happens.

## Trace

A bounded trace ring records traffic, enqueue, attempts, receptions, collisions,
routing messages, repairs, deliveries and drops with tick, source, destination,
static detail and one numeric value. An FNV-1a digest covers every record ever
pushed, including evicted records. Equal seeds must produce equal digests.
