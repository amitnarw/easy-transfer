import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, ask } from "@tauri-apps/plugin-dialog";
import QRCode from "qrcode";
import { EtIcon, deviceIconKind, fileIconKind } from "./Icons";
import {
  BackChip,
  Backdrop,
  CircleChip,
  DestinationBadge,
  DeviceArt,
  DeviceCardRow,
  DoneHero,
  DoneWord,
  EtLogo,
  FrostedPanel,
  GlassDialog,
  GlyphRing,
  HomeTile,
  SearchPulse,
  SegmentedPick,
  SettingsGroupLabel,
  SettingsRow,
} from "./AndroidUi";
import "./App.css";

// EasyTransfer UI. Only paths and intents cross the JS/Rust boundary —
// bytes are never handled here. Commands/events are the P2 backend
// contract implemented by the Rust engine (transfer-core).

const ALIAS_KEY = "easy-transfer.alias";
const SIGNALING_KEY = "et.signaling_url";
const THEME_KEY = "et.theme_mode";
const RECEIVE_DIR_KEY = "et.receive_dir";
const RECENT_KEY = "et.recent_peers";
const LOG_CAP = 200;

interface TransferProgress {
  id: string;
  kind: string;
  phase: string;
  message: string;
  files_total: number;
  files_done: number;
  chunks_total: number;
  chunks_done: number;
  bytes_done: number;
  bytes_total: number;
  done: boolean;
  ok: boolean;
}

interface PrepareFile {
  name: string;
  size: number;
}

interface PrepareRequest {
  request_id: string;
  sender_alias: string;
  sender_fingerprint: string;
  peer: string;
  files: PrepareFile[];
  total_bytes: number;
  via?: string;
}

interface WanRoomSecret {
  room_hex: string;
  secret_hex: string;
}

interface WanTyped {
  digits: string;
  phrase: string;
  room_hex: string;
  secret_hex: string;
}

interface ServeStarted {
  id: string;
  qr: string;
}

interface PeerFound {
  alias: string;
  device_type: string;
  ip: string;
  port: number;
  fingerprint: string;
  via: string;
}

// Mirror of the Rust `HistoryEntry` (transfer journal, newest first).
interface HistoryEntry {
  ts_ms: number;
  direction: string; // "sent" | "received"
  ok: boolean;
  peer: string;
  files: string[];
  total_bytes: number;
  dest: string;
}

// Mirror of the Rust `HotspotStatus` (Windows Mobile Hotspot control).
interface HotspotStatus {
  state: string; // "on" | "off" | "transition" | "unknown"
  ssid: string;
  passphrase: string;
  band: string;
  five_ghz_supported: boolean;
  client_count: number;
}

/** Escape a field of a `WIFI:` QR payload (backslash before \ ; , : "). */
function wifiQrEscape(s: string): string {
  return s.replace(/([\\;,:""])/g, "\\$1");
}

function loadInitialAlias(): string {
  try {
    return localStorage.getItem(ALIAS_KEY) || "desktop";
  } catch {
    return "desktop";
  }
}

function loadInitialSignalingUrl(): string {
  try {
    return localStorage.getItem(SIGNALING_KEY) || "";
  } catch {
    return "";
  }
}

// WAN (tunnel) sends relay the ENTIRE file through the signaling server,
// base64-encoded on the wire (~1.33x). Warn sender-side above this total;
// receive-side auto-accepts trusted senders, so sender is the effective
// place. Direct (P2P) sends never warn here.
const WAN_RELAY_WARN_BYTES = 100 * 1024 * 1024;

/** Sum tracked file sizes; null when any size is unavailable (never guessed). */
function totalKnownSize(
  selected: string[],
  sizes: Record<string, number | null>,
): number | null {
  let total = 0;
  for (const p of selected) {
    const s = sizes[p];
    if (typeof s !== "number" || !Number.isFinite(s) || s < 0) return null;
    total += s;
  }
  return total;
}

/** "Today 14:32" / "Yesterday 09:05" / "3 Dec 14:32" for History rows. */
function historyTimeLabel(tsMs: number): string {
  if (!tsMs || tsMs <= 0) return "";
  const d = new Date(tsMs);
  const startOf = (x: Date) =>
    new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diffDays = Math.round((startOf(new Date()) - startOf(d)) / 86400000);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (diffDays === 0) return `Today ${time}`;
  if (diffDays === 1) return `Yesterday ${time}`;
  return `${d.toLocaleDateString([], { day: "numeric", month: "short" })} ${time}`;
}

