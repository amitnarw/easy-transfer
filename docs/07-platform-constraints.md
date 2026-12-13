# 07 — Platform constraints (the brutal truths)

> **Implementation status (2026-12-11):** Historical/design research below,
> kept intact. Android-phone design is now validated on device (see Android
> specifics). Android TV is a plain-Compose skeleton; Windows desktop is an
> unbuilt scaffold; iOS/macOS/Linux/browser rows remain **untested design**.
>
> **Status (2026-12-13): supersedes the Windows clause above.** The
> Windows Tauri GUI shipped (P2 done 2026-12-11; polish left: code
> signing, Explorer integration, firewall/UAC guidance). P3 Phases
> 0–2 are done and Phase 3 direct (iroh) gates 1–3 PASS (M1+M2 mobile
> direct PASS; Gate 5 PC substitute legs PASS, formal firewall leg
> manual/open; Wi-Fi longevity PASS — 4 GiB, 361 s, 11.9 MB/s,
> hash-identical); mobile testing is CLOSED by user decision
> 2026-12-13 (Gate 4 and 2 GB-over-mobile waived; Wi-Fi only;
> free-only). Android TV remains a plain-Compose skeleton with the
> real-TV/emulator 5 GB gate open (needs TV image + x86_64 `.so`);
> iOS/macOS/Linux/browser (P5/P4) remain not started / **untested
> design**. The P0 real-LAN gate remains open/hardware-blocked.

| Platform | Receive in background? | Discovery | Save huge files | Gotchas to design around |
|---|---|---|---|---|
| **Android** | ✅ FGS (`dataSync`) + wake lock — implemented & verified screen-off/dozing | mDNS needs `MulticastLock`; NSD unreliable — use raw UDP (mDNS via `mdns-sd` now also works on device, with `.local.` suffix + IPv4-only caveats) | SAF folder picker (Android 17: subfolder required, e.g. `Download/EasyTransfer`) | No `MANAGE_EXTERNAL_STORAGE` (Play policy). Android 14+ FGS types. Battery-opt kills services → prompt exemption. Wi-Fi power-save halves throughput → `WifiLock` high-perf. |
| **Android TV** | ✅ same as Android | same | SAF, but picker UI poor on TV | Leanback launcher, D-pad focus, no touch. **QR on screen, phone scans.** Auto-accept trusted devices. Remote must accept transfers (LocalSend bug #249). **Status (2026-12-11): plain Compose/Material3 `TvActivity`, NO `androidx.tv` dependency, NO SAF picker (hardcoded `files/incoming`), Leanback banner still TODO, real-TV gate pending.** |
| **iOS** | ❌ **app must be foreground to receive** | `NSBonjourServices` + `NSLocalNetworkUsageDescription`; raw multicast needs Apple-approved entitlement | Files app OK; Photos fails >~2 GB video | Local Network denial fails silently → "fix it" flow. Share Extension to send. No programmatic hotspot. $99/yr Apple account. App Store scrutiny. **Untested design (2026-12-11).** |
| **Windows** | ✅ tray app (Tauri) | mDNS flaky; ship own responder + sweep/QR | NTFS fine | **Firewall inbound rule needs elevation (UAC)** or transfers fail while discovery works. Explorer "Send to"/context menu. Code signing ~$200/yr (optional). **Status (2026-12-11): Tauri GUI shipped (MSVC Build Tools installed; manual + discovered-peer send, prompted receive, tray/close-to-tray, NSIS+MSI bundles with silent install/uninstall verified); firewall/UAC guidance still untested.** |
| **macOS** | ✅ | Bonjour native | APFS fine | Sandbox network-server entitlement, notarization, Local Network prompt. Tauri target = mostly free after Windows. **Untested design (2026-12-11).** |
| **Linux** | ✅ | Avahi | ext4 fine | AppImage; ufw rules; glibc variance. Tauri target. **Untested design (2026-12-11).** |
| **Browser** | ❌ tab must stay open | signaling server | **Chromium only** streams to disk (FS Access API) | ~2 GB practical cap Safari/Firefox; no resume without FS Access. **Untested design (2026-12-11; P4).** |

## Filesystem ceilings

FAT32 = 4 GB/file (USB sticks!), exFAT 16 EB, NTFS/APFS/ext4 effectively
unlimited. Warn when destination FS cannot hold the file.

## Android specifics

- Foreground service type `dataSync` must be declared (Android 14+);
  `react-native-background-actions`-style aging libs avoided — we're
  native Kotlin + Rust FFI, FGS owned by the Kotlin shell.
  **Implemented & validated (2026-12-11):** `dataSync` FGS + wake lock +
  `WIFI_MODE_FULL_HIGH_PERF` `WifiLock` + `MulticastLock` — PC→phone
  receive verified screen-off/dozing, hash match. Note `compileSdk`/
  `targetSdk`=35, `minSdk`=26; arm64-v8a-only `.so` blocks x86_64
  emulator/TV testing.
- SAF (`ACTION_OPEN_DOCUMENT_TREE`) for user-chosen save folders;
  media via MediaStore where appropriate. **Discovered on Android 17:**
  top-level trees (storage root *and* `Download` itself) are refused
  ("Can't use this folder") — users must pick/create a subfolder such as
  `Download/EasyTransfer`. Persistable URI grants work across reboots.
  Receives stage in app-private `incoming`, then are fully copied to the
  SAF folder and staging is deleted — invisible in Files until SAF is
  picked; extra full-file copy cost.
- NSD (`NsdManager`) is flaky → raw UDP multicast + HTTP `/register`,
  exactly like LocalSend. `MulticastLock` required. **Partly superseded
  (2026-12-11):** mDNS via `mdns-sd` (`_easytransfer._tcp`) works on
  device alongside raw multicast — `.local.` suffix + IPv4-only caveats.
- TV: `androidx.tv:tv-material` (first-party leanback), D-pad focus
  engine, overscan-safe layouts, 10-foot type. **Implementation note
  (2026-12-11):** the shipped TV skeleton uses plain Compose/Material3 +
  `FocusRequester` instead (NO `androidx.tv` dependency, NO SAF picker —
  hardcoded `files/incoming`; Leanback banner still TODO, real-TV gate
  pending) — `tv-material` 1.1.x requires Kotlin
  2.1.20/Compose 1.10.3 (incompatible with current pins); 1.0.1 is the
  compatible pin if/when browse UI justifies it. QR is rendered as a
  Bitmap (zxing-core); height-aware sizing keeps it on-screen.

## iOS specifics (phase 2)

Engine compiles unchanged (`aarch64-apple-ios` static lib); UI via
Compose Multiplatform (Stable for iOS since CMP 1.8.0, May 2025).
Constraints above are OS policy, not framework limits.
