# 13 — Risks, ranked

1. **Solo scope.** Six platforms is company-sized. Mitigation: milestone
   order, macOS/Linux as cheap Tauri targets, iOS phase 2.
   Status (2026-12-11): materializing as placeholder platforms —
   desktop/web/iOS/signaling are stubs while the P0 CLI + P1 Android
   phone/TV slice are real. Risk remains open.
   **Status (2026-12-13): partially retired.** Desktop GUI (P2) and
   the signaling server + WAN clients (P3 Phases 0–2) are real, not
   stubs; web (P4) and iOS (P5) remain not started and TV remains a
   plain-Compose skeleton (real-TV gate open). Scope risk remains
   open for the unbuilt platforms.
2. **Rust learning curve.** Biggest personal risk. Mitigation: P0 is a
   CLI-only spike, 1–2 weeks, no UI — find out fast, cheaply.
   **Retired/mitigated 2026-12-11:** P0 CLI (loopback + Wi-Fi verified)
   and the P1 Android phone slice landed; the spike de-risked this.
3. **iOS receive is foreground-only.** OS policy. Set expectations in UI
   ("open EasyTransfer to receive").
4. **NAT traversal failure → relay cost.** 10–25% of sessions need TURN.
   Cloudflare free tier = 1,000 GB/mo, then $0.05/GB with **no hard stop**.
   Mitigate: in-app relay budget + configurable/self-hostable TURN endpoints.
   Status (2026-12-11): still valid/open — WAN/TURN (P3) not built yet;
   no relay spend incurred, but the cost exposure is unchanged.
   **Status (2026-12-13): superseded as written.** P3 Phases 0–2 are
   done and Phase 3 direct (iroh) gates 1–3 PASS (M1+M2 mobile direct
   PASS; Gate 5 PC substitute legs PASS, formal firewall leg
   manual/open; Wi-Fi longevity PASS — 4 GiB, 361 s, 11.9 MB/s,
   hash-identical). NAT traversal no longer defaults to paid TURN:
   user decision 2026-12-13 is free-only (no paid services/cards) with
   iroh primary + signaling tunnel fallback and WebRTC preserved/
   P4-forced, so the per-GB TURN cost exposure is removed by
   constraint rather than by a relay budget. Residual risk: sessions
   that need the tunnel/WebRTC fallback still depend on free-tier/
   self-hosted endpoints (see risk 9 and `14-p3-wan-design.md`).
   Mobile testing is CLOSED (Gate 4 ≥8/10 and 2 GB-over-mobile
   waived; Wi-Fi only henceforth).
5. **LocalSend ships resume + WebRTC.** PR #2204 already merged. Window =
   TV niche + big-file reliability. Move fast or accept a learning project.
   Status (2026-12-11): still valid/open — the window has not widened;
   TV + big-file reliability remain the wedge.
6. **Support burden.** Discovery/firewall will be ~80% of bug reports.
   Build diagnostics early: reachability badges, logs, "why can't I see
   devices?" wizard.
   Status (2026-12-11): diagnostics NOT built — no reachability badges
   or "why can't I see devices?" wizard in any UI yet. Discovery bugs
   have already bitten: self/IPv6 duplicate mDNS peers, mDNS suffix
   handling. Risk open and already materializing.
7. **UniFFI/NDK plumbing.** ~2–3 days; Gobley/OxiKT as fallback tooling.
   **Retired 2026-12-11:** UniFFI 0.33 surface + Kotlin bindings +
   `arm64-v8a` `.so` via `cargo-ndk` landed and load on device
   (`engineVersion=0.1.0`); phone↔PC transfers hash-verified both ways.
8. **Two UIs drift.** ~8 screens each. Keep dumb (render snapshots, send
   intents); shared conformance tests between engines' protocol layers.
9. **Free-tier dependency.** Limits can change without notice.
10. **Store review / signing costs.** Play $25 one-time; Apple $99/yr;
    Windows code signing ~$200/yr (all optional for v1 sideload/GitHub).

## Discovered risks (2026-12-11)

11. **Unauthenticated LAN trust.** Plain TCP, no TLS/cert/keypair; the
    "fingerprint" is a spoofable unauthenticated string (CLI:
    BLAKE3(alias:port); Android: persisted random UUID) used as a
    display/trust string, and trusted-device auto-accept trusts it.
    Anyone on the LAN can spoof a trusted fingerprint.
    **Status 2026-12-12: mitigated on LAN** — mTLS cert pinning +
    authenticated-fingerprint trust (Phase 0); WAN trust still to come (Phase 1+).
12. **Bitmap not bound to transfer identity.** Receiver trusts the
    on-disk bitmap sidecar unbound to transferId/size/chunk hashes →
    wrong-file resume corruption risk if the partial is mismatched.
    (Real IDs are `pid-seconds` per send; wire session is `"p0-session"`.)
13. **Same-basename collisions.** File `id` = `file_name` (sender
    flattens paths) → two files with the same basename collide.
14. **Android 17 SAF subfolder restriction.** SAF receive folder must
    be a subfolder (e.g. `Download/EasyTransfer`), not the root —
    permanent URI grants are constrained accordingly.
15. **arm64-only native library.** Only `arm64-v8a` `.so` is built →
    blocks emulator and real Android TV testing (no x86_64/emulator
    receive verification yet).
16. **Tauri/desktop build blocked.** ~~P2 Windows GUI build is blocked on
    MSVC Build Tools on the dev machine.~~ **Retired 2026-12-11:** minimal
    MSVC Build Tools installed (VS 18 BuildTools); desktop app builds and
    runs via `tauri build` (NSIS/MSI bundles built, silent-install tested).
17. **Per-chunk persist + double-hash costs.** Bitmap save/flush +
    file reopen per 4 MiB chunk, sender whole-file hash pre-pass +
    per-chunk re-read/re-hash, receiver per-chunk alloc/hash/flush +
    whole-file re-hash — known top performance costs, still to
    quantify on device at large sizes (see `11-performance.md`).
