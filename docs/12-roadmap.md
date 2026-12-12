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
| P3 | Phases 0-1 done (2026-12-12) | Phase 0: identity + LAN mTLS + trait + bitmap binding (device-verified). Phase 1: axum WS signaling (register/presence/rooms), SPAKE2-QR pairing, AEAD tunnel relay, CLI WAN — 2 GB hash-verified + kill/resume (255 chunks skipped), wrong-secret rejected. Next: Phase 2 Android/GUI WAN → official 5G gate. Design: `docs/14-p3-wan-design.md`. |
| P4-P5 | Not started | Browser receiver is a static placeholder; iOS untouched. |

Living checklist: root `README.md` Status section (updated per increment).

Total to full Android+TV+Windows product: ~3.5 months focused solo.
P0–P2 deliver the two things nobody else does (resume + TV).

## Order rationale

Engine first (CLI, no UI) because every UI depends on the P0 gate.
TV before WAN because TV is the durable moat and WAN's upstream window
(LocalSend WebRTC) is closing — but TV differentiation outlasts it.
iOS last: engine is free, platform policy (foreground receive) is not.
