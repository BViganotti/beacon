# Scenario cookbook

Short recipes for common experiments. Each is a starting point; the schema is in
`SCENARIOS.md`, and the eight built-ins are in `examples/`.

## Measure route repair

1. Start with two disjoint paths between the flow endpoints. A line has no
   alternate path, so a cut is a real partition.
2. Add a flow across the mesh with enough time for discovery (`start >= 100`).
3. Schedule `cut_link` and `restore_link` events.
4. Watch **Repairs**, the event trace and the route table:
   - `route_broken` marks invalidation;
   - `route_discovered` marks a fresh path;
   - **Repairs** is cumulative RERR invalidation count, not deliveries.
5. Check that delivery continues only after discovery; do not expect instant
   recovery. The first packets in the gap are counted as losses.

`partition-repair.json` is the reference.

## Force a genuine partition

Cut every disjoint path, or fail an articulation point. Pending discovery then
exhausts its attempts and the loss category is `discovery_failed`. That is a
correct result, not a failed test. Do not add a "fake" repair fallback.

## Study hidden terminals

Place A and C 200 m apart with B between them, and a fourth node D at 300 m from
A. Give A and C simultaneous flows. A distant transmitter can raise noise at B
below its own decode threshold and prevent a weaker frame from decoding. Use
the **SNR** field in link inspection for the static budget and the trace
`collision`/`drop` records for the dynamic result. Raising power is a different
experiment from changing the path-loss exponent.

## Saturate the queues

Use 16 nodes in a dense grid (150–190 m spacing), 8–12 flows at interval 4–10,
and payload 96. Keep the duration short. The dashboard queue gauge shows a
bounded number; **queue drops**, **retry drops** and **expired frames** appear in
MAC metrics. Per-node queue depth never exceeds 48 data + 16 control frames.

## Observe a jammer

Give a jammer a finite active window, place it over a relay, and keep a flow
crossing the area. During the window you should see:
- lower link quality is *not* redrawn (quality is static), but transmissions
  fail with SINR collisions;
- route discovery and repair counters rise;
- delivery resumes after the window ends.
A jammer is constant noise inside its radius, not a directional radio.

## Move a node

Use a `move_node` event. The simulator rebuilds all link budgets, tells both
endpoints of removed links, and routing rediscovers. A move that breaks every
path is a partition. A move that keeps at least one link can be repaired without
a reset. `moving-relay.json` demonstrates the latter.

## Compare seeds honestly

Run the same scenario twice with the same seed; summaries, trace digests and
snapshots must match. Change only the seed to get different traffic jitter, payload
bytes and MAC deferrals. Do not compare runs with different durations or flow
windows and call the difference a protocol effect.

## Inspect a route table

Click a node. The inspector fetches `/api/routes?node=N` and shows destination,
next hop, hops, cost, sequence and expiry. A selected node is refreshed about
once a second while the simulation runs. If the table is empty, wait for a
beacon or generate traffic; a freshly reset node has no routes.

## Export and re-import

`GET /api/scenario` returns a self-contained document, including every default
the simulator is using. Save it, edit a value, upload with **Open JSON**, and the
same seed reproduces the same initial topology and schedules. The running
simulation is replaced; nothing is written to disk by the server.

## Add a scenario as a built-in

1. Add the JSON file under `examples/`.
2. Add it to `BUILTIN_DOCS` in `crates/beacon-sim/src/scenario.rs` with a stable
   key.
3. Add the key to the built-in acceptance loop.
4. Update the tables in `README.md`, `examples/README.md` and
   `docs/SCENARIOS.md`.
5. Run `cargo test -p beacon-sim`; the scenario is parsed, validated, round-
   tripped and simulated by the acceptance suite.
