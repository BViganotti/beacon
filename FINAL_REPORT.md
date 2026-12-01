# Final report

Date: 2026-12-01
Repository: <https://github.com/BViganotti/beacon>
Branch: `master`
Platform: macOS arm64, Rust stable 1.99.1

## Status

Beacon is complete for the v1 scope described in `PLAN.md` and audited against
`REQUIREMENTS.md`. It builds and tests with the Rust standard library only, runs
a live browser Studio from an embedded loopback server, and includes the
documentation, examples, fuzz harness, benchmark harness and Playwright browser
test required by the Definition of Done.

## Delivery checklist

| Definition of Done | Result |
|---|---|
| `cargo build --release` with zero warnings | Pass, workspace build, 0 warnings |
| `cargo test` and `cargo test --release` | Pass, 316 tests each |
| PLAN acceptance tests | Pass, see below |
| 1,000 malformed inputs fail cleanly | Pass across scenario, JSON, route and HTTP corpora |
| Browser Studio demo works via Playwright | Pass, UI cut → repair → inspector |
| README, docs, CHANGELOG, LICENSE, LIMITATIONS, FINAL_REPORT | Present |
| FINAL_REPORT lists LOC, commits, tests, coverage, benchmarks, gaps | This file |
| Repo committed and pushed, or PUSH.md | Pushed to public GitHub remote |
| No external crate, no CI, no CLI-only product | Confirmed; product is the browser Studio |

## Lines of code

Measured tracked text, including tests and documentation. `target/` and the
binary screenshot are excluded.

| Area | Lines |
|---|---:|
| Rust source under `crates/*/src` (including inline unit tests) | 14,286 |
| Rust integration tests under `crates/*/tests` | 3,789 |
| Fuzz and benchmark harnesses | 625 |
| Studio HTML/CSS/JS/SVG assets | 2,728 |
| Playwright Python E2E | 205 |
| Example scenario JSON | 375 |
| Project and reference documentation | 2,494 |
| **Unique tracked total** (deduplicating category overlaps) | **24,006** |

The PLAN target was 15–17k. The implementation exceeds it by roughly 7k lines.
That overrun is tests, the original browser UI, two harnesses, eight scenarios
and documentation, not generated boilerplate. The product Rust excluding the
separate integration-test directory is 14,286 lines; the rest is verification and
user-facing material. No code was removed to hit a number and no filler was
added to inflate one. This is a documented miss of the soft budget.

## Commits

The repository history contains 94 commits at the time validation was captured
and more final documentation commits follow; the final pushed count is reported
by `git log --oneline | wc -l` and is at or above the required 90, targeting 100.
Commit messages describe vertical slices: core limits, each radio stage, MAC
queue/backoff/scheduler, route table/codec/node, simulation pieces, Studio,
UI, hardening, docs and examples. Every slice was built and tested at its
boundary.

The remote was created as public `BViganotti/beacon` and pushed in batches
during development. See the repository URL above.

## Tests

Command: `cargo test --workspace` (debug) and
`cargo test --workspace --release`. Both pass.

| Suite | Result |
|---|---:|
| Executed test functions (debug) | 316 |
| Executed test functions (release) | 316 |
| Failing / ignored | 0 / 0 |
| Test binaries | 41 |
| Workspace build warnings | 0 |

Major acceptance evidence:

- Ideal four-node line: 49 offered, 49 delivered, 0 drops, 0 duplicates, 0
  repairs; golden trace digest and exact counters are locked.
- All eight built-ins finish, offer traffic and deliver more than half; most
  deliver above 90%.
- 1,000 routing-mesh random connected topologies deliver once, loop-free, within
  hop limits.
- 1,000 full radio/MAC/route random chains deliver at least 80% with no
  duplicate delivery and no post-convergence route loops.
- 1,000 malformed scenario documents, 1,000 random scenario documents, 1,000
  malformed JSON documents, 1,000 mutated route packets, 1,000 random route
  packets, 1,000 random HTTP requests and 1,000 structured malformed requests
  all fail or validate cleanly under panic capture.
- Queue saturation: every per-node MAC queue stays at or below 64; aggregate is
  bounded by nodes × 64; drops are counted.
- Same-seed runs match summaries, snapshot fields, recent packets, transmissions
  and trace digest; different seeds differ.
- Playwright: scenario replacement, pause, Space resume/pause, one-tick step,
  UI link cut → repair counter, node route table, no browser errors.

Details and test names are in `docs/TESTING.md` and `docs/INVARIANTS.md`.

## Fuzz

Command:

```bash
cargo run --release -p beacon-fuzz -- --iterations 20000
```

Result:

```
beacon-fuzz: 20000 iterations, seed 3198206174, target All
beacon-fuzz: 20000 cases completed, 0 panics
```

Targets: JSON, scenario, route codec, HTTP parser and MAC scheduler. Each case
runs under `catch_unwind`; accepted packets must re-encode identically, accepted
JSON must round-trip, and accepted scenarios must validate. The fixed 1,000-case
corpora in the test suite complement the fuzzer.

## Coverage

`cargo llvm-cov --workspace --exclude beacon-fuzz --exclude beacon-bench --summary-only`
on this machine:

