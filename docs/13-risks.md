# 13 — Risks, ranked

1. **Solo scope.** Six platforms is company-sized. Mitigation: milestone
   order, macOS/Linux as cheap Tauri targets, iOS phase 2.
2. **Rust learning curve.** Biggest personal risk. Mitigation: P0 is a
   CLI-only spike, 1–2 weeks, no UI — find out fast, cheaply.
3. **iOS receive is foreground-only.** OS policy. Set expectations in UI
   ("open EasyTransfer to receive").
4. **NAT traversal failure → relay cost.** 10–25% of sessions need TURN.
   Cloudflare free tier = 1,000 GB/mo, then $0.05/GB with **no hard stop**.
   Mitigate: in-app relay budget + configurable/self-hostable TURN endpoints.
5. **LocalSend ships resume + WebRTC.** PR #2204 already merged. Window =
   TV niche + big-file reliability. Move fast or accept a learning project.
6. **Support burden.** Discovery/firewall will be ~80% of bug reports.
   Build diagnostics early: reachability badges, logs, "why can't I see
   devices?" wizard.
7. **UniFFI/NDK plumbing.** ~2–3 days; Gobley/OxiKT as fallback tooling.
8. **Two UIs drift.** ~8 screens each. Keep dumb (render snapshots, send
   intents); shared conformance tests between engines' protocol layers.
9. **Free-tier dependency.** Limits can change without notice.
10. **Store review / signing costs.** Play $25 one-time; Apple $99/yr;
    Windows code signing ~$200/yr (all optional for v1 sideload/GitHub).
