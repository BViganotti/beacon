# Glossary

**Backoff** — deterministic deferral before a MAC attempt. It doubles on unicast
failure up to a cap and resets on success.

**Capture** — selection of at most one decodable frame per receiver per slot,
choosing the strongest SINR. Ties go to the lower transmitter index.

**Control frame** — RREQ, RREP, RERR or hello. It has priority over data in the
MAC queue and is subject to a small initial deferral.

**Cost** — accumulated routing metric derived from link quality; lower is better.
A perfect link costs 100, a marginal link up to 2,000.

**Delivery ratio** — delivered application packets divided by offered packets.
Duplicates are excluded from both and counted separately.

**Discovery** — route request/reply exchange that installs a forward route.

**Duplicate suppression** — two layers: MAC remembers `(source, frame id)` for a
short time; routing remembers `(origin, flow, sequence)` at the destination.

**ETX-like** — the route cost is inspired by expected transmission count but is
computed directly from static link quality, not measured retransmissions.

**Flow** — a constant-bit-rate application stream identified by source,
destination, start/end ticks, interval and payload size.

**Hello** — periodic neighbour beacon. It updates liveness but does not carry a
route table.

**Hop limit / TTL** — bounded forwarding budget for RREQ and data. A packet that
exhausts it is dropped and counted.

**Jammer** — a time-windowed noise source adding a constant interference power
inside a circular radius.

**Link** — an unordered pair of nodes with a static budget: distance, path loss,
obstacle loss, received power, SNR, margin, quality and usability.

**Loop freedom** — after convergence, following next hops from a node with a
route to a target must reach that target without revisiting a node. Data also
carries a TTL safety net.

**MAC** — the slotted medium-access layer owning queues, backoff, retries and
frame duplicate state.

**Node** — a radio-equipped station with an id, position, power and gain. Up to
64 per scenario.

**Offered** — an application packet emitted by a traffic flow and submitted to
routing.

**Pending** — an application packet buffered while the source has no route. It
is bounded and retried a limited number of times.

**Quality** — logistic mapping of SNR margin to `[0, 1]`, 0.5 at the decode edge.
Used for colour and routing cost, not for the slot-level decode decision.

**RERR** — route error listing unreachable destinations. A zero sequence is a
local-repair wildcard that clears any route through the sender.

**RREP** — route reply from the target. Only the target replies; intermediate
nodes do not answer from cached routes.

**RREQ** — flooded route request with origin sequence, request id, hop limit and
cost.

**SINR** — signal-to-interference-plus-noise ratio in dB, computed per receiver
and slot from the intended signal, all other concurrent transmissions and active
jammers.

**Slot / tick** — one simulation step of 10 ms. MAC allows at most one candidate
transmission per node per slot.

**Snapshot** — bounded immutable projection of the simulation for the Studio.

**Trace digest** — FNV-1a over every trace record ever produced, including records
evicted from the display ring. Same seed and scenario must produce the same digest.

**Usable** — a link passing the static margin, quality, range, power and cut
checks. Actual delivery additionally depends on per-slot SINR.

**Wildcard RERR** — a route error with sequence zero, emitted when a packet
reaches a node without a route; it tells the upstream path to rediscover.
