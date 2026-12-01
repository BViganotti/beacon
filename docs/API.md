# Studio API

The Studio is a loopback HTTP/1.1 server. It binds `127.0.0.1` only, requires a
token on the UI and every API request except health and static assets, and
closes each non-SSE connection after one request. The token is printed as part
of the launch URL.

```
http://127.0.0.1:PORT/?token=TOKEN
```

You can pass the token as the `token` query parameter or as the
`X-Beacon-Token` header. The `Host` header must be loopback (`127.0.0.1`,
`localhost` or `[::1]`); anything else gets `403`. Tokens are compared in constant time.

## Common behavior

- JSON responses are compact, deterministic and use sorted object keys.
- Errors are `4xx`/`5xx` with `{"ok":false,"error":"..."}` for JSON endpoints,
  or a short text body for request-level failures.
- Request headers are capped at 16 KiB, bodies at 1 MiB; chunked transfer
  encoding is not supported.
- A known path with the wrong method returns `405`.
- There is no CORS header. The API is not intended for cross-origin access.
- API responses are `Cache-Control: no-store`.
- The server refuses more than 32 simultaneous connections and 16 SSE clients.

## Endpoints

### `GET /` and `GET /index.html`

Returns the tokenized UI shell with a strict Content Security Policy. Requires
the token.

### `GET /assets/{app.js,style.css,favicon.svg}`

Static files compiled into the binary. Public because they contain no secrets.
Unknown assets return `404`.

### `GET /api/health`

Public, no token:

```json
{"app":"beacon","api":1,"ok":true}
```

### `GET /api/state`

Returns the cached full state document. Requires the token. Important fields:

```json
{
  "app": "beacon",
  "api": 1,
  "tick": 345,
  "finished": false,
  "paused": true,
  "speed": 50,
  "state_version": 37,
  "scenario_key": "crossroads",
  "scenario": {
    "name": "Crossroads", "description": "...", "seed": 20261201,
    "width": 1000, "height": 700, "duration_ticks": 3000,
    "sample_interval": 20
  },
  "nodes": [
    {"id":0,"name":"NW","x":170,"y":150,"tx_power_dbm":23,
     "alive":true,"queue":0,"routes":3,"neighbors":1}
  ],
  "links": [
    {"a":0,"b":1,"quality":0.75,"snr_db":8.5,"path_loss_db":110.3,
     "active":true,"cut":false,"usable":true}
  ],
  "obstacles": [{"id":0,"kind":"rect","x":495,"y":250,"w":12,"h":210,
                 "attenuation_db":22}],
  "jammers": [],
  "flows": [{"index":0,"name":null,"src":0,"dst":11,"start":100,"end":2900,
             "interval":40,"payload":64,"active":true,"next_tick":1100}],
  "metrics": {
    "offered":184,"delivered":175,"dropped_total":9,"duplicates":0,
    "delivery_ratio":0.9511,"mean_latency_ms":186.5,
    "p50_latency_ms":120,"p95_latency_ms":680,"p99_latency_ms":940,
    "throughput_per_sec":5.83,"queue_depth":0,"active_links":15,
    "avg_quality":0.73,"drops":{"no_route":6,"discovery_failed":3},
    "route":{"rreq_sent":10,"rrep_sent":6,"rerr_sent":11,"repairs":25},
    "mac":{"attempts":2051,"successes":1789,"failed_attempts":262}
  },
  "history": [
    {"tick":320,"offered":4,"delivered":3,"dropped":0,"throughput":3.0,
     "latency":140.0,"p95":300.0,"queue":2,"links":15,"quality":0.73}
  ],
  "tx": [
    {"tick":344,"src":5,"dst":6,"success":true,"receivers":[6],
     "kind":"data","frame":123}
  ],
  "recent": [
    {"tick":343,"src":0,"dst":11,"flow":0,"seq":42,"hops":5,
     "kind":"data","delivered":true,"detail":"delivered"}
  ],
  "trace": [
    {"tick":344,"kind":"tx","src":5,"dst":6,"detail":"data","value":1}
  ],
  "trace_hash": 123456789,
  "trace_total": 4000
}
```

`history` retains up to 240 recent samples in the state projection, `tx` up to
the bounded recent ring, and `trace` 160 records. The complete trace is not
exported; the digest covers all records.

