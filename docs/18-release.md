# 18 — Local release artifacts (built 2026-12-13, not yet uploaded)

Fresh builds at HEAD `05afddc` (all gitignored `target/` outputs;
copies also under `%TEMP%\opencode\release-artifacts\` on the build
PC). GitHub Release upload is blocked: the `gh` CLI is not installed
on the build machine (`winget install GitHub.cli` + `gh auth login`
are user-side steps). Installers ship **unsigned** (code-signing
decided against 2026-12-13 — expect SmartScreen).

| Artifact | Bytes | SHA-256 | Built |
|---|---|---|---|
| NSIS `EasyTransfer_0.1.0_x64-setup.exe` | 5,985,795 | `BB16770A508C2A388224406C45A39CB83B3A7B75B3C776C066CD0DB3CC8651E4` | 2026-12-13 15:53 |
| MSI `EasyTransfer_0.1.0_x64_en-US.msi` | 8,884,224 | `DEB99907946483ADB367DC9368DB0481F1DF4B6B4F15EFB3053327BF28A074D5` | 2026-12-13 15:53 |
| GUI `easy-transfer-desktop.exe` | 24,598,016 | `7DD68AB678932CAB3C3403013A109F8BAE839C4E77849002250F12530C46EE5B` | 2026-12-13 15:53 |
| CLI `easy-transfer.exe` | 15,733,471 | `86C530066402E9266EAC580488637380CB9CC8C0CCD787AE0FDB1378863E9B87` | 2026-12-13 15:35 |
| Signaling `easy-transfer-signaling.exe` | 4,986,783 | `394288261e17fe9f2502a30b2721824498d15c85a76b8f15d758c4d72131b376` | 2026-12-13 16:04 |
| Android `.so` (arm64-v8a) | 17,469,768 | `95370D901949CA88159B6A559712E1BAB0D2D192B09FF1F5469C10375B1C57B6` | 2026-12-13 15:59 |
| Android APK (debug) `app-debug.apk` | 28,749,616 | `F752E5B3AF73685BF72A22BABC8D08E1D7C9A2B08B50AB842C7058430A09BD84` | 2026-12-13 16:02 |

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
