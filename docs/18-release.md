# 18 — Release artifacts (v0.1.0 published 2026-12-13; v0.1.1 UX rebuild same evening)

Fresh builds at the UX Inc-2 commit (2026-12-13 ~20:45;
GUI bundles + APK rebuilt then with the simple-flow redesign,
docs/20; CLI/signaling/.so unchanged since the v0.1.0 builds
below) (all gitignored `target/` outputs;
copies also under `%TEMP%\opencode\release-artifacts\` on the build
PC). **Published 2026-12-13** as GitHub Release `v0.1.0`
(https://github.com/amitnarw/easy-transfer/releases/tag/v0.1.0) —
all 7 assets uploaded and size-verified against this table (gh
used from a portable copy under `%TEMP%\opencode\gh-portable\`;
the MSI installer needs elevation and winget is absent on the
build machine; user ran one-time `gh auth login`). Installers
ship **unsigned** (code-signing decided against 2026-12-13 —
expect SmartScreen). **v0.1.1 (UX redesign, docs/20) published
2026-12-13 evening** — tag `v0.1.1` pushed at the UX Inc-2
commit, all 7 assets uploaded (GUI/NSIS/MSI/APK rebuilt that
evening; CLI/signaling/.so unchanged from v0.1.0), sizes
re-verified via `gh release view`:
https://github.com/amitnarw/easy-transfer/releases/tag/v0.1.1

| Artifact | Bytes | SHA-256 | Built |
|---|---|---|---|
| NSIS `EasyTransfer_0.1.0_x64-setup.exe` | 6,025,772 | `0E9438E9C966FBBC936B1DA7D3A6861152937066592FA721881EBB2943978431` | 2026-12-13 20:45 |
| MSI `EasyTransfer_0.1.0_x64_en-US.msi` | 8,945,664 | `53F7FA012CB5532446ECAB196E2F3C9F11B6DDF7DEE4EA9371DD41D1FDDE8CE9` | 2026-12-13 20:45 |
| GUI `easy-transfer-desktop.exe` | 24,828,416 | `FBA8996EE190857BFC32D6E74DDD4B4B163E837A9D324E4F1D62B968D5017AFC` | 2026-12-13 20:45 |
| CLI `easy-transfer.exe` | 15,733,471 | `86C530066402E9266EAC580488637380CB9CC8C0CCD787AE0FDB1378863E9B87` | 2026-12-13 15:35 |
| Signaling `easy-transfer-signaling.exe` | 4,986,783 | `394288261e17fe9f2502a30b2721824498d15c85a76b8f15d758c4d72131b376` | 2026-12-13 16:04 |
| Android `.so` (arm64-v8a) | 17,469,768 | `95370D901949CA88159B6A559712E1BAB0D2D192B09FF1F5469C10375B1C57B6` | 2026-12-13 15:59 |
| Android APK (debug) `app-debug.apk` | 28,748,997 | `F0D808AE098E9B623BCD3864B0AE78D4389D2BFAE1734BB45CB8F5C9A271729A` | 2026-12-13 20:42 |

Paths: GUI/installers under
`apps/desktop/src-tauri/target/release/` (`bundle/nsis|msi/`),
CLI under `target/release/`, signaling under
`server/signaling/target/release/`, APK under
`apps/android/app/build/outputs/apk/debug/`, `.so` under
`apps/android/app/src/main/jniLibs/arm64-v8a/`.

Build notes: NSIS/MSI via `npm run tauri build` (MSI grew vs
Dec 11 — `direct-iroh` now linked into GUI); APK via
`cargo ndk -t arm64-v8a` + `gradlew assembleDebug --offline`
(APK zip carries only the app `.so` + JetBrains/androidx libs, no
stray iroh libs). Signaling binary was refreshed 16:04 after
stopping the stale 18787 instance that locked the old exe
(Windows file lock); the restarted instance (swarm-capable build)
serves `127.0.0.1:18787` (`/v1/info` 200 verified). Published
2026-12-13: tag `v0.1.0` pushed, release created with the table
above as assets, sizes re-verified via `gh release view`.
