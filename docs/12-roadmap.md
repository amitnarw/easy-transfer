# 12 — Roadmap with acceptance gates

| Phase | Scope | Time (solo) | Gate (must pass to proceed) |
|---|---|---|---|
| **P0 — Engine spike** | Rust workspace + CLI: mDNS/UDP + sweep discovery, TLS server/client, 4 MB chunks, bitmap resume, BLAKE3. Windows↔Linux/Windows. | 1–2 wks | **≥85% of `iperf3`**; 20 GB file; `kill -9` receiver at 60% → resume, <2 s re-transfer, hash match |
| **P1 — Android + TV** | UniFFI bindings, Compose UI, SAF, share sheet, FGS, QR, `androidx.tv` leanback screens, D-pad, auto-accept | 3–4 wks | Phone→CLI 10 GB + resume; **TV receives 5 GB using only remote + QR**; TV→phone works |
| **P2 — Windows GUI** | Tauri 2 app: tray, firewall rule (UAC onboarding), drag-drop, save folder, autostart | 3–4 wks | Phone→Tauri GUI 10 GB; resume after kill; discovered behind default firewall |
| **P3 — WAN** | Signaling (axum WS; Cloudflare DO port later), room/QR + typed pairing, SPAKE2 session key, iroh direct primary behind the transport seam with signaling-tunnel final fallback (WebRTC+TURN preserved fallback, P4-browser-forced) | 3–4 wks | Original gate: phone on 5G → laptop home Wi-Fi, 2 GB, E2E; works with UDP blocked. Mobile-count / 2 GB-over-mobile parts waived by user decision 2026-12-13 (see Implementation status) |
| **P4 — Browser + Swarm** | WebRTC receiver (Pages); 1→N swarm mode | ~3 wks | Zero-install receive on Chromium; one upload seeds 3 TVs |
| **P5 — iOS** | Compose MP target, share extension, Files save, Local Network flow; macOS/Linux Tauri targets earlier (cheap) | ~4 wks | iPhone↔Android 2 GB (foreground receive) |

## Implementation status (2026-12-13)

| Phase | State | Gate evidence / remaining |
|---|---|---|
| P0 | Spike done; gate **provisional** | Loopback 10 GB kill→resume→hash match (2026-12-11). Real-LAN ≥85% `iperf3` / 20 GB / two machines still open (no second computer available; phone↔PC Wi-Fi verified at ≤1 GB). |
| P1 | Largely implemented (phone) | UniFFI, Compose UI, SAF, share sheet, FGS, QR, discovery (multicast+mDNS+sweep), confirmation prompt + trust, progress/cancel, TV-landscape activity (phone-as-TV). Remaining gate items: phone→CLI 10 GB run; TV 5 GB on real TV/emulator (needs x86_64 `.so` + TV image for emulator). |
| P2 | Done (2026-12-11) | MSVC Build Tools installed (VS 18 BuildTools; VC x64 + Windows 11 SDK 26100 + UCRT SDK); Tauri 2 app via per-dir `stable-x86_64-pc-windows-msvc` override — manual + discovered-peer send (multicast/mDNS/sweep picker), prompted/trusted receive, hash, QR payload, tray with close-to-tray, NSIS (2.6 MB) + MSI (4.0 MB) bundles (silent install/uninstall verified). Remaining polish: code signing, Explorer integration, firewall/UAC guidance. |
| P3 | Phases 0–3 complete (2026-12-13); Phase 4 hosting decision pending | **Completed:** Phase 0 identity/mTLS/trait (2026-12-12); Phase 1 signaling+SPAKE2 tunnel+CLI (2 GB hash-verified, kill/resume at 39 MB/s loopback); Phase 2 Android/GUI WAN shells (room+typed pairing, QR v2) — the two quick-tunnel 5G gate attempts proved the internet path (register/PAKE/tunnel/mTLS/manifest/auto-accept) but bulk was byte-throttled (~0.2–0.4 MB/s PC-side; phone leg collapsing to ~0.03 MB/s on attempt #2; wake-lock/doze ruled out), so the 2026-12-12 decision was to proceed to Phase 3 on that evidence. Phase 3: spike gates 1–2 PASS 2026-12-12 (PC↔PC 512 MB @ 87 MB/s hash-identical; Android arm64 `tls-ring` build clean, aws-lc absent); engine integration + FFI/Android done; Gate 3 LAN PASS both directions (2 GiB phone→PC with kill/resume; 512 MiB PC→phone); M1 PASS phone→PC 200 MB over mobile data (2026-12-12); M2 PASS PC→phone 200 MB over mobile data (2026-12-13) after cross-session resume 43/50 → 50/50 chunks (first run stalled on carrier-path silence; sender 120 s stall guard + direct step tracing now in build); Gate 5 PC legs PASS with the stall-guard build (direct IPv6 18.1 MB/s, relay-only 18.4 MB/s, tunnel fallback 81.0 MB/s, all hash-identical); Wi-Fi longevity PASS — PC→phone 4 GiB `long4.bin` direct LAN, 361.23 s (≥5 min), 11.9 MB/s, 1024 chunks, SAF SHA-256 `8479e43911dc45e89f934fe48d01297e16f51d17aa561d4d1c216b1ae0fcddca` = source (duration evidence, not a mobile trial). **Waived by user decision 2026-12-13:** mobile 5G/4G testing is CLOSED (tested properly; no more mobile trials; all further transfer testing on Wi-Fi only) — Gate 4's literal ≥8/10 count (achieved: 2 completed mobile direct transfers + 1 incomplete 512 MB longevity attempt: ~100 MiB, 25/128 chunks, ~14 min at ~0.12 MB/s on weak 4G, then the carrier path died, stall guard fired cleanly, bitmap preserved in stem sidecars `big512.et-partial`/`big512.et-bitmap`) and the "2 GB over mobile" gate are WAIVED; the remaining ~412 MB of that parked partial must NOT be resumed on mobile (limited mobile data). GUI direct wiring + on-device GUI↔phone smoke DONE 2026-12-13 (CDP-driven embedded `tauri build` binary invoking `start_direct_send`; phone SAF hash-identical, receiver direct steps logged); sender-side relay-size warning (>100 MiB tunnel sends) and Explorer "Send with EasyTransfer" registry verb also landed (argv prefill future work). **Remaining:** Phase 4 free-tier/self-host (BYO) hosting decision PARKED by user decision 2026-12-13 (decide later; + deploy/abuse smoke test when chosen) under the hard free-only constraint (no paid services/cards, no iroh Pro, Tailscale declined); formal Gate 5 firewall UDP-deny leg OPEN/manual (elevated attempts from the agent shell never completed UAC; commands in `docs/15`). JNI-context hardening DONE 2026-12-13 (`jni` 0.22.4 + Kotlin `NativeBridge` Application-context global ref; on-device logcat proof + Wi-Fi direct smoke PASS). Adoption + full Gate 4 count table: `docs/15-p3-phase3-spike.md`; design: `docs/14-p3-wan-design.md`. |
| P4-P5 | Not started | Browser receiver is a static placeholder; iOS untouched. |

Living checklist: root `README.md` Status section (updated per increment).

Total to full Android+TV+Windows product: ~3.5 months focused solo.
P0–P2 deliver the two things nobody else does (resume + TV).

## Order rationale

Engine first (CLI, no UI) because every UI depends on the P0 gate.
TV before WAN because TV is the durable moat and WAN's upstream window
(LocalSend WebRTC) is closing — but TV differentiation outlasts it.
iOS last: engine is free, platform policy (foreground receive) is not.
