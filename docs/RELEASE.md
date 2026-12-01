# Release checklist

Beacon is released from the local workspace. There is intentionally no CI/CD.

## Before tagging

1. `cargo fmt --all --check`
2. `cargo build --workspace --release 2>&1 | tee /tmp/build.log` and confirm no
   warnings.
3. `cargo test --workspace` (debug).
4. `cargo test --workspace --release`.
5. `cargo run --release -p beacon-fuzz -- --iterations 20000`.
6. `cargo run --release -p beacon-bench` and replace the table in
   `docs/BENCHMARKS.md` only with the new measured output.
7. `cargo llvm-cov --workspace --exclude beacon-fuzz --exclude beacon-bench --summary-only`
   and update `docs/COVERAGE.md`.
8. `cargo build --release -p beacon-app` then `python3 tests/e2e/studio.py`.
   Regenerate `docs/screenshot.png` if the UI changed.
9. Check `git status` for accidental files, caches or build output.
10. `git log --oneline | wc -l`; confirm the commit history is real slices.
11. Update `CHANGELOG.md`, `FINAL_REPORT.md`, version in `Cargo.toml` and crate
    manifests if the release line changed.
12. Push the branch: `git push origin master`.
13. If no remote exists, create or update `PUSH.md` with the exact remote and
    commands. Do not fabricate a push.

## Product smoke test

- Launch `target/release/beacon`.
- Confirm the browser opens to the tokenized URL.
- Confirm SSE live status, link colours, node list, trace.
- Pause, step, reset.
- Load `partition-repair`; cut link 1–2; resume; see repairs and delivery.
- Fail and restore a node.
- Open the inspector route table.
- Upload `examples/line.json` and confirm the scenario name changes.
- Close the browser; the server keeps running until the process is stopped.

## Packaging notes

- `assets/` is compiled into the binary; no files need to ship beside it.
- No database, config file, cache directory or network service is required.
- Rust stable and the standard library are the only build requirements.
- Playwright and Python are development-only test tools.
- `Cargo.lock` is committed for reproducible workspace builds.

## Failure policy

If a check cannot run because a tool is missing, record the exact gap in
`LIMITATIONS.md` and `FINAL_REPORT.md`, ship the sound fallback, and do not claim
the check passed. A failing invariant is a release blocker; a missing external
tool is a documented limitation.
