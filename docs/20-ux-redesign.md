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
  (NSIS + MSI produced). Live CDP click-through 2026-12-13 PASS:
  home shows no Fingerprint/console text, Send view shows
  "Tap the device" + Look button, Advanced tools restores the full
  console. Screenshots reviewed (warm light theme renders as
  intended). Installed GUI silently upgraded via the new NSIS.

## Android Inc 2 (2026-12-13)

Same staging and words as desktop:

- Default screen: **Home (Send files / Receive files big buttons)
  → Send (tap device → choose file; the pick sends) / Receive
  ("Be ready to receive")**. Old console under **Advanced tools**.
- Peer field now defaults empty (was a leftover hard-coded
  developer IP). Device buttons show friendly name + Ready/Selected,
  no addresses.
- One shared scan handler: hotspot QR auto-joins (system dialog
  still required by Android), device QR picks the device and jumps
  to Send. Buttons read "Scan a code".
- Receive prompt rewritten like desktop ("Receive files?",
  who/what/total/where, "Always receive from this device",
  Yes, receive / No). Fingerprint no longer shown.
- Material light theme matching desktop (teal primary, warm
  background). Bug caught by on-device screenshot: the light
  colorScheme alone left the window background dark (black text on
  black) — fixed by painting the theme background on the root
  Column; re-screenshot verified readable.
- Service status lines mapped to plain sentences for simple
  screens (`humanStatus`); raw lines stay in the Advanced log.
- Verified: `assembleDebug --offline` PASS; installed on the phone
  over ADB; home/send screens driven live (Send tap → device step
  rendered). Regression: phone→GUI generated 16 MiB over LAN
  through the rewired UI, GUI auto-accepted (trusted), BLAKE3 of
  received file (`10eda199…758b02`) identical to phone-side hash.

## Sample-kit Inc 3+4 (2026-12-13, user-picked references)

User supplied 13 reference designs and asked for both Light and
Dark with the samples' exact theme/fields/structure where needed
(style kit, not literal screens). Extracted kit, applied to both
apps with the flow/words unchanged:

- Color sets: Light off-white/white/black; Dark true-black/
  near-black/white. Mono pill primary (black on light, white on
  dark), one green accent for progress/done/selected, red only
  danger. Same layout in both modes; only colors flip.
- Cards 24–28px radius, pill buttons (999px), fields 16px soft
  fill, floating/segmented pill appearance control.
- File rows: colored type tiles (PDF/ZIP/IMG/DOC/XLS/VID/MP3)
  + name + size + status/remove (desktop simple list; Android
  picker flow unchanged).
- Progress: device-to-device header (phone ··· Wi-Fi ··· laptop,
  names beneath), big % ring on desktop Home + Android simple
  progress, details card rows (Done/Files/Size/Left), Cancel/Stop
  pills — structure from the Smart WiFi Transfer reference.
- Appearance: System/Light/Dark picker (`et.theme_mode` desktop
  localStorage, Android `theme_mode` prefs), resolved against OS
  setting in System mode, remembered per device.
- Mapping: bento/hero cards (bank/activity refs), upload field +
  file rows (CreateUI/Send File refs), settings groups +
  appearance tiles (Settings ref), black/white contrast tabs
  (Timeblok ref). No sample artwork/names copied.

Bugs found by screenshots: (1) Android dark text stayed black on
black — plain Text did not pick up the dark scheme's content
color; fixed by rooting the screen in a themed Surface (re-shot
verified). (2) A swipe-gesture keyboard typed garbage into the
Advanced peer field during one automation attempt — not app
code; recovered by restart and retest via the simple flow.

Verified 2026-12-13: desktop `npm run build` + `tauri build`
PASS, installed via NSIS, CDP theme flips (System→Dark→Light
stored + applied), screenshots both modes reviewed; Android
`assembleDebug --offline` PASS, installed over ADB, screenshots
both modes reviewed (Light tap→apply, Dark readable after fix);
live simple-flow transfer phone→GUI (device card → system picker
→ f-auto.bin 2 MiB): SHA-256 `A8009AAA…45F863` identical both
sides. Both apps left on System look.

## Premium pass (2026-12-13, user-rated 3/10 → press-only + icons + motion)

User feedback: almost no animation, emoji placeholders instead of
icons, and simple flows still stopped to type/choose (folder pick,
manual look-for-devices, anywhere setup buried in Advanced). Fixed
in one pass on both apps:

- Press-only plumbing: both apps auto-discover and auto-receive on
  open. Desktop starts receiving into `Downloads\EasyTransfer`
  (new `default_receive_dir` Tauri command creates it; the folder
  choice is remembered and restarts receiving when changed); phone
  starts its serve loop + discovery on launch ("Ready now" without
  tapping Receive). Recent devices (last 4 picked, remembered per
  device) show on Home — tap, pick a file, done. Anywhere got a
  Simple "Far away" screen on both apps: show/scan a code, be
  ready, pick a file — no typing; a blank signaling setup routes to
  a one-time Advanced setup button. Every error line carries one
  big "Try again" button (re-look + get ready).
- Premium icons: one rounded-stroke line set shared by both apps
  (desktop `src/Icons.tsx` SVGs; Android `res/drawable/et_*.xml`
  vectors) — phone, laptop, TV, Wi-Fi, hotspot, shield, check,
  send, receive, folder, radar, globe, home, chevron. Zero emoji
  left in simple screens (CDP text check). Line-art device drawing
  (phone ··· Wi-Fi ··· laptop tiles) on hero + progress headers.
- Motion: staggered fade/rise entrances (desktop CSS `anim-in`
  with per-card delays; Android `AnimIn` + screen-level fade),
  button press scale/ripple, radar pulse while looking, counting
  % ring (`@property --pct` transition), drawn ✓ on success
  (desktop SVG stroke animation; Android check icon swap), glass
  gradient hero + bento widgets on Home, floating pill nav
  (Home/Send/Receive/Far away) on both. All motion respects
  reduced-motion (CSS media query; Android animator-scale check).
- Bugs found by screenshots: desktop secondary buttons were
  white-on-white in Dark (hard-coded #fff bg) → theme card color;
  Android "Far away" nav label wrapped/truncated → tighter pill
  padding + single-line label; laptop glyph redrawn taller on
  both icon sets.

Verified 2026-12-13: desktop `npm run build` + `tauri build` PASS,
NSIS installed; CDP smoke (hero/bento/floating nav present, no
emoji, receive auto-ready into the created default folder, Far
screen has no banned words, theme flips). Android
`assembleDebug --offline` PASS, installed over ADB; screenshots
reviewed Light+Dark on both apps (hero, cards, nav, recents).
Live press-only transfers both directions with no typing:
phone→laptop (open app → device card → system picker → 2 MiB
f-auto.bin into `Downloads\EasyTransfer`, SHA-256
`A8009AAA…45F863` identical) and laptop→phone (Explorer-arg
prefill → device card → Send now; phone auto-receive landed
`two-way.bin` in its EasyTransfer folder, SHA-256 identical).
Recent-devices entry appeared on phone Home after the first send.
Test copies cleaned from both Downloads folders; both apps left
on System look.

## Still to do

- Live first-time-user test with no help (same Wi-Fi send,
  hotspot, anywhere QR, receive accept/decline); target <60s to
  first send, ≤3 decisions, no typing. Needs a person at the phone
  for the file picker + hotspot system dialog.
- Browser receiver gets the same words/theme when it is unparked.
