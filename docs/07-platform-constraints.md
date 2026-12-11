# 07 — Platform constraints (the brutal truths)

| Platform | Receive in background? | Discovery | Save huge files | Gotchas to design around |
|---|---|---|---|---|
| **Android** | ✅ FGS (`dataSync`) + wake lock | mDNS needs `MulticastLock`; NSD unreliable — use raw UDP | SAF folder picker | No `MANAGE_EXTERNAL_STORAGE` (Play policy). Android 14+ FGS types. Battery-opt kills services → prompt exemption. Wi-Fi power-save halves throughput → `WifiLock` high-perf. |
| **Android TV** | ✅ same as Android | same | SAF, but picker UI poor on TV | Leanback launcher, D-pad focus, no touch. **QR on screen, phone scans.** Auto-accept trusted devices. Remote must accept transfers (LocalSend bug #249). |
| **iOS** | ❌ **app must be foreground to receive** | `NSBonjourServices` + `NSLocalNetworkUsageDescription`; raw multicast needs Apple-approved entitlement | Files app OK; Photos fails >~2 GB video | Local Network denial fails silently → "fix it" flow. Share Extension to send. No programmatic hotspot. $99/yr Apple account. App Store scrutiny. |
| **Windows** | ✅ tray app (Tauri) | mDNS flaky; ship own responder + sweep/QR | NTFS fine | **Firewall inbound rule needs elevation (UAC)** or transfers fail while discovery works. Explorer "Send to"/context menu. Code signing ~$200/yr (optional). |
| **macOS** | ✅ | Bonjour native | APFS fine | Sandbox network-server entitlement, notarization, Local Network prompt. Tauri target = mostly free after Windows. |
| **Linux** | ✅ | Avahi | ext4 fine | AppImage; ufw rules; glibc variance. Tauri target. |
| **Browser** | ❌ tab must stay open | signaling server | **Chromium only** streams to disk (FS Access API) | ~2 GB practical cap Safari/Firefox; no resume without FS Access. |

## Filesystem ceilings

FAT32 = 4 GB/file (USB sticks!), exFAT 16 EB, NTFS/APFS/ext4 effectively
unlimited. Warn when destination FS cannot hold the file.

## Android specifics

- Foreground service type `dataSync` must be declared (Android 14+);
  `react-native-background-actions`-style aging libs avoided — we're
  native Kotlin + Rust FFI, FGS owned by the Kotlin shell.
- SAF (`ACTION_OPEN_DOCUMENT_TREE`) for user-chosen save folders;
  media via MediaStore where appropriate.
- NSD (`NsdManager`) is flaky → raw UDP multicast + HTTP `/register`,
  exactly like LocalSend. `MulticastLock` required.
- TV: `androidx.tv:tv-material` (first-party leanback), D-pad focus
  engine, overscan-safe layouts, 10-foot type.

## iOS specifics (phase 2)

Engine compiles unchanged (`aarch64-apple-ios` static lib); UI via
Compose Multiplatform (Stable for iOS since CMP 1.8.0, May 2025).
Constraints above are OS policy, not framework limits.
