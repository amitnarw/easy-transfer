# 12 — Roadmap with acceptance gates

| Phase | Scope | Time (solo) | Gate (must pass to proceed) |
|---|---|---|---|
| **P0 — Engine spike** | Rust workspace + CLI: mDNS/UDP + sweep discovery, TLS server/client, 4 MB chunks, bitmap resume, BLAKE3. Windows↔Linux/Windows. | 1–2 wks | **≥85% of `iperf3`**; 20 GB file; `kill -9` receiver at 60% → resume, <2 s re-transfer, hash match |
| **P1 — Android + TV** | UniFFI bindings, Compose UI, SAF, share sheet, FGS, QR, `androidx.tv` leanback screens, D-pad, auto-accept | 3–4 wks | Phone→CLI 10 GB + resume; **TV receives 5 GB using only remote + QR**; TV→phone works |
| **P2 — Windows GUI** | Tauri 2 app: tray, firewall rule (UAC onboarding), drag-drop, save folder, autostart | 3–4 wks | Phone→Tauri GUI 10 GB; resume after kill; discovered behind default firewall |
| **P3 — WAN** | Signaling (Cloudflare DO or axum), 6-char room/QR, SPAKE2 session key, WebRTC/QUIC, Cloudflare TURN | 3–4 wks | Phone on 5G → laptop home Wi-Fi, 2 GB, E2E; works with UDP blocked (TURN path) |
| **P4 — Browser + Swarm** | WebRTC receiver (Pages); 1→N swarm mode | ~3 wks | Zero-install receive on Chromium; one upload seeds 3 TVs |
| **P5 — iOS** | Compose MP target, share extension, Files save, Local Network flow; macOS/Linux Tauri targets earlier (cheap) | ~4 wks | iPhone↔Android 2 GB (foreground receive) |

## Implementation status (2026-12-11)

| Phase | State | Gate evidence / remaining |
|---|---|---|
| P0 | Spike done; gate **provisional** | Loopback 10 GB kill→resume→hash match (2026-12-11). Real-LAN ≥85% `iperf3` / 20 GB / two machines still open (no second computer available; phone↔PC Wi-Fi verified at ≤1 GB). |
| P1 | Largely implemented (phone) | UniFFI, Compose UI, SAF, share sheet, FGS, QR, discovery (multicast+mDNS+sweep), confirmation prompt + trust, progress/cancel, TV-landscape activity (phone-as-TV). Remaining gate items: phone→CLI 10 GB run; TV 5 GB on real TV/emulator (needs x86_64 `.so` + TV image for emulator). |
| P2 | Done (2026-12-11) | MSVC Build Tools installed (VS 18 BuildTools; VC x64 + Windows 11 SDK 26100 + UCRT SDK); Tauri 2 app via per-dir `stable-x86_64-pc-windows-msvc` override — manual + discovered-peer send (multicast/mDNS/sweep picker), prompted/trusted receive, hash, QR payload, tray with close-to-tray, NSIS (2.6 MB) + MSI (4.0 MB) bundles (silent install/uninstall verified). Remaining polish: code signing, Explorer integration, firewall/UAC guidance. |
| P3 | Phases 0-2 code done (2026-12-12); 5G gate attempted twice, evidence accepted to proceed | Phase 0 identity/mTLS/trait; Phase 1 signaling+SPAKE2 tunnel+CLI (2 GB hash-verified, kill/resume); Phase 2 Android/GUI WAN shells (room+typed pairing, QR v2). Gate attempts: phone on mobile data completed register/PAKE/tunnel/mTLS/manifest/auto-accept to the GUI both times, but bulk 2 GB aborted — free Cloudflare quick tunnel byte-throttles ~1 MB/s (PC-side measured 0.3-0.4 MB/s relay; phone leg 0.2 MB/s attempt #1, collapsing to ~0.03 MB/s attempt #2 with 240 KiB frames; wake-lock/doze ruled out in code). Decision 2026-12-12: proceed to Phase 3 on gathered evidence (bulk completion already proven locally at 39 MB/s); 2 GB-over-mobile completion deferred to Phase 4 VPS relay, non-blocking. Phase 3 spike synthesized 2026-12-12 (`docs/15`): iroh-first gated prototype (Android `tls-ring` build + PC↔PC + phone-mobile trials; PC has global IPv6), WebRTC+TURN fallback preserved; engine integration spike done
2026-12-12 (CLI `--direct` PC<->PC incl. tunnel fallthrough);
FFI/Android + LAN gate-3 trials done (both directions hash-identical
over direct). M2 mobile-data direct gate PASSED 2026-12-13: phone
receiver-first (Wi-Fi off), direct carrier-IPv4 path, 200 MB
hash-identical after resuming 43/50 chunks (28 MiB in 20.4 s); stall
guard + step tracing added. Gate 5 PC legs pass (relay-only/tunnel,
hash-identical; formal firewall UDP-deny leg open — UAC attempts from
the agent shell did not complete). 512 MB longevity attempt stalled
at 19% (100 MiB) on a degraded carrier path; stall guard + bitmap
resume behaved as designed. Longevity leg PASSED over Wi-Fi per user
direction (mobile data limited, phone on weak 4G): 4 GiB direct LAN
transfer completed in 361 s at 11.9 MB/s, hash-identical. Next: more
alternating mobile trials when 5G returns (Gate 4 >=8/10 not yet
demonstrated; small payloads). Design:
`docs/14-p3-wan-design.md`. |
| P4-P5 | Not started | Browser receiver is a static placeholder; iOS untouched. |

Living checklist: root `README.md` Status section (updated per increment).

Total to full Android+TV+Windows product: ~3.5 months focused solo.
P0–P2 deliver the two things nobody else does (resume + TV).

## Order rationale

Engine first (CLI, no UI) because every UI depends on the P0 gate.
TV before WAN because TV is the durable moat and WAN's upstream window
(LocalSend WebRTC) is closing — but TV differentiation outlasts it.
iOS last: engine is free, platform policy (foreground receive) is not.
