# 18 — Release artifacts (built 2026-12-13, PUBLISHED same day)

Fresh builds at the hotspot Inc-2 commit (2026-12-13 ~19:16;
GUI bundles + APK (manifest fix) rebuilt then; CLI/signaling/.so
from the same-day earlier builds below, sources unchanged since) (all gitignored `target/` outputs;
copies also under `%TEMP%\opencode\release-artifacts\` on the build
PC). **Published 2026-12-13** as GitHub Release `v0.1.0`
(https://github.com/amitnarw/easy-transfer/releases/tag/v0.1.0) —
all 7 assets uploaded and size-verified against this table (gh
used from a portable copy under `%TEMP%\opencode\gh-portable\`;
the MSI installer needs elevation and winget is absent on the
build machine; user ran one-time `gh auth login`). Installers
ship **unsigned** (code-signing decided against 2026-12-13 —
expect SmartScreen).

| Artifact | Bytes | SHA-256 | Built |
|---|---|---|---|
| NSIS `EasyTransfer_0.1.0_x64-setup.exe` | 6,004,857 | `EDD541580D3C027257DB8B74B88FB96E684833C2E61A1837B7ED256157F72FCD` | 2026-12-13 19:16 |
| MSI `EasyTransfer_0.1.0_x64_en-US.msi` | 8,925,184 | `3B6375E9674EE755ABB28956977625DFD44F44E458C954EBDAE34D32A67FF711` | 2026-12-13 19:16 |
| GUI `easy-transfer-desktop.exe` | 24,680,960 | `DE06B146EC2CE6FA9ABA026E4BCC700A4AFB83ED3D4AC99C7C489EFFE789F090` | 2026-12-13 19:16 |
| CLI `easy-transfer.exe` | 15,733,471 | `86C530066402E9266EAC580488637380CB9CC8C0CCD787AE0FDB1378863E9B87` | 2026-12-13 15:35 |
| Signaling `easy-transfer-signaling.exe` | 4,986,783 | `394288261e17fe9f2502a30b2721824498d15c85a76b8f15d758c4d72131b376` | 2026-12-13 16:04 |
| Android `.so` (arm64-v8a) | 17,469,768 | `95370D901949CA88159B6A559712E1BAB0D2D192B09FF1F5469C10375B1C57B6` | 2026-12-13 15:59 |
| Android APK (debug) `app-debug.apk` | 28,734,431 | `AB18F90829B23840A346C22F4292946493A6E2E9D1BB59F05B1440D77EF081DB` | 2026-12-13 18:51 |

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