function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "0 B";
  if (n < 1024) return `${n} B`;
  const units = ["KiB", "MiB", "GiB", "TiB", "PiB"];
  let value = n / 1024;
  let unit = units[0];
  for (let i = 1; i < units.length && value >= 1024; i++) {
    value /= 1024;
    unit = units[i];
  }
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${unit}`;
}

function baseName(p: string): string {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : p;
}

function progressPercent(p: TransferProgress | undefined): number {
  if (!p) return 0;
  if (p.bytes_total > 0) {
    return Math.min(100, Math.max(0, (p.bytes_done / p.bytes_total) * 100));
  }
  if (p.chunks_total > 0) {
    return Math.min(100, Math.max(0, (p.chunks_done / p.chunks_total) * 100));
  }
  return p.done ? 100 : 0;
}

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// Plain-words version of a failure for the simple screens. The raw text
// still goes to the log (Advanced tools) — people never see jargon here.
function humanFailText(what: string, e: unknown): string {
  const raw = errText(e).toLowerCase();
  const byAction: Record<string, string> = {
    start_send: "Sending didn't start. Try again.",
    start_serve: "Receiving didn't start. Try again.",
    start_wan_send: "Sending didn't start. Try again.",
    start_wan_receive: "Receiving didn't start. Try again.",
    start_direct_send: "Sending didn't start. Try again.",
    start_direct_receive: "Receiving didn't start. Try again.",
    hotspot_start: "Hotspot didn't turn on. Try again, or turn it on in Windows Settings.",
    hotspot_stop: "Hotspot didn't turn off. Try again.",
    start_discovery: "Couldn't look for devices. Try again.",
    stop_discovery: "Couldn't stop looking for devices. Try again.",
  };
  for (const [key, text] of Object.entries(byAction)) {
    if (what.toLowerCase().includes(key)) return text;
  }
  if (what.toLowerCase().includes("picker")) {
    return "That didn't open. Try again.";
  }
  if (raw.includes("already in use") || raw.includes("10048")) {
    return "EasyTransfer is already doing that. You only need to click once.";
  }
  if (raw.includes("timed out") || raw.includes("timeout")) {
    return "The other device didn't answer in time. Check Wi-Fi on both, then try again.";
  }
  if (raw.includes("connection refused") || raw.includes("actively refused")) {
    return "The other device didn't answer. Make sure EasyTransfer is open there, then try again.";
  }
  if (raw.includes("permission") || raw.includes("denied") || raw.includes("access is denied")) {
    return "EasyTransfer needs permission. Allow it, then try again.";
  }
  if (raw.includes("no such file") || raw.includes("not found") || raw.includes("cannot find")) {
    return "That file can't be found now. Choose it again.";
  }
  if (raw.includes("cancel")) {
    return "Couldn't cancel. Try again.";
  }
  return "Something went wrong. Try again.";
}

/** Shared row data for the Home "Recent transfers" strip and History. */
function historyRowMeta(e: HistoryEntry) {
  const single = e.files.length === 1;
  const title = single
    ? e.files[0]
    : e.files.length === 0
      ? "Transfer"
      : `${e.files.length} files`;
  const kind = single ? fileIconKind(e.files[0]) : "file";
  const peerText =
    e.direction === "sent" ? `Sent to ${e.peer}` : `From ${e.peer}`;
  const sizeText = e.total_bytes > 0 ? formatBytes(e.total_bytes) : "";
  const whenText = historyTimeLabel(e.ts_ms);
  const clickable = e.direction === "received" && e.ok && !!e.dest;
  return { single, title, kind, peerText, sizeText, whenText, clickable };
}

function loadInitialReceiveDir(): string {
  try {
    return localStorage.getItem(RECEIVE_DIR_KEY) || "";
  } catch {
    return "";
  }
}

function loadRecentPeers(): PeerFound[] {
  try {
    const raw = localStorage.getItem(RECENT_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (p): p is PeerFound =>
        !!p &&
        typeof p === "object" &&
        typeof (p as PeerFound).ip === "string" &&
        ((p as PeerFound).ip as string).length > 0 &&
        typeof (p as PeerFound).port === "number",
    );
  } catch {
    return [];
  }
}

function peerKey(p: PeerFound): string {
  const fp = typeof p.fingerprint === "string" ? p.fingerprint.trim() : "";
  return fp.length > 0 ? fp : `${p.ip}:${p.port}`;
}

// Explorer launch args are drained backend-side on first read, so cache
// the mount-time invoke at module scope: StrictMode's dev double-mount
// re-runs effects, and the discarded first mount must not lose the
// (single-use) result before the second mount can consume it.
let pendingFilesPromise: Promise<string[]> | null = null;
function takePendingFilesOnce(): Promise<string[]> {
  pendingFilesPromise ??= invoke<string[]>("take_pending_files");
  return pendingFilesPromise;
}

// Same module-scope caching for the post-listener drain (see the
// `pending-files` listener registration): a discarded StrictMode mount
// must not consume the single-use backend drain before the live mount.
let latePendingFilesPromise: Promise<string[]> | null = null;
function takeLatePendingFilesOnce(): Promise<string[]> {
  latePendingFilesPromise ??= invoke<string[]>("take_pending_files");
  return latePendingFilesPromise;
}

export default function App() {
  const [version, setVersion] = useState<string>("…");
  const [alias, setAlias] = useState<string>(loadInitialAlias);

  // First run (or a leftover literal "desktop"): adopt this machine's
  // real name so other devices see e.g. DESKTOP-LE4H363, not "desktop".
  useEffect(() => {
    let stored: string | null = null;
    try {
      stored = localStorage.getItem(ALIAS_KEY);
    } catch {
      /* ignore */
    }
    if (stored !== null && stored.trim() !== "" && stored !== "desktop") return;
    let cancelled = false;
    invoke<string>("machine_name")
      .then((name) => {
        const clean = (name || "").trim();
        if (!cancelled && clean && clean !== "desktop") {
          setAlias(clean);
          try {
            localStorage.setItem(ALIAS_KEY, clean);
          } catch {
            /* ignore */
          }
        }
      })
      .catch(() => {
        /* keep the "desktop" fallback */
      });
    return () => {
      cancelled = true;
    };
  }, []);
  const [fingerprint, setFingerprint] = useState<string>("…");

  const [peer, setPeer] = useState<string>("");
  const [expectedFp, setExpectedFp] = useState<string | null>(null);
  const [files, setFiles] = useState<string[]>([]);
  // Per-path byte sizes (null = unavailable) for the WAN relay-size warning.
  const [fileSizes, setFileSizes] = useState<Record<string, number | null>>({});
  const [sendId, setSendId] = useState<string | null>(null);
  const [progressById, setProgressById] = useState<Record<string, TransferProgress>>({});
  const [lastProgress, setLastProgress] = useState<TransferProgress | null>(null);

  const [receiveDir, setReceiveDir] = useState<string>(loadInitialReceiveDir);
  const [recentPeers, setRecentPeers] = useState<PeerFound[]>(loadRecentPeers);
  const [port, setPort] = useState<number>(53317);
  const [serveId, setServeId] = useState<string | null>(null);
  const [qrPayload, setQrPayload] = useState<string>("");

  const [hashPath, setHashPath] = useState<string>("");
  const [hashResult, setHashResult] = useState<string>("");

  const [discoveryId, setDiscoveryId] = useState<string | null>(null);
  const [sweeping, setSweeping] = useState<boolean>(false);
  const [peers, setPeers] = useState<PeerFound[]>([]);

  // WAN (internet) state
  const [signalingUrl, setSignalingUrl] = useState<string>(loadInitialSignalingUrl);
  const [wanPublicKeyB64, setWanPublicKeyB64] = useState<string>("");
  const [wanRoomHex, setWanRoomHex] = useState<string>("");
  const [wanSecretHex, setWanSecretHex] = useState<string>("");
  const [wanQrDataUrl, setWanQrDataUrl] = useState<string>("");
  const [wanTyped, setWanTyped] = useState<WanTyped | null>(null);
  const [wanServeId, setWanServeId] = useState<string | null>(null);
  const [wanSendRoomHex, setWanSendRoomHex] = useState<string>("");
  const [wanSendSecretHex, setWanSendSecretHex] = useState<string>("");
  const [wanSendTypedDigits, setWanSendTypedDigits] = useState<string>("");
  const [wanSendTypedPhrase, setWanSendTypedPhrase] = useState<string>("");
  const [wanSendExpectedFp, setWanSendExpectedFp] = useState<string>("");
  const [wanSendId, setWanSendId] = useState<string | null>(null);
  const [directServeId, setDirectServeId] = useState<string | null>(null);
  const [directSendId, setDirectSendId] = useState<string | null>(null);

  // Windows Mobile Hotspot (one-click "Hotspot direct" method).
  const [hotspotStatus, setHotspotStatus] = useState<HotspotStatus | null>(null);
  const [hotspotBusy, setHotspotBusy] = useState<boolean>(false);
  const [hotspotQrDataUrl, setHotspotQrDataUrl] = useState<string>("");

  const [prepareQueue, setPrepareQueue] = useState<PrepareRequest[]>([]);
  const [logs, setLogs] = useState<string[]>([]);
  const [status, setStatus] = useState<string>("");

  // Simple screens (default): home → send / receive, one step at a time.
  // The full console below stays available under "Advanced tools".
  // One-screen Simple: "home" shows Send and Receive together; "far" is
  // the only separate simple task screen (opened from one small line).
  // Android-style flow: Home tiles -> Choose device / Receive, plus
  // History, Settings, Other ways, Far away and the Advanced console.
  type Screen =
    | "home"
    | "device"
    | "sending"
    | "receive"
    | "otherways"
    | "far"
    | "history"
    | "settings"
    | "advanced";
  const [screen, setScreen] = useState<Screen>("home");
  const [farBack, setFarBack] = useState<Screen>("otherways");
  const [recvDone, setRecvDone] = useState<boolean>(false);
  const [sendPeerLabel, setSendPeerLabel] = useState<string>("");
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [showClearHistory, setShowClearHistory] = useState<boolean>(false);

  // Look: System / Light / Dark, remembered. Same layout in both modes.
  const [themeMode, setThemeMode] = useState<"system" | "light" | "dark">(() => {
    try {
      const v = localStorage.getItem(THEME_KEY);
      return v === "light" || v === "dark" ? v : "system";
    } catch {
      return "system";
    }
  });
  const [systemDark, setSystemDark] = useState<boolean>(
    () =>
      typeof window !== "undefined" &&
      !!window.matchMedia?.("(prefers-color-scheme: dark)").matches,
  );
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, []);
  useEffect(() => {
    const dark = themeMode === "dark" || (themeMode === "system" && systemDark);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    try {
      localStorage.setItem(THEME_KEY, themeMode);
    } catch {
      // storage unavailable; keep in-memory choice
    }
  }, [themeMode, systemDark]);

  const sendIdRef = useRef<string | null>(null);
  useEffect(() => {
    sendIdRef.current = sendId;
  }, [sendId]);

  // Mirrors for auto-start / restart logic that must not rely on stale
  // state closures (mount effect, folder changes).
  const serveIdRef = useRef<string | null>(null);
  useEffect(() => {
    serveIdRef.current = serveId;
  }, [serveId]);
  const discoveryIdRef = useRef<string | null>(null);
  useEffect(() => {
    discoveryIdRef.current = discoveryId;
  }, [discoveryId]);
  const receiveDirRef = useRef<string>(receiveDir);
  useEffect(() => {
    receiveDirRef.current = receiveDir;
    if (receiveDir.trim()) {
      try {
        localStorage.setItem(RECEIVE_DIR_KEY, receiveDir);
      } catch {
        // storage unavailable; default folder still applies this session
      }
    }
  }, [receiveDir]);

  const rememberPeer = (found: PeerFound) => {
    setRecentPeers((prev) => {
      const key = peerKey(found);
      const next = [found, ...prev.filter((p) => peerKey(p) !== key)].slice(0, 4);
      try {
        localStorage.setItem(RECENT_KEY, JSON.stringify(next));
      } catch {
        // storage unavailable; recents last this session only
      }
      return next;
    });
  };

  // True only while the hotspot was turned on by our button (not
  // pre-existing from Windows Settings). The next successful GUI
  // transfer turning `done` then auto-stops it (Inc 2 auto-off).
  const hotspotOwnedRef = useRef<boolean>(false);

  // Mirror of `files` for the mount-time Explorer-args handler, so it can
  // dedupe against the current selection without a stale closure.
  const filesRef = useRef<string[]>([]);
  useEffect(() => {
    filesRef.current = files;
  }, [files]);

  const appendLog = (message: string) => {
    const time = new Date().toLocaleTimeString();
    setLogs((prev) => [...prev.slice(-(LOG_CAP - 1)), `[${time}] ${message}`]);
  };
  const appendLogRef = useRef(appendLog);
  appendLogRef.current = appendLog;

  // Transfer journal (backend-owned; survives restarts). Refreshed on
  // mount, on `history-changed`, and when the History screen opens.
  const refreshHistory = async () => {
    try {
      const list = await invoke<HistoryEntry[]>("history_list");
      setHistory(Array.isArray(list) ? list : []);
    } catch {
      // History unavailable (older backend): show the empty state.
    }
  };
  const refreshHistoryRef = useRef(refreshHistory);
  refreshHistoryRef.current = refreshHistory;
  useEffect(() => {
    void refreshHistoryRef.current();
  }, []);

  // Engine version + event listeners (cleaned up on unmount).
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];

    // Shared append path for launch args: the mount-time
    // `take_pending_files` drain and the `pending-files` event (launches
    // forwarded to this already-running instance over the named pipe).
    // Dedupes by path against the current selection, logs one line, and
    // best-effort populates per-file sizes (WAN relay-size warning).
    const appendPendingPaths = async (rawPaths: unknown): Promise<void> => {
      if (disposed) return;
      const received = (Array.isArray(rawPaths) ? rawPaths : []).filter(
        (p): p is string => typeof p === "string" && p.length > 0,
      );
      if (received.length === 0) return;
      const seen = new Set(filesRef.current);
      const added = received.filter((p) => {
        if (seen.has(p)) return false;
        seen.add(p);
        return true;
      });
      if (added.length === 0) return;
      // Mirror synchronously so back-to-back calls (mount drain + a
      // forwarded event carrying the same paths) dedupe even before the
      // `files` effect re-syncs `filesRef` from state.
      filesRef.current = [...filesRef.current, ...added];
      setFiles((prev) => {
        const existing = new Set(prev);
        const fresh = added.filter((p) => !existing.has(p));
        return fresh.length > 0 ? [...prev, ...fresh] : prev;
      });
      appendLogRef.current(
        `Received from Explorer: ${added.length} file(s) queued`,
      );
      // Same best-effort size population as pickSendFiles (WAN warning).
      try {
        const sizes = await invoke<Array<number | null>>("file_sizes", {
          paths: added,
        });
        if (disposed) return;
        setFileSizes((prev) => {
          const next = { ...prev };
          added.forEach((p, i) => {
            const s = sizes[i];
            next[p] = typeof s === "number" && Number.isFinite(s) && s >= 0 ? s : null;
          });
          return next;
        });
      } catch {
        // Sizes unavailable; leave entries unknown (warning skipped).
      }
    };

    invoke<string>("engine_version")
      .then((v) => {
        if (!disposed) setVersion(v);
      })
      .catch((e: unknown) => {
        if (!disposed) {
          setVersion("unavailable");
          appendLogRef.current(`engine_version failed: ${errText(e)}`);
        }
      });

    invoke<string>("device_fingerprint")
      .then((fp) => {
        if (!disposed) setFingerprint(fp);
      })
      .catch((e: unknown) => {
        if (!disposed) {
          appendLogRef.current(`device_fingerprint failed: ${errText(e)}`);
        }
      });

    invoke<string>("wan_device_public_key_b64")
      .then((pk) => {
        if (!disposed) setWanPublicKeyB64(pk);
      })
      .catch((e: unknown) => {
        if (!disposed) {
          appendLogRef.current(`wan_device_public_key_b64 failed: ${errText(e)}`);
        }
      });

    // Files passed at launch (Explorer "Send with EasyTransfer", argv %1),
    // pre-queued into the send list. The backend drains them, so this runs
    // effectively once; empty on a normal launch. Failures are log-only.
    takePendingFilesOnce()
      .then((paths) => {
        if (!disposed) void appendPendingPaths(paths);
      })
      .catch((e: unknown) => {
        if (!disposed) {
          appendLogRef.current(
            `take_pending_files failed (continuing): ${errText(e)}`,
          );
        }
      });

    const setup = async () => {
      try {
        const un1 = await listen<TransferProgress>("transfer-progress", (event) => {
          const p = event.payload;
          if (disposed || !p || typeof p.id !== "string") return;
          setProgressById((prev) => ({ ...prev, [p.id]: p }));
          if (p.id !== sendIdRef.current) setLastProgress(p);
          if (p.done) {
            appendLogRef.current(
              `transfer done: files=${p.files_total} ok=${p.ok} hotspotOwned=${hotspotOwnedRef.current}`,
            );
          }
          // Auto-off: a hotspot we turned on stops itself after the
          // next successful transfer (send or receive) completes.
          // files_total > 0 excludes probe-only serve cycles.
          if (p.done && p.ok && p.files_total > 0 && hotspotOwnedRef.current) {
            hotspotOwnedRef.current = false;
            appendLogRef.current(
              "Transfer complete — turning hotspot off (auto-off)",
            );
            void invoke<HotspotStatus>("hotspot_stop")
              .then((s) => {
                if (!disposed) setHotspotStatus(s);
              })
              .catch(() => {
                // Poll will reconcile the card state.
              });
          }
          // Progress messages are shown in the progress line, not the log
          // (they fire repeatedly and would flood the log panel).
        });
        if (disposed) un1();
        else unlisteners.push(un1);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen transfer-progress failed: ${errText(e)}`);
      }

      try {
        const unHist = await listen("history-changed", () => {
          if (disposed) return;
          void refreshHistoryRef.current();
        });
        if (disposed) unHist();
        else unlisteners.push(unHist);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen history-changed failed: ${errText(e)}`);
      }

      try {
        const un2 = await listen<PrepareRequest>("prepare-request", (event) => {
          if (disposed) return;
          const req = event.payload;
          if (req && typeof req.request_id === "string") {
            setPrepareQueue((prev) => [...prev, req]);
            appendLogRef.current(
              `Incoming transfer request from ${req.sender_alias} (${req.peer})`,
            );
          }
        });
        if (disposed) un2();
        else unlisteners.push(un2);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen prepare-request failed: ${errText(e)}`);
      }

      try {
        const un3 = await listen<{ message: string }>("transfer-log", (event) => {
          if (disposed) return;
          const msg = event.payload?.message;
          if (typeof msg === "string" && msg.length > 0) appendLogRef.current(msg);
        });
        if (disposed) un3();
        else unlisteners.push(un3);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen transfer-log failed: ${errText(e)}`);
      }

      try {
        const un4 = await listen<PeerFound>("peer-found", (event) => {
          if (disposed) return;
          const p = event.payload;
          if (!p || typeof p.ip !== "string" || p.ip.length === 0) return;
          const found: PeerFound = {
            alias: typeof p.alias === "string" ? p.alias : "",
            device_type: typeof p.device_type === "string" ? p.device_type : "",
            ip: p.ip,
            port: typeof p.port === "number" ? p.port : Number(p.port ?? 0),
            fingerprint: typeof p.fingerprint === "string" ? p.fingerprint : "",
            via: typeof p.via === "string" && p.via.length > 0 ? p.via : "unknown",
          };
          const key = peerKey(found);
          setPeers((prev) => {
            const idx = prev.findIndex((existing) => peerKey(existing) === key);
            if (idx === -1) return [...prev, found];
            const next = [...prev];
            next[idx] = found;
            return next;
          });
        });
        if (disposed) un4();
        else unlisteners.push(un4);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen peer-found failed: ${errText(e)}`);
      }

      // Files forwarded by a second launch to this already-running
      // instance (Windows named pipe): the backend pushes them to
      // `pending_files` and emits them here for immediate append, using
      // the same dedupe/log/size path as the mount-time drain.
      try {
        const un5 = await listen<string[]>("pending-files", (event) => {
          if (disposed) return;
          void appendPendingPaths(event.payload);
        });
        if (disposed) un5();
        else unlisteners.push(un5);
      } catch (e) {
        if (!disposed) appendLogRef.current(`listen pending-files failed: ${errText(e)}`);
      }

      // Close the registration race: paths the backend pushed to
      // `pending_files` (and emitted) between the mount drain above and
      // this listener going live would otherwise be missed. Drain once
      // now that the listener is registered; the backend pushes before
      // emitting and `appendPendingPaths` dedupes by path, so overlap
      // with an event-delivered copy is harmless.
      try {
        const latePaths = await takeLatePendingFilesOnce();
        if (!disposed) void appendPendingPaths(latePaths);
      } catch (e) {
        if (!disposed) {
          appendLogRef.current(
            `pending-files drain failed (continuing): ${errText(e)}`,
          );
        }
      }
    };

    void setup();

    return () => {
      disposed = true;
      for (const un of unlisteners) {
        try {
          un();
        } catch {
          // listener already gone
        }
      }
    };
  }, []);

  const handleAliasChange = (value: string) => {
    setAlias(value);
    try {
      localStorage.setItem(ALIAS_KEY, value);
    } catch {
      // storage unavailable; keep in-memory value
    }
  };

  // WAN QR v2: re-render whenever pairing values, identity, alias or
  // signaling URL change.
  useEffect(() => {
    let cancelled = false;
    const room = wanRoomHex.trim();
    const secret = wanSecretHex.trim();
    if (
      !room ||
      !secret ||
      !wanPublicKeyB64 ||
      !fingerprint ||
      fingerprint === "…" ||
      fingerprint === "unavailable"
    ) {
      setWanQrDataUrl("");
      return;
    }
    const payload = JSON.stringify({
      v: 2,
      name: alias.trim() || "desktop",
      room,
      secret,
      pk: wanPublicKeyB64,
      fp: fingerprint,
      sig_url: signalingUrl.trim(),
    });
    QRCode.toDataURL(payload, { width: 256, margin: 2 })
      .then((url) => {
        if (!cancelled) setWanQrDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setWanQrDataUrl("");
      });
    return () => {
      cancelled = true;
    };
  }, [wanRoomHex, wanSecretHex, wanPublicKeyB64, fingerprint, alias, signalingUrl]);

  const fail = (what: string, e: unknown) => {
    setStatus(humanFailText(what, e));
    appendLog(`${what}: ${errText(e)}`);
  };

  const clearStatus = () => setStatus("");

  const pickSendFiles = async (): Promise<string[]> => {
    clearStatus();
    try {
      const selected = await open({ multiple: true, directory: false });
      if (selected === null) return [];
      const paths = Array.isArray(selected) ? selected : [selected];
      const strings = paths.filter((p): p is string => typeof p === "string");
      if (strings.length > 0) {
        setFiles((prev) => [...prev, ...strings]);
        appendLog(`Selected ${strings.length} file(s) to send`);
        // Best-effort sizes for the WAN relay-size warning. If the backend
        // cannot stat a path, keep it unknown: the warning is then skipped
        // rather than estimated.
        try {
          const sizes = await invoke<Array<number | null>>("file_sizes", {
            paths: strings,
          });
          setFileSizes((prev) => {
            const next = { ...prev };
            strings.forEach((p, i) => {
              const s = sizes[i];
              next[p] = typeof s === "number" && Number.isFinite(s) && s >= 0 ? s : null;
            });
            return next;
          });
        } catch {
          // Sizes unavailable; leave entries unknown (warning skipped).
        }
      }
      return strings;
    } catch (e) {
      fail("File picker failed", e);
      return [];
    }
  };

  const removeFile = (path: string) => {
    setFiles((prev) => prev.filter((f) => f !== path));
    setFileSizes((prev) => {
      const next = { ...prev };
      delete next[path];
      return next;
    });
  };

  const sendProgress = sendId ? progressById[sendId] : undefined;
  const sending = sendId !== null && !(sendProgress?.done ?? false);
  const sendPercent = progressPercent(sendProgress);

  // Overrides let a device tap send right after picking, before React
  // state for peer/files has caught up.
  const startSend = async (targetOverride?: string, filesOverride?: string[]): Promise<boolean> => {
    clearStatus();
    const target = (targetOverride ?? peer).trim();
    const sendFiles = filesOverride ?? files;
    if (!target) {
      setStatus("Choose a device first.");
      return false;
    }
    if (sendFiles.length === 0) {
      setStatus("Add at least one file first.");
      return false;
    }
    try {
      const targetName =
        (peers.find((p) => `${p.ip}:${p.port}` === target)?.alias || "").trim() ||
        (recentPeers.find((p) => `${p.ip}:${p.port}` === target)?.alias || "").trim() ||
        target;
      setSendPeerLabel(targetName);
      const id = await invoke<string>("start_send", {
        peer: target,
        files: [...sendFiles],
        alias,
        expectedFingerprint: expectedFp,
        peerLabel: targetName,
      });
      setSendId(id);
      sendIdRef.current = id;
      appendLog(`Send started (${id}) to ${target}: ${sendFiles.length} file(s)`);
      return true;
    } catch (e) {
      fail("start_send failed", e);
      return false;
    }
  };

  const cancelSend = async () => {
    if (!sendId) return;
    clearStatus();
    try {
      await invoke<void>("cancel_transfer", { id: sendId });
      appendLog(`Cancel requested for ${sendId}`);
    } catch (e) {
      fail("cancel_transfer failed", e);
    }
  };

  const pickReceiveDir = async () => {
    clearStatus();
    try {
      const selected = await open({ directory: true, multiple: false });
      if (selected === null) return;
      const dir = Array.isArray(selected) ? selected[0] : selected;
      if (typeof dir === "string") {
        setReceiveDir(dir);
        receiveDirRef.current = dir;
        appendLog(`Receive folder: ${dir}`);
        // Keep the promise: if we were already ready, restart ready
        // in the new folder so files land where the user just chose.
        if (serveIdRef.current !== null) {
          await stopServe();
          await startServeInternal(dir);
        }
      }
    } catch (e) {
      fail("Folder picker failed", e);
    }
  };

  // Press-only default: the folder EasyTransfer created for received
  // files (Downloads\EasyTransfer). Used whenever none was chosen yet,
  // so no simple flow ever stops to ask for a folder.
  const ensureReceiveDir = async (): Promise<string> => {
    const known = receiveDirRef.current.trim();
    if (known) return known;
    try {
      const dir = await invoke<string>("default_receive_dir");
      receiveDirRef.current = dir;
      setReceiveDir(dir);
      return dir;
    } catch (e) {
      fail("default folder failed", e);
      return "";
    }
  };

  const startServeInternal = async (dir: string) => {
    if (serveIdRef.current !== null) return;
    try {
      const raw = await invoke<string>("start_serve", {
        dir,
        port,
        alias,
      });
      let parsed: Partial<ServeStarted> = {};
      try {
        parsed = JSON.parse(raw) as Partial<ServeStarted>;
      } catch {
        parsed = {};
        appendLog("start_serve returned non-JSON payload; showing it raw");
      }
      const id = typeof parsed.id === "string" ? parsed.id : null;
      const qr = typeof parsed.qr === "string" ? parsed.qr : raw;
      setServeId(id);
      serveIdRef.current = id;
      setQrPayload(qr);
      appendLog(`Receiving started${id ? ` (${id})` : ""} on port ${port}`);
      // Being ready also means looking for devices, so the phone shows up
      // on its own (the simple Receive screen relies on this).
      if (discoveryIdRef.current === null) void startDiscovery();
    } catch (e) {
      fail("start_serve failed", e);
    }
  };

  const startServe = async () => {
    clearStatus();
    if (serveIdRef.current !== null) {
      setStatus("This laptop is already ready to receive files.");
      return;
    }
    if (!Number.isFinite(port) || port <= 0 || port > 65535) {
      setStatus("That number doesn't look right. It should be between 1 and 65535.");
      return;
    }
    const dir = await ensureReceiveDir();
    if (!dir) return;
    await startServeInternal(dir);
  };

  // Simple Receive screen: one big button. The app is normally already
  // ready (auto-started into the EasyTransfer folder); this stops
  // waiting, or gets ready again with the default folder — no picking.
  const toggleReady = async () => {
    if (serveIdRef.current) {
      await stopServe();
      return;
    }
    clearStatus();
    const dir = await ensureReceiveDir();
    if (dir) await startServeInternal(dir);
  };

  const openReceiveFolder = async () => {
    clearStatus();
    try {
      await invoke<void>("open_folder", { path: receiveDir.trim() });
    } catch (e) {
      fail("open folder failed", e);
    }
  };

  // History row tap (received + completed): open the folder the
  // files landed in. Sent/failed rows are display-only.
  const openHistoryDest = async (entry: HistoryEntry) => {
    if (!entry.dest) return;
    clearStatus();
    try {
      await invoke<void>("open_folder", { path: entry.dest });
    } catch (e) {
      fail("open folder failed", e);
    }
  };

  const clearHistory = async () => {
    clearStatus();
    try {
      await invoke<void>("history_clear");
      setHistory([]);
      setShowClearHistory(false);
      appendLog("History cleared");
    } catch (e) {
      fail("history_clear failed", e);
    }
  };

  const stopServe = async () => {
    if (!serveId) return;
    clearStatus();
    try {
      await invoke<void>("stop_serve", { id: serveId });
      appendLog(`Receiving stopped (${serveId})`);
      setServeId(null);
      serveIdRef.current = null;
      setQrPayload("");
    } catch (e) {
      fail("stop_serve failed", e);
    }
  };

  const handleSignalingUrlChange = (value: string) => {
    setSignalingUrl(value);
    try {
      localStorage.setItem(SIGNALING_KEY, value);
    } catch {
      // storage unavailable; keep in-memory value
    }
  };

  const generateWanPairing = async () => {
    clearStatus();
    try {
      const pair = await invoke<WanRoomSecret>("wan_new_room_secret");
      setWanRoomHex(pair.room_hex);
      setWanSecretHex(pair.secret_hex);
      appendLog(`WAN pairing generated (room ${pair.room_hex})`);
    } catch (e) {
      fail("wan_new_room_secret failed", e);
    }
  };

  const generateWanTyped = async () => {
    clearStatus();
    try {
      const typed = await invoke<WanTyped>("wan_generate_typed");
      setWanTyped(typed);
      appendLog(`WAN typed code generated (digits ${typed.digits})`);
    } catch (e) {
      fail("wan_generate_typed failed", e);
    }
  };

  const startWanReceive = async (roomHex: string, secretHex: string) => {
    if (wanServeId !== null) return;
    clearStatus();
    const dir = await ensureReceiveDir();
    if (!dir) return;
    const url = signalingUrl.trim();
    if (!url) {
      setStatus("Enter a signaling URL to receive over WAN.");
      return;
    }
    if (!roomHex.trim() || !secretHex.trim()) {
      setStatus("Generate a WAN pairing (room/QR or typed code) first.");
      return;
    }
    try {
      const id = await invoke<string>("start_wan_receive", {
        dir,
        signalingUrl: url,
        roomIdHex: roomHex.trim(),
        secretHex: secretHex.trim(),
        alias,
      });
      setWanServeId(id);
      appendLog(`WAN receiving started (${id})`);
    } catch (e) {
      fail("start_wan_receive failed", e);
    }
  };

  const stopWanReceive = async () => {
    if (!wanServeId) return;
    clearStatus();
    try {
      await invoke<void>("cancel_transfer", { id: wanServeId });
      appendLog(`WAN receiving stopped (${wanServeId})`);
      setWanServeId(null);
    } catch (e) {
      fail("cancel_transfer (WAN receive) failed", e);
    }
  };

  const startWanSend = async () => {
    clearStatus();
    const url = signalingUrl.trim();
    if (!url) {
      setStatus("Enter a signaling URL to send over WAN.");
      return;
    }
    if (files.length === 0) {
      setStatus("Add at least one file to send (Send card above).");
      return;
    }
    let roomHex = wanSendRoomHex.trim();
    let secretHex = wanSendSecretHex.trim();
    const typedDigits = wanSendTypedDigits.trim();
    const typedPhrase = wanSendTypedPhrase.trim();
    try {
      // Typed fields take precedence when both are non-empty; the
      // backend normalizes them exactly like the engine.
      if (typedDigits && typedPhrase) {
        roomHex = await invoke<string>("wan_typed_room_hex", { digits: typedDigits });
        secretHex = await invoke<string>("wan_typed_secret_hex", { phrase: typedPhrase });
      }
    } catch (e) {
      fail("typed WAN code lookup failed", e);
      return;
    }
    if (!roomHex || !secretHex) {
      setStatus(
        "Enter room + secret hex, or both typed digits and phrase, for the WAN send.",
      );
      return;
    }
    // Relay-size warning (WAN tunnel only; LAN and Direct are untouched):
    // the whole file is relayed through the signaling server at ~1.33x
    // (base64) on the wire. Sizes unknown => skip, never guess.
    const totalBytes = totalKnownSize(files, fileSizes);
    if (totalBytes !== null && totalBytes > WAN_RELAY_WARN_BYTES) {
      const relayedBytes = Math.ceil((totalBytes * 4) / 3);
      let proceed: boolean;
      try {
        proceed = await ask(
          `These files total ${formatBytes(totalBytes)}. In WAN (tunnel) mode the entire transfer is relayed through the signaling server (base64 on the wire adds ~33%), so ≈ ${formatBytes(relayedBytes)} will be relayed through the signaling server. Large relayed transfers can be very slow — consider Direct (P2P) instead. Proceed?`,
          {
            title: "Large WAN relay transfer",
            kind: "warning",
            okLabel: "Proceed",
            cancelLabel: "Cancel",
          },
        );
      } catch (e) {
        fail("relay-size warning dialog failed", e);
        return;
      }
      if (!proceed) {
        setStatus("WAN send cancelled: large relayed transfer declined.");
        appendLog(
          `WAN send cancelled by user at relay-size warning (${formatBytes(totalBytes)} selected, ≈${formatBytes(relayedBytes)} relayed)`,
        );
        return;
      }
    }
    const expected = wanSendExpectedFp.trim();
    try {
      const id = await invoke<string>("start_wan_send", {
        signalingUrl: url,
        roomIdHex: roomHex,
        secretHex,
        files: [...files],
        alias,
        expectedFingerprint: expected ? expected : null,
      });
      setWanSendId(id);
      appendLog(`WAN send started (${id}): ${files.length} file(s)`);
    } catch (e) {
      fail("start_wan_send failed", e);
    }
  };

  const cancelWanSend = async () => {
    if (!wanSendId) return;
    clearStatus();
    try {
      await invoke<void>("cancel_transfer", { id: wanSendId });
      appendLog(`Cancel requested for WAN send ${wanSendId}`);
    } catch (e) {
      fail("cancel_transfer (WAN send) failed", e);
    }
  };

  const startDirectReceive = async (roomHex: string, secretHex: string) => {
    if (directServeId !== null) return;
    clearStatus();
    const dir = await ensureReceiveDir();
    if (!dir) return;
    const url = signalingUrl.trim();
    if (!url) {
      setStatus("Enter a signaling URL to receive directly.");
      return;
    }
    if (!roomHex.trim() || !secretHex.trim()) {
      setStatus("Generate a pairing (room/QR or typed code) first.");
      return;
    }
    try {
      const id = await invoke<string>("start_direct_receive", {
        dir,
        signalingUrl: url,
        roomIdHex: roomHex.trim(),
        secretHex: secretHex.trim(),
        alias,
      });
      setDirectServeId(id);
      appendLog(`Direct receiving started (${id})`);
    } catch (e) {
      fail("start_direct_receive failed", e);
    }
  };

  const stopDirectReceive = async () => {
    if (!directServeId) return;
    clearStatus();
    try {
      await invoke<void>("cancel_transfer", { id: directServeId });
      appendLog(`Direct receiving stopped (${directServeId})`);
      setDirectServeId(null);
    } catch (e) {
      fail("cancel_transfer (direct receive) failed", e);
    }
  };

  const startDirectSend = async () => {
    clearStatus();
    const url = signalingUrl.trim();
    if (!url) {
      setStatus("Enter a signaling URL to send directly.");
      return;
    }
    if (files.length === 0) {
      setStatus("Add at least one file to send (Send card above).");
      return;
    }
    let roomHex = wanSendRoomHex.trim();
    let secretHex = wanSendSecretHex.trim();
    const typedDigits = wanSendTypedDigits.trim();
    const typedPhrase = wanSendTypedPhrase.trim();
    try {
      // Typed fields take precedence when both are non-empty; the
      // backend normalizes them exactly like the engine.
      if (typedDigits && typedPhrase) {
        roomHex = await invoke<string>("wan_typed_room_hex", { digits: typedDigits });
        secretHex = await invoke<string>("wan_typed_secret_hex", { phrase: typedPhrase });
      }
    } catch (e) {
      fail("typed WAN code lookup failed", e);
      return;
    }
    if (!roomHex || !secretHex) {
      setStatus(
        "Enter room + secret hex, or both typed digits and phrase, for the direct send.",
      );
      return;
    }
    const expected = wanSendExpectedFp.trim();
    try {
      const id = await invoke<string>("start_direct_send", {
        signalingUrl: url,
        roomIdHex: roomHex,
        secretHex,
        files: [...files],
        alias,
        expectedFingerprint: expected ? expected : null,
      });
      setDirectSendId(id);
      appendLog(`Direct send started (${id}): ${files.length} file(s)`);
    } catch (e) {
      fail("start_direct_send failed", e);
    }
  };

  const cancelDirectSend = async () => {
    if (!directSendId) return;
    clearStatus();
    try {
      await invoke<void>("cancel_transfer", { id: directSendId });
      appendLog(`Cancel requested for direct send ${directSendId}`);
    } catch (e) {
      fail("cancel_transfer (direct send) failed", e);
    }
  };

  const startDiscovery = async () => {
    if (discoveryIdRef.current !== null) return;
    clearStatus();
    try {
      const id = await invoke<string>("start_discovery", { alias });
      setDiscoveryId(id);
      discoveryIdRef.current = id;
      appendLog(`Discovery started (${id})`);
    } catch (e) {
      fail("start_discovery failed", e);
    }
  };

  const stopDiscovery = async () => {
    if (!discoveryId) return;
    clearStatus();
    try {
      await invoke<void>("stop_discovery", { id: discoveryId });
      appendLog(`Discovery stopped (${discoveryId})`);
      setDiscoveryId(null);
      discoveryIdRef.current = null;
    } catch (e) {
      fail("stop_discovery failed", e);
    }
  };

  const sweepNow = async () => {
    if (sweeping) return;
    clearStatus();
    setSweeping(true);
    try {
      const count = await invoke<number>("sweep_now", {});
      appendLog(`sweep found ${count} peer(s)`);
    } catch (e) {
      fail("sweep_now failed", e);
    } finally {
      setSweeping(false);
    }
  };

  const selectPeer = (found: PeerFound) => {
    clearStatus();
    setPeer(`${found.ip}:${found.port}`);
    const fp = typeof found.fingerprint === "string" ? found.fingerprint.trim() : "";
    setExpectedFp(fp.length > 0 ? fp : null);
    rememberPeer(found);
    appendLog(`peer selected: ${found.alias} at ${found.ip}:${found.port}`);
  };

  // --- Windows Mobile Hotspot (one-click hotspot-direct method) ---

  const refreshHotspot = async () => {
    try {
      const s = await invoke<HotspotStatus>("hotspot_status");
      setHotspotStatus(s);
      // NOTE: never reset hotspotOwnedRef here — a transient
      // unknown/transition poll reading must not disarm auto-off.
      // Only manual off / auto-off clear it.
    } catch {
      // Hotspot control unavailable (non-Windows / no profile): the card
      // shows the manual fallback; poll retries stay silent.
    }
  };

  // Initial read + light poll so the card reflects a hotspot toggled in
  // Windows Settings as well as one started from this button, and shows
  // the connected-client count while on.
  useEffect(() => {
    void refreshHotspot();
    const timer = setInterval(() => {
      void refreshHotspot();
    }, 5000);
    return () => clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const turnHotspotOn = async () => {
    if (hotspotBusy) return;
    clearStatus();
    setHotspotBusy(true);
    try {
      const s = await invoke<HotspotStatus>("hotspot_start");
      setHotspotStatus(s);
      // A successful start invoke means tethering is on/already-on even
      // if the immediate status read caught the InTransition window.
      hotspotOwnedRef.current = true;
      appendLog(`Hotspot on: ${s.ssid} (${s.band})`);
      // The phone will appear via LAN discovery once it joins.
      if (discoveryIdRef.current === null) void startDiscovery();
    } catch (e) {
      fail("hotspot_start failed", e);
    } finally {
      setHotspotBusy(false);
    }
  };

  const turnHotspotOff = async () => {
    if (hotspotBusy) return;
    clearStatus();
    setHotspotBusy(true);
    try {
      const s = await invoke<HotspotStatus>("hotspot_stop");
      setHotspotStatus(s);
      hotspotOwnedRef.current = false;
      appendLog("Hotspot off");
    } catch (e) {
      fail("hotspot_stop failed", e);
    } finally {
      setHotspotBusy(false);
    }
  };

  // Scan-to-join QR for the phone's built-in Wi-Fi scanner / our Scan QR.
  useEffect(() => {
    let cancelled = false;
    const s = hotspotStatus;
    if (!s || s.state !== "on" || !s.ssid) {
      setHotspotQrDataUrl("");
      return;
    }
    const payload = `WIFI:T:WPA;S:${wifiQrEscape(s.ssid)};P:${wifiQrEscape(s.passphrase)};;`;
    QRCode.toDataURL(payload, { width: 256, margin: 2 })
      .then((url) => {
        if (!cancelled) setHotspotQrDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setHotspotQrDataUrl("");
      });
    return () => {
      cancelled = true;
    };
  }, [hotspotStatus]);

  const pickHashFile = async () => {
    clearStatus();
    setHashResult("");
    try {
      const selected = await open({ multiple: false, directory: false });
      if (selected === null) return;
      const path = Array.isArray(selected) ? selected[0] : selected;
      if (typeof path !== "string") return;
      setHashPath(path);
      const hex = await invoke<string>("hash_file", { path });
      setHashResult(hex);
      appendLog(`Hashed ${path}`);
    } catch (e) {
      fail("hash_file failed", e);
    }
  };

  const currentPrepare = prepareQueue[0];

  const respondPrepare = async (accept: boolean, trust: boolean) => {
    if (!currentPrepare) return;
    clearStatus();
    const requestId = currentPrepare.request_id;
    try {
      // Tauri v2 maps camelCase JS keys to snake_case Rust parameters
      // (requestId -> request_id).
      await invoke<void>("respond_prepare", {
        requestId,
        accept,
        trust,
      });
      appendLog(
        `Prepare request ${requestId}: ${accept ? (trust ? "trusted + accepted" : "accepted") : "rejected"}`,
      );
      if (accept) {
        // Recent devices: this sender becomes one tap next time.
        const m = /^(.*):(\d+)$/.exec(currentPrepare.peer || "");
        if (m) {
          rememberPeer({
            alias: currentPrepare.sender_alias || "Other device",
            device_type: "",
            ip: m[1],
            port: Number(m[2]),
            fingerprint: currentPrepare.sender_fingerprint || "",
            via: currentPrepare.via || "wan",
          });
        }
      }
      setPrepareQueue((prev) => prev.slice(1));
    } catch (e) {
      fail("respond_prepare failed", e);
    }
  };

  const receiveProgress =
    serveId !== null && lastProgress && lastProgress.id !== sendId ? lastProgress : undefined;
  const receivePercent = progressPercent(receiveProgress);
  // Real receive only (ignore idle probe cycles with zero files).
  const liveReceive =
    receiveProgress && receiveProgress.files_total > 0 ? receiveProgress : undefined;
  useEffect(() => {
    if (!receiveProgress || receiveProgress.files_total <= 0) return;
    if (receiveProgress.done) {
      if (receiveProgress.ok) setRecvDone(true);
    } else {
      setRecvDone(false);
    }
  }, [receiveProgress]);

  const wanReceiveProgress = wanServeId ? progressById[wanServeId] : undefined;
  const wanReceivePercent = progressPercent(wanReceiveProgress);
  const wanSendProgress = wanSendId ? progressById[wanSendId] : undefined;
  const wanSending = wanSendId !== null && !(wanSendProgress?.done ?? false);
  const wanSendPercent = progressPercent(wanSendProgress);
  const directReceiveProgress = directServeId ? progressById[directServeId] : undefined;
  const directReceivePercent = progressPercent(directReceiveProgress);
  const directSendProgress = directSendId ? progressById[directSendId] : undefined;
  const directSending = directSendId !== null && !(directSendProgress?.done ?? false);
  const directSendPercent = progressPercent(directSendProgress);

  // --- Simple-screen helpers (Android-style flow) ---
  const filesTotalKnown = totalKnownSize(files, fileSizes);

  // Press-only on open: look for devices right away and be ready to
  // receive into the EasyTransfer folder. Opening the app is the only
  // step; everything else is tappable from the simple screens.
  const autoStartedRef = useRef<boolean>(false);
  useEffect(() => {
    if (autoStartedRef.current) return;
    autoStartedRef.current = true;
    void (async () => {
      await startDiscovery();
      const dir = await ensureReceiveDir();
      if (dir) await startServeInternal(dir);
    })();
    // Mount-only by design (refs guard re-runs).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // One-big-button recovery for error lines: clear, look again, and
  // get ready to receive. The child never has to read a paragraph.
  const tryAgain = async () => {
    clearStatus();
    await startDiscovery();
    void sweepNow();
    const dir = await ensureReceiveDir();
    if (dir && serveIdRef.current === null) await startServeInternal(dir);
  };

  const ensureDiscover = () => {
    if (discoveryIdRef.current === null) void startDiscovery();
    if (!sweeping) void sweepNow();
  };

  // Home SEND: pick files first when nothing is queued, then choose a
  // device (same order as Android Pick -> Choose device).
  const openSendFlow = async () => {
    clearStatus();
    let queued = files;
    if (queued.length === 0) {
      const picked = await pickSendFiles();
      if (picked.length === 0) return;
      queued = picked;
    }
    setSendPeerLabel("");
    ensureDiscover();
    setScreen("device");
  };

  const chooseDevice = async (found: PeerFound) => {
    clearStatus();
    selectPeer(found);
    setSendPeerLabel((found.alias || "").trim() || "Other device");
    let toSend = files;
    if (toSend.length === 0) {
      const picked = await pickSendFiles();
      if (picked.length === 0) return;
      toSend = picked;
    }
    const ok = await startSend(`${found.ip}:${found.port}`, toSend);
    if (ok) setScreen("sending");
  };

  const resetSendState = () => {
    setSendId(null);
    sendIdRef.current = null;
    setFiles([]);
    setFileSizes({});
    setSendPeerLabel("");
  };

  const leaveSendingForHome = () => {
    resetSendState();
    setScreen("home");
  };

  const sendAnotherFile = async () => {
    resetSendState();
    const picked = await pickSendFiles();
    if (picked.length > 0) {
      ensureDiscover();
      setScreen("device");
    } else {
      setScreen("home");
    }
  };

  const retrySend = async () => {
    const ok = await startSend(peer, files);
    if (ok) setScreen("sending");
  };

  // One device list: nearby now, plus remembered devices not seen right
  // now (so repeat sends stay one tap even before discovery catches up).
  const mergedPeers = [
    ...peers,
    ...recentPeers.filter((r) => !peers.some((p) => peerKey(p) === peerKey(r))),
  ].filter(
    (p) => (p.alias || "").trim().toLowerCase() !== (alias || "").trim().toLowerCase(),
  );

  const appearanceRow = (
    <SegmentedPick
      options={[
        { value: "system" as const, label: "System" },
        { value: "light" as const, label: "Light" },
        { value: "dark" as const, label: "Dark" },
      ]}
      value={themeMode}
      onChange={setThemeMode}
    />
  );

  const receiveFolder = receiveDir.trim() || "Downloads\\EasyTransfer";
  const homeActive =
    screen === "home" ||
    screen === "device" ||
    screen === "sending" ||
    screen === "receive" ||
    screen === "otherways" ||
    screen === "far" ||
    screen === "advanced";

  const goHome = () => {
    clearStatus();
    setScreen("home");
  };
  const goHistory = () => {
    clearStatus();
    void refreshHistory();
    setScreen("history");
  };
  const goSettings = () => {
    clearStatus();
    setScreen("settings");
  };
  const goReceive = () => {
    clearStatus();
    setRecvDone(false);
    setScreen("receive");
  };

  return (
    <main className="et-app">
      <Backdrop />
      {status && (
        <div className="et-status" role="alert">
          <span>{status}</span>
          <button
            type="button"
            className="et-btn primary small"
            onClick={() => void tryAgain()}
          >
            Try again
          </button>
        </div>
      )}
      <div className="et-shell" data-screen={screen}>
        <aside className="et-sidebar" aria-label="Main navigation">
          <div className="et-sidebar-brand">
            <EtLogo size={34} />
            <span className="et-wordmark">easytransfer</span>
          </div>
          <nav className="et-nav">
            <button
              type="button"
              className={`et-nav-item${homeActive ? " active" : ""}`}
              aria-current={screen === "home" ? "page" : undefined}
              onClick={goHome}
            >
              <EtIcon kind="home" size={20} />
              <span>Home</span>
            </button>
            <button
              type="button"
              className={`et-nav-item${screen === "history" ? " active" : ""}`}
              aria-current={screen === "history" ? "page" : undefined}
              onClick={goHistory}
            >
              <EtIcon kind="history" size={20} />
              <span>History</span>
            </button>
          </nav>
          <div className="et-sidebar-spacer" />
          <div className="et-side-device">
            <span className="et-side-state">
              <span className={`et-ready-dot${serveId ? " on" : ""}`} />
              {serveId ? "Ready for files" : "Not receiving"}
            </span>
            <strong className="et-side-alias" title={alias}>
              {alias.trim() || "This laptop"}
            </strong>
            <span className="et-side-path" title={receiveFolder}>
              {receiveFolder}
            </span>
          </div>
          <nav className="et-nav et-nav-foot">
            <button
              type="button"
              className={`et-nav-item${screen === "settings" ? " active" : ""}`}
              aria-current={screen === "settings" ? "page" : undefined}
              onClick={goSettings}
            >
              <EtIcon kind="gear" size={20} />
              <span>Settings</span>
            </button>
          </nav>
        </aside>
        <div className="et-main">
        {screen === "home" && (
          <div className="et-screen et-fixed et-home-screen">
            <header className="et-home-head et-narrow-only">
              <EtLogo size={44} />
              <span className="et-wordmark">easytransfer</span>
              <span className="et-flex-spacer" />
              <CircleChip label="History" onClick={goHistory}>
                <EtIcon kind="history" size={24} />
              </CircleChip>
              <CircleChip label="Settings" onClick={goSettings}>
                <EtIcon kind="gear" size={24} />
              </CircleChip>
            </header>
            <div className="et-pane-head">
              <div className="et-pane-head-text">
                <h1 className="et-pane-title">Transfer files</h1>
                <p className="et-pane-sub">
                  Pick a file to send, or let a phone send to this laptop.
                </p>
              </div>
            </div>
            <div className="et-home-tiles">
              <HomeTile
                title="SEND"
                sub={"Pick a file \u00b7 choose a device"}
                icon="send"
                filled
                onClick={() => void openSendFlow()}
              />
              <HomeTile
                title="RECEIVE"
                sub="Files come here"
                icon="receive"
                status={{
                  label: serveId ? "Ready for files" : "Not receiving",
                  on: serveId !== null,
                }}
                onClick={goReceive}
              />
            </div>
            <section className="et-home-recent" aria-label="Recent transfers">
              <div className="et-section-head">
                <h2 className="et-section-title">Recent transfers</h2>
                {history.length > 0 && (
                  <button type="button" className="et-text-btn" onClick={goHistory}>
                    View all
                  </button>
                )}
              </div>
              {history.length === 0 ? (
                <div className="et-recent-empty glass">
                  <span className="et-recent-icon">
                    <EtIcon kind="history" size={18} />
                  </span>
                  <span className="et-recent-empty-text">
                    <strong>No transfers yet</strong>
                    <span>Send or receive a file and it shows up here.</span>
                  </span>
                </div>
              ) : (
                <div className="et-recent-list glass">
                  {history.slice(0, 4).map((e, i) => {
                    const m = historyRowMeta(e);
                    return (
                      <button
                        key={`${e.ts_ms}-${i}`}
                        type="button"
                        className="et-recent-row"
                        disabled={!m.clickable}
                        title={m.clickable ? "Open the folder" : undefined}
                        onClick={() => void openHistoryDest(e)}
                      >
                        <span className="et-recent-icon">
                          <EtIcon kind={m.kind} size={18} />
                        </span>
                        <span className="et-recent-text">
                          <strong>{m.title}</strong>
                          <span>
                            {m.peerText}
                            {m.sizeText ? ` \u00b7 ${m.sizeText}` : ""}
                            {m.whenText ? ` \u00b7 ${m.whenText}` : ""}
                            {e.ok ? "" : " \u00b7 Didn\u2019t finish"}
                          </span>
                        </span>
                        <EtIcon
                          kind={e.direction === "sent" ? "send" : "receive"}
                          size={16}
                          className="et-muted-icon"
                        />
                      </button>
                    );
                  })}
                </div>
              )}
            </section>
          </div>
        )}

        {screen === "device" && (
          <div className="et-screen et-fixed">
            <div className="et-pinned-head">
              <BackChip onClick={() => setScreen("home")} />
              <div className="et-gap-12" />
              <h1 className="et-screen-title">Choose device</h1>
            </div>
            <div
              className={`et-device-body${files.length > 0 ? " has-files" : ""}`}
            >
              {files.length > 0 && (
                <FrostedPanel className="et-files-card">
                  <div className="et-files-head">
                    <span className="et-kicker">FILES TO SEND</span>
                    <span className="et-files-count">
                      {files.length} {files.length === 1 ? "file" : "files"}
                      {filesTotalKnown !== null
                        ? ` \u00b7 ${formatBytes(filesTotalKnown)}`
                        : ""}
                    </span>
                  </div>
                  <div className="et-files-list">
                    {files.map((f, idx) => {
                      const size = fileSizes[f];
                      return (
                        <div key={f} className="et-file-row-wrap">
                          <div className="et-file-row">
                            <EtIcon kind={fileIconKind(baseName(f))} size={22} />
                            <span className="et-file-row-name" title={f}>
                              {baseName(f)}
                            </span>
                            <span className="et-file-size">
                              {typeof size === "number" && Number.isFinite(size)
                                ? formatBytes(size).toUpperCase()
                                : ""}
                            </span>
                          </div>
                          {idx < files.length - 1 && <div className="et-divider" />}
                        </div>
                      );
                    })}
                  </div>
                </FrostedPanel>
              )}
              {mergedPeers.length === 0 ? (
                <div className="et-empty-device">
                  <div className="et-kicker et-full">NEARBY DEVICES</div>
                  <SearchPulse />
                  <strong className="et-empty-title">Looking for devices&hellip;</strong>
                  <p className="et-body-text muted et-center">
                    Make sure your phone is open and on the same Wi-Fi.
                  </p>
                  <button
                    type="button"
                    className="et-btn primary full"
                    onClick={() => {
                      ensureDiscover();
                    }}
                  >
                    Look again
                  </button>
                </div>
              ) : (
                <div className="et-nearby-scroll">
                  <div className="et-nearby">
                    <div className="et-kicker et-full">NEARBY DEVICES</div>
                    <div className="et-gap-8" />
                    {mergedPeers.map((found, idx) => {
                      const name = (found.alias || "").trim() || "Unknown device";
                      const kind = deviceIconKind(found.device_type || found.alias || "");
                      const kindLabel =
                        kind === "phone" ? "Phone" : kind === "tv" ? "TV" : "Laptop";
                      const discovered = peers.some(
                        (p) => peerKey(p) === peerKey(found),
                      );
                      return (
                        <div
                          key={peerKey(found)}
                          className="et-stagger"
                          style={{ animationDelay: `${idx * 70}ms` }}
                        >
                          <DeviceCardRow
                            kind={kind}
                            name={name}
                            sub={discovered ? kindLabel : `Recent \u00b7 ${kindLabel}`}
                            onClick={() => void chooseDevice(found)}
                          />
                          <div className="et-gap-12" />
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
            <div className="et-gap-12" />
            <button
              type="button"
              className="et-btn variant full"
              onClick={() => {
                setFarBack("device");
                setScreen("otherways");
              }}
            >
              Other ways to connect
            </button>
          </div>
        )}

        {screen === "sending" &&
          (() => {
            const outcome = !sendProgress
              ? "active"
              : sendProgress.done
                ? sendProgress.ok
                  ? "done"
                  : "failed"
                : "active";
            const pct = sendProgress ? progressPercent(sendProgress) : null;
            const filesSummary =
              files.length === 1 ? baseName(files[0]) : `${files.length} files`;
            const totalBytes = filesTotalKnown ?? 0;
            const targetName =
              sendPeerLabel || (peer.trim() ? "the other device" : "your other device");
            const targetKind = deviceIconKind(
              peers.find((p) => `${p.ip}:${p.port}` === peer.trim())?.device_type ||
                recentPeers.find((p) => `${p.ip}:${p.port}` === peer.trim())?.device_type ||
                "",
            );
            if (outcome === "done") {
              return (
                <div className="et-screen et-fixed">
                  <div className="et-done-wide">
                    <div className="et-done-center">
                      <DoneHero size={224} />
                      <div className="et-gap-8" />
                      <DoneWord />
                    </div>
                    <div className="et-done-side">
                      <FrostedPanel className="et-done-chip">
                        <EtIcon
                          kind={files.length === 1 ? fileIconKind(filesSummary) : "file"}
                          size={28}
                        />
                        <div className="et-done-chip-text">
                          <strong>{filesSummary}</strong>
                          <span className="et-kicker-sub">
                            {`Sent to ${targetName}${
                              totalBytes > 0 ? ` \u00b7 ${formatBytes(totalBytes)}` : ""
                            }`.toUpperCase()}
                          </span>
                        </div>
                      </FrostedPanel>
                      <div className="et-done-actions">
                        <button
                          type="button"
                          className="et-btn primary full"
                          onClick={leaveSendingForHome}
                        >
                          Home
                        </button>
                        <button
                          type="button"
                          className="et-btn variant full"
                          onClick={() => void sendAnotherFile()}
                        >
                          Send another file
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              );
            }
            if (outcome === "failed") {
              return (
                <div className="et-screen et-fixed">
                  <div className="et-state-wide">
                    <div className="et-state-main">
                      <h1 className="et-screen-title">Didn&apos;t finish</h1>
                      <p className="et-flow-sub">
                        You can click Try again &mdash; it continues where it stopped.
                      </p>
                    </div>
                    <div className="et-state-side">
                      <div className="et-done-actions">
                        <button
                          type="button"
                          className="et-btn primary full"
                          onClick={() => void retrySend()}
                        >
                          Try again
                        </button>
                        <button
                          type="button"
                          className="et-btn variant full"
                          onClick={leaveSendingForHome}
                        >
                          Home
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              );
            }
            return (
              <div className="et-screen et-fixed">
                <div className="et-flow-head">
                  <span className="et-back-slot et-narrow-only">
                    <BackChip onClick={() => setScreen("home")} />
                  </span>
                  <div className="et-flow-heading">
                    <h1 className="et-screen-title">Sending&hellip;</h1>
                    <p className="et-flow-sub">
                      {filesSummary} to {targetName}
                    </p>
                  </div>
                </div>
                <div className="et-flow-grid">
                  <div className="et-flow-main">
                    <FrostedPanel className="et-device-panel">
                      <DeviceArt
                        left="laptop"
                        right={targetKind}
                        leftLabel={alias.trim() || "This laptop"}
                        rightLabel={targetName}
                        active
                      />
                    </FrostedPanel>
                  </div>
                  <div className="et-flow-side">
                    <div className="et-ring-zone">
                      <GlyphRing
                        progress={pct === null ? null : pct / 100}
                        size={230}
                      >
                        {pct !== null && (
                          <span className="et-ring-percent">
                            {Math.floor(pct)}%
                          </span>
                        )}
                      </GlyphRing>
                    </div>
                    <p className="et-flow-note">
                      You can close this and come back.
                    </p>
                    <button
                      type="button"
                      className="et-btn variant full"
                      onClick={() => void cancelSend()}
                    >
                      Stop sending
                    </button>
                  </div>
                </div>
              </div>
            );
          })()}

        {screen === "receive" &&
          (() => {
            const receiving = liveReceive && !liveReceive.done;
            const failed = liveReceive && liveReceive.done && !liveReceive.ok;
            const pct = liveReceive ? progressPercent(liveReceive) : null;
            if (recvDone) {
              return (
                <div className="et-screen et-fixed">
                  <div className="et-done-wide">
                    <div className="et-done-center">
                      <DoneHero size={224} />
                      <div className="et-gap-8" />
                      <DoneWord />
                    </div>
                    <div className="et-done-side">
                      <p className="et-flow-sub">Files arrived.</p>
                      <DestinationBadge label="Saved to" path={receiveFolder} />
                      <div className="et-done-actions">
                        <button
                          type="button"
                          className="et-btn primary full"
                          onClick={() => void openReceiveFolder()}
                        >
                          Open
                        </button>
                        <button
                          type="button"
                          className="et-btn variant full"
                          onClick={() => {
                            setRecvDone(false);
                            setScreen("home");
                          }}
                        >
                          Home
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              );
            }
            if (receiving) {
              return (
                <div className="et-screen et-fixed">
                  <div className="et-flow-head">
                    <span className="et-back-slot et-narrow-only">
                      <BackChip onClick={() => setScreen("home")} />
                    </span>
                    <div className="et-flow-heading">
                      <h1 className="et-screen-title">Receiving&hellip;</h1>
                    </div>
                  </div>
                  <div className="et-flow-grid">
                    <div className="et-flow-main">
                      <FrostedPanel className="et-device-panel">
                        <DeviceArt
                          left="laptop"
                          right="phone"
                          leftLabel={alias.trim() || "This laptop"}
                          rightLabel="Other device"
                          active
                        />
                      </FrostedPanel>
                      <DestinationBadge label="Files go to" path={receiveFolder} />
                    </div>
                    <div className="et-flow-side">
                      <div className="et-ring-zone">
                        <GlyphRing
                          progress={pct === null ? null : pct / 100}
                          size={230}
                        >
                          {pct !== null && (
                            <span className="et-ring-percent">
                              {Math.floor(pct)}%
                            </span>
                          )}
                        </GlyphRing>
                      </div>
                      <p className="et-flow-note">
                        You can close this and come back.
                      </p>
                    </div>
                  </div>
                </div>
              );
            }
            if (failed) {
              return (
                <div className="et-screen et-fixed">
                  <div className="et-state-wide">
                    <div className="et-state-main">
                      <h1 className="et-screen-title">Didn&apos;t finish</h1>
                      <p className="et-flow-sub">
                        You can try again &mdash; files already received are kept.
                      </p>
                      <DestinationBadge label="Files go to" path={receiveFolder} />
                    </div>
                    <div className="et-state-side">
                      <div className="et-done-actions">
                        <button
                          type="button"
                          className="et-btn primary full"
                          onClick={() => {
                            void toggleReady();
                          }}
                        >
                          Be ready to receive
                        </button>
                        <button
                          type="button"
                          className="et-btn variant full"
                          onClick={() => {
                            setRecvDone(false);
                            setScreen("home");
                          }}
                        >
                          Home
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              );
            }
            return (
              <div className="et-screen et-fixed">
                <div className="et-flow-head">
                  <span className="et-back-slot et-narrow-only">
                    <BackChip onClick={() => setScreen("home")} />
                  </span>
                  <div className="et-flow-heading">
                    <h1 className="et-screen-title">Waiting for files&hellip;</h1>
                    <p className="et-flow-sub">
                      {serveId
                        ? "Send from your phone. Files come here on their own."
                        : "Click below, then send from your phone."}
                    </p>
                  </div>
                </div>
                <div className="et-flow-grid">
                  <div className="et-flow-main">
                    <FrostedPanel className="et-device-panel">
                      <DeviceArt
                        left="laptop"
                        right="phone"
                        leftLabel={alias.trim() || "This laptop"}
                        rightLabel="Other device"
                        active={serveId !== null}
                      />
                    </FrostedPanel>
                    <DestinationBadge label="Files go to" path={receiveFolder} />
                  </div>
                  <div className="et-flow-side">
                    <div className="et-ring-zone">
                      <GlyphRing progress={null} size={230} />
                    </div>
                    {!serveId && (
                      <button
                        type="button"
                        className="et-btn primary full"
                        onClick={() => void toggleReady()}
                      >
                        Be ready to receive
                      </button>
                    )}
                  </div>
                </div>
              </div>
            );
          })()}

        {screen === "otherways" && (
          <div className="et-screen et-fixed">
            <div className="et-pinned-head">
              <BackChip onClick={() => setScreen("device")} />
              <div className="et-gap-12" />
              <h1 className="et-screen-title geist">Other ways to connect</h1>
            </div>
            <div className="et-body et-scroll">
              <div className="et-gap-20" />
              <div className="et-two-col">
                <div className="et-two-col-col">
                  <DeviceCardRow
                    kind="globe"
                    name="Far away"
                    sub={"Send over the internet \u2014 show a code, no typing"}
                    onClick={() => {
                      setFarBack("otherways");
                      setScreen("far");
                    }}
                  />
                </div>
                <div className="et-two-col-col">
                  <p className="et-body-text">
                    Fastest when your phone is right here: turn on this laptop&apos;s
                    hotspot, then scan its code on the phone or pick this laptop&apos;s
                    name when it appears.
                  </p>
                  <div className="et-gap-16" />
                  <FrostedPanel className="et-hotspot-panel">
                    <span className="et-kicker">Hotspot direct</span>
                    <div className="et-gap-12" />
                    {hotspotStatus?.state === "on" && hotspotStatus.ssid ? (
                      <>
                        <strong className="et-title-medium">
                          Laptop hotspot: {hotspotStatus.ssid}
                        </strong>
                        <p className="et-body-text muted">
                          Password: {hotspotStatus.passphrase}
                        </p>
                        {hotspotQrDataUrl && (
                          <img
                            className="et-qr"
                            src={hotspotQrDataUrl}
                            alt="Hotspot code to scan with the phone"
                          />
                        )}
                        <div className="et-gap-12" />
                        <button
                          type="button"
                          className="et-btn variant full"
                          disabled={hotspotBusy}
                          onClick={() => void turnHotspotOff()}
                        >
                          Turn off hotspot
                        </button>
                      </>
                    ) : (
                      <>
                        <button
                          type="button"
                          className="et-btn primary full"
                          disabled={hotspotBusy || !hotspotStatus}
                          onClick={() => void turnHotspotOn()}
                        >
                          {hotspotBusy ? "Turning on\u2026" : "Turn on laptop hotspot"}
                        </button>
                        {!hotspotStatus && (
                          <p className="et-small muted et-hotspot-note">
                            Hotspot control unavailable here &mdash; turn on Windows
                            Mobile hotspot in Settings.
                          </p>
                        )}
                      </>
                    )}
                  </FrostedPanel>
                </div>
              </div>
              <div className="et-gap-24" />
            </div>
          </div>
        )}

        {screen === "far" && (
          <div className="et-screen et-fixed">
            <div className="et-pinned-head">
              <BackChip onClick={() => setScreen(farBack)} />
              <div className="et-gap-12" />
              <h1 className="et-screen-title geist">Far away</h1>
            </div>
            <div className="et-body et-scroll">
              <div className="et-gap-20" />
              <p className="et-body-text">
                No typing here. Show a code or scan one, pick a file, click Send.
              </p>
              <div className="et-gap-20" />
              {!signalingUrl.trim() ? (
                <FrostedPanel className="et-far-card et-far-setup">
                  <p className="et-body-text">
                    Internet sending needs a one-time setup. Click below, then come
                    back here &mdash; after that it is just codes and buttons.
                  </p>
                  <div className="et-gap-16" />
                  <button
                    type="button"
                    className="et-btn primary full"
                    onClick={() => setScreen("advanced")}
                  >
                    Open one-time setup
                  </button>
                </FrostedPanel>
              ) : (
                <div className="et-far-grid">
                  <FrostedPanel className="et-far-card">
                    <h2 className="et-title-medium">Receive from far away</h2>
                    <div className="et-gap-12" />
                    <button
                      type="button"
                      className="et-btn primary full"
                      onClick={() => void generateWanPairing()}
                    >
                      Show a code for the other device
                    </button>
                    {wanQrDataUrl && (
                      <img
                        className="et-qr"
                        src={wanQrDataUrl}
                        alt="Code for the other device to scan"
                      />
                    )}
                    <div className="et-gap-12" />
                    <button
                      type="button"
                      className="et-btn primary full"
                      disabled={
                        !wanRoomHex ||
                        !wanSecretHex ||
                        directServeId !== null
                      }
                      onClick={() => void startDirectReceive(wanRoomHex, wanSecretHex)}
                    >
                      Be ready to receive from far away
                    </button>
                    <div className="et-gap-12" />
                    <button
                      type="button"
                      className="et-btn variant full"
                      disabled={directServeId === null}
                      onClick={() => void stopDirectReceive()}
                    >
                      Stop waiting
                    </button>
                    {directReceiveProgress && (
                      <FrostedPanel className="et-progress-card">
                        <span className="et-kicker">RECEIVING</span>
                        <strong>{Math.floor(directReceivePercent)}%</strong>
                        <span className="et-small muted">
                          {formatBytes(directReceiveProgress.bytes_done)} of{" "}
                          {formatBytes(directReceiveProgress.bytes_total)}
                        </span>
                      </FrostedPanel>
                    )}
                  </FrostedPanel>
                  <FrostedPanel className="et-far-card">
                    <h2 className="et-title-medium">Send to far away</h2>
                    <div className="et-gap-12" />
                    <p className="et-body-text muted">
                      Sending from this laptop needs the other device&apos;s room
                      code and secret &mdash; open Advanced tools to paste them.
                    </p>
                    <div className="et-gap-16" />
                    <button
                      type="button"
                      className="et-btn variant full"
                      onClick={() => setScreen("advanced")}
                    >
                      Open Advanced tools
                    </button>
                  </FrostedPanel>
                </div>
              )}
              <div className="et-gap-24" />
            </div>
          </div>
        )}

        {screen === "history" && (
          <div className="et-screen et-fixed">
            <div className="et-narrow-only">
              <div className="et-head-row">
                <BackChip onClick={() => setScreen("home")} />
                <span className="et-flex-spacer" />
                {history.length > 0 && (
                  <button
                    type="button"
                    className="et-text-btn"
                    onClick={() => setShowClearHistory(true)}
                  >
                    Clear history
                  </button>
                )}
              </div>
              <div className="et-gap-12" />
              <h1 className="et-screen-title">History</h1>
              <div className="et-gap-8" />
              <p className="et-body-text muted">Sent and received files.</p>
            </div>
            <div className="et-pane-head">
              <div className="et-pane-head-text">
                <h1 className="et-pane-title">History</h1>
                <p className="et-pane-sub">Sent and received files.</p>
              </div>
              <span className="et-flex-spacer" />
              {history.length > 0 && (
                <button
                  type="button"
                  className="et-btn variant small"
                  onClick={() => setShowClearHistory(true)}
                >
                  Clear history
                </button>
              )}
            </div>
            <div className="et-body et-scroll et-history-body">
              <div className="et-gap-20" />
              {history.length === 0 ? (
                <div className="et-empty-panel glass">
                  <span className="et-empty-icon">
                    <EtIcon kind="history" size={22} />
                  </span>
                  <div>
                    <strong>No transfers yet</strong>
                    <p>Send or receive a file and it shows up here.</p>
                  </div>
                </div>
              ) : (
                <>
                  <div className="et-history-table-head" aria-hidden="true">
                    <span>Name</span>
                    <span>Device</span>
                    <span>Size</span>
                    <span>When</span>
                    <span />
                  </div>
                  <div className="et-history-list">
                    {history.map((e, i) => {
                      const m = historyRowMeta(e);
                      return (
                        <div
                          key={`${e.ts_ms}-${i}`}
                          className="et-stagger"
                          style={{ animationDelay: `${Math.min(i, 8) * 60}ms` }}
                        >
                          <button
                            type="button"
                            className={`et-history-row glass${e.ok ? "" : " failed"}`}
                            disabled={!m.clickable}
                            title={m.clickable ? "Open the folder" : undefined}
                            onClick={() => void openHistoryDest(e)}
                          >
                            <span className="et-h-name">
                              <EtIcon kind={m.kind} size={22} />
                              <span className="et-h-title">
                                <strong title={m.title}>{m.title}</strong>
                                {!m.single && e.files.length > 1 && (
                                  <span className="et-h-files">
                                    {e.files.join(" \u00b7 ")}
                                  </span>
                                )}
                              </span>
                            </span>
                            <span className="et-h-peer">{m.peerText}</span>
                            <span className="et-h-size">{m.sizeText || "\u2014"}</span>
                            <span className="et-h-when">{m.whenText}</span>
                            <span className="et-h-dir">
                              {!e.ok && (
                                <span className="et-h-fail">Didn&apos;t finish</span>
                              )}
                              <EtIcon
                                kind={e.direction === "sent" ? "send" : "receive"}
                                size={18}
                                className="et-muted-icon"
                              />
                            </span>
                          </button>
                          {i < history.length - 1 && <div className="et-gap-12" />}
                        </div>
                      );
                    })}
                  </div>
                </>
              )}
              <div className="et-gap-24" />
            </div>
          </div>
        )}

        {screen === "settings" && (
          <div className="et-screen et-fixed">
            <div className="et-narrow-only">
              <div className="et-pinned-head">
                <BackChip onClick={() => setScreen("home")} />
                <div className="et-gap-12" />
                <h1 className="et-screen-title">Settings</h1>
                <div className="et-gap-8" />
                <p className="et-body-text muted">Look and folders.</p>
              </div>
            </div>
            <div className="et-pane-head">
              <div className="et-pane-head-text">
                <h1 className="et-pane-title">Settings</h1>
                <p className="et-pane-sub">Look and folders.</p>
              </div>
            </div>
            <div className="et-body et-scroll et-settings-body">
              <div className="et-settings-groups">
                <section className="et-settings-group glass">
                  <SettingsGroupLabel>Appearance</SettingsGroupLabel>
                  <SegmentedPick
                    options={[
                      { value: "system" as const, label: "System" },
                      { value: "light" as const, label: "Light" },
                      { value: "dark" as const, label: "Dark" },
                    ]}
                    value={themeMode}
                    onChange={setThemeMode}
                  />
                </section>
                <section className="et-settings-group glass">
                  <SettingsGroupLabel>Files</SettingsGroupLabel>
                  <SettingsRow
                    icon="folder"
                    label="Files go to"
                    sub={receiveFolder}
                    onClick={() => void pickReceiveDir()}
                  />
                </section>
              </div>
            </div>
          </div>
        )}

        {screen === "advanced" && (
          <>
            <div className="et-pinned-head">
              <BackChip onClick={() => setScreen("far")} />
              <div className="et-gap-12" />
              <h1 className="et-screen-title">Advanced tools</h1>
              <div className="et-gap-8" />
              <p className="et-small muted">Version {version}</p>
            </div>
            <div className="et-body et-scroll et-adv">
      <div className="et-adv-cols">
      <div className="et-adv-col">
      <section className="card plain-card">
        <h2>Look</h2>
        <p className="plain-text">Same screens either way. Pick light, dark, or follow this computer.</p>
        {appearanceRow}
      </section>

      <section className="identity card">
        <h2>Identity</h2>
        <div className="row">
          <label htmlFor="alias">Alias</label>
          <input
            id="alias"
            type="text"
            value={alias}
            placeholder="desktop"
            onChange={(e) => handleAliasChange(e.target.value)}
          />
        </div>
        <div className="row">
          <label htmlFor="fingerprint">Fingerprint</label>
          <span id="fingerprint" className="fingerprint-text" title={fingerprint}>
            {fingerprint}
          </span>
        </div>
      </section>

      <section className="card">
        <h2>Discover</h2>
        <div className="row">
          <button
            type="button"
            onClick={() => void startDiscovery()}
            disabled={discoveryId !== null}
          >
            Start discovery
          </button>
          <button
            type="button"
            onClick={() => void stopDiscovery()}
            disabled={discoveryId === null}
          >
            Stop discovery
          </button>
          <button type="button" onClick={() => void sweepNow()} disabled={sweeping}>
            Sweep now
          </button>
          <button type="button" onClick={() => setPeers([])} disabled={peers.length === 0}>
            Clear
          </button>
        </div>
        <p className="discovery-status">
          {discoveryId ? `Discovery: listening (${discoveryId})` : "Discovery: off"}
        </p>
        {peers.length === 0 ? (
          <p className="hint">No peers yet — start discovery (peers on the same LAN appear here)</p>
        ) : (
          <ul className="peer-list">
            {peers.map((found) => (
              <li key={peerKey(found)}>
                <button
                  type="button"
                  className="peer-row"
                  title="Use as peer"
                  onClick={() => selectPeer(found)}
                >
                  {`${found.alias} (${found.device_type}) · ${found.ip}:${found.port} · ${found.via}`}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
      </div>
      <div className="et-adv-col">

      <section className="card">
        <h2>Connection methods</h2>
        <p className="hint">
          <strong>Hotspot direct (fastest, same room):</strong> one click starts
          this PC&apos;s mobile hotspot (5 GHz when supported); the other device
          joins it directly — no router in the path, usually 2–4× faster than
          same-router Wi-Fi. A hotspot started here turns itself off after the
          next successful transfer completes.
        </p>
        <div className="row">
          <button
            type="button"
            onClick={() => void turnHotspotOn()}
            disabled={hotspotBusy || hotspotStatus?.state === "on"}
          >
            Turn on hotspot (fastest)
          </button>
          <button
            type="button"
            onClick={() => void turnHotspotOff()}
            disabled={hotspotBusy || hotspotStatus?.state !== "on"}
          >
            Turn off hotspot
          </button>
        </div>
        {hotspotStatus ? (
          <p className="discovery-status">
            Hotspot: {hotspotStatus.state} — {hotspotStatus.ssid} (
            {hotspotStatus.band}) · {hotspotStatus.client_count} client(s)
            connected
          </p>
        ) : (
          <p className="hint">
            Hotspot control unavailable here — turn on Windows Mobile hotspot
            manually (Settings → Network &amp; Internet → Mobile hotspot; 5 GHz
            band if offered), then connect the other device as usual.
          </p>
        )}
        {hotspotStatus?.state === "on" && hotspotStatus.ssid && (
          <div className="qr-block">
            <p className="hint">
              On the phone, tap <strong>Join laptop hotspot</strong> (enter
              network <strong>{hotspotStatus.ssid}</strong>, password{" "}
              <strong>{hotspotStatus.passphrase}</strong>) or scan this with
              the phone camera / Scan QR, then tap Discover peers here:
            </p>
            {hotspotQrDataUrl && (
              <img
                className="wan-qr-img"
                src={hotspotQrDataUrl}
                alt="Hotspot join QR code"
              />
            )}
          </div>
        )}
        <p className="hint">
          <strong>Same Wi-Fi (default):</strong> both devices on the same
          Wi-Fi/LAN — discovery is automatic, nothing to configure.
          <span className="row">
            <button
              type="button"
              onClick={() => void startDiscovery()}
              disabled={discoveryId !== null}
            >
              Use same Wi-Fi (start discovery)
            </button>
          </span>
        </p>
        <p className="hint">
          <strong>Anywhere / mobile data:</strong> set a signaling URL and pair
          with room + secret (or scan QR): works across networks including phone
          mobile data, direct P2P preferred with tunnel fallback.
          <span className="row">
            <button
              type="button"
              onClick={() =>
                document
                  .getElementById("wan-section")
                  ?.scrollIntoView({ behavior: "smooth" })
              }
            >
              Use anywhere / mobile data (WAN card below)
            </button>
          </span>
        </p>
      </section>

      <section className="card">
        <h2>Send</h2>
        <div className="row">
          <label htmlFor="peer">Peer</label>
          <input
            id="peer"
            type="text"
            value={peer}
            placeholder="192.168.1.10:53317"
            onChange={(e) => {
              setPeer(e.target.value);
              setExpectedFp(null);
            }}
          />
        </div>

        <div className="row">
          <button type="button" onClick={() => void pickSendFiles()}>
            Add files…
          </button>
          {files.length > 0 && (
            <button type="button" onClick={() => setFiles([])}>
              Clear
            </button>
          )}
        </div>

        {files.length > 0 ? (
          <ul className="file-list">
            {files.map((f) => (
              <li key={f}>
                <span className="file-name" title={f}>
                  {baseName(f)}
                </span>
                <span className="file-path">{f}</span>
                <button type="button" aria-label={`Remove ${f}`} onClick={() => removeFile(f)}>
                  ×
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="hint">No files selected yet.</p>
        )}

        <div className="row">
          <button type="button" onClick={() => void startSend()} disabled={sending}>
            Send
          </button>
          <button type="button" onClick={() => void cancelSend()} disabled={!sending}>
            Cancel
          </button>
          {sendId && <span className="muted">Transfer {sendId}</span>}
        </div>

        <div className="progress-track" aria-label="Send progress">
          <div className="progress-fill" style={{ width: `${sendPercent.toFixed(1)}%` }} />
        </div>
        <p className="progress-text">
          {sendProgress
            ? `${sendPercent.toFixed(1)}% — ${sendProgress.phase} ${sendProgress.message} ` +
              `(files ${sendProgress.files_done}/${sendProgress.files_total}` +
              (sendProgress.bytes_total > 0
                ? `, ${formatBytes(sendProgress.bytes_done)} / ${formatBytes(sendProgress.bytes_total)}`
                : `, chunks ${sendProgress.chunks_done}/${sendProgress.chunks_total}`) +
              `)${sendProgress.done ? (sendProgress.ok ? " — done" : " — failed") : ""}`
            : "No active send."}
        </p>
      </section>

      <section className="card">
        <h2>Receive</h2>
        <div className="row">
          <label htmlFor="receive-dir">Folder</label>
          <input
            id="receive-dir"
            type="text"
            value={receiveDir}
            placeholder="Choose where received files go"
            onChange={(e) => setReceiveDir(e.target.value)}
          />
          <button type="button" onClick={() => void pickReceiveDir()}>
            Browse…
          </button>
        </div>
        <div className="row">
          <label htmlFor="port">Port</label>
          <input
            id="port"
            type="number"
            min={1}
            max={65535}
            value={port}
            onChange={(e) => setPort(Number(e.target.value))}
          />
        </div>
        <div className="row">
          <button type="button" onClick={() => void startServe()} disabled={serveId !== null}>
            Start receiving
          </button>
          <button type="button" onClick={() => void stopServe()} disabled={serveId === null}>
            Stop
          </button>
          {serveId && <span className="muted">Listening ({serveId})</span>}
        </div>

        <p className="hint">
          If a phone or other device cannot connect, allow EasyTransfer through
          Windows Firewall on Private networks (first-run prompt, or Windows
          Defender Firewall settings).
          <br />
          Leave the signaling URL empty for LAN-only mode.
          <br />
          The sender and receiver must pair/trust each other (confirm the
          prompt, or use a trusted device) before a transfer starts.
        </p>

        {qrPayload && (
          <div className="qr-block">
            <p className="hint">Share this payload (other device scans / enters it):</p>
            <pre className="qr-pre">{qrPayload}</pre>
          </div>
        )}

        {receiveProgress && (
          <p className="progress-text">
            Receiving: {receivePercent.toFixed(1)}% — {receiveProgress.phase}{" "}
            {receiveProgress.message}
            {receiveProgress.done ? (receiveProgress.ok ? " — done" : " — failed") : ""}
          </p>
        )}
      </section>

      <section className="card" id="wan-section">
        <h2>WAN (internet)</h2>
        <div className="row">
          <label htmlFor="wan-signaling-url">Signaling URL</label>
          <input
            id="wan-signaling-url"
            type="text"
            value={signalingUrl}
            placeholder="ws://signaling.example.com:8787/v1/ws"
            onChange={(e) => handleSignalingUrlChange(e.target.value)}
          />
        </div>
        <p className="discovery-status">
          {wanServeId
            ? `WAN receive: listening (${wanServeId})`
            : "WAN receive: off"}
        </p>
        <p className="hint">
          WAN receive saves into the folder chosen in the Receive card above.
        </p>

        <div className="wan-subsection">
          <h3>Room / QR pairing</h3>
          <div className="row">
            <button type="button" onClick={() => void generateWanPairing()}>
              Generate pairing
            </button>
            <button
              type="button"
              onClick={() => void startWanReceive(wanRoomHex, wanSecretHex)}
              disabled={wanServeId !== null || !wanRoomHex || !wanSecretHex}
            >
              Start WAN receive
            </button>
            <button
              type="button"
              onClick={() => void stopWanReceive()}
              disabled={wanServeId === null}
            >
              Stop
            </button>
          </div>
          <div className="row">
            <label htmlFor="wan-room-hex">Room</label>
            <input
              id="wan-room-hex"
              type="text"
              className="wan-hex-input"
              value={wanRoomHex}
              readOnly
              placeholder="Generate a pairing first"
            />
          </div>
          <div className="row">
            <label htmlFor="wan-secret-hex">Secret</label>
            <input
              id="wan-secret-hex"
              type="text"
              className="wan-hex-input"
              value={wanSecretHex}
              readOnly
              placeholder="Generate a pairing first"
            />
          </div>
          {wanQrDataUrl && (
            <div className="qr-block">
              <p className="hint">Scan this QR with the other device:</p>
              <img className="wan-qr-img" src={wanQrDataUrl} alt="WAN pairing QR code" />
            </div>
          )}
        </div>

        <div className="wan-subsection">
          <h3>Typed pairing</h3>
          <div className="row">
            <button type="button" onClick={() => void generateWanTyped()}>
              Generate typed code
            </button>
            <button
              type="button"
              onClick={() =>
                wanTyped &&
                void startWanReceive(wanTyped.room_hex, wanTyped.secret_hex)
              }
              disabled={wanServeId !== null || !wanTyped}
            >
              Start WAN receive (typed)
            </button>
          </div>
          {wanTyped && (
            <div className="wan-typed-block">
              <p className="wan-typed-digits">{wanTyped.digits}</p>
              <p className="wan-typed-phrase">{wanTyped.phrase}</p>
              <p className="hint">
                Enter the digits and phrase on the other device, then start WAN
                receive (typed) here.
              </p>
            </div>
          )}
          {wanReceiveProgress && (
            <p className="progress-text">
              WAN receiving: {wanReceivePercent.toFixed(1)}% —{" "}
              {wanReceiveProgress.phase} {wanReceiveProgress.message}
              {wanReceiveProgress.done
                ? wanReceiveProgress.ok
                  ? " — done"
                  : " — failed"
                : ""}
            </p>
          )}
        </div>

        <div className="wan-subsection">
          <h3>Send over WAN</h3>
          <p className="hint">
            Uses the files selected in the Send card above ({files.length}{" "}
            selected). Typed digits + phrase take precedence over the hex fields
            when both typed fields are filled in.
          </p>
          <div className="row">
            <label htmlFor="wan-send-room">Room hex</label>
            <input
              id="wan-send-room"
              type="text"
              className="wan-hex-input"
              value={wanSendRoomHex}
              placeholder="Room hex from the receiver's QR / typed code"
              onChange={(e) => setWanSendRoomHex(e.target.value)}
            />
          </div>
          <div className="row">
            <label htmlFor="wan-send-secret">Secret hex</label>
            <input
              id="wan-send-secret"
              type="text"
              className="wan-hex-input"
              value={wanSendSecretHex}
              placeholder="Secret hex from the receiver's QR / typed code"
              onChange={(e) => setWanSendSecretHex(e.target.value)}
            />
          </div>
          <div className="row">
            <label htmlFor="wan-send-digits">Typed digits</label>
            <input
              id="wan-send-digits"
              type="text"
              value={wanSendTypedDigits}
              placeholder="6-digit code (optional)"
              onChange={(e) => setWanSendTypedDigits(e.target.value)}
            />
            <label htmlFor="wan-send-phrase">Typed phrase</label>
            <input
              id="wan-send-phrase"
              type="text"
              value={wanSendTypedPhrase}
              placeholder="word phrase (optional)"
              onChange={(e) => setWanSendTypedPhrase(e.target.value)}
            />
          </div>
          <div className="row">
            <label htmlFor="wan-send-fp">Expected fingerprint</label>
            <input
              id="wan-send-fp"
              type="text"
              className="wan-hex-input"
              value={wanSendExpectedFp}
              placeholder="Optional expected fingerprint hex"
              onChange={(e) => setWanSendExpectedFp(e.target.value)}
            />
          </div>
          <div className="row">
            <button
              type="button"
              onClick={() => void startWanSend()}
              disabled={files.length === 0 || !signalingUrl.trim() || wanSending}
            >
              Send over WAN
            </button>
            <button
              type="button"
              onClick={() => void cancelWanSend()}
              disabled={!wanSending}
            >
              Cancel
            </button>
            {wanSendId && <span className="muted">Transfer {wanSendId}</span>}
          </div>
          <div className="progress-track" aria-label="WAN send progress">
            <div
              className="progress-fill"
              style={{ width: `${wanSendPercent.toFixed(1)}%` }}
            />
          </div>
          <p className="progress-text">
            {wanSendProgress
              ? `${wanSendPercent.toFixed(1)}% — ${wanSendProgress.phase} ${wanSendProgress.message} ` +
                `(files ${wanSendProgress.files_done}/${wanSendProgress.files_total}` +
                (wanSendProgress.bytes_total > 0
                  ? `, ${formatBytes(wanSendProgress.bytes_done)} / ${formatBytes(wanSendProgress.bytes_total)}`
                  : `, chunks ${wanSendProgress.chunks_done}/${wanSendProgress.chunks_total}`) +
                `)${wanSendProgress.done ? (wanSendProgress.ok ? " — done" : " — failed") : ""}`
              : "No active WAN send."}
          </p>
        </div>

        <div className="wan-subsection">
          <h3>Direct (P2P)</h3>
          <p className="hint">
            Same signaling URL and room/secret as above, but tries a direct
            peer-to-peer connection first and falls back to the WAN tunnel
            when direct cannot be established. If a transfer has to go via a
            relay it can be slow for large files — a direct path is much
            faster.
          </p>
          <p className="discovery-status">
            {directServeId
              ? `Direct receive: listening (${directServeId})`
              : "Direct receive: off"}
          </p>
          <div className="row">
            <button
              type="button"
              onClick={() => void startDirectReceive(wanRoomHex, wanSecretHex)}
              disabled={directServeId !== null || !wanRoomHex || !wanSecretHex}
            >
              Start direct receive
            </button>
            <button
              type="button"
              onClick={() =>
                wanTyped &&
                void startDirectReceive(wanTyped.room_hex, wanTyped.secret_hex)
              }
              disabled={directServeId !== null || !wanTyped}
            >
              Start direct receive (typed)
            </button>
            <button
              type="button"
              onClick={() => void stopDirectReceive()}
              disabled={directServeId === null}
            >
              Stop direct
            </button>
          </div>
          {directReceiveProgress && (
            <p className="progress-text">
              Direct receiving: {directReceivePercent.toFixed(1)}% —{" "}
              {directReceiveProgress.phase} {directReceiveProgress.message}
              {directReceiveProgress.done
                ? directReceiveProgress.ok
                  ? " — done"
                  : " — failed"
                : ""}
            </p>
          )}
          <div className="row">
            <button
              type="button"
              onClick={() => void startDirectSend()}
              disabled={files.length === 0 || !signalingUrl.trim() || directSending}
            >
              Send over direct
            </button>
            <button
              type="button"
              onClick={() => void cancelDirectSend()}
              disabled={!directSending}
            >
              Cancel
            </button>
            {directSendId && <span className="muted">Transfer {directSendId}</span>}
          </div>
          <div className="progress-track" aria-label="Direct send progress">
            <div
              className="progress-fill"
              style={{ width: `${directSendPercent.toFixed(1)}%` }}
            />
          </div>
          <p className="progress-text">
            {directSendProgress
              ? `${directSendPercent.toFixed(1)}% — ${directSendProgress.phase} ${directSendProgress.message} ` +
                `(files ${directSendProgress.files_done}/${directSendProgress.files_total}` +
                (directSendProgress.bytes_total > 0
                  ? `, ${formatBytes(directSendProgress.bytes_done)} / ${formatBytes(directSendProgress.bytes_total)}`
                  : `, chunks ${directSendProgress.chunks_done}/${directSendProgress.chunks_total}`) +
                `)${directSendProgress.done ? (directSendProgress.ok ? " — done" : " — failed") : ""}`
              : "No active direct send."}
          </p>
        </div>
      </section>

      <section className="card">
        <h2>Hash</h2>
        <div className="row">
          <button type="button" onClick={() => void pickHashFile()}>
            Hash a file…
          </button>
          {hashPath && <span className="file-path">{hashPath}</span>}
        </div>
        {hashResult && <p className="hash-result">blake3: {hashResult}</p>}
      </section>

      <section className="card log-card">
        <h2>Log</h2>
        <div className="log-panel">
          {logs.length === 0 ? (
            <p className="hint">No log messages yet.</p>
          ) : (
            logs.map((line, i) => <div key={`${i}-${line}`}>{line}</div>)
          )}
        </div>
      </section>
      </div>
      </div>
            </div>
          </>
        )}
        </div>
      </div>

      {currentPrepare && (
        <GlassDialog
          label="Receive files?"
          onDismiss={() => void respondPrepare(false, false)}
        >
          <h2 className="et-dialog-title">
            {currentPrepare.sender_alias?.trim() || "Another device"} wants to send you files
          </h2>
          <p className="et-body-text muted">
            {formatBytes(currentPrepare.total_bytes)} in total. They&apos;ll go to the folder you
            chose.
          </p>
          <ul className="et-prepare-files">
            {(currentPrepare.files ?? []).map((f, i) => (
              <li key={`${f.name}-${i}`}>
                <span className="et-file-row-name">{f.name}</span>
                <span className="et-file-size">{formatBytes(f.size)}</span>
              </li>
            ))}
          </ul>
          <p className="et-small muted">
            If nobody answers, this goes away in 2 minutes.
            {prepareQueue.length > 1
              ? ` ${prepareQueue.length - 1} more ${prepareQueue.length - 1 === 1 ? "request is" : "requests are"} waiting.`
              : ""}
          </p>
          <div className="et-dialog-actions vertical">
            <button
              type="button"
              className="et-btn primary full"
              onClick={() => void respondPrepare(true, false)}
            >
              Yes, receive
            </button>
            <button
              type="button"
              className="et-btn variant full"
              onClick={() => void respondPrepare(true, true)}
            >
              Always receive from this device
            </button>
            <button
              type="button"
              className="et-btn variant full"
              onClick={() => void respondPrepare(false, false)}
            >
              No
            </button>
          </div>
        </GlassDialog>
      )}

      {showClearHistory && (
        <GlassDialog label="Clear history?" onDismiss={() => setShowClearHistory(false)}>
          <h2 className="et-dialog-title">Clear history?</h2>
          <p className="et-body-text muted">
            This removes the list of past transfers on this device. Files already
            sent or received are not affected.
          </p>
          <div className="et-dialog-actions">
            <button
              type="button"
              className="et-btn variant half"
              onClick={() => setShowClearHistory(false)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="et-btn primary half"
              onClick={() => void clearHistory()}
            >
              Clear
            </button>
          </div>
        </GlassDialog>
      )}
    </main>
  );
}
