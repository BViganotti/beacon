# Measured benchmarks

Command:

```bash
cargo run --release -p beacon-bench
```

Machine: macOS arm64 (Apple Silicon), Rust stable 1.99.1, single process, single
thread, release profile. The harness warms up each row and then runs one timed
loop. Units are semantic operations, not loop iterations.

| Benchmark | Unit | ns / unit | Units / second | Total ms |
|---|---|---:|---:|---:|
| radio path loss | call | 3.6 | 276,054,050 | 7.2 |
| radio SINR | call | 14.4 | 69,554,331 | 14.4 |
| 64-node link graph | build | 261,364.2 | 3,826 | 26.1 |
| JSON parse `crossroads` | document | 16,365.4 | 61,105 | 81.8 |
| JSON write `crossroads` | document | 18,951.7 | 52,766 | 94.8 |
| scenario parse + validate | document | 23,992.5 | 41,680 | 48.0 |
| route packet encode | packet | 71.4 | 14,013,715 | 71.4 |
| route packet decode | packet | 39.5 | 25,319,794 | 39.5 |
| route table insert | insert | 34.6 | 28,940,210 | 17.3 |
| route table lookup | lookup | 1.4 | 738,120,958 | 2.7 |
| HTTP request parse | request | 649.2 | 1,540,476 | 324.6 |
| MAC slot, 64 nodes | slot | 10,564.6 | 94,655 | 1,352.3 |
| simulation tick, 4-node line | tick | 415.4 | 2,407,531 | 13.3 |
| simulation tick, 12-node crossroads | tick | 1,617.8 | 618,109 | 14.6 |

## Interpretation

- A tick of the 12-node demo costs about 1.6 µs in this environment. The
  simulated duration is 3,000 ticks, so a complete run is about 4.9 ms of CPU
  excluding snapshots and serialization. The Studio deliberately steps at 50
  ticks per second for a viewable animation.
- A 64-node MAC slot costs about 10.6 µs including candidate selection and
  completion of up to 64 transmissions. This is the dominant per-tick cost at
  scale, as expected.
- JSON parsing is intentionally strict and bounded; 16.4 µs for the 12-node
  scenario is fast enough for load/upload operations, which are rare.
- Route decode is faster than encode because encoding validates and allocates a
  fresh vector; decoding validates into owned fields. Both are far below a
  network slot.
- These numbers are point measurements. No confidence intervals, CPU pinning or
  frequency scaling control were used.

The authoritative final run and environment are also recorded in
`FINAL_REPORT.md`. Re-run the command on your machine rather than assuming these
numbers transfer.
