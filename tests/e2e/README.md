# Browser end-to-end test

`studio.py` drives the real Beacon launcher and a real Chromium browser with
Playwright. It does not mock the server or call internal Rust functions.

## Prerequisites

```bash
cargo build --release -p beacon-app
python3 -c 'import playwright; print(playwright.__version__)'
```

Playwright is a development-time tool installed in the test environment. It is
not a product dependency and is not shipped. If it is unavailable, record that
in `FINAL_REPORT.md` rather than fabricating a browser result.

## Run

```bash
python3 tests/e2e/studio.py
```

The script launches:

```text
target/release/beacon --no-open --port 0
```

It reads the first `BEACON_URL=` line, navigates to that tokenized loopback URL,
and cleans up the child process in `finally`.

## Assertions

1. The canvas and lists render; the SSE-driven state delivers a packet.
2. Node list has 12 nodes; the trace has entries.
3. The scenario select loads `partition-repair` (6 nodes) and returns to
   `crossroads` (12 nodes), proving live scenario replacement.
4. Pause freezes the tick; the Space keyboard shortcut resumes and pauses;
   Step advances exactly one tick.
5. Clicking **Cut** on an active link then resuming produces a route repair in
   the metrics and event trace.
6. Selecting a node loads its route table in the inspector.
7. No page errors or console errors occurred.
8. A documentation screenshot is written to `docs/screenshot.png`.

The browser test uses the same UI controls a person would use. It does not use
the command API to cut the link.

## Environment

- `BEACON_BIN` overrides the binary path.
- The server chooses an ephemeral port, so parallel local runs do not collide.
- The test is headless by default; set `headless=False` in the script when
  debugging.
- The screenshot is a tracked documentation artifact. Regenerate it after a
  material UI change and mention that in the commit.

## What it does not cover

- Cross-browser rendering beyond Chromium.
- Screen-reader behavior, though controls have labels and ARIA attributes.
- Long-running browser memory behavior.
- Network failures beyond the SSE reconnect indicator.
- Mobile touch interaction; the layout is responsive but not touch-tested.
