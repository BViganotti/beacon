# Benchmarks

The benchmark harness is a release-only program using `std::time::Instant` and
`std::hint::black_box`. It reports semantic operations, not loop iterations:
one parse, one tick, one MAC slot, one link-graph build.

## Run

```bash
cargo run --release -p beacon-bench
cargo run --release -p beacon-bench -- --quick   # reduced iteration counts
```

The default run takes a few seconds. The exact machine and measured table are
recorded in `FINAL_REPORT.md`.

## What is measured

- path-loss arithmetic and SINR arithmetic;
- building all 2,016 pair links for 64 nodes;
- JSON parse/write and full scenario parse+validate for the `crossroads` demo;
- route packet encode/decode and route-table insert/lookup;
- HTTP request parsing;
- a 64-node MAC slot batch (2,000 batches, 64 slots each);
- full simulation ticks for the four-node `line` and twelve-node `crossroads`
  scenarios.

The simulator benchmark runs the actual engine through `run_to_end`; it is not a
microbenchmark of an isolated function. Warm-up iterations are discarded. The
reported total is wall-clock time for the timed loop only.

## Method limits

- Single process, single thread, no CPU isolation or frequency control.
- No statistical confidence intervals; the output is a reproducible point
  measurement on the current machine.
- JSON and scenario benchmarks include allocation.
- The MAC batch includes fresh scheduler construction; the per-slot number is
  normalized across the batch.
- No results are hardcoded. Numbers in the final report come from the run
  captured there.

## Reference output shape

```
benchmark                           unit     ns / unit      units / s   total ms
----------------------------------------------------------------------------------
radio path loss                     call           3.6      276054050        7.2
...
sim engine (12-node crossroads)      tick        1617.8         618109       14.6
```

The values above are illustrative of the format; the authoritative table lives
in `FINAL_REPORT.md`.