### `GET /api/stream`

Server-Sent Events. Requires the token. Sends an initial `data:` event and a new
event whenever the cached state version advances (at most ten times per second
while running) plus a comment heartbeat every ten seconds.

```
retry: 1000

id: 12
data: { ...same state document... }

```

The connection stays open. More than 16 concurrent clients receive `503`.

### `GET /api/scenarios`

Lists built-in scenarios. Requires the token.

```json
{"scenarios":[
  {"key":"crossroads","name":"Crossroads","description":"...",
   "nodes":12,"flows":4,"duration_ticks":3000,"width":1000,"height":700}
]}
```

### `GET /api/scenario`

Exports the current scenario as a complete JSON document suitable for upload.

### `POST /api/scenario`

Loads a scenario document. Requires the token and `Content-Type` is not used for
authorization; the body is parsed as JSON.

```bash
curl -X POST 'http://127.0.0.1:PORT/api/scenario?token=TOKEN' \
  --data-binary @examples/line.json
```

On success the simulation is replaced, tick resets to zero, the uploaded
scenario is named in state but is not saved to disk. Validation or simulation
failure returns `400`.

### `POST /api/command`

All runtime control. Body must be a JSON object with a `cmd` string.

| Command | Fields | Effect |
|---|---|---|
| `pause` | | stop advancing |
| `resume` | | start advancing |
| `toggle` | | flip paused |
| `step` | | pause and advance exactly one tick |
| `speed` | `value` 1..500 | ticks per second |
| `reset` | | restart current scenario at tick 0, running |
| `load_key` | `key` | load a built-in and run from tick 0 |
| `load_scenario` | `scenario` object | same as upload |
| `cut` | `a`, `b` | cut link immediately |
| `restore` | `a`, `b` | restore link |
| `fail` | `node` | fail node, clear queues/routes |
| `restore_node` | `node` | restore node |
| `move` | `node`, `x`, `y` | move inside the map |
| `add_jammer` | `x`,`y`,`radius`,`power_dbm`, optional `id`,`start`,`end` | add noise source |
| `remove_jammer` | `id` | remove noise source |

Responses:

```json
{"ok":true,"tick":346,"paused":true,"speed":50,"changed":true}
```

`changed` is false when the requested state was already in effect (for example
cutting an already cut link). Unknown commands and invalid fields return `400`.
Commands never block waiting for the next tick; they mutate the simulation under
its lock and publish a fresh state version.

### `GET /api/routes?node=N`

Returns routing state for one node.

```json
{
  "node": 0,
  "tick": 345,
  "pending": 0,
  "neighbors": [{"id":1,"cost":138,"last_heard":344}],
  "routes": [
    {"dst":11,"next_hop":4,"hops":5,"cost":729,"seq":31,
     "expires_in":973,"state":"active"}
  ]
}
```

Unknown or missing node ids return `400`.

### `GET /api/trace?limit=N`

Returns up to 2,000 retained trace records (default 200) plus the digest over the
full sequence:

```json
{"tick":345,"limit":200,"total":4000,"trace_hash":123456789,
 "entries":[{"tick":344,"kind":"tx","src":5,"dst":6,
             "detail":"data","value":1}]}
```

Trace detail strings are static labels; numeric context is in `value`.

## HTTP examples

```bash
URL='http://127.0.0.1:7373/?token=TOKEN'
TOKEN='...'
curl "$URL/api/state"                      # token only in URL
curl -H "X-Beacon-Token: $TOKEN" \
  http://127.0.0.1:7373/api/state
curl -X POST -H "X-Beacon-Token: $TOKEN" \
  --data '{"cmd":"pause"}' \
  http://127.0.0.1:7373/api/command
```

The product opens the browser itself; these requests are for development and
tests.

## Launcher flags

```
beacon [--port N] [--no-open] [--scenario KEY] [--speed N]
```

- `--port 0` (default) chooses an ephemeral port and prints it.
- `--no-open` suppresses browser launch; `BEACON_NO_OPEN=1` does the same.
- `--scenario` loads a built-in key.
- `--speed` sets initial ticks per second (clamped 1..500).

The launcher prints `BEACON_URL=...` as its first line, which the Playwright test
uses. No terminal input is ever read.
