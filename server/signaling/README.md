# easy-transfer-signaling

The EasyTransfer signaling server: a single-binary Rust (axum)
WebSocket rendezvous for WAN pairing — Ed25519 challenge/register,
presence lookup, and 2-member rooms. State is in-memory only (lost on
restart); there are no accounts, no config file, and no TLS in the
binary (plain HTTP/WS; put a TLS-terminating reverse proxy in front
for public `wss://`).

Full self-hosting guide ($0, build/run/systemd/Caddy/client setup,
security notes, troubleshooting):
**[`docs/17-self-hosting.md`](../../docs/17-self-hosting.md)**

## Build & run

This crate is a standalone workspace (empty `[workspace]` in its
`Cargo.toml`); the repo-root workspace does not include it, so build
by manifest path from the repo root:

```powershell
cargo build --release --manifest-path server/signaling/Cargo.toml
$env:PORT = "8787"   # optional; 8787 is the default
.\server\signaling\target\release\easy-transfer-signaling.exe
```

```bash
cargo build --release --manifest-path server/signaling/Cargo.toml
PORT=8787 ./server/signaling/target/release/easy-transfer-signaling
# equivalently: cd server/signaling && cargo build --release
```

`PORT` is the only environment variable read. The server binds
`0.0.0.0:$PORT`, prints nothing on successful startup, and runs in
the foreground — validate with `GET /v1/info` (below).

## Endpoints

| Endpoint | Response |
|---|---|
| `GET /v1/ws` | WebSocket upgrade (signaling endpoint clients connect to) |
| `GET /v1/info` | `{"signaling_version":"1.0","turn_mode":"none","caps":["rooms","presence"]}` |
| `GET /health` | `{"ok":true,"service":"easy-transfer-signaling (P3 placeholder)"}` |

Clients configure the full WS URL, e.g. `ws://127.0.0.1:8787/v1/ws`
locally or `wss://your-host/v1/ws` behind a TLS terminator. An empty
signaling URL on clients means LAN-only mode (this server unused).
