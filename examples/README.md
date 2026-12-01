# Examples

These JSON files are both documentation and test inputs. They are compiled into
`beacon-sim` as the built-in scenario list, so a change here is exercised by the
scenario tests and appears in the Studio **Scenario** menu.

| File | Key | Nodes | Flows | Purpose |
|---|---|---:|---:|---|
| `line.json` | `line` | 4 | 1 | Minimal chain; must deliver everything |
| `crossroads.json` | `crossroads` | 12 | 4 | Default demo; walls, cut/restore, node failure |
| `partition-repair.json` | `partition-repair` | 6 | 2 | Disjoint alternate paths and mid-run cut |
| `obstacle-course.json` | `obstacle-course` | 9 | 3 | Three obstacle shapes and a repair |
| `dense-grid.json` | `dense-grid` | 16 | 8 | Collisions, backoff and queue pressure |
| `jammer.json` | `jammer` | 5 | 2 | A noise source with an active window |
| `star.json` | `star` | 7 | 5 | Hub-and-spoke contention with crossing flows |
| `moving-relay.json` | `moving-relay` | 6 | 2 | A relay moves and returns at scheduled ticks |

## Run one

```bash
cargo run --release -p beacon-app -- --scenario crossroads
```

Inside the Studio, choose a built-in in the **Scenario** select and press
**Load**, or use **Open JSON** for a local copy.

## Validate from a test or script

The scenario parser is available from the library:

```rust
let scenario = beacon_sim::Scenario::from_json(
    &std::fs::read("examples/line.json").unwrap(),
)?;
scenario.validate()?;
```

Or use the running Studio:

```bash
curl -X POST 'http://127.0.0.1:PORT/api/scenario?token=TOKEN' \
  --data-binary @examples/line.json
```

## Writing a useful scenario

- Keep adjacent node distances below the decode range. With defaults (20 dBm,
  exponent 3, 1 m reference loss, −96 dBm noise, 6 dB threshold) clear-line range
  is about 215 m. `crossroads` raises power to 23 dBm for extra margin.
- Put at least one alternate path around any link you plan to cut; otherwise the
  scenario is a genuine partition and the metrics should show discovery
  failures, not a fake repair.
- Prefer several lower-rate flows over one very fast flow if you want to study
  routing rather than saturation.
- Obstacles must lie entirely inside the map. A wall between two nodes can make
  a short link unusable even if the Euclidean distance is small.
- Jammers add constant noise inside their radius while active. A jammer centred
  on a relay can remove several links at once.
- Keep traffic windows shorter than the scenario duration so the final metrics
  include a drain period.
- Use a stable seed for comparisons. Changing `seed` changes traffic jitter,
  payload bytes and MAC deferrals, which changes collisions and traces.

`docs/SCENARIOS.md` contains the complete schema and limits.
