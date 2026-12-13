# 18 — Local release artifacts (built 2026-12-13, not yet uploaded)

Fresh builds at the one-click-hotspot commit (2026-12-13 ~17:45;
GUI bundles + APK rebuilt then; CLI/signaling/.so from the
same-day earlier builds below, sources unchanged since) (all gitignored `target/` outputs;
copies also under `%TEMP%\opencode\release-artifacts\` on the build
PC). GitHub Release upload is blocked: the `gh` CLI is not installed
on the build machine (`winget install GitHub.cli` + `gh auth login`
are user-side steps). Installers ship **unsigned** (code-signing
decided against 2026-12-13 — expect SmartScreen).

| Artifact | Bytes | SHA-256 | Built |
|---|---|---|---|
| NSIS `EasyTransfer_0.1.0_x64-setup.exe` | 6,005,448 | `41023C23EEC3E8489EF09E8E79BA16C7C756B407BBE459A727A7255E74172982` | 2026-12-13 17:46 |
| MSI `EasyTransfer_0.1.0_x64_en-US.msi` | 8,925,184 | `5BAAE5EB204FD15B3273A75C84508463F2CBBEA4ED836D6C0D93B248B0AE0781` | 2026-12-13 17:45 |
| GUI `easy-transfer-desktop.exe` | 24,680,960 | `419D56B952927FEDCDC669555CD4FEEA1C690B8E5209C3B45BCB12DB7EEAB61B` | 2026-12-13 17:46 |
| CLI `easy-transfer.exe` | 15,733,471 | `86C530066402E9266EAC580488637380CB9CC8C0CCD787AE0FDB1378863E9B87` | 2026-12-13 15:35 |
| Signaling `easy-transfer-signaling.exe` | 4,986,783 | `394288261e17fe9f2502a30b2721824498d15c85a76b8f15d758c4d72131b376` | 2026-12-13 16:04 |
| Android `.so` (arm64-v8a) | 17,469,768 | `95370D901949CA88159B6A559712E1BAB0D2D192B09FF1F5469C10375B1C57B6` | 2026-12-13 15:59 |
| Android APK (debug) `app-debug.apk` | 28,734,431 | `0D69AE0366A6735AD55F31582CCBCC3A8D705362C940D93D1F6D01A3DBC382CC` | 2026-12-13 17:42 |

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
serves `127.0.0.1:18787` (`/v1/info` 200 verified). To publish:
install/auth `gh`, tag `v0.1.0`, upload the table above.
