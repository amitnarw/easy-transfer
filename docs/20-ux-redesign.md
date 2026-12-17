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

## One-screen Simple (2026-12-13, after a failed cold-open test)

The user (the adult who watched the premium pass being built and
tested) opened v0.1.3 cold and still had to stop and think what to
tap — so the child test had honestly failed, and the earlier
"verified press-only" claim was builder-knowledge automation, not
cold-user evidence. Diagnosis from the screens: Home stacked hero,
Send/Receive cards, bento widgets, Recent, Nearby, Far-away row and
a hotspot section plus a floating menu (many competing first taps);
desktop ordered steps file→device→"Send now" while Android ordered
device→file; Receive still looked like toggle/folder setup. User
direction: **one screen with both Send and Receive options visible**.

Fixed on both apps (Advanced untouched):

- Simple is now a single screen: **Send card on top** (one merged
  device list — nearby plus remembered not currently seen; tap a
  device → file picker → sending starts on pick, no "Send now";
  files already picked via Explorer/share/"Add files first" send
  on the device tap), **Receive card below** (ready state visible
  without tapping anything, tap only pauses/resumes waiting, folder
  shown as text only, progress + Open folder after a receive),
  one small Far-away line, then the Look picker. Progress renders
  between the cards (phone) / inside its card (desktop).
- Removed from Simple: floating pill nav, hero card, bento widgets,
  separate Recent/Nearby lists, always-visible hotspot section,
  separate Send/Receive pages. Hotspot is now contextual: desktop
  shows "Turn on hotspot (fastest)" + QR inside Send only when no
  device is listed; phone keeps Scan-a-code and Join-laptop-hotspot
  (saved network) under the device list. Far away remains its own
  small task screen opened from the one line. Receive folder choice
  lives in Advanced only now.
- Same order/semantics on both apps: Send top, Receive below, tap
  device → pick → sends.

Verified 2026-12-13: desktop `npm run build` + `tauri build` PASS,
NSIS installed; CDP smoke (Send card before Receive card, both
present, receiver-ready text present, device card A024 present, no
floating nav, no "Send now", Far line + Look present). Android
`assembleDebug --offline` PASS, installed over ADB; phone home
screenshot shows Send + device + Receive-ready + Far line with no
scrolling; desktop Light screenshot reviewed (Send card, picked-file
chip, selected device) and reset to System. Live transfers with the
new flow both directions, hashes identical (SHA-256 `42FA3035…493`,
2 MiB): phone→laptop by tapping the device card (picker opened
directly) then the file; laptop→phone with the file pre-picked by
launch argument, where one device-card tap sent immediately with
no Send-now step. Test copies cleaned from both Downloads folders.
Still owed: the user's own cold test — child-usability is now
plausible, not proven.

## Sample-matched visual redesign (2026-12-13, awaiting owner approval)

After v0.1.4 the owner said — repeatedly, by their count — to make a
better design and that the result looked bad. Side-by-side gap
analysis (owner samples in `C:\Users\Narwal\Desktop\file transfer`
vs the v0.1.4 screenshots): samples use vivid gradient/glowing
tinted cards (orange file-send sample; blue/purple/pink dark bento
dashboards), elevated 24–32px-radius cards, inset field-style
device/file rows with colored tiles, one strong colored action bar,
big bold type and layered shadows. v0.1.4 was monochrome
black/grey/white, Send/Receive as bare text on Android, flat slabs
on desktop, three equal giant white pills, and no focal artwork.
Root cause admitted in-thread: samples were treated as vague
inspiration and each simplification stripped visual richness;
builder automation checked function, never compared screenshots.

Visual-layer-only rebuild (one-screen structure and all flows
unchanged; Advanced inherits the same components):

