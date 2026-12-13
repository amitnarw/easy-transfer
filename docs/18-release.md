# 18 — Release artifacts (v0.1.0–v0.1.2 published 2026-12-13; v0.1.3 premium rebuild same evening)

Fresh builds at the premium-pass commit (2026-12-13 ~21:41;
GUI bundles + APK rebuilt then with press-only flows, line icons
and motion, docs/20; CLI/signaling/.so unchanged since the v0.1.0
builds below) (all gitignored `target/` outputs;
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
**v0.1.2 (sample-kit Light/Dark, docs/20) published 2026-12-13
night** — tag `v0.1.2` pushed at the Inc-3+4 commit, all 7 assets
uploaded (GUI/NSIS/MSI/APK rebuilt; CLI/signaling/.so unchanged),
sizes re-verified via `gh release view`:
https://github.com/amitnarw/easy-transfer/releases/tag/v0.1.2
**v0.1.3 (premium pass, docs/20) published 2026-12-13 night** —
tag `v0.1.3` pushed at the premium-pass commit, all 7 assets
uploaded (GUI/NSIS/MSI/APK rebuilt; CLI/signaling/.so unchanged),
sizes re-verified via `gh release view`:
https://github.com/amitnarw/easy-transfer/releases/tag/v0.1.3

| Artifact | Bytes | SHA-256 | Built |
|---|---|---|---|
| NSIS `EasyTransfer_0.1.0_x64-setup.exe` | 6,042,454 | `094BE39C6EBB2A15415051D70094BBEEEF564E54ED50C02EA9E26DD02E974E91` | 2026-12-13 21:41 |
| MSI `EasyTransfer_0.1.0_x64_en-US.msi` | 8,962,048 | `B8E3BEFC5EBF71A351D59860D5D1AC18559404E2A881D5DA2B69C9BFF0EAB96D` | 2026-12-13 21:41 |
| GUI `easy-transfer-desktop.exe` | 24,825,856 | `E746FA460687DEA13A44EE169A2FA76DEBB0447F9A4BBC94B62A35C521A8668C` | 2026-12-13 21:41 |
| CLI `easy-transfer.exe` | 15,733,471 | `86C530066402E9266EAC580488637380CB9CC8C0CCD787AE0FDB1378863E9B87` | 2026-12-13 15:35 |
| Signaling `easy-transfer-signaling.exe` | 4,986,783 | `394288261e17fe9f2502a30b2721824498d15c85a76b8f15d758c4d72131b376` | 2026-12-13 16:04 |
| Android `.so` (arm64-v8a) | 17,469,768 | `95370D901949CA88159B6A559712E1BAB0D2D192B09FF1F5469C10375B1C57B6` | 2026-12-13 15:59 |
| Android APK (debug) `app-debug.apk` | 29,185,293 | `D6924DC5141D2C0BC74585FCF587DBFBBAF48BA23193E2DCB6857BA1EEFE21C2` | 2026-12-13 21:39 |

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
