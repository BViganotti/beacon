# Scenarios

A scenario is a single JSON document containing the map, radio settings, nodes,
obstacles, flows, jammers and scheduled failures. The same document can be:

- loaded from `examples/` by the launcher with `--scenario KEY`;
- selected in the Studio;
- uploaded through **Open JSON** or `POST /api/scenario`;
- embedded as a built-in (the six files under `examples/` are compiled in).

The parser is strict: unknown fields are errors, duplicate object keys are
errors, numbers must be finite, and every array and string has a hard limit.
Invalid documents never reach the simulator.

## Minimal document

```json
{
  "nodes": [
    { "id": 0, "x": 200, "y": 300 },
    { "id": 1, "x": 400, "y": 300 }
  ]
}
```

Defaults fill area `1000x700`, duration 3000 ticks, sample interval 25, default
radio/MAC/routing parameters, no flows, no obstacles and no events. `nodes` is
the only required root field.

## Root fields

| Field | Type | Default | Notes |
|---|---|---|---|
| `name` | string | `Untitled` | ≤80 bytes, no control chars |
| `description` | string | | ≤400 chars, no control chars |
| `seed` | u64 | 1 | drives traffic and MAC randomness |
| `area` | object | 1000×700 | `width`, `height` in 100..10000 m |
| `duration_ticks` | u64 | 3000 | 1..1,000,000 |
| `sample_interval` | u64 | 25 | 1..1000 ticks per chart sample |
| `radio` | object | see below | |
| `mac` | object | see below | |
| `route` | object | see below | |
| `nodes` | array | required | 1..64 entries |
| `obstacles` | array | `[]` | 0..64 entries |
| `flows` | array | `[]` | 0..64 entries |
| `jammers` | array | `[]` | 0..16 entries |
| `events` | array | `[]` | 0..256 entries |

## Nodes

```json
{ "id": 4, "name": "Relay", "x": 480, "y": 320,
  "tx_power_dbm": 23, "antenna_gain_db": 0 }
```

- `id` is required, unique, and below 64.
- `x` and `y` are required and must lie inside the area.
- `name` defaults to `N{id}`; names are labels only.
- `tx_power_dbm` and `antenna_gain_db` default to the radio configuration.
- Node ids do not have to be contiguous.

## Obstacles

Rectangles use the top-left corner and positive size. Circles use the centre and
positive radius. Both must be fully inside the map.

```json
{ "id": 0, "kind": "rect", "x": 480, "y": 120, "w": 16, "h": 300,
  "attenuation_db": 22 }
{ "id": 1, "kind": "circle", "x": 760, "y": 500, "r": 70,
  "attenuation_db": 18 }
```

`attenuation_db` is optional and defaults to 10 dB. It is paid once per obstacle
when a link segment crosses the shape.

## Flows

```json
{ "name": "north-south", "src": 0, "dst": 11,
  "start": 100, "end": 2900, "interval": 40, "payload": 64 }
```

| Field | Default | Meaning |
|---|---|---|
| `src`, `dst` | required | existing, distinct node ids |
| `start` | 0 | first tick eligible for generation |
| `end` | duration | first tick after which generation stops |
| `interval` | 20 | ticks between packets; at least 1 |
| `payload` | 64 | application bytes, 0..1024 |
| `name` | none | optional label |

A deterministic jitter smaller than `min(interval, 10)` staggers flow starts.
Generation is constant bit rate within the window. `end` must not exceed the
scenario duration.

## Jammers

```json
{ "id": 1, "x": 460, "y": 300, "radius": 230,
  "power_dbm": -68, "start": 700, "end": 1500 }
```

A jammer adds constant noise power inside its radius while
`start <= tick < end`. Power is in `-160..=20 dBm`; radius is positive and no
larger than the map's largest dimension. Jammer ids are unique.

## Scheduled events

```json
{ "at": 1000, "action": "cut_link", "a": 0, "b": 1 }
{ "at": 1200, "action": "restore_link", "a": 0, "b": 1 }
{ "at": 2200, "action": "fail_node", "node": 6 }
{ "at": 2600, "action": "restore_node", "node": 6 }
{ "at": 300, "action": "move_node", "node": 3, "x": 700, "y": 200 }
```

Events are sorted by tick while preserving input order for equal ticks. `at`
must be in `1..=duration`. Cut and restore take two distinct existing node ids;
node actions take one; move also takes finite coordinates inside the map.
Events are applied at the start of the tick.

## Radio object

All fields optional; defaults shown.

```json
{
  "tx_power_dbm": 20,
  "antenna_gain_db": 0,
  "path_loss_exponent": 3.0,
  "ref_distance_m": 1.0,
  "ref_loss_db": 40.0,
  "noise_floor_dbm": -96.0,
  "sinr_threshold_db": 6.0,
  "min_quality": 0.05,
  "max_range_m": 1200
}
```

Validation ranges: power `-30..=60`, gain `-20..=40`, exponent `1.5..=6.0`,
reference distance `0.1..=100`, reference loss `0..=200`, noise floor
`-160..=-20`, threshold `-20..=40`, min quality `0..=1`, max range `1..=100000`.

## MAC object

All fields optional; defaults shown.

```json
{
  "max_retries": 5,
  "control_queue": 16,
  "data_queue": 48,
  "cw_min": 4,
  "cw_max": 64,
  "frame_ttl_ticks": 200
}
```

`control_queue + data_queue <= 64`. Retries are `1..=16`; TTL `1..=100000`.

## Routing object

All fields optional; defaults shown.

```json
{
  "hello_interval": 40,
  "hello_jitter": 8,
  "neighbor_timeout": 200,
  "route_lifetime": 1000,
  "max_hops": 12,
  "pending_capacity": 32,
  "rreq_cache_capacity": 256,
  "discovery_interval": 20,
  "max_discovery_attempts": 3,
  "data_ttl": 12,
  "pending_burst": 8
}
```

See `PROTOCOL.md` for what each timer means. Constraints include
`neighbor_timeout >= 2 * hello_interval`, `route_lifetime >= neighbor_timeout`,
and `max_hops <= 32`.

## Built-in examples

| Key | What it shows |
|---|---|
| `crossroads` | 12 nodes, two walls, four crossing flows, cut/restore, node failure |
| `line` | four nodes, one flow, ideal delivery baseline |
| `partition-repair` | disjoint alternate paths, mid-run cut and restore |
| `obstacle-course` | three obstacle shapes force long routes |
| `dense-grid` | 16 nodes and eight flows; queue pressure and collisions |
| `jammer` | a time-windowed noise source disrupting a line |
| `star` | a hub and six spokes with five crossing flows |
| `moving-relay` | a chain whose central relay moves and returns |

Use `examples/` as starting points. The Studio's **Open JSON** reads a local
file and validates it before replacing the running simulation.

## CLI and API loading

```bash
cargo run --release -p beacon-app -- --scenario partition-repair
```

```http
POST /api/scenario?token=... HTTP/1.1
Content-Type: application/json

{ ...scenario... }
```

`GET /api/scenario` exports the current scenario in the same format. Uploaded
scenarios are not persisted to disk; Beacon has no database and no filesystem
state beyond the running process.