- Light (file-send sample): warm beige ground (#F3EDE6), white
  cards, peach-orange Send tint gradient, pale-blue Receive tint,
  orange (#F97316) action accent, blue (#2563EB) receive accent,
  warm borders and soft warm shadows.
- Dark (bento/glass samples): near-black ground (#08080D), Send
  card orange radial glow into dark warm gradient, Receive card
  blue radial glow into dark blue gradient, lighter field surfaces.
- Components both apps: 28px-radius elevated cards; device rows as
  inset fields (surface + 1px border + shadow, colored icon tile,
  right chevron, orange 2px ring + green check when selected);
  picked files as inset rows with colored type tiles; green Ready
  pill; one orange-gradient CTA style with tonal secondaries
  (Scan/Join/Stop-waiting demoted from giant primary pills);
  orange progress bar/ring (green reserved for done); appearance
  selection orange. Android: matching Material schemes, gradient
  Surface cards, per-kind icon-tile tints; fixed device-row chevron
  to point right (new et_chevron_right vector).

Verified 2026-12-13: desktop `npm run build` + `tauri build` PASS,
NSIS installed; CDP smoke still green (Send before Receive, ready
text, device card, no floating nav/Send now). Android
`assembleDebug --offline` PASS, installed over ADB. Light+Dark
screenshots reviewed on both apps against the samples (tinted
cards, field rows, colored tiles, ready pill present; desktop
Receive heading visible without scrolling). Live phone→laptop
transfer on the new design: device tap opened the picker, 2 MiB
arrived in Downloads\EasyTransfer, SHA-256 `28267743…203`
identical; test copies cleaned; both apps left on System look.
**Release deliberately held**: v0.1.5 publishes only after the
owner approves the screenshots/live look; iterate on their visual
feedback first (the new approval gate).

## Three design previews on the phone (2026-12-14, owner selection pending)

Owner verdict on the sample-matched redesign: “still bad and ugly”,
then direction: create all candidate designs, owner selects by
seeing them on the phone. Three pure directions built into the
Android Simple home behind a temporary persisted “Design preview”
switcher row (A/B/C, prefs `design_variant`, default A) — same
actions/flows in every variant (device tap → picker → sends,
receive toggle, hotspot join/scan, Far away, Look picker):

- **A · Orange File-Send** (file-send sample): warm beige / navy
  sheet, white elevated cards, field device row, peach-orange
  bottom send bar (“Send a file to …” / scan fallback when no
  device), Scan button hidden (bar replaces it).
- **B · Bento** (dark dashboard samples): huge Ready/Looking
  headline, vivid gradient Send/Receive cards, Hotspot/Far-away
  mini widget cards, floating glass dock (Scan / Far away /
  Advanced — all real actions). Light mode gets pastel gradients.
- **C · Minimal** (Smart WiFi Transfer sample): grey ground, white
  hero sheet with large phone···Wi-Fi···laptop DeviceArt, title,
  thin green status line, flat white Send/Receive cards, Scan
  button kept.

Desktop unchanged this round; the winner gets ported to desktop
(A+dark treatment) and the switcher removed after the pick.
**Verified:** `assembleDebug --offline` PASS (after FontWeight
import fix). Wireless ADB refused connections earlier on
2026-12-14 (mDNS 192.168.29.60:33955, port refused), but the phone
reconnected the same day on a new mDNS port (35505, dual ADB
entries — commands pinned with `-s`). APK installed over ADB;
A/B/C screenshots captured and reviewed (A navy/white cards with
orange bar below the fold, B huge Ready headline + gradient cards,
C DeviceArt hero sheet). Switcher labels initially wrapped
(“Oran/Bent”) — fixed to single-line A·Orange/B·Bento/C·Minimal,
rebuilt/reinstalled, screenshot re-checked. App left open on
Design A for the owner's live pick on the phone. Release still
held (approval gate).

## SFTTV flow + Nothing OS look on Android (2026-12-14, owner judging)

Owner verdicts: the A/B/C previews were rejected ("really really
bad ... AI slop", 1/10), and a straight SFTTV-flow rebuild was then
also judged "really ugly still". Owner direction: **Android only
first** (desktop port only if the phone look is approved), Nothing
OS latest look filling the whole screen, with beautiful animation
(Rive suggested).

Research first: the owner's reference app is Yablio "Send Files to
TV" (com.yablio.sendfilestotv). Its whole flow is five screens —
home (Send/Receive only) → in-app file list → device list (tap =
send) → progress → "Succeeded"; receiver taps Receive once and
waits; settings (incl. folder) live in a separate panel. Four taps
to send, zero typing.

Android Simple rebuilt to that flow (desktop deliberately
untouched this round — the brief desktop port was reverted):

- **Home:** wordmark + red dot, settings sliders icon top-right;
  animated dot-wave hero fills the screen; two huge buttons —
  **Send** (filled) / **Receive** (outline) — with spring press
  scale. Nothing else.
- **Pick a file:** in-app category list (Photos / Videos /
  Downloads / Documents / All folders) over MediaStore (latest
  200/category, photo/video thumbnails; READ_MEDIA_* requested on
  Send tap), tap file (or ○ multi-pick + Next) → device screen.
  Tiny **Browse any file…** (system picker) is the fallback if
  permission is denied or a file is missing from the lists — the
  flow never depends on a system picker existing. Share-sheet
  entry stages the file and lands on the device list (SFTTV-style).
- **Choose device:** full-width flat rows (discovered + recent);
  tap = send starts, no second button. The *“Laptop not showing?
  Other ways to connect”* line (hotspot join/scan + Far away)
  appears only when no device is listed.
- **Sending…:** Nothing glyph-style segmented dot ring (fills
  clockwise with progress, leading dot red, % in the centre) →
  **Done** ✓ screen.
- **Receive:** waiting screen with slowly rotating glyph dot ring;
  first-time sender gets one **Allow / No** prompt — Allow
  remembers the device in the engine trust store (dialog AND
  notification action), later files arrive with no prompt.
  Done + **Open** (opens the received file).
- **Settings** behind the gear: Look (System/Light/Dark), receive
  folder, Advanced tools (full old console unchanged there).
- **Look:** Nothing palette — pure white Light / pure black Dark,
  monochrome tiles/buttons, red (#D71921) as the only accent
  (wordmark dot, ring centre/leader). Status-bar icons follow the
  scheme. Same layout in both modes.
- **Animation:** live Canvas dot animations instead of a Rive
  file (Glyph-matrix-style dot-wave ripple on Home, rotating
  segmented glyph ring while waiting/sending, press springs,
  existing fade/rise screen entrances) — same motion language,
  no new dependency, offline/free-safe. A/B/C preview switcher
  and all variant branches removed.

**Verified on-device 2026-12-14:** `assembleDebug --offline`
PASS; APK installed over wireless ADB (`-s 192.168.29.60:35505`).
Home / Pick / Downloads list / Choose device / Waiting screenshots
reviewed in Dark, Home in Light (inversion correct). Live
phone→laptop transfer through the new flow (Downloads pick →
device tap): SHA-256 identical both sides
(`944CB044…F682`). First-time-confirm proof (laptop trust entry
for the phone removed, GUI restarted): the new Allow/No prompt
appeared, Allow re-added the phone to the trust store
(`trusted_v2.json`, new `first_seen`) and the transfer completed;
trusted repeat sends auto-accept with no prompt (both directions
observed during development). Desktop: **not built or released**
this round per owner instruction; release still held pending the
owner's verdict on the phone look.

**Notification follow-up (owner complaint, same day):** the
foreground-service notification showed the raw internal status
(`Receiving on :53317 → /data/user/0/.../incoming`) and, because
the app auto-started the receiver + discovery on every launch,
it never went away. Fixed on Android only: the notification now
has its own plain-words text that never contains ports, paths or
room ids ("Waiting for files — EasyTransfer is ready to receive.",
"Sending… <file> · 42%", "Done", prompt buttons Allow/No matching
the in-app dialog; raw status stays in logs/Advanced tools), and
nothing auto-starts on open — Send tap starts discovery, Receive
screen starts waiting, arriving Home stops leftovers unless
explicitly waiting/sending. Verified on-device via
`dumpsys notification`: no notification after launch or after
backing out of an abandoned send; plain waiting text while
receiving; gone after Stop waiting.

**Fonts (owner-specified, 2026-12-14): Geist for everything, Doto
for titles.** Research: the referenced Behance concept (Geex
Arts, Jul 2025) is dot-matrix + glassmorphism + widget-centric
minimalism; official Nothing rules reserve the dot font (NDot)
for product names/clocks/big numbers and keep body text in a
clean sans, borders over shadows, one red accent. Implementation
(Android first per owner decision): variable Geist[wght] and
Doto[ROND,wght] bundled in `res/font/` (OFL texts in
`assets/fonts/`); Compose `FontVariation` loads Geist weights
and Doto at wght 700 + ROND 100 (round dots like NDot circles).
Material typography is all-Geist except headlineLarge/Medium =
Doto (30sp+ floor — below that the dots stop reading), which
covers screen titles, the big % in the glyph ring, pairing codes
and the wordmark; the long passphrase line in Advanced tools was
moved to Geist headlineSmall. Verified on-device: wordmark and
"Pick a file" / "Waiting for files…" titles render in Doto,
buttons/body in Geist. Concept polish (dot-grid backdrop,
translucent panels, widget tiles) and the desktop port follow
only after the owner's verdict on the phone (docs/20 research in
chat 2026-12-14; desktop still pre-SFTTV, untouched).

**Concept polish, Phase 2 (same day, after owner chose:
translucent-over-dot-grid, round Doto dots, Android first):**
faint fixed dot-grid backdrop behind the scrolling column on
every screen; device cards and pick-category tiles are
translucent (surface 72% alpha + 1px border) so they float over
the grid — translucent glass, deliberately no true backdrop
blur (cost/compat); short device kinds under the name render as
the Nothing micro-label (uppercase, letterspaced, muted —
"desktop / LAPTOP"), longer helper sentences stay body text.
Verified on-device: Dark + Light Home, Downloads list, Choose
device with the desktop GUI discovered, live phone→desktop
send (Keep_Warm.mp4, SHA-256 `9DA63706…E24` identical both
sides) through the new screens, Done screen; theme reset to
System, desktop GUI stopped again, no notification lingering.
Desktop port still gated on the owner's verdict on the phone
look.

**Animation + layout rebuild (owner rejected the first
animations, same day):** owner verdicts — the Canvas dot-wave
hero and rigidly rotating waiting ring were "really bad", the
Done screen "really really ugly", the waiting screen only
occupied the top half, and Home's Send/Receive had to be
full-height like Send Files to TV. Decisions (owner picks):
stacked full-height tiles, Doto tile words, native Compose
motion (no Rive — quality `.riv` files need the Rive editor),
all screens then judge. Rebuilt on Android:

- **Home:** dot-wave block and bottom row deleted. Two stacked
  tiles flex to fill the viewport height (explicit
  screen-height-based sizing inside the scroll column): SEND
  filled, RECEIVE outlined over the dot grid; icon + Doto word
  (44sp) + one Geist sublabel each. Entry staggered; press =
  spring scale + one-shot dot-burst ripple from centre +
  haptic tick.
- **Motion system:** `StaggerIn` (70ms/index rise+fade,
  reduced-motion aware) on home tiles, pick categories, file
  rows, device tiles; stronger keyed screen entrance.
- **Ring:** indeterminate is now a clockwise comet chase over
  dim dots + faint outward ripple rings (calm, no rigid spin);
  determinate leading dot pops (spring) on each filled-count
  tick. Searching on the device screen pulses expanding rings
  (`SearchPulse`) instead of a spinner.
- **Done (both send and receive):** bordered circle + icon
  replaced by `DotMatrixCheck` — dots pop in along the tick
  path order; block vertically centered (170dp top spacer);
  Doto "Done" letters stagger; send-done button relabelled
  "Done" → "Home". Haptic tick on send-done and receive-done.
- **Waiting/Receiving screens full-height:** title block top,
  250dp ring centered in the flexible middle, Stop waiting /
  folder line pinned at the bottom (was top-half only).

Verified on-device: Dark + Light Home tiles, Pick, Downloads,
device discovery, sending chase frames (head moves between
captures), two live phone→desktop sends (Keep_Warm.mp4,
SHA-256 `9DA63706…E24` identical), new Done, full-height
waiting (notification clears on Stop waiting). Theme reset to
System; desktop GUI stopped. Owner verdict on the whole set
still pending; desktop port remains gated on it.

**Screen transitions + system Back (owner: "still each screen
doesn't have enter and exit animation", 2026-12-14):** root
cause was structural — screens swapped via a plain
`when (screen)` inside one scrolling column with a whole-column
`graphicsLayer` entrance (`enterP`), so an exit animation was
impossible (old content deleted the instant state changed), there
was no direction, no `BackHandler`, and one shared scroll state
leaked positions between screens. Rebuilt navigation (Increment
A of the Settings/Nothing-fidelity pass):

- `AnimatedContent(targetState = navKey)` wraps all destinations
  (simple screens + Advanced as its own destination) with
  **paired enter+exit** specs (`screenTransitionSpec`): forward
  (depth increases: home→pick→device→sending/otherways→far)
  slides in from the right 10% + fades while the old screen
  slides out left, fades and scales 0.985; back moves mirror it.
  Settings is a sheet: rises from the bottom over the scaling/
  fading home screen, sinks away on return. 380ms
  FastOutSlowIn; reduced-motion (animator scale 0) = instant.
  In-place swaps (sending→done, receive→done) are not navigation
  and keep their own animations.
- Each destination gets its own `ScrollState` (keyed `remember`),
  so pick/device scroll positions no longer leak across screens.
- System Back (`BackHandler`) now follows the on-screen backs:
  files→categories→home (Bucket→Folders first), device→pick/home,
  settings→home, otherways→device, far→farBack, advanced→simple,
  done screens→home. During an active send/receive Back is
  disabled (visible buttons own leaving; transfers keep running
  in the service). Home = default exit.
- Whole-column `enterP` entrance deleted (AnimatedContent owns
  screen motion now; per-element `StaggerIn` unchanged).

Verified on-device: mid-transition frames show both screens
crossfading/sliding (home→pick, home→settings sheet); Back walk
pick-categories→home, files→categories, settings→home; live
phone→desktop send (Keep_Warm.mp4, SHA-256 `9DA63706…E24`
identical), Done→Home. Desktop untouched.

**Settings redesign + real receive path (owner: Settings "really
really bad and ugly", "Files Go to should also show the path",
2026-12-14; Increment B):** old Settings was a text back-button,
three chunky Material buttons and two full-width buttons, and
the folder line showed only the folder *name*
(`safFolderLabel` returned `DocumentFile.name`). Rebuilt on the
Nothing OS 3.0 settings pattern (owner's reference image):

- **Layout:** circular outlined back chip (top-left), large
  title + grey subline, uppercase grey group labels
  (APPEARANCE / FILES / MORE), flat hairline-separated rows —
  outline icon in a circle chip, semibold label, grey sublabel,
  trailing chevron (`SettingsRow`, reused pattern). No Material
  buttons or cards on the screen; empty space stays empty.
- **Appearance:** System/Light/Dark is now a segmented pill with
  a sliding selected segment (300ms), replacing the three
  buttons (also fixes the "✓ System" text wrapping onto two
  lines). Same component reused in Advanced tools.
- **Files go to:** the row sublabel is now the **full path** via
  new `receiveFolderPath()`: SAF tree URI decoded to an absolute
  path (`primary:Download/EasyTransfer` →
  `/storage/emulated/0/Download/EasyTransfer`; removable volumes
  resolved through `StorageManager`), or the internal staging
  dir when no folder was picked — matching where the service
  truly lands files (staging `files/incoming`, copied into the
  picked SAF tree by `copyNewToSaf`, unchanged). Tapping the row
  opens the existing folder picker (the separate "Choose folder"
  button is gone). The waiting screen's bottom line and the
  Advanced "Receive folder:" line use the same resolver.
- **More tools:** folder/gear rows replace the "Advanced tools"
  button; row tap opens Advanced tools as before.

Verified on-device: Settings Dark + Light screenshots (segment
slides System↔Light, theme switches); displayed path matches
the stored tree URI exactly (`run-as` pref read:
`primary%3ADownload%2FEasyTransfer`) and the system picker's
breadcrumb/root; Files row opens the picker at the current
folder; Advanced row opens Advanced tools and system Back
returns to Settings; waiting screen bottom line shows the full
path and Stop waiting clears the notification. Theme left on
System. Desktop untouched.

**Nothing-fidelity pass (Increment C, 2026-12-14):** owner
asked whether the UI truly copies Nothing OS and to research
more. Honest audit: it did not — it was *inspired* (dot grid,
Doto titles everywhere, Material buttons). Verified against
Nothing OS 3.0 coverage and the brand reference (NDot55 is for
logotype/product names only; OS 3.0 removed the dot font from
Settings/app headers for readability, headers became a clean
sans/serif; dots moved into animations and widgets; circular
QS toggles; palette pure black/white with warm greys, widget
red `#D71921`) and against the owner's reference images
(Kornilov concept = glass cards over photos — a concept, not
the OS; official settings = flat hairline list, two-tone type).
Owner approved the plan's recommendations ("go"): hybrid
target — official Nothing OS 3.0 structure + concept touches
where they fit a file app; full-height home tiles kept;
warm-off-white Light ground. Changes (Android only):

- **Type rule:** headlineLarge/Medium are now Geist SemiBold
  (all screen titles). Doto is set explicitly only for hero
  moments where the dot font is legitimate: wordmark, giant
  SEND/RECEIVE tile words, ring percentages, and the Done word.
  Pairing digits in Advanced now Geist (readable).
- **Palette:** Light ground is warm off-white `#F4F3EF` with
  pure-white widget surfaces (like the reference home screen),
  warm grey secondary text `#63615A` and hairline `#DCD9D0`;
  Dark stays pure black with secondary text raised to
  `#ADADAD`. Grey scale carries hierarchy; red stays the only
  accent, used sparsely.
- **Home tiles → widget anatomy** (still full-height):
  centred icon+word deleted. Top row: icon in a circular
  outline chip + dot trio; bottom-left: giant Doto word + one
  muted sublabel. Press burst/haptics unchanged.
- **Ring:** sparse 12/4/8 hour ticks inside the dot ring, from
  the owner's timer reference; comet chase unchanged.
- **Cards:** device + pick-category tiles radius 24→28dp,
  device padding 16dp, real selected state on device rows
  (heavier ink border); settings row labels semibold.

Verified on-device: Home/Pick/Device/Waiting/Settings/Done in
Dark, Home + Settings in Light (warm ground, white widgets);
waiting ring ticks visible; Done word still Doto (screenshot);
two live phone→desktop sends (Keep_Warm.mp4, SHA-256
`9DA63706…E24` identical). Ring percent in Doto is explicit in
code but the settled mid-send frame is sub-second on LAN and
was not capturable — noted, not faked. Theme reset to System;
desktop GUI stopped; no notification. Desktop port still
gated on the owner's verdict on the phone look.

**Shared BackChip, theme crossfade, Receive Back fix, app
logo, exit confirmation (Increment D, 2026-12-14; owner asks):**
Android only.

- **One back button:** Settings' circular chevron chip is now a
  component — `CircleChip` (48dp ring, ripple, Button role +
  "Back" label) + `BackChip` — used top-left on Pick, Choose
  device, Receive (all states), Other ways, Far away, Settings
  and Advanced tools, replacing the old text Back/Pick a
  file/Home links and the `‹ Back to simple` button. The Home
  gear uses the same `CircleChip` base. Sending (in progress)
  gained the chip too, so leaving mid-send is visible.
- **Slow Light<->Dark:** both schemes are defined once and every
  color role blends between them (`blendColorSchemes`, ~600ms
  FastOutSlowIn) instead of snapping in one frame — works for
  manual Light/Dark and for System switches. Status/nav icon
  color flips at the midpoint; reduced motion (animator scale
  0) stays instant. Incidental fix: three screens compared the
  scheme background against a stale `0xFF08080D` that no longer
  exists (progress accent colors never followed Dark) — they
  now use the animated background's luminance.
- **Physical Back on Receive closed the app** — root cause: the
  `BackHandler` was explicitly disabled while Receive was
  waiting/receiving (and while Sending was active), so Android's
  default Back finished the activity. The handler is now always
  enabled: Back mirrors the on-screen chip everywhere (Receive
  -> Home in every state, waiting keeps running via the
  foreground service/notification; Sending in progress -> Home,
  transfer keeps running). The Home-arrival cleanup that stops
  leftover discovery now also requires `!transferActive &&
  progress < 0`, with `transferActive` set synchronously when a
  send starts and cleared on terminal status — arriving Home
  can never kill an in-flight send.
- **App logo (there was none anywhere):** `AndroidManifest`
  had no `android:icon` at all (launcher showed the system
  placeholder) and notifications used stock upload/download
  icons. New mark — ring + red file dot on the ring + centre
  arrow: adaptive launcher icon (black ground, white ring/red
  dot, monochrome layer for Android 13+ themed icons,
  `android:icon` + `roundIcon` wired), in-app `EtLogo` Canvas
  lockup on Home (28dp, theme-following ink, replaces the bare
  10dp red dot), and `et_logo_notification` as the notification
  small icon.
- **Home Back confirmation:** Back on Home opens a modal
  ("Close EasyTransfer?" / idle: "You can open it again
  anytime." / active: "Files keep moving while EasyTransfer is
  closed." / **Cancel** / **Exit**). Cancel, Back gesture and
  outside tap dismiss and keep the app open; only Exit finishes
  the activity. Nothing-styled card (28dp, hairline border),
  short scale/fade entrance (instant under reduced motion).

Verified on-device 2026-12-14: BackChip screenshots on Home
(gear)/Pick/Choose device/Waiting/Settings/Advanced; physical
Back Advanced->Settings, Receive waiting->Home (app alive,
waiting notification kept), Home->modal (active + idle texts),
Cancel dismisses, Back dismisses the modal, Exit closes to the
launcher (first attempt exposed a real bug: `(context as?
Activity)` silently failed on the wrapper context — fixed with
`findActivity()` unwrap, re-verified); Light and Dark settled
screenshots both ways (early-blend frame captured showing the
pill mid-crossfade; a true mid-grey background frame was not
captured — screencap latency overshot the 250ms attempt);
launcher drawer shows the new icon; shade shows the mark on
the "Waiting for files" notification; live phone->desktop send
with physical Back pressed immediately after tapping the device
— file arrived, SHA-256 `9DA63706…E24` identical, app back
Home. Settled Sending-screen chip frame not captured (transition
ghost only); Other-ways/Far chips are the same component
(code-proven, screens not captured because the desktop was
present). Theme reset to System, desktop GUI stopped, no
notification. Desktop port still gated on the owner's verdict.

**Owner feedback round 2 (Increment E, 2026-12-15):** five
complaints + device names/art, all fixed on Android (+ desktop
identity default only; desktop UI port still gated).

- **Receive Back cancels waiting (no more "Stop waiting"):**
  the waiting screen's Stop waiting button is gone. `leaveReceive()`
  (chip + system Back) stops the receive service immediately when
  idle; mid-file it arms `stopWaitingAfterReceive` and the sticky
  outcome effect stops waiting once that transfer settles, so Back
  never kills a file in flight. Re-entering Receive clears the flag.
- **SEND always opens Pick a file:** a stale `queuedFiles` queue
  left over from an abandoned/failed send made SEND jump straight
  to Choose device (and its Back then went to Pick). The SEND tile
  now clears the queue + picker state and always lands on Pick;
  single-tap and multi-pick (Next) selections also replace the
  staged queue ("back to change the file" semantics).
- **New logo:** dot-matrix "E" whose middle-right dot breaks free
  as the red file dot (+ faint trail). Canvas `EtLogo` glides the
  dot out once on Home entry (static under reduced motion);
  adaptive launcher foreground (+ monochrome), notification vector
  regenerated to match. Replaces the owner-rejected ring/arrow mark.
- **Real gear icon:** `et_gear.xml` was three slider lines, not a
  gear. Now eight rotated teeth around a centre ring; used by the
  Home chip and the Settings "Advanced tools" row.
- **Home tile dot trios removed** (decorative "···" read as a menu).
- **Real device names everywhere:** Android `deviceAlias()` =
  saved alias pref → system `device_name` ("Nothing Phone (3)")
  → model fallback; all `Build.MODEL` hardcodings removed (LAN
  discovery, LAN send prompt alias, TV QR). Desktop defaults its
  alias to the machine name via a new `machine_name` Tauri command
  (`COMPUTERNAME`/`HOSTNAME`/`hostname`), migrating the stored
  literal "desktop" once; desktop UI untouched (identity-only
  rebuild, installed over the previous exe).
- **Device art on Sending/Receiving:** proper phone/laptop
  outline illustrations (camera pill, laptop base trapezoid, TV
  variant) with a dotted Wi-Fi link (dots travel while active)
  and real names underneath — phone-left on Sending
  ("Nothing Phone (3)" → peer), laptop-left on Receive. Sending
  already showed % (ring centre Doto + "— NN%" line); confirmed
  live and now labelled with the real names.
- Progress block (Far/Advanced) "This phone" → real device name.

Verified on-device 2026-12-15: clean Home screenshot (new logo,
cog chip, tile trios gone — a floating YouTube PiP covered early
shots; later frames clean); Settings gear row cog; launcher
search shows dot-E icon (renders tight in the adaptive safe
zone — owner to judge); Receive waiting (art + real name, no
Stop waiting) → Back → Home; SEND → Pick (not device); 400 MB
phone->desktop send with Sending screenshots at 3% and 24%
(art + names + %), Done screen, SHA-256 `F9C8FFE7…4FA`
identical; phone device list shows live `DESKTOP-LE4H363`;
desktop localStorage holds the migrated alias; CLI->phone
400 MB receive: first-time prompt reads "DESKTOP-LE4H363 wants
to send you files", Allow at 26% then physical Back mid-transfer
-> Home, file completed in Download/EasyTransfer hash-identical,
waiting auto-stopped (services dump empty; shade keeps the
normal "Done" completion notice). Desktop rebuilt + installed
(identity only), GUI left stopped; test big400 files deleted
both sides. Desktop UI port still gated on the owner's verdict.

**Owner feedback round 3 (Increment F, 2026-12-15):** waiting
screen congestion, bare save path, ring around the settings
icon, logo still not reading as transfer, and the flat/pale
look — fixed on Android (desktop untouched, still gated).

- **Waiting/Receiving/Sending de-cluttered:** the duplicate
  "This phone: …" line is gone (the real name already sits
  under the phone illustration); the laptop↔phone art now sits
  in a frosted glass panel; the Receiving screen's duplicate
  percentage above the ring is removed (ring-centre Doto % is
  the one number); ring sized 250→232dp on Waiting/Receiving
  so the fixed-height layouts breathe. Art labels are 11sp
  single-line so long names ("DESKTOP-LE4H363") never wrap
  mid-name.
- **Destination badge:** the lone grey path caption is now a
  frosted panel — folder tile, "FILES GO TO" micro-label,
  folder name in semibold, full real path wrapping below
  (never truncated) — on Waiting and Receiving, and reused as
  "SAVED TO" on the receive Done screen (replacing "Files are
  in your receive folder."). Same `receiveFolderPath()` source
  as the Settings row.
- **Top-bar icons bare:** `CircleChip` lost its resting circle
  border everywhere (Home gear + every Back arrow now bare ink
  icons; the circle appears only as a soft press highlight).
  List-row circular icon tiles unchanged.
- **New logo (3rd mark):** a red file sheet in flight between
  a laptop and a phone, one motion dot trailing — reads as
  file transfer at a glance. Canvas `EtLogo` glides the file
  in from the laptop once on Home entry (static under reduced
  motion); launcher colour + monochrome vectors match;
  notification icon is the simplified file+dots silhouette.
  First launcher render was clipped by the circular adaptive
  mask — the mark now sits well inside the safe zone
  (verified in the drawer under both squircle and circle).
- **Blur/depth:** an ambient bloom layer (large blurred colour
  fields — Nothing red as light, warm/cool mist — behind the
  dot grid, drifting very slowly, static under reduced motion)
  sits behind everything; glass panels (`glassTint`/
  `glassBorder`/`FrostedPanel` with a top-edge sheen) float
  over it: device-art panels, destination badge, RECEIVE home
  tile, picker/device/file rows, and a 92%-alpha exit dialog
  over the dimmed screen. Deliberately no backdrop-blur
  library: the bloom itself is truly blurred (RenderEffect via
  `Modifier.blur`), panels are translucent over it — no new
  dependency, no compat risk on minSdk 26.

Verified on-device 2026-12-15: Dark + Light Home (new logo,
bare gear, glass RECEIVE tile, bloom visible), Pick categories
and Choose device glass rows, Waiting Dark+Light (panel, no
"This phone", badge with full path), Sending at 24%/49%
(panel, one-line `DESKTOP-LE4H363`, hashes identical
`9DA63706…E24`), Receiving at 72% (panel + badge, single %),
receive Done with "SAVED TO" badge, CLI→phone 200 MB ×2
(12.4s each, SHA-256 `72ABF2CA…89DA` identical, waiting
notification present while waiting, gone after Back), exit
dialog over dimmed Home, launcher drawer icon unclipped.
Test big200 files deleted both sides; desktop GUI stopped;
theme reset to System (pref verified), phone on Home, no
service running. Desktop port still gated on the owner's
verdict on the phone look.

**Owner feedback round 4 (Increment G, 2026-12-15):** one back
button everywhere with no border around *any* icon (not only
the back button); the Pick-a-file screen rebuilt from scratch
with the pixelated font on its title; and the Done screen,
called "really basic", rebuilt as a proper hero. Android only.

- **Icons wear no rings, anywhere.** `IconTile` is now a bare
  glyph with a fixed footprint (picker rows, device rows,
  Settings rows, folder board all inherit this), and the Home
  SEND/RECEIVE tiles lost their circular icon chips. The one
  shared `BackChip` remains the only back button on every
  screen (circle only as a press highlight); remaining
  `CircleShape` uses are press feedback and bloom blobs, not
  icon decoration.
- **Picker hub is a bento board.** "Pick a file" in Doto Bold
  (~42sp, the pixelated dot-matrix face) over the one-line
  subtitle "Tap where your files are.", then PHOTOS/VIDEOS
  big tiles, a wide DOWNLOADS tile, and DOCUMENTS/ALL FOLDERS
  tiles — bare glyph top-left, Doto word bottom-left, frosted
  glass over the bloom, staggered entrance. "Browse any
  file…" stays as the quiet system-picker fallback.
- **Inside a category:** Doto title (32sp, folder names wrap
  to two lines) + one plain instruction line. Photos/Videos
  are a 3-column full-bleed mosaic (tap = send now; corner
  square or long-press = multi-pick, red frame + filled red
  square when picked). All folders is a 2-column tile board.
  Downloads/Documents/a folder's files are an open editorial
  list on the dot grid — bare glyph, name, tiny uppercase
  size label, hairlines — with a square select marker
  replacing the old circular tick. Loading shows pulsing
  skeleton tiles (static under reduced motion); the
  permission state is a glass panel with the bare glyph and
  the Allow button.
- **Pinned Next bar.** Multi-pick's Next lives in an overlay
  bar at the screen bottom (`AnimatedVisibility` slide/fade,
  instant under reduced motion) so it is always in reach;
  while staging it shows "Getting the file ready…" with a
  spinner. The pick column leaves 96dp of clearance so the
  bar never covers the last row or Browse link.
- **Done hero (send + receive).** `DoneHero`: a 48-dot ring
  fills clockwise with a red leading dot (~900ms), the
  dot-matrix check assembles inside it (delayed, ~750ms),
  then a 12-dot burst (every third dot red) radiates out and
  fades — one ~1.6s celebration, then still; instant under
  reduced motion (`DotMatrixCheck` gained delay/reduced-motion
  params and its dots scale with size). "Done" is now 40sp
  Doto. Send Done adds a frosted file chip (bare file glyph,
  name semibold, "SENT TO <device> · <size>" micro-label) and
  a secondary "Send another file" button straight back to a
  fresh picker; receive Done keeps its destination badge and
  Open/Home actions under the same hero. The dead `doneGreen`
  locals were removed.

Verified on-device 2026-12-15: Dark + Light hub (Doto title,
bento tiles, no icon rings — Home tiles, device row and
Settings rows checked too), Photos mosaic with square
multi-pick (red frame/check + pinned "Next (1)" bar),
multi-pick Next staging to Choose device, Videos mosaic,
All-folders board, DCIM bucket editorial list, Downloads
list; live phone→desktop sends through the new picker
(single-tap Keep_Warm.mp4, Dark and Light) with identical
SHA-256 `9DA63706…E24`, new Done hero captured mid-animation
(red-lead ring) and settled in both modes, "Send another
file" returning to a fresh hub. Desktop copy and phone
screenshots deleted; desktop GUI stopped; theme reset to
System (pref verified), phone on Home, no service running.
Desktop port still gated on the owner's verdict.

**Owner feedback round 5 (Increment H, 2026-12-15):** layout
still "not crisp" enough to call premium — direction right,
arrival not yet. A full polish pass over the existing screens
(Android only), plus two late requests folded in: Advanced
tools hidden, and Doto pixelated titles on Waiting and
Settings.

- **One surface system.** Glass tint is now near-opaque
  (Dark 0.82, Light 0.96) so the dot grid stops at panel edges
  instead of showing through; every frosted surface (Home
  tiles, bento tiles, device cards, panels, folder tiles,
  permission panel, Done chip, device-screen file chip) gets
  soft elevation (4–8dp) and a shared cylindrical gradient
  overlay (`SurfaceGradientOverlay`: light top edge settling
  darker to the base), with stronger hairlines (Dark 0.22 /
  Light 0.16). The dot grid itself drops to 0.045 alpha and
  the bloom is tightened (Light amber 0.40 → 0.22, red
  0.20/0.12 → 0.16/0.10) so backgrounds stop washing out
  edges.
- **Type + rhythm.** Micro-labels tighten globally
  (labelSmall 1.4sp → 0.8sp tracking, labelMedium 0.8 → 0.5;
  file sizes/device kinds/Done chip at 0.7sp Medium instead
  of over-tracked SemiBold sparkle). Headline tracking −0.2sp.
  Settings header spacing matches the shared back-row pattern
  (16dp), group labels 0.9sp with 24/8 padding, row dividers
  at 0.35 alpha. Buttons standardise on 20dp radius with
  60dp primaries (was a mix of 18dp/64dp).
- **Icons and markers.** The gear is redrawn outline-only
  (8 stroked teeth + ring + hub at the shared ~1.7 stroke)
  instead of solid-filled. File rows and chips now use
  type-aware bare glyphs (`fileIconForName`: image/video/file
  by extension). The multi-pick square shrinks 30dp/9dp →
  24dp/6dp with a frosted fill (dark scrim + white hairline
  over photos); mosaic cells go 18dp → 14dp radius with the
  marker inset 8dp, skeleton cells matching.
- **Composition.** Home tiles gain a faint dotted-ring motif
  in their empty middle and 24dp padding. The Pick hub fills
  the viewport (`screenHeight − 282dp`) so "Browse any
  file…" pins above the gesture bar instead of floating
  mid-screen; tile heights settle at 168/104/128. Choose
  device replaces its plain subtitle line with a compact
  frosted file chip (type glyph, name, size). Both Done
  screens centre the hero group (hero now 224dp with the
  check scaling proportionally, "Done" 44sp) in a flexible
  viewport-height column with actions anchored at the
  bottom — the dead space becomes breathing room. Editorial
  rows tighten to a 68dp rhythm (14dp vertical padding).
- **Advanced tools hidden (owner request).** The Settings
  "More → Advanced tools" row is removed; Settings now shows
  only Appearance and Files ("Look and folders."). The full
  console remains reachable solely from the Far-away
  one-time setup button, where it is actually needed.
- **Doto titles extended (owner request).** "Waiting for
  files…" and "Settings" now render in the pixelated Doto
  face at 32sp (the ≥30sp floor), joining Pick-a-file,
  SEND/RECEIVE, ring percents and Done.

Verified on-device 2026-12-15: Dark + Light Home (dotted
motif, outline gear, gradient tiles), Pick hub (solid glass
tiles, Browse pinned clear of the gesture bar), Photos
mosaic (24dp markers with photo scrims), Downloads list
(type-aware video/image glyphs), Choose device (file chip +
24dp-radius device cards), Waiting (Doto title, crisp
panels/badge), Settings (Doto title, no Advanced row),
live phone→desktop sends Dark and Light with identical
SHA-256 `9DA63706…E24`, Done hero centred with bottom
actions in both modes. A first Done capture exposed the
chip stretching under the gradient overlay's `fillMaxSize`
in the bounded Done column; fixed via `matchParentSize`
at the bounded call sites and re-verified. Test copies and
phone screenshots deleted; desktop GUI stopped; theme reset
to System (pref verified), phone on Home, no service
running. Desktop port still gated on the owner's verdict.

**Exit-modal follow-up (2026-12-15):** the Home Back exit
confirmation now sits on a genuinely blurred backdrop in
both modes. The dialog window is transparent full-screen
(light 0.20 platform dim on API 31+); the screen content
underneath takes an 18dp RenderEffect blur while the modal
is up, so the frost is real in the compositor. The card
itself moved onto the shared glass tokens (`glassTint` +
gradient overlay + `glassBorder`, 12dp elevation, 24dp
radius) with an explicit `onSurface` content color — the
translucent tint does not match a scheme role, so the
dialog's default content color had rendered the title
black-on-dark. Pre-API-31 the blur is a no-op and the
dialog draws its own scheme-aware scrim instead (black
0.55 Dark / 0.38 Light); outside-tap and Back dismiss are
preserved via a full-screen tap-catcher that card taps
consume. Verified on-device in Dark and Light (frosted
Home behind a crisp readable card, Cancel and outside-tap
dismiss both work); theme reset to System afterwards.

**Owner feedback round 6 (Increment I, 2026-12-16):** Done
animation still not premium, back button needs its border,
spacing/gap inconsistencies everywhere, and the exit modal
must lose its border. Android only.

- **Done animation rebuilt** (`DoneHero`/`DotMatrixCheck`/
  `DoneWord`): one ~1.75s choreography — 48-dot ring seals
  clockwise with a red leading dot (halo + two-dot fading
  trail) and per-dot overshoot pops; the check is now 21 dots
  sampled evenly by arc length along a rounded tick, springing
  in with `easeOutBack`, the tip settling red; a haptic tick
  fires as the check closes; then a soft red/neutral halo
  swell, two ripples and 14 particles radiate from the ring
  edge. "Done" letters spring-pop staggered from 650ms; the
  info chip/badge and action buttons fade-rise after it.
  Reduced motion renders the finished static frame.
- **Back chip bordered:** `BackChip` is now a frosted glass
  disc (44dp `glassTint` + 1dp `glassBorder` + gradient sheen
  + soft shadow, press spring) inside the 48dp touch target —
  all nine back buttons update from the one component. Home
  History/Settings chips stay bare.
- **Spacing pass (all screens):** shared tokens (24dp gutter/
  section, 20dp to content, 12dp after header/between items,
  8dp title-to-subtitle, 56dp buttons, 16/14dp card padding,
  one 48dp leading-tile + 12dp icon gap). The root column now
  applies status+navigation insets; fixed-viewport screens
  (Home, Pick hub, Sending done/failed, Receive all states)
  fill by weight — every `screenHeightDp - 170/282` magic
  height is gone; tall/list screens scroll. Receiving/
  Waiting rings size adaptively to the flexible middle;
  Receive Done drops its duplicate back chip (explicit
  Open/Home actions); trailing spacers after last rows/cards
  removed; Device/Settings/History/badge/chips share one
  row rhythm; Advanced console header/section gaps aligned.
- **Borderless dialogs:** the exit modal's hairline border is
  removed (keeps the blurred backdrop + glass card), and
  Clear-history + the receive prompt moved from stock
  `AlertDialog` onto the same borderless `GlassDialog` shell
  (own scheme-aware scrim, 24dp padding, 56dp actions).

Verified on-device 2026-12-16 on A024: Dark + Light Home,
Pick hub (weighted bento), Waiting (bordered back disc,
centred adaptive ring, pinned badge), Settings, History,
exit modal borderless in both modes over the blurred Home,
Clear-history glass dialog, and a live 120MB CLI→phone
receive capturing the Done animation mid-assembly (letters
staggering in, chip/badge/buttons rising after) and settled
(red tip dot, still frame). Theme reset to System, test file
deleted from phone + PC, service stopped, phone on Home
idle. Desktop untouched (port still gated on owner verdict).

**Owner feedback round 7 (Increment J, 2026-12-16):** pinned
headers, full-screen Sending, Choose-device redesign, top-right
Clear history, premium shadows, animated device link. Android
only.

- **Pinned headers:** the back chip, title and subtitle of every
  tall screen stay fixed at the top; only the body below scrolls
  (Pick category/folder lists, Other ways, Far away, Settings,
  History, Advanced console). Fixed-viewport screens (Home, Pick
  hub, all Sending states, all Receive states, Choose device)
  fill the column with weighted children.
- **Sending full-screen + Doto:** the in-progress state uses the
  same full-height spread as Receiving: title and subtitle on
  top, the frosted DeviceArt card, the adaptive dotted ring
  (232/200/160dp) with the Doto percent centred in the flexible
  middle, the close hint, and a full-width "Stop sending"
  anchored to the bottom gutter. "Sending…", "Receiving…" and
  "Didn't finish" now use the Doto pixel face (32sp bold), like
  Waiting/Settings/History; Choose device + History titles too.
- **Choose device rebuilt:** Doto title, a "Files to send" frosted
  card listing every queued file (type glyph, name, size; count +
  total in the header, scrolls inside the card past ~4 rows),
  then a centred "Nearby devices" group (label + device cards;
  recently seen peers marked "Recent · Laptop"); empty state
  centres the search pulse + Look again; a full-width "Other
  ways to connect" is pinned to the bottom so Far away/hotspot/QR
  never disappear once a device is found.
- **History:** Clear history moved from the list bottom to the
  top-right of the pinned header row (same row as the back
  chip); shown only while the journal has entries.
- **Premium shadow system:** one `premiumShadow` modifier draws
  two soft layers behind every raised surface (tight contact
  shadow + wide low ambient shadow) in cool ink-black (Light) or
  pure black (Dark) via BlurMaskFilter, replacing all
  `Surface(shadowElevation)` call sites (back chip, dialogs,
  frosted panels/destination badge, Home tiles, bento tiles,
  folder tiles, device rows, history rows, picker cards,
  Choose-device files card, Done chip). API < 28 falls back to
  platform elevation.
- **DeviceArt + Wi-Fi animation:** the connector is rebuilt as an
  edge-to-edge evenly pitched dotted track between the actual
  device footprints (laptop 116dp, phone 44dp) with a Canvas
  Wi-Fi beacon at centre whose three arcs broadcast inner → outer
  — slow gentle pulse in Waiting, faster/stronger with two
  travelling dot waves flowing left → right during transfers;
  static under reduced motion. Labels align to the outer edges
  under each shape (no clipping).

Verified on-device 2026-12-16 on A024, Light + Dark: pinned
Downloads header while scrolling the list, full-screen Sending
with animated beacon + adaptive ring, Done mid-animation and
settled, Choose device with queued files + centred device card,
Far away/Other ways, Settings, History with top-right Clear →
borderless glass confirm → cleared empty state, soft shadows
on Home/Pick tiles/cards/dialogs. Reset to System theme, Home
idle, no service running; test history cleared; desktop app
closed. Desktop untouched (port still gated on owner verdict).

**Owner feedback round 8 (Increment K, 2026-12-16):** softer
shadows, border-only back chip, tighter top gap, distributed
Settings spacing. Android only.

- **Softer shadows:** `shadowSpec` retuned to a whisper-quiet
  contact layer (Light α 0.028–0.04, blur 14–16dp, dy 2–3dp) under
  a wide diffused ambient layer (Light α 0.075–0.12, blur
  32–44dp, dy 8–14dp); Dark α lowered from 0.55–0.72 to
  0.34–0.46. The tight 4–5dp contact ring that read as a grey rim
  is gone; API < 28 fallback elevations lowered (4/5/8dp).
- **Back chip:** `premiumShadow` removed from `BackChip`; frosted
  tint, hairline border and gradient sheen stay. The now-unused
  `Chip` shadow tier was deleted.
- **Top gap halved:** new `SpaceTop = 12.dp` used as the root
  column's top padding (was the 24dp `SpaceScreen` gutter); side
  and bottom gutters remain 24dp.
- **Settings rhythm:** group labels use bottom-only 12dp spacing
  (`top` moved to layout), row vertical padding 14→20dp, and the
  body is one cohesive scrolling column with a calm fixed rhythm:
  28dp after the subtitle, 36dp between Appearance and Files,
  12dp label-to-control. No viewport distribution — sparse groups
  stay grouped at the top rather than floating as islands.

Verified on-device 2026-12-16 on A024, Light + Dark: soft diffuse
shadow under the Receive card/Home tiles (no dark rim), border-only
BackChip, reduced status-bar-to-content gap on Home and Settings,
Settings sections grouped at the top with a calm fixed rhythm. Reset to
System theme, Home idle, no service running. Desktop untouched.

**Home tile tap feedback fix (2026-12-16):** the SEND/RECEIVE
ring burst was keyed to `pressed`, so releasing a quick tap
cancelled it before it was ever seen — only a hold showed it. It
is now triggered from the tile's press interaction on press-down
and runs to completion on release; a click replays the burst from
zero, keeps the tile in its pressed scale for 150ms, then
navigates while the ring finishes during the outgoing screen
transition. Holds keep their press-in animation.

## Desktop Android-look port (2026-12-17)

Owner asked for the desktop UI to match the Android app. The
desktop React frontend now uses the same Nothing-OS design system
(backend/Tauri commands, history store, discovery, WAN and hotspot
logic are unchanged):

- **Fonts + palette + backdrop:** bundled Geist + Doto variable
  fonts (`apps/desktop/public/fonts`), Light/Dark tokens matched to
  the Android schemes (warm off-white / pure black, ink primary,
  red `#D71921` accent used sparingly), fixed 32dp dot grid with
  drifting red/warm ambient bloom, soft two-layer shadows and
  frosted glass surfaces (button-style BackChip has border only,
  no shadow).
- **Home + flow:** centered phone-width column inside the 900x640
  window. Header logo/wordmark with History + Settings chips;
  full-height SEND/RECEIVE tiles with Doto words, dotted ring
  motif, press scale, click dot-ring burst and 150ms feedback hold.
  SEND opens the native Windows picker when nothing is queued, then
  Choose device.
- **Choose device:** frosted Files-to-send card (type glyph, name,
  uppercase size, count/total header, inner scroll), centered
  Nearby devices list with SearchPulse empty state and Look again,
  pinned Other ways to connect button; own alias filtered out.
- **Transfer screens:** Sending/Receiving/Waiting with Doto titles,
  frosted DeviceArt card (laptop/phone outlines + animated dotted
  Wi-Fi beacon and travelling dot waves), 48-dot GlyphRing with
  Doto percent, Stop sending, DestinationBadge; Done with the
  canvas DoneHero (sealing ring, dot-matrix check, halo, ripple +
  particle burst), per-letter Done word, file/destination chip and
  bottom actions; Didn't finish with Try again / Home.
- **History:** top-right Clear history text button (only when
  entries exist) opening a borderless frosted glass confirm dialog
  over a blurred scrim; glass row cards with type glyph, direction
  glyph, failed sub in error red, received rows open the folder.
- **Settings:** same cohesive fixed rhythm as Android (28px after
  subtitle, 36px between groups, 12px label gap, 20px rows):
  Appearance segmented pill (System/Light/Dark), Files row
  ("Files go to" opens the folder picker), plus a Tools group with
  "Advanced tools" so the desktop-only console stays reachable.
- **Other ways / Far away / Advanced:** Other ways has the Far away
  card and Windows hotspot controls + QR; Far away has QR pairing,
  direct receive/stop, progress card and Advanced links; Advanced
  tools holds the existing full console restyled into glass cards,
  Android inputs/buttons and the segmented appearance picker.
- **Desktop-only differences kept on purpose:** native Windows file
  picker before Choose device; Settings Tools group for Advanced
  tools (desktop WAN/port/log/hash controls need a route); Windows
  Mobile Hotspot controls; prepare prompt uses the glass dialog
  shell (borderless frosted card over blurred backdrop).

Verified 2026-12-17 on Windows (production `npm run build` +
`tauri build --no-bundle` PASS, CDP screenshots Light + Dark):
Home, Settings (Light/Dark), History rows + Clear button, Waiting
for files, Choose device with queued file and self filtered, Other
ways, Far away, Sending in progress, Didn't finish, glass prepare
prompt, and Done hero from an end-to-end loopback CLI -> desktop
transfer (11 B accepted through the prompt, saved to
Downloads\EasyTransfer, history row written). Test received file,
test history entries and test queue file removed afterwards.

## Desktop layout pass (2026-12-17)

The Android-look port reused the phone geometry verbatim: `.et-shell`
was capped at 520px inside a 900x640 window, so the desktop app showed
a centered phone-width column with stacked SEND/RECEIVE cards and
Android touch wording ("tap a device"). A first pass only widened
that column (larger tiles, side-by-side cards, per-screen max-widths);
the owner rejected it as "still a phone UI enlarged" and flagged that
Settings still exposed Advanced tools, which Android round 5 hides.
Rebuilt as a genuinely desktop-native structure with a restrained
Nothing-OS look:

- **Window:** default 1120x760, centered, minWidth 860, minHeight 600
  (`tauri.conf.json`).
- **Desktop shell (>= 820px):** a persistent 232px glass sidebar sits
  left of the main pane — brand lockup (logo + Doto wordmark), Home /
  History nav, then pinned at the bottom a "This device" block (ready
  dot + Ready for files / Not receiving, alias, destination folder)
  and Settings. The sidebar is the only top-level navigation, so Home,
  History and Settings lose their Back chips; Back chips remain only
  on task screens (Choose device, Other ways, Far away, Sending,
  Advanced tools). The status toast moves from top-center to
  bottom-right of the window. Below 820px the sidebar and desktop-only
  elements are hidden and the original 520px phone layout (header
  chips, Back chips, stacked cards) is unchanged.
- **Restrained Nothing-OS:** palette, glass surfaces, dot grid, bloom,
  red accent, Geist/Doto and glass dialogs are kept; Doto is used
  sparingly (sidebar wordmark, 36px SEND/RECEIVE, flow titles, Done,
  ring percents). Rings stay compact (156px home motif, 230px flows),
  buttons drop to 44px desktop height, body text 14–15px, spacing
  tighter; no full-height hero cards.
- **Home hub:** pane header "Transfer files", compact SEND + RECEIVE
  tiles side by side (264px tall, 36px Doto words; RECEIVE carries a
  wide-only ready-status pill), and a "Recent transfers" card below
  listing the last 4 history entries (View all → History; received
  rows open the folder; compact empty state when history is empty).
- **Flow screens (Sending, Waiting/Receiving, Other ways, Far away):**
  two-column layout — device panel + destination/badge on the left,
  ring + status + action on the right, vertically centred in the pane.
  Done / receive-done shows the dot-ring hero left and summary card +
  horizontal actions right; "Didn't finish" uses the same split.
- **Choose device:** two columns when files are queued — files card
  left (list scrolls inside the card height), nearby devices right
  (two-column peer grid from 1280px); "Other ways to connect" is an
  auto-width button under the left column.
- **Other ways / Far away:** Far-away card beside the hotspot-direct
  card; Far away shows the one-time setup card when no signaling URL
  is set, otherwise two side-by-side cards (Receive / Send from far
  away).
- **History:** pane header with Clear history on the right; entries
  sit in one list card and, from 1040px, lay out as a table with
  aligned Name / Device / Size / When columns plus direction and
  failure state. Empty state is a compact glass panel.
- **Settings:** main-pane page with Appearance and Files as grouped
  glass cards (same grouping hidden on the narrow phone layout).
  Advanced tools is removed from Settings (matching Android round 5);
  it is reachable only from Far away ("Open one-time setup" / "Open
  Advanced tools"), and its Back chip returns to Far away. The
  fallback error copy now matches Android ("Something went wrong. Try
  again."), with details still in the log/Advanced console.
- **Advanced tools:** unchanged functionality, cards split into two
  balanced columns from 1100px.

Verified: `npm run build` PASS; headless-Chrome CDP screenshots of the
production bundle with mocked IPC (Light + Dark): Home with history /
empty history, Choose device (3 files, 18 files, 4 peers at 1440px),
Sending, Done, Send failed, Waiting for files (not ready + ready),
Receiving, Receive done, Receive failed, Other ways, Far away
(unconfigured + signaling set), Advanced tools (Light/Dark), History
with entries and empty, Settings; 860x600 minimum window (Home,
Choose device, Sending, Receive) and 760x640 narrow fallback (Home,
Choose device, Sending, Done, Receive, History, Settings, Advanced
tools) confirming the phone layout is untouched. `tauri build
--no-bundle` PASS after closing the previously running EasyTransfer
app that had been locking `target/release/easy-transfer-desktop.exe`.

## Still to do

- Live first-time-user test with no help (same Wi-Fi send,
  hotspot, anywhere QR, receive accept/decline); target <60s to
  first send, ≤3 decisions, no typing. Needs a person at the phone
  for the file picker + hotspot system dialog.
- Browser receiver gets the same words/theme when it is unparked.
