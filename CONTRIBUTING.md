# Contributing

Beacon is a standard-library-only Rust workspace. Contributions should preserve
that property and the determinism/bounded-memory guarantees.

## Ground rules

- No external crates, vendored code, runtime downloads or remote assets.
- No CI workflows are added by project requirement.
- Do not fake convergence, delivery, coverage or benchmark results.
- Every parser gets hard limits and a malformed-input test.
- Every queue and cache has a bound and a saturated test where practical.
- Simulation randomness comes from the seeded RNG; no `SystemTime` in the
  simulation path.
- Commit at a green build/test boundary and describe the vertical slice.

## Local loop

```bash
cargo fmt --all
cargo test --workspace
cargo test --workspace --release
cargo run --release -p beacon-fuzz -- --iterations 5000
cargo run --release -p beacon-bench
python3 tests/e2e/studio.py
```

There is no formatter configuration beyond rustfmt defaults; run `cargo fmt`
before a commit that changes Rust code.

## Where to change what

| Change | Crate |
|---|---|
| ids, bounds, RNG, generic stats | `beacon-core` |
| JSON syntax/value behavior | `beacon-json` |
| propagation, obstacles, SINR, topology | `beacon-radio` |
| frames, queues, backoff, slots | `beacon-mac` |
| messages, tables, discovery, repair | `beacon-route` |
| scenarios, engine, traffic, metrics, traces | `beacon-sim` |
| HTTP/SSE, auth, API projections, assets | `beacon-studio` |
| launcher and flags | `beacon-app` |

Add tests next to the logic (`#[cfg(test)]`) for unit behavior and in
`crates/*/tests/` for cross-module or property suites. The simulator acceptance
tests live in `crates/beacon-sim/tests/`.

## Adding a built-in topology

1. Add `examples/<key>.json` strictly using the schema in `SCENARIOS.md`.
2. Add the key and `include_str!` to `BUILTIN_DOCS` in
   `crates/beacon-sim/src/scenario.rs`.
3. Add the key to the built-in acceptance loop.
4. Update `README.md`, `examples/README.md` and `docs/SCENARIOS.md`.
5. Run `cargo test -p beacon-sim`; the parser, round-trip and engine acceptance
   cover it.

Ensure the topology is actually connected if the scenario claims delivery. A
line with no alternate path is a valid partition test, not a repair test.

## Modifying protocol behavior

- Update `docs/PROTOCOL.md` and `LIMITATIONS.md` in the same change.
- Preserve or deliberately update the golden replay values in
  `crates/beacon-sim/tests/golden.rs`. Do not loosen a golden to hide a
  regression; explain why the trace changes.
- Re-run the 1,000-topology tests and loop-freedom checks.
- Re-run the fuzz suite and, if a parser changed, add a fixed regression test.
- Re-run Playwright if Studio behavior changed.

## Performance changes

Measure before and after with `cargo run --release -p beacon-bench`. Report the
actual machine and units. Do not cite a speedup without a repeatable command.
Correctness, determinism and bounded memory take priority over throughput.

## Commits and pushes

Use focused commit messages. The full project history demonstrates vertical
slices. Push to the configured remote when available; do not add generated CI
configuration.

If a change is blocked by a missing external tool (for example Playwright), ship
the sound fallback, document it in `LIMITATIONS.md`, and record the gap in
`FINAL_REPORT.md`. Never fabricate the missing verification.

## Security reports

See `docs/SECURITY.md`. The Studio is a local single-user tool; do not treat its
token or loopback port as a public service boundary.
