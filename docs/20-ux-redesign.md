# 20 — UX redesign: simple first, advanced tools second

Started 2026-12-13 after a competitor + UX-psychology review. The
engine was already strong; the screens were not. The old desktop page
led with Identity/Fingerprint, IPs and ports, signaling URLs, room
secrets and a raw log. The old Android screen said "P1 slice: manual
IP" and asked for `ip:port` and hex fields up front.

## What the winners do (researched 2026-12-13)

Sources: official LocalSend site/GitHub, Apple/Google/Microsoft
support pages, PairDrop FAQ, KDE Connect docs, Warpinator README,
Nielsen Norman Group articles.

- **AirDrop / Quick Share / Windows Nearby Sharing:** start from the
  file (share sheet, Explorer), tap a device/person name, receiver
  taps Accept, finished screen opens the file. Visibility is
  time-boxed ("Everyone for 10 minutes"); your own devices
  auto-accept.
- **LocalSend:** three steps — install/open, select files, tap the
  nearby device. No account, no internet. Manual IP is a
  troubleshooting fallback; working devices become favourites.
- **PairDrop:** no install at all (open the site on both devices);
  its FAQ calls itself "a study in radical simplicity" and refuses
  features that hurt the average flow.
- **KDE Connect / Warpinator:** pairing/group code is paid once,
  then trusted devices are one tap. Warpinator shows the cost of
  typing codes: we avoid asking people to type codes in Simple mode.

Common pattern: **file-first, people-first, system picks the path,
receiver confirms who/what, progress lets you walk away, done opens
the file, repeat is one tap.** Preinstalled competitors also win on
distribution; we win on Android+Windows ownership, resume, fastest
hotspot path, and anywhere without cloud.

## Psychology used

- Progressive disclosure (NN/g): few important choices first,
  advanced tools on request — better learnability and fewer errors.
- Fewer choices (NN/g "simplicity vs choice", Hick): home offers
  Send / Receive, then a device. Not five connection methods.
- Recognition over recall (Nielsen #6) + user's own words (#2):
  device cards with friendly names/icons, never IPs to remember.
- Visibility of status (#1) + response-time limits: instant % with
  human size/ETA words; cancel always visible.
- Error prevention/recovery (#5/#9): defaults do the work; errors
  say what happened and what to tap next, in plain words. Raw
  errors stay in the log under Advanced tools only.
- Trust (NN/g four factors): the receive prompt says who, what,
  how big, and where files go — before asking. Security codes move
  into a Details fold.
- Peak–end rule: a clear "Found your device" moment and a Done
  card with **Open the folder** at the end.
- Fitts + kids (NN/g children research): big icon+label targets
  (56px buttons here; ≥2cm touch targets before any child-mode
  claim), tap-first flows, no precise dragging or typing required.

## Words rule (user-set, hard)

All user-facing text must sound like a person, not a brochure:
home words only (*send, receive, laptop, phone, done, try again*),
short sentences, one idea per line. Banned in Simple mode:
*peer, serve, signaling, payload, fingerprint, endpoint, session,
seamless, effortless* and fake excitement. Test: would a normal
person say this out loud? If not, rewrite.

## Desktop Inc 1 (2026-12-13)

- Default view is now staged: **Home (Send files / Receive files) →
  Send (add files → tap device → Send now) / Receive (one big
  "Be ready to receive" button, folder choice built in)**.
- Device picker = big cards (📱/💻/📺 icon, friendly name, type,
  Ready/Selected). No addresses shown in Simple mode.
- Hotspot card on Home: turn on, QR, "On the phone… Scan a code".
- Progress in plain words ("Sending… 42% — 1.2 GiB of 2.8 GiB. You
  can close this and come back."); Done card + resume reassurance.
- Receive prompt rewritten: sender name, total size, destination,
  Details fold for codes; buttons **Yes, receive / Always receive
  from this device / No**.
- Errors mapped to plain sentences (`humanFailText`); raw text only
  in the Advanced log.
- New `open_folder` Tauri command (explorer.exe) powers
  "Open the folder" after a receive.
- Theme rewritten: warm light background, white rounded cards,
  teal primary, 56px main buttons, visible focus, reduced-motion
  respect. The full old console is unchanged under
  **Advanced tools** (same commands/handlers).
- Verified: `npm run build` PASS; `npm run tauri build` PASS
  (NSIS + MSI produced). Live click-through + Android parity next.

## Still to do

- Android parity: same home/send/receive staging, same words,
  Material light theme, prompt rewrite.
- Live tests: first-time user with no help (same Wi-Fi send,
  hotspot, anywhere QR, receive accept/decline); target <60s to
  first send, ≤3 decisions, no typing.
- Browser receiver gets the same words/theme when it is unparked.
