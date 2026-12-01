# Security model

Beacon is a single-user, local development workbench. It is not a multi-tenant
service and it is not hardened for exposure to a network.

## Binding and reachability

- The HTTP listener binds only `127.0.0.1`. It never binds `0.0.0.0` and has no
  configuration to do so.
- The `Host` header must be `127.0.0.1`, `localhost` or `[::1]` (optionally with
  a port). Requests through an attacker-controlled DNS name that resolves to
  loopback are rejected. This limits DNS-rebinding style browser attacks.
- There is no CORS header. Cross-origin JavaScript cannot read API responses.
- The UI shell and API require a token. Static assets (`/assets/*`) and
  `/api/health` are public but contain no simulation state or secrets.

## Token

At start-up Beacon generates 32 random bytes from `/dev/urandom` and renders them
as 64 hexadecimal characters. If `/dev/urandom` is unavailable it mixes the
nanosecond clock, process id and a splitmix-style hash; this is a degraded
fallback for unusual environments, not a cryptographic guarantee.

The token is accepted as a query parameter or `X-Beacon-Token` header and
compared without early exit. The token is included in the URL the launcher
prints and opens in the browser. Consequences:

- browser history, local extensions, and anyone watching the terminal may see
  the token;
- any local process that can read the launcher output or the browser can control
  the simulation;
- there is no per-token expiry or rotation while the process runs;
- there is no rate limiting on failed token attempts. A remote attacker cannot
  reach the socket, and a local attacker able to spam requests can already
  control the process.

The token protects against accidental cross-site requests and other local web
origins, not against a compromised local account.

## Browser content

- HTML, CSS, JavaScript and the favicon are compiled into the binary. There are
  no CDN links, external fonts, remote images or runtime downloads.
- Content Security Policy:
  `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';
  img-src 'self' data:; connect-src 'self'; font-src 'self'; base-uri 'none';
  form-action 'self'; frame-ancestors 'none'`.
- `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`,
  `Referrer-Policy: no-referrer`.
- The client inserts scenario names, node names, trace details and other
  server-provided strings with `textContent`, never `innerHTML`. A malicious
  scenario name cannot become markup.
- JSON responses escape control characters. The writer only emits finite
  numbers; non-finite values become `null`.

## Input handling

- Every parser has hard length, count and depth limits from
  `beacon_core::limits`.
- HTTP headers are capped at 16 KiB, bodies at 1 MiB, query parameters at 32,
  path length at 2 KiB. Chunked transfer encoding is rejected.
- Malformed requests return a bounded error. The connection is closed.
- The server accepts at most 32 concurrent connections and 16 SSE clients, with
  read/write timeouts, so a stalled local client cannot consume unbounded
  memory or threads.
- Scenario uploads only create in-memory simulation structures. There is no
  file write, path traversal, shell execution or dynamic code loading.
- Node, link and event ids are validated before use. Runtime commands validate
  ranges; numbers must be finite.
- Fuzz and malformed-input suites drive the JSON, scenario, route and HTTP
  parsers and require clean failure rather than panics.

## Filesystem and network

Beacon reads nothing at runtime except `/dev/urandom` for the token. It writes
no files. It does not persist scenarios, traces or settings. The browser launch
uses the platform's `open`, `xdg-open` or `cmd /C start`; failure is ignored and
the URL remains printed.

There is no update mechanism, telemetry, analytics, account system or network
call other than the loopback HTTP server.

## Non-goals

Beacon does not model radio security, authentication in the simulated network,
traffic confidentiality, jamming resistance or denial-of-service resilience. A
scenario is trusted input from the local operator even though it is parsed
defensively. If you expose the port through a proxy, SSH tunnel or browser
extension, you leave the intended security model.

To report a security concern in the code itself, open an issue with a minimal
reproduction and the platform/version. Do not include tokens or private
scenarios.
