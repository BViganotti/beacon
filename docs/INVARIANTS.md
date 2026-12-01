# Invariants

Beacon's tests are built around a small set of invariants. This file explains
what each one means and where it is enforced. Passing a test is evidence for the
setup it exercises, not a proof for every possible network.

## 1. Ideal delivery

**Statement.** With clean, sufficiently strong links, enough airtime and no
failures, every offered application packet is delivered exactly once, and route
maintenance does not invent repairs.

**Enforced by**
- `crates/beacon-sim/tests/acceptance.rs::line_delivers_every_packet_without_duplicates`;
- `crates/beacon-sim/tests/golden.rs::line_scenario_matches_golden_counters`;
- the line built-in in the built-ins acceptance loop.

Every packet in that scenario is counted at the origin and destination, with a
zero duplicate count and zero RERR/repair count.

## 2. No duplicate delivery

**Statement.** A data packet identified by `(origin, flow, sequence)` is handed
to the application at most once at its target. Frames retransmitted by the MAC
are suppressed at the receiver cache, and data duplicates are suppressed again at
the routing target.

**Enforced by**
- MAC duplicate-cache unit and property tests;
- route destination duplicate tests;
- `summary.duplicates == 0` in the 1,000 full-stack convergences and the
  built-ins;
- route mesh harness delivery counts.

A duplicate is counted separately from an application loss; it is never silently
treated as a drop or delivery.

## 3. Loop freedom after convergence

**Statement.** After routes settle, following next hops from any node with a
route to a target terminates at that target without revisiting a node. Data also
carries a hop budget and immediate back-forwarding is rejected, so a transient
stale route cannot circulate forever.

**Enforced by**
- `crates/beacon-route/tests/mesh.rs::one_thousand_random_topologies_converge_to_loop_free_routes`
  (1,000 connected graphs, delivery and chain walk);
- `crates/beacon-sim/tests/convergence.rs::one_thousand_full_sim_topologies_deliver_and_stay_loop_free`
  (1,000 full radio/MAC/route runs, route-chain walk);
- node duplicate and TTL unit tests.

## 4. Convergence and repair

**Statement.** Connected nodes discover routes; cutting a link invalidates routes
through it and triggers rediscovery; an alternate path is used when one exists.
A genuinely disconnected topology reports discovery failures rather than a fake
delivery.

**Enforced by**
- partition-repair acceptance and runtime cut/restore;
- route mesh alternate-path repair;
- scheduled cut/restore and fail/restore event tests;
- disconnected-target discovery-failure test;
- RERR wildcard and sequence table tests.

## 5. Bounded queues and caches

**Statement.** No queue grows without limit. At saturation, frames are rejected or
dropped and counted; no packet storm or unbounded allocation occurs.

**Enforced by**
- MAC queue capacity tests and 3,000-tick saturated scheduler property;
- 10,000-call duplicate-cache capacity test;
- dense-grid queue bound test;
- saturation test with 16 nodes and 12 fast flows;
- bounded HTTP/JSON/scenario parsers and fuzz corpora.

The dashboard reports aggregate and per-node queue depth. Aggregate depth can be
`nodes × 64`, not 64; per-node depth is the bounded quantity.

## 6. Determinism and replay

**Statement.** The same scenario and seed produce the same packet sequence,
summaries, chart history and trace digest. Different seeds produce different
traffic and MAC decisions.

**Enforced by**
- acceptance `deterministic_runs_match_exactly` and `different_seeds…`;
- golden replay equality of snapshots and digest;
- full-stack 1,000-topology route chains (same deterministic corpus);
- fuzz harness deterministic seeds.

There is no OS randomness in the simulation. The token uses `/dev/urandom` but is
outside the simulation.

## 7. Parser totality

**Statement.** Every parser either returns a valid value or a located error for
any bounded byte string. It never panics, overflows, or allocates unbounded
memory.

**Enforced by**
- JSON parser truncation, depth, size, random and mutation corpora;
- scenario 1,000 malformed + 1,000 random documents;
- route 1,000 mutations + 1,000 random packets + every truncation;
- HTTP 1,000 random + 1,000 structured malformed requests;
- fuzz harness under `catch_unwind`;
- limits in `beacon-core`.

## 8. Reproducible failure injection

**Statement.** Cutting a link, failing a node or moving one immediately updates
the radio graph and informs routing. Restarting a node clears stale routing and
queue state.

**Enforced by**
- runtime operations tests, scheduled event tests, and Studio command tests;
- Playwright UI cut → repair flow;
- `RouteNode::reset_state` unit test;
- snapshot tests confirming moved positions are reflected.

## 9. Honest metrics

**Statement.** Offered, delivered, duplicates, losses by cause, MAC and route
counters are incremented where events occur. A loss is never counted as a
delivery; a pending packet at scenario end is not delivered after the run.

**Enforced by**
- metric accounting unit tests;
- MAC attempt accounting property (`attempts == successes + failures`);
- delivery/loss assertions in acceptance;
- snapshot privacy and history monotonicity tests.

## 10. Loopback-only, tokenized Studio

**Statement.** The Studio is reachable only on loopback, rejects non-loopback
Host headers, requires the token for state/control, escapes scenario strings in
the DOM and makes no remote requests.

**Enforced by**
- HTTP auth and Host tests;
- malformed HTTP fuzz tests;
- CSP and asset tests;
- Playwright page error capture;
- `docs/SECURITY.md` threat model.

## Where an invariant is not claimed

- Transient loops during rapid topology changes are possible until convergence;
  only post-convergence chains and TTL-bounded forwarding are asserted.
- A disconnected scenario is valid. Discovery failure is the expected result.
- MAC frame drops and application losses are different layers. Beacon reports
  both instead of pretending every frame drop maps to a known flow.
- Golden digests depend on the recorded floating-point platform; replay equality
  is platform-independent within the same build environment.
