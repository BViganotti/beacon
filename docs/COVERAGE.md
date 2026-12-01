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
| Regions | 9,498 | 655 | 93.10% |
| Functions | 938 | 76 | 91.90% |
| Lines | 15,950 | 1,131 | 92.91% |

Representative per-file line coverage:

| File | Lines | Missed | Coverage |
|---|---:|---:|---:|
| `beacon-json/src/parser.rs` | 687 | 23 | 96.65% |
| `beacon-json/src/writer.rs` | 309 | 7 | 97.73% |
| `beacon-radio/src/topology.rs` | 623 | 34 | 94.54% |
| `beacon-radio/src/model.rs` | 433 | 22 | 94.92% |
| `beacon-mac/src/scheduler.rs` | 923 | 75 | 91.87% |
| `beacon-route/src/node.rs` | 1,162 | 63 | 94.58% |
| `beacon-route/src/codec.rs` | 645 | 16 | 97.52% |
| `beacon-sim/src/engine.rs` | 1,483 | 125 | 91.57% |
| `beacon-sim/src/scenario.rs` | 2,041 | 199 | 90.25% |
| `beacon-studio/src/http.rs` | 707 | 54 | 92.36% |
| `beacon-studio/src/server.rs` | 1,290 | 224 | 82.64% |
| `beacon-studio/src/api.rs` | 1,122 | 72 | 93.58% |

`beacon-studio/src/server.rs` is the least-covered production file because
connection-limit, panic-recovery, shutdown and rare SSE branches are not all
exercised in-process.

## Including harnesses

```bash
cargo llvm-cov --workspace --summary-only
```

Including the fuzz and benchmark binaries produces 89.23% line coverage, because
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
