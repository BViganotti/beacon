# Fuzz harness

`beacon-fuzz` is a deterministic, standard-library-only mutation fuzzer. It is
not a replacement for a coverage-guided engine; it is a reproducible hardening
gate that runs anywhere the workspace builds.

## Run

```bash
cargo run --release -p beacon-fuzz -- --iterations 20000
cargo run --release -p beacon-fuzz -- --iterations 5000 --target scenario
cargo run --release -p beacon-fuzz -- --iterations 5000 --target route --seed 7
```

Targets: `json`, `scenario`, `route`, `http`, `mac`, `all`.
Default: 20,000 iterations, seed `3198206174`, all targets.

## What it checks

- **JSON** — random bytes and mutations of valid documents; accepted values must
  serialize and reparse identically.
- **Scenario** — mutated and random documents; accepted scenarios must pass
  validation. This catches panic paths in nested references, numeric ranges and
  array limits.
- **Route** — mutated and random binary packets; accepted packets must validate,
  re-encode and decode to the same value.
- **HTTP** — random request bytes and mutated valid requests through the bounded
  parser. It does not open sockets.
- **MAC** — a 50-slot, 8-node scheduler run with random payload sizes and random
  success outcomes; total pending frames must stay within the bound.

Every call runs under `catch_unwind`. A panic is printed with the iteration and
seed, and the process exits with status 1 after at most five failures. This means
a panic is a real failure rather than a crash that ends the run silently.

The harness is deterministic: rerunning the same iteration count and seed
replays the same corpus. It uses `beacon_core::rng::Rng` and no OS randomness.

## Measured result

On macOS arm64, 5,000 iterations of the combined targets completed with zero
panics. The complete final run is recorded in `FINAL_REPORT.md`.

## Limitations

- No coverage feedback or corpus minimization.
- No multi-process timeout watchdog; an infinite loop would stall the process.
- The HTTP target exercises the parser only, not the network server.
- The MAC target is a state-machine stress test, not a radio fuzzer.

The malformed-input tests in `crates/beacon-sim/tests/malformed.rs`,
`crates/beacon-route/tests/malformed.rs` and
`crates/beacon-studio/tests/malformed_http.rs` complement the fuzzer with fixed
1,000-case corpora that run under `cargo test`.