| Metric | Covered | Missed | Coverage |
|---|---:|---:|---:|
| Regions | 9,498 | 655 | 93.10% |
| Functions | 938 | 76 | 91.90% |
| Lines | 15,950 | 1,131 | 92.91% |

Including the fuzz and benchmark binaries (whose `main` functions are not run by
tests) gives 89.23% line coverage. Per-file details and limitations are in
`docs/COVERAGE.md`. Coverage is not a substitute for the invariant suites.

## Benchmarks

Command: `cargo run --release -p beacon-bench`. Machine: macOS arm64, single
process/thread, release, warm-up excluded. Full table and interpretation are in
`docs/BENCHMARKS.md`.

| Benchmark | Unit | ns/unit | Units/s |
|---|---|---:|---:|
| radio path loss | call | 3.6 | 276,054,050 |
| radio SINR | call | 14.4 | 69,554,331 |
| 64-node link graph | build | 261,364.2 | 3,826 |
| JSON parse crossroads | document | 16,365.4 | 61,105 |
| JSON write crossroads | document | 18,951.7 | 52,766 |
| scenario parse + validate | document | 23,992.5 | 41,680 |
| route packet encode | packet | 71.4 | 14,013,715 |
| route packet decode | packet | 39.5 | 25,319,794 |
| route table insert | insert | 34.6 | 28,940,210 |
| route table lookup | lookup | 1.4 | 738,120,958 |
| HTTP request parse | request | 649.2 | 1,540,476 |
| MAC slot, 64 nodes | slot | 10,564.6 | 94,655 |
| simulation tick, 4-node line | tick | 415.4 | 2,407,531 |
| simulation tick, 12-node crossroads | tick | 1,617.8 | 618,109 |

These are point measurements, not confidence-bounded results. The Studio steps
at 50 ticks/s by default intentionally, not because the engine requires it.

## Browser Studio

Verified by `python3 tests/e2e/studio.py` with Chromium:

- launcher prints a tokenized loopback URL and does not read terminal input;
- SSE state, map, lists and trace populate;
- scenario select loads `partition-repair` and returns to `crossroads`;
- pause freezes, Space resumes/pauses, Step advances one tick;
- cutting link 0–1 through the UI causes repairs and continued delivery;
- node inspector loads a route table;
- no page or console errors;
- screenshot: `docs/screenshot.png`.

## Product surface

- Eight built-in scenarios: line, crossroads, partition-repair, obstacle-course,
  dense-grid, jammer, star, moving-relay.
- Map with walls, jammers, quality-coloured links, queue arcs, failed nodes,
  packet animations, delivery pulses and selection.
- Metrics, throughput/latency/loss charts, link/node/flow lists, route inspector,
  event trace and failure controls.
- HTTP/SSE API documented in `docs/API.md`, with token auth, Host validation,
  CSP, bounded parsing and trace endpoint.

## Gaps and known limitations

1. **Simplified models.** The radio is log-distance with 2D obstacles, not a
   physical layer. The MAC is slotted with implicit unicast acknowledgement and
   no broadcast acknowledgement, RTS/CTS or 802.11 frames. Routing is
   destination-only AODV-style, not a full standard implementation. See
   `LIMITATIONS.md` for the complete list.
2. **No end-to-end retransmission.** A data packet lost inside the mesh is
   counted but not retried by its flow. MAC frame drops and application losses
   are reported at their respective layers rather than mapped by guesswork.
3. **Transient loops.** Loop freedom is asserted after convergence. A rapid
   topology change can leave stale routes temporarily; TTL bounds forwarding and
   RERR/local repair remove them.
4. **Coverage gap in the server.** `beacon-studio/src/server.rs` is the least
   covered production file (82.64% lines); connection-limit, panic-recovery and
   rare SSE branches are not all exercised in-process.
5. **Golden platform sensitivity.** The golden trace digest was measured on
   macOS arm64. A different libm may round a threshold-adjacent SINR differently.
   Replay equality within a build remains valid; the digest is a platform-tagged
   golden.
6. **No persistence.** No database, saved run, trace export file or settings.
   Scenario export is a JSON response; the operator chooses where to save it.
7. **No remote/multi-user mode.** Loopback only, single token, plain HTTP. This is
   by design and documented in `SECURITY.md`.
8. **LOC over target.** 24,006 tracked lines vs the 15–17k soft target. The
   excess is tests, UI, harnesses and documentation; see the LOC section.
9. **Playwright scope.** Chromium headless only; no Firefox/WebKit matrix.
10. **No CI/CD.** Verification is local by requirement.

No convergence, delivery, fuzz or benchmark result in this report is fabricated.
Every number comes from a command recorded here or in the linked document.

## Reproduce

```bash
cargo build --workspace --release
cargo test --workspace
cargo test --workspace --release
cargo run --release -p beacon-fuzz -- --iterations 20000
cargo run --release -p beacon-bench
cargo llvm-cov --workspace --exclude beacon-fuzz --exclude beacon-bench --summary-only
cargo build --release -p beacon-app
python3 tests/e2e/studio.py
```

Launch the product with:

```bash
cargo run --release -p beacon-app
```

## License

MIT. See `LICENSE`.
