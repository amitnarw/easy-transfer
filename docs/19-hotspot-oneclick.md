# 19 — One-click hotspot direct (spike PASS 2026-12-13, Inc 1 shipped)

Goal: the user picks **Hotspot direct** in-app instead of manually
toggling Windows/Android radios. Topology (decided 2026-12-13):
**laptop hosts, phone joins** — the PC side has the capable API; the
phone side joins with one unavoidable Android system confirmation.

## Spike (experiments/hotspot-spike, standalone Rust binary)

Ran on the build PC (MediaTek MT7921, unpackaged binary, `windows`
0.62.2 — the version already in the desktop lockfile):

- `NetworkInformation::GetInternetConnectionProfile()` +
  `NetworkOperatorTetheringManager::CreateFromConnectionProfile` — OK.
- Read current AP config: SSID, passphrase, band=Auto, 5 GHz supported
  (6 GHz not), 2.4 GHz supported, `ClientCount`/`MaxClientCount` (8).
- `StartTetheringAsync` → `Success`, state Off(2)→On(1);
  `StopTetheringAsync` → `Success`, back to Off. No elevation needed.
- `ConfigureAccessPointAsync` with `SetBand(FiveGigahertz)` — OK,
  band persisted as 5 GHz (read back band=2).

APIs used: `Windows.Networking.NetworkOperators` +
`Windows.Networking.Connectivity` + `Win32_System_Com`
(`CoInitializeEx` MTA). WinRT objects are `!Send`, so production
commands run the work via `spawn_blocking` + a per-call
current-thread Tokio runtime (the spike's proven shape); Tauri
command futures only carry owned results.

## Shipped (Inc 1)

Desktop (`apps/desktop`):

- Backend commands `hotspot_status` / `hotspot_start` / `hotspot_stop`
  (new `windows` dep on the desktop crate, version pinned to the
  lockfile's existing 0.62.2). Start prefers 5 GHz (best-effort
  configure when band is Auto), reports `AlreadyOn` as success.
- GUI "Connection methods" card now actionable: **Turn on hotspot
  (fastest)** / **Turn off hotspot**, live status line (SSID, band,
  client count, 5 s poll), scan-to-join `WIFI:` QR + SSID/password
  text, auto-starts LAN discovery on turn-on. Same-Wi-Fi button starts
  discovery; Anywhere button scrolls to the WAN card. Manual fallback
  text when hotspot control is unavailable.

Android (`MainActivity.kt` + manifest):

- **Join laptop hotspot** button: SSID/password fields (persisted in
  prefs), runtime permission (`NEARBY_WIFI_DEVICES` API 33+,
  `ACCESS_FINE_LOCATION` below), then `WifiNetworkSpecifier`
  `requestNetwork` — Android shows its confirmation dialog (silent
  join is impossible by design). On grant: `bindProcessToNetwork`
  (routes transfer sockets onto the hotspot) + auto-start discovery.
  Pre-Android-10 falls back to system Wi-Fi settings; "Open Wi-Fi
  settings instead" button always available.
- Existing **Scan QR** now also parses standard `WIFI:` join payloads
  (the PC card's QR) into the SSID/password fields.

## Verification (2026-12-13, main agent)

- Desktop: `cargo check` clean; `npm run build` PASS; full
  `tauri build` PASS (bundles refreshed). GUI click-through via
  WebView2 CDP against the release binary: real DOM clicks on
  **Turn on hotspot (fastest)** → `hotspot_status` = on, card shows
  SSID/band/client count and the join QR renders; **Turn off
  hotspot** → status off. (Band reads back "5 GHz".)
- Android: `gradlew assembleDebug --offline` BUILD SUCCESSFUL
  (one `Handler` vs `Looper` fix during bring-up).
- **Live phone join + transfers PASS 2026-12-13 (user present):**
  hotspot turned on (5 GHz), phone A024 joined at 192.168.137.236
  (wireless ADB offline as expected). PC CLI serve received:
  `f-auto.bin` 2 MiB complete (write window 0.161 s ≈ 12.4 MiB/s,
  SHA-256 `A8009AAA…45F863`) and `med200.bin` 200 MiB complete
  (window 9.081 s ≈ **22.0 MiB/s**, SHA-256
  `0A271BB6D074A98241D8E1008DF38DCB7B77082A873BCFC6705CEE972A7167AC`),
  zero log errors. Router-path comparison (phone10 gate, same
  write-window method): ≈6.9 MiB/s → hotspot ≈3.2× faster here.
  Caveats: rates are .et-partial create→last-write windows
  (exclude phone pre-hash + cache staging copy); the second
  connection's source IP logged as the PC's router IP (peer-field
  default reached via the hotspot gateway/local delivery) — the
  air path was still the single phone→PC hotspot hop.
- **In-app join exercised on-device 2026-12-13 (driven over ADB):**
  `WifiNetworkSpecifier` flow end-to-end — runtime permission
  dialog (Allow) → system "Connect to device" dialog (Connect tap)
  → joined, `bindProcessToNetwork`, auto-discovery found the PC.
  Two real bugs found+fixed by this exercise: (1) Android 17
  requires `CHANGE_NETWORK_STATE` for the specifier call (manifest
  had only `CHANGE_WIFI_STATE`) — added; (2) a later re-join
  happened via saved-network auto-join (phone fell back to the
  known hotspot SSID by itself; new DHCP lease .107).
  `med200.bin` phone→GUI over the hotspot at 19:08: window 2.75 s
  (≈72 MiB/s, direct hotspot-IP peer, single hop; hash verified).
- **Auto-off Inc 2 PASS 2026-12-13:** GUI turns its hotspot off
  after the next successful GUI transfer (`files_total > 0` guard
  excludes probe-only serve cycles), only when started by its own
  button (`hotspotOwnedRef`). Log evidence: `transfer done:
  files=1 ok=true hotspotOwned=true` → `Transfer complete —
  turning hotspot off (auto-off)` → `hotspot off` (2 s), spike
  re-read state=Off/clients=0, phone fell back to router Wi-Fi.
  Two trigger bugs found+fixed: a 5 s status poll resetting
  `owned` on any non-`on` reading (removed — only manual/auto off
  clear it), and the Turn-on button being disabled when the
  hotspot is already on OS-wide (by design — `owned` only set by
  a real start invoke from this instance).

## Limits / not yet verified

- Discovery over the hotspot subnet (192.168.137.x) relies on the
  existing multicast/sweep path; if multicast is filtered there, the
  manual peer field (`192.168.137.1:53317`) still works. (In
  practice mDNS carried discovery in all live runs above.)
- Phone-as-host direction stays semi-guided (Android apps cannot
  toggle their own hotspot; documented manual path in the card).
