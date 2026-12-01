# Coverage

Collected on macOS arm64 with `cargo-llvm-cov 0.8.7` and the installed LLVM
tools, on the final tree. Two commands were used because the fuzz and benchmark
binaries are harnesses rather than product paths.

## Product workspace

```bash
cargo llvm-cov --workspace --exclude beacon-fuzz --exclude beacon-bench --summary-only
```

| Metric | Covered | Missed | Coverage |
|---|---:|---:|---:|
| Regions | 14,858 | 1,096 | 93.13% |
| Functions | 862 | 76 | 91.90% |
| Lines | 8,865 | 653 | 93.14% |

`beacon-studio/src/server.rs` is the least-covered production file (82.97%
regions, 83.82% lines) because connection-limit, panic-recovery, shutdown and
rare SSE branches are not all exercised in-process.

## Including harnesses

```bash
cargo llvm-cov --workspace --summary-only
```

Including the fuzz and benchmark binaries produces 88.89% line coverage, because
those standalone `main` functions are not run by `cargo test`. That number is
recorded here for transparency, not used as the product coverage claim.

## Interpretation

- Coverage is line/function coverage, not a proof of protocol correctness.
- The behavioral burden is carried by the invariant suites in
  `docs/INVARIANTS.md`, the 1,000-topology runs, the golden trace and fuzzing.
- The fuzz harness and malformed corpora intentionally drive error branches that
  unit tests cannot enumerate.
- Playwright coverage is not included in Rust coverage; it exercises the live
  browser UI and loopback server.
- Re-run the commands on this machine to reproduce; coverage can vary slightly
  with compiler and LLVM version.
