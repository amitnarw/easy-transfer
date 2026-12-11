# Sources (accessed 2026-12-11)

> **Researched vs used (2026-12-11):** Entries below mix research
> consulted with dependencies actually adopted. See "Implemented deps"
> addendum at the end for what shipped; Gobley/OxiKT/`quinn`/`rustls`
> were researched, **not used**.

## Repos (GitHub API verified)

- localsend/localsend — 103,276★, Apache-2.0, Dart; v1.19.0 2026-11-24.
  https://github.com/localsend/localsend
- localsend/protocol — v2.2 spec. https://github.com/localsend/protocol
- schlagmichdoch/PairDrop — 12,012★, GPL-3.0. https://github.com/schlagmichdoch/PairDrop
- syncthing/syncthing — 91,631★, MPL-2.0. https://github.com/syncthing/syncthing
- schollz/croc — 41,148★, MIT (PAKE, resume, relay). https://github.com/schollz/croc
- magic-wormhole/magic-wormhole — MIT (PAKE codes). https://github.com/magic-wormhole/magic-wormhole
- spieglt/FlyingCarpet — 5,407★, GPL-3.0, Rust+Tauri, hotspot+LAN v10.
- KDE/kdeconnect-kde — 4,249★, GPL-3.0.
- BIShare-project/bishare-flutter — 14★, Apache-2.0 (Flutter+Rust, links).
- seemoo-lab/owl — 1,576★ AWDL; seemoo-lab/opendrop — AirDrop compat (research).
- anacrolix/torrent (6,148★ Go), ikatson/rqbit (2,046★ Rust) — torrent libs.
- tauri-apps/tauri — 113,621★, v2.13.0 (2026-11-28).[^1]
- JetBrains/compose-multiplatform — 19,527★, v1.13.0 (2026-12-01); iOS stable since 1.8.0 (May 2025).[^1]
- JetBrains/kotlin, ktorio/ktor, square/okio, Kotlin/kotlinx-io.
- mozilla/uniffi-rs — 5,215★, v0.33.0 (2026-11-20, JNI bindgen experimental); UbiqueInnovation/oxikt + gobley/gobley (Rust↔KMP).
- quinn-rs/quinn (QUIC), rustls/rustls (TLS), BLAKE3-team/BLAKE3, keepsimple1/mdns-sd, tokio-rs/axum, bbqsrc/cargo-ndk.
- react-native-tvos/react-native-tvos (1,435★), Expo TV guide (docs.expo.dev/guides/building-for-tv, SDK 56 / tvos 0.85-stable).
- Genymobile/gnirehtet (reverse tethering, context), linuxmint/warpinator (1,608★).

## LocalSend issues / PRs / discussions

- #2469 WAN/STUN/TURN feature request; #3454 cellular; #3160 LAN+WAN background.
- #2670 WebRTC speed; #3604 HTTPS badge/mTLS evidence.
- Resume: #1191, #2440, #2820, #2824, #2934, #3682, #3741, #3762.
- Android TV: #249, #1220, #1264, #2190, #2409, #2476, #3335, #3627, #3837.
- Discussion #3655 "Sending files over the internet (WAN)" (incl. discovery-vs-transfer fact).
- PR #2204 "feat: webrtc discovery" merged 2026-11-23 (closes #1703); PR #3806 Wi-Fi Aware draft (Android↔Android, iOS↔iOS; A↔i interop open).
- v3 state note: Claudiney-Santos/localsend.koplugin `docs/localsend_protocol_v3.md` (v2.2 ships; WebRTC disabled).

## Reddit / articles

- r/software "easiest way to transfer PC↔phone" (LocalSend second-batch restart).
- r/androidapps "Is localsend still best offline" (2026-01): discovery failures outside home Wi-Fi; KDE Connect/Syncthing/Blip alternatives.
- r/foss "LocalSend (un)reliability" (500 MB PDFs, 5→35 min); "Is LocalSend dead?" (v3 WebRTC WIP); Android TV↔iPad Deco failure (2026-08).
- r/selfhosted "most underrated project LocalSend"; r/linux LocalSend thread; r/opensource hostel-Wi-Fi thread.
- Vecosys/XDA/Sekin/LionScripts/iTechGuides comparisons (2026): AirDrop vs Quick Share vs LocalSend.
- GreySpace guide (2026-12-04): six-app matrix incl. resume/checksum rows.
- note.com joseg Pixel 8a real-device test (2026-12-08): LocalSend 24 MB/4.89 s; PairDrop 24 MB/52.42 s; Quick Share↔AirDrop timeout + 10-min Everyone mode.
- Android Quick Share pages (25 m range, Windows app rules, QR-to-iPhone limits: 10 GB/24 h, 1,000 files, 20 recipients, 24 h expiry).

## Send Files to TV

- sendfilestotv.app; Play listing com.yablio.sendfilestotv (10M+, 4.3★, ~97K reviews, port 45001, ads/IAP) + 1★ review corpus; Pocket-lint Android TV roundup (2026-02).

## Platform & services

- Expo "Build Expo apps for TV" + config-tv README (react-native-tvos, EXPO_TV, DevClient limits; Expo Go unsupported on TV).
- react-native-webrtc README (no RN-Windows support — decisive against RN Windows).
- Cloudflare Realtime pricing/TURN docs (2026-09-22): STUN free unlimited; TURN $0.05/GB egress, first 1,000 GB/mo free; 50–100 Mbps/allocation documented limits.
- Cloudflare Durable Objects limits/pricing (2026): free 100k req/day, 13k GB-s/day, 5 GB; SQLite backend; hibernation WebSockets; 20:1 message discount.
- Apple multicast entitlement doc; Android NSD doc (NsdManager).
- Kotlin/Compose stability pages (kotlinlang.org): Android/iOS/Desktop Stable; Web Wasm Beta; CMP 1.13 platform minimums (Windows 10 x86-64/arm64).
- UniFFI changelog v0.33.0; OxiKT/Gobley docs (production Rust↔KMP).

## Implemented deps (addendum, 2026-12-11)

Shipped in the repo today: `mdns-sd` 0.22, `blake3`, `tokio`, `serde`,
`anyhow`, CLI-only `qrcode` 0.14, UniFFI 0.33.0 + JNA 5.14 (Android),
zxing + play-services-code-scanner (Android). Researched, **not used**:
Gobley/OxiKT, `quinn`, `rustls`.

[^1]: Tauri 2.13 / CMP 1.13 were cited as current at research time.
Desktop was unbuilt at research time (MSVC blocker then; first GUI slice
built 2026-12-11 after installing MSVC Build Tools); Android uses
Compose BOM 2024.10.01, not CMP.

*All pricing/limits re-verify at implementation time — free tiers change.*
