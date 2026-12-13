# 17 — Self-hosting the signaling server (BYO, $0)

Run your own EasyTransfer signaling server: one small Rust binary, no
account, no database, no paid service. This guide builds and runs
`server/signaling` — the server in `server/signaling/src/main.rs` — and
points the desktop, Android, and CLI clients at it.

## What it is — and what it isn't

**Is:**

- A WebSocket rendezvous server: Ed25519 challenge/register, presence
  (`lookup`), and 2-member rooms for pairing (by default this is all
  that touches it — pairing + presence only).
- Configuration-free: no config file, no command-line flags. The only
  setting is the `PORT` environment variable (default `8787`).
- Plain HTTP/WebSocket only: the binary binds `0.0.0.0:$PORT` and
  serves with axum. **There is no TLS in the binary** — for `wss://`
  you put a TLS-terminating reverse proxy in front (below).

**Isn't:**

- Not an account system and not an authorisation gate. Anyone who can
  reach the URL can register their own keypair (see *Security*).
- Not persistent: presence and rooms live in in-memory hash maps.
  Restarting the server drops every registration and room; clients
  must reconnect and re-register. Nothing is written to disk.
- Not a file server in direct mode. *Direct (P2P)* mode still uses
  this server for registration, the room, SPAKE2 pairing, and the
  small authenticated address exchange inside the tunnel — but bulk
  bytes then flow device-to-device over iroh (its own relays, not
  this server, may carry traffic if no direct path exists).
- In *WAN (tunnel)* fallback mode it **does relay the transfer**:
  opaque tunnel ciphertext is forwarded verbatim between room
  members as base64 JSON text, so bytes on the wire are ≈1.33× the
  file size. The server never decrypts or interprets it — no
  pairing secret, no manifests, no file contents — but it does carry
  the ciphertext, so expect tunnel transfers to be limited by your
  server's bandwidth. (The desktop GUI warns before relaying files
  totalling over 100 MiB.)
- No TURN: `GET /v1/info` reports `"turn_mode":"none"`. NAT traversal
  is iroh's job in direct mode; this server issues no TURN credentials.

Endpoints (the complete list, from `app_router` in `main.rs`):

| Endpoint | What |
|---|---|
| `GET /health` | Liveness JSON |
| `GET /v1/info` | Version/caps JSON (use it to validate a deployment) |
| `GET /v1/ws` | WebSocket upgrade — the actual signaling endpoint |

## Build

Prerequisite: a Rust stable toolchain from
[rustup](https://rustup.rs) (root `README.md`: on Windows,
`winget install Rustlang.Rustup`). The signaling server's dependencies
(axum, tokio, serde, ed25519-dalek, …) are pure Rust.

Important layout detail: `server/signaling` is a **standalone
workspace** — its `Cargo.toml` ends with an empty `[workspace]` table,
and the repo-root workspace lists only `core/*` members. So from the
repo root, plain `-p easy-transfer-signaling` does **not** resolve;
build it by manifest path (or from its own directory):

```powershell
# PowerShell, from the repo root:
cargo build --release --manifest-path server/signaling/Cargo.toml
```

```bash
# Linux/macOS, from the repo root:
cargo build --release --manifest-path server/signaling/Cargo.toml

# …equivalently, from the signaling directory itself:
cd server/signaling && cargo build --release
```

Output binary (package `easy-transfer-signaling`, from `src/main.rs`):

- Windows: `server\signaling\target\release\easy-transfer-signaling.exe`
- Linux/macOS: `server/signaling/target/release/easy-transfer-signaling`

## Run locally / on your LAN

`PORT` is the only environment variable the server reads; it defaults
to `8787` when unset. The server prints nothing on a successful start
(check it with `/v1/info`, below) and runs in the foreground until
Ctrl-C.

```powershell
# Windows PowerShell (8787 shown explicitly; omit for the default):
$env:PORT = "8787"
.\server\signaling\target\release\easy-transfer-signaling.exe
```

```bash
# Linux/macOS:
PORT=8787 ./server/signaling/target/release/easy-transfer-signaling
```

Validate from a second terminal:

```powershell
curl.exe -s http://127.0.0.1:8787/v1/info
```

```bash
curl -s http://127.0.0.1:8787/v1/info
```

