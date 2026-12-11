# 09 — "Send Files to TV" (SFTTV) analysis

> **Implementation status (2026-12-11):** SFTTV facts below are a
> Dec-2026 competitor snapshot — still valid dated research; re-verify
> ratings/downloads before any external use. Our wedge claims are
> corrected per-claim at the end: only resume is delivered today.

Incumbent researched at user's request (sendfilestotv.app, Play listing).

## Facts

- **Send Files to TV** by Yablio (independent dev). Since April 2019.
- **10M+ downloads, 4.3★, ~97K reviews** on Google Play.
- Platforms: Android, Android TV, Fire TV, Windows, macOS, Linux.
- Closed source, ad-supported, paid ad-removal. Own protocol — no interop.
  **Protocols do not interoperate (2026-12-11):** SFTTV TCP/UDP 45001 vs
  EasyTransfer 53317 plain-TCP JSON.
- LAN only (TCP/UDP port 45001), no internet required. Hotspot mode exists.
- Built-in FTP server is a praised secondary feature.
- Common use: sideload APKs to TV, movies/photos phone→TV.

## Weaknesses (Play 1★ reviews + listing, Dec 2026)

| Complaint | Evidence |
|---|---|
| Device discovered, transfer times out / stuck "Connecting…" | very common |
| TV→phone direction fails for some users | common |
| PC→TV doesn't work at all for many (phone→TV fine) | common |
| No folder sending — files only, manual organise after | confirmed limitation |
| No resume — mid-transfer failures on 300–400 MB files; Wi-Fi needs toggle after | confirmed |
| Giant ad-consent screen (~100 vendors, no reject-all) | widely criticised |
| Android 15+ discovery/foreground-service breakage | patched repeatedly ("What's new" recurs) |
| "It places a non-dismissable notification; force-close to remove" | common complaint |

## What it proves

10M downloads for a closed, ad-riddled, flaky app = huge demonstrated
demand for TV file transfer. Google still hasn't shipped Quick Share for
Android TV — the lane is open.

## Our wedge vs SFTTV

Open source, no ads, no accounts. Real D-pad UX + QR pairing.
Resume. Folder transfer. WAN fallback. Windows PC→TV that works.
LocalSend-v2 interop (SFTTV peers remain siloed — acceptable).

**Per-claim status (2026-12-11):**

- Resume — ✅ delivered (own protocol, Android/CLI; bitmap + BLAKE3).
- Folder transfer — ❌ flattened/not implemented.
- WAN fallback — ❌ placeholder (signaling crate only; P3).
- Windows PC→TV — 🟡 GUI shipped 2026-12-11 (manual + discovered peers, installers; TV-specific UX remains).
- LocalSend-v2 interop — ❌ none. (SFTTV interop also none — see port/protocol note above.)
