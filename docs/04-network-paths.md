# 04 — Network paths: "if not on the same Wi-Fi, then how?"

There is no single trick. There is a **fallback ladder**, walked
automatically. Key architectural fact (confirmed in LocalSend Discussion
#3655): **"local" lives entirely in discovery, not in transfer.** LocalSend
transfer is plain HTTP(S)/TCP — it doesn't care whether the peer is
on-link. Build one transfer engine; swap discovery + transport underneath.

> **Implementation status (2026-12-11):** Implemented today: rung 0 + rung 2
> only (multicast + mDNS + UDP subnet sweep + QR/manual IP). Rungs 3–8
> (ICE/STUN/TURN, hotspot automation, Wi-Fi Direct/Aware, Bluetooth, QR Beam,
> link upload) are **not available**; signaling is a `/health` placeholder
> only. The ladder below is the design, with a per-rung status column.

## The ladder

| # | Path | Works when | Speed | Cost | Caveat | Status (2026-12-11) |
|---|---|---|---|---|---|---|
| 0 | Same LAN (mDNS + UDP multicast) | same router | 40–110 MB/s † | free | guest/AP isolation blocks it | **Implemented** (multicast + mDNS + UDP subnet sweep) |
| 1 | Phone hotspot | no shared network | 20–60 MB/s | free | iOS can't create hotspot programmatically — user taps it | Not available (no hotspot automation) |
| 2 | QR / manual IP | discovery blocked, same subnet | same as LAN | free | IP must be reachable; defeats AP isolation | **Implemented** (QR/manual IP) |
| 3 | P2P over internet (STUN + ICE hole punch) | normal NATs | 5–50 MB/s | free | fails ~15–30% (symmetric NAT/CGNAT) | Not available |
| 4 | Relay / TURN | anything incl. CGNAT | 2–20 MB/s | **egress** | only 100% path; use Cloudflare free tier | Not available |
| 5 | Link upload (encrypted, expiring) | recipient has no app | uplink-limited | storage | not P2P; WeTransfer-with-E2E | Not available |
| 6 | Wi-Fi Aware / Wi-Fi Direct | Android↔Android no router; iOS 26+ Aware | 20–80 MB/s | free | Android↔iOS interop still open upstream | Not available |
| 7 | Bluetooth | absolute last resort | ~0.1 MB/s | free | fine for contacts, useless for video | Not available |
| 8 | QR Beam (animated QR) | airplane mode, tiny files | bytes/s | free | novelty; <1 MB realistically | Not available |

LAN covers ~80% of stated scenarios. #3+#4 cover ~99%.

† **Speed reality (2026-12-11):** measured ~40.2 MB/s same-disk loopback
including the whole-file hash pre-pass (explicitly **not** an `iperf3`
ratio) and ~20 MB/s observed PC↔phone over Wi-Fi. The real-LAN gate —
≥85% of `iperf3`, 20 GB file, two machines — is still **OPEN** (no second
computer yet), so the 40–110 MB/s rung-0 figure above remains a design
expectation, not a measurement.

**Discovery specifics (2026-12-11):** the mDNS service type must be
`_easytransfer._tcp.local.` (`mdns-sd` 0.22 requires the `.local.` suffix);
browse is IPv4-only with non-loopback preferred; the subnet sweep is a UDP
probe (→ unicast announce reply), not an HTTP `/register`.

## Free-services map (verified Dec 2026, $0/month target)

> **Status (2026-12-11):** Unverified design map, not yet integrated (P3).
> Signaling today is a `/health` placeholder only; no STUN/TURN/Worker
> integration exists yet.

| Need | Service | Free allowance | Notes |
|---|---|---|---|
| STUN | `stun.cloudflare.com` (3478/udp) | unlimited | no key/account |
| TURN relay | Cloudflare Realtime | **1,000 GB egress/month free** (SFU+TURN shared), then $0.05/GB | **no hard stop** — monitor usage; per-allocation 50–100 Mbps documented |
| Signaling | Cloudflare Worker + Durable Object | 100k req/day, 13k GB-s/day, 5 GB storage | free `*.workers.dev`; hibernation WebSockets; 20:1 incoming-message billing discount |
| Web hosting | Cloudflare Pages | unlimited static, 100k req/day | browser receiver |
| Updates | self-hosted `expo-updates`-style or Tauri updater / GitHub Releases | free | Android: local Gradle builds |
| Distribution | GitHub Releases | free | Play Store is $25 one-time (not free); Apple $99/yr (later) |

Alternatives considered: Twilio TURN $0.40/GB (8× Cloudflare), self-hosted
coturn on a free VM (egress cost returns as VM bandwidth), LiveKit Cloud
free tier. Cloudflare is the pick; make TURN endpoints configurable so a
self-hosted coturn can replace it without app changes.

**Free-tier risks:** limits can change; TURN egress past 1,000 GB bills
with no published stop — cap relay usage in-app and make relay opt-in per
transfer above a threshold.

## NAT reality

10–25% of WebRTC sessions need TURN (carrier NAT, corporate firewalls,
symmetric NAT). Design: try direct ICE → TURN → link upload, in that
order, automatically. Never require port forwarding from normal users
(document it for power users: LocalSend-style manual IP + 53317 forward).

## Hotspot note

Phone hotspot = instant private LAN with no router. On Android the app
cannot toggle system hotspot without privileged APIs; guide the user
("turn on hotspot, connect this device"). iOS likewise manual.