Expected response (exactly — this is the `info` handler's JSON):

```json
{"signaling_version":"1.0","turn_mode":"none","caps":["rooms","presence"]}
```

(`/health` likewise answers
`{"ok":true,"service":"easy-transfer-signaling (P3 placeholder)"}`.)

Firewall notes: the binary binds all interfaces (`0.0.0.0`), not just
localhost. On Windows, allow it through the firewall prompt on
**Private** networks only if other LAN devices must reach it. On
Linux with ufw: `sudo ufw allow 8787/tcp` (scope to your LAN if your
firewall supports it). No router port-forwarding is needed for
LAN-only use.

## Public deployment (wss://) — TLS terminator required

Expose the binary via a TLS-terminating reverse proxy: it speaks
plain `ws://`/HTTP, so public clients must connect to the proxy at
`wss://…`, which forwards the WebSocket upgrade to the binary.
Any reverse proxy with WebSocket support works; Caddy is the simplest
because it obtains and renews ACME certificates automatically.

### Caddy example

Point a DNS name you control (e.g. `signaling.example.com`) at the
host, open ports 80/443, and give Caddy this `Caddyfile`:

```caddyfile
signaling.example.com {
	reverse_proxy 127.0.0.1:8787
}
```

Then validate the public endpoint (note `https`, whereas LAN/local
validation above used `http` against the raw binary):

```bash
curl -s https://signaling.example.com/v1/info
# {"signaling_version":"1.0","turn_mode":"none","caps":["rooms","presence"]}
```

Client URL for this deployment: `wss://signaling.example.com/v1/ws`
(no `:8787` — that's the proxy-to-binary hop, internal to the host).

Because the binary always binds `0.0.0.0:$PORT`, if the proxy runs on
the same host, firewall off direct internet access to port 8787 —
otherwise anyone could bypass your TLS terminator over plain
`ws://host:8787`.

### systemd unit (Linux)

```bash
sudo install -d -m 0755 /opt/easy-transfer
sudo install -m 0755 server/signaling/target/release/easy-transfer-signaling /opt/easy-transfer/
sudo useradd --system --shell /usr/sbin/nologin easytransfer 2>/dev/null || true
```

`/etc/systemd/system/easy-transfer-signaling.service`:

```ini
[Unit]
Description=EasyTransfer signaling server
After=network-online.target
Wants=network-online.target

[Service]
User=easytransfer
ExecStart=/opt/easy-transfer/easy-transfer-signaling
Environment=PORT=8787
Restart=on-failure
RestartSec=2
NoNewPrivileges=yes

[Install]
WantedBy=multi-user.target
```

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now easy-transfer-signaling
sudo systemctl status easy-transfer-signaling
curl -s http://127.0.0.1:8787/v1/info
```

### Windows: run at logon (Task Scheduler)

Briefly: create a task triggered **At logon** whose action starts the
built `.exe` by full path (e.g.
`C:\path\to\easy-transfer\server\signaling\target\release\easy-transfer-signaling.exe`).
If you
need a non-default port, point the action at a small launcher instead
(Task Scheduler has no env-var field):

```bat
@echo off
set "PORT=8787"
"C:\path\to\easy-transfer\server\signaling\target\release\easy-transfer-signaling.exe"
```

## Web receiver on Vercel (static page only)

The browser receiver (`web/receiver/`) is a static Vite build — it can
be hosted on Vercel's free Hobby tier. Signaling **cannot** run on
Vercel (serverless functions do not hold persistent WebSocket rooms);
the Rust binary above stays BYO behind Caddy.

1. Vercel dashboard → Import this repo → **Root Directory:
   `web/receiver`**. `web/receiver/vercel.json` pins the rest:
   framework `vite`, install `npm ci`, build `npm run build`, output
   `dist` (`dist/` is gitignored — Vercel builds from source).
2. Optional env var `VITE_SIGNALING_URL=wss://<your signaling
   host>/v1/ws` seeds the page's Signaling URL field (a saved
   per-browser value still wins).
3. **The page is HTTPS, so it may only open `wss://`** — point it at
   the Caddy deployment above. A deployed page against `ws://…`
   (loopback/LAN) will be blocked as mixed content in most browsers;
   plain `ws://` remains fine when serving the page locally
   (`npm run dev` / `vite preview` on loopback).

## Client setup

Clients take the **full WebSocket endpoint, including `/v1/ws`** —
nothing is appended or normalised client-side. Examples:

| Situation | Signaling URL |
|---|---|
| Client on the same machine as the server | `ws://127.0.0.1:8787/v1/ws` |
| Other device on your LAN → host machine | `ws://192.168.1.42:8787/v1/ws` (host's LAN IP) |
| Public, behind Caddy | `wss://signaling.example.com/v1/ws` |

An **empty URL means LAN-only mode**: no signaling connection is made
at all. (LAN mode is the default everywhere below.)

- **Desktop GUI** — the *Signaling URL* field in the **WAN
  (internet)** card (placeholder `ws://signaling.example.com:8787/v1/ws`).
  Persisted in localStorage; leave empty for LAN-only.
- **Android** — the *Signaling URL (wss://…)* field under
  **WAN (over the internet)**. Persisted in app preferences; empty =
  unset, WAN features stay inactive. Plain `ws://…` works on a LAN
  despite the label — the underlying client accepts both schemes.
- **CLI** — `--signaling URL` on `serve`/`send` (plus `--direct` for
  direct mode, which falls back to the tunnel). The receiver prints
  its room, secret and fingerprint; on `serve` they are generated if
  `--wan-room`/`--wan-secret` (32-hex-char values) are omitted, but a
  WAN **send requires** `--wan-room`, `--wan-secret` and
  `--expect-fp <receiver fingerprint>` (no LAN-style TOFU over WAN):

```powershell
# receiver:
cargo run -p transfer-cli -- serve --dir D:\incoming --signaling ws://127.0.0.1:8787/v1/ws

# sender (second machine/shell):
cargo run -p transfer-cli -- send .\movie.mkv --signaling ws://127.0.0.1:8787/v1/ws --wan-room <32-hex room> --wan-secret <32-hex secret> --expect-fp <fingerprint printed by serve>
```

Before debugging a client, validate the deployment with the HTTP
counterpart of the client URL — swap `ws`→`http` / `wss`→`https` and
`/v1/ws`→`/v1/info` — and compare against the exact JSON above.

## Security & abuse notes

- **Anyone with the URL can register.** Registration is an Ed25519
  signature over `"{nonce}|{device_id}|{alias}|{ts}"` answering a
  server challenge nonce — that proves possession of a keypair, not
  identity or permission. There are no accounts, passwords, tokens,
  or allowlists to configure. Treat a public URL as open to the
  internet; the pairing secret is what protects a session.
- **The pairing secret never reaches this server.** The `room_id`
  (routing only), device pubkey/`device_id`, alias and device type
  are visible to the operator; the SPAKE2 secret/phrase is not sent.
  Tunnel payloads are end-to-end encrypted ciphertext. The operator
  nonetheless sees metadata: who connected, from where, room ids,
  timing and relay sizes.
- **Don't expose it without TLS.** Plain `ws://` over the internet
  lets a network attacker read that metadata and tamper with or
  inject relay frames. Public = `wss://` via a terminator, with the
  raw port firewalled off.
- **Built-in abuse limits** (per connection, from `main.rs`):
  control messages 20 burst / 20 msg/s; `relay` messages get a
  separate 50,000 burst / 50,000 msg/s bucket (an abuse ceiling, far
  above real tunnel throughput). Exceeding a bucket returns
  `rate_limited` and closes the connection. Text frames are capped
  at 1 MiB (1,048,576 bytes); binary frames are rejected — clients
  must speak JSON text.
- **Rooms** are capped at 2 members, `room_id` ≤ 128 chars, one room
  per connection, with a **10-minute TTL** (`ROOM_TTL` = 600 s);
  a disconnecting member destroys the room.
- **Clock skew:** `register` requires the client timestamp within
  **±300 s** of the server clock, else registration fails as
  `bad_signature`. Run NTP/time-sync on server and clients.
- **Keep it updated** (rebuild on new releases) and watch stderr —
  the only logging is per-error/connection lines (e.g. `rate_limited`,
  connection *closing*); there are no metrics or audit logs built in.
- A restart loses all live state; in-progress pairings/transfers
  drop and must be redone.

## Troubleshooting

| Symptom | Likely cause / fix |
|---|---|
| `/v1/info` unreachable | Server not running (it is silent on success — don't look for a startup log line). Check the client URL's port matches the server's `PORT`, test `http://127.0.0.1:$PORT/v1/info` **on the server host first**, then firewall/DNS/proxy. Against the raw binary use `http`, never `https` (no TLS in the binary); against Caddy use `https`. |
| `bind signaling port: … AddrInUse` panic at startup | Port already in use. Stop the other process or set a different `PORT`. Find the owner: Windows `Get-NetTCPConnection -LocalPort 8787`; Linux `ss -ltnp \| grep 8787`. |
| HTTPS web page can't connect (`ws://…` blocked) | Mixed content: an `https://` page may only open `wss://` — browsers block plain `ws://` from secure contexts. Native desktop/Android/CLI clients have no mixed-content rule, but public deployments should still use `wss://`. |
| Client connects but registration fails (`bad_signature`) | Clock skew beyond ±300 s between client and server — sync time (NTP) on both. |
| `frame exceeds 1048576 bytes` / binary-frame errors | Clients must send JSON text frames ≤ 1 MiB. |
| `rate_limited`, then disconnect | Control-plane bucket exceeded (20 burst, 20/s) or relay bucket exceeded — a pacing/buggy client, or abuse. |
| `room_exists` / `room_full` / `room_not_found` / `already_in_room` / `peer_not_found` | Rooms hold at most 2 members, one room per connection, 10-minute TTL, and vanish when a member disconnects. Re-generate the pairing and retry with a fresh room. |
| Wrong URL shape | The client field needs the full endpoint ending in `/v1/ws`; `/v1/info` is only for curl validation. No path is appended automatically. |
| Tunnel-mode transfers very slow through your server | Expected: fallback mode relays the whole transfer through this server at ≈1.33× wire size. Prefer Direct (P2P) or LAN mode for large files. |

## References

- Server: `server/signaling/src/main.rs` (endpoints, limits, `PORT`),
  `server/signaling/Cargo.toml` (standalone workspace, binary name).
- Design: `docs/14-p3-wan-design.md` (D5–D8); client wire contract:
  `core/transfer-core/src/signaling.rs`.
- Short pointer: `server/signaling/README.md`.
