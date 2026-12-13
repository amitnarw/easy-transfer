import { useEffect, useRef, useState, type CSSProperties } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, ask } from "@tauri-apps/plugin-dialog";
import QRCode from "qrcode";
import { DeviceArt, EtIcon, deviceIconKind, type IconKind } from "./Icons";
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
    return "EasyTransfer is already doing that. You only need to tap once.";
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
  return "Something went wrong. Try again. If it keeps happening, the details are in Advanced tools.";
}

function deviceTypeLabel(deviceType: string): string {
  const t = deviceType.toLowerCase();
  if (t.includes("mobile") || t.includes("phone") || t.includes("android")) return "Phone";
  if (t.includes("tv")) return "TV";
  if (t.includes("desktop") || t.includes("laptop") || t.includes("windows") || t.includes("pc")) {
    return "Laptop";
  }
  return deviceType || "Device";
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

// Colored type square for file rows (PDF/ZIP/IMG/...), from the samples.
function fileTile(name: string): { label: string; cls: string } {
  const ext = name.split(".").pop()?.toLowerCase() || "";
  if (ext === "pdf") return { label: "PDF", cls: "tile-pdf" };
  if (["zip", "rar", "7z", "tar", "gz"].includes(ext)) return { label: "ZIP", cls: "tile-zip" };
  if (["png", "jpg", "jpeg", "gif", "webp", "heic", "bmp", "svg"].includes(ext)) {
    return { label: "IMG", cls: "tile-img" };
  }
  if (["doc", "docx", "txt", "md", "rtf", "odt"].includes(ext)) return { label: "DOC", cls: "tile-doc" };
  if (["xls", "xlsx", "csv", "ods"].includes(ext)) return { label: "XLS", cls: "tile-sheet" };
  if (["mp4", "mov", "mkv", "avi", "webm"].includes(ext)) return { label: "VID", cls: "tile-video" };
  if (["mp3", "wav", "flac", "m4a", "ogg"].includes(ext)) return { label: "MP3", cls: "tile-music" };
  return { label: "FILE", cls: "tile-file" };
}

// One plain sentence about a transfer in progress / finished.
function humanProgressText(p: TransferProgress | undefined, verb: string): string {
  if (!p) return "";
  if (p.done) {
    return p.ok
      ? "Done. The files arrived."
      : "Didn't finish. You can tap Send again — it continues where it stopped.";
  }
  const pct = Math.round(progressPercent(p));
  if (p.bytes_total > 0) {
    return `${verb}… ${pct}% — ${formatBytes(p.bytes_done)} of ${formatBytes(p.bytes_total)}. You can close this and come back.`;
  }
  return `${verb}… ${pct}%. You can close this and come back.`;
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
  const [simpleView, setSimpleView] = useState<"home" | "send" | "receive" | "far">("home");
  const [advanced, setAdvanced] = useState<boolean>(false);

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

  const pickSendFiles = async () => {
    clearStatus();
    try {
      const selected = await open({ multiple: true, directory: false });
      if (selected === null) return;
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
    } catch (e) {
      fail("File picker failed", e);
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

  const startSend = async () => {
    clearStatus();
    const target = peer.trim();
    if (!target) {
      setStatus("Choose a device first. Tap a name under Nearby devices.");
      return;
    }
    if (files.length === 0) {
      setStatus("Add at least one file first.");
      return;
    }
    try {
      const id = await invoke<string>("start_send", {
        peer: target,
        files: [...files],
        alias,
        expectedFingerprint: expectedFp,
      });
      setSendId(id);
      sendIdRef.current = id;
      appendLog(`Send started (${id}) to ${target}: ${files.length} file(s)`);
    } catch (e) {
      fail("start_send failed", e);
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

  // --- Simple-screen helpers (plain words, device cards, one next step) ---
  const selectedPeerFound = peers.find((p) => `${p.ip}:${p.port}` === peer.trim());
  const selectedPeerName = selectedPeerFound?.alias?.trim()
    ? selectedPeerFound.alias
    : peer.trim()
      ? "the other device"
      : "";
  const filesTotalKnown = totalKnownSize(files, fileSizes);

  const simpleActiveEntry: { verb: string; p: TransferProgress } | null =
    (sendProgress ? { verb: "Sending", p: sendProgress } : null) ??
    (wanSendProgress ? { verb: "Sending", p: wanSendProgress } : null) ??
    (directSendProgress ? { verb: "Sending", p: directSendProgress } : null) ??
    (receiveProgress ? { verb: "Receiving", p: receiveProgress } : null) ??
    (wanReceiveProgress ? { verb: "Receiving", p: wanReceiveProgress } : null) ??
    (directReceiveProgress ? { verb: "Receiving", p: directReceiveProgress } : null);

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

  const renderDeviceCards = (goToSend: boolean) => (
    <>
      {peers.length === 0 ? (
        <div>
          <div className="radar-wrap" aria-hidden="true">
            <span className="radar-ring" />
            <span className="radar-ring r2" />
            <span className="radar-ring r3" />
            <EtIcon kind="radar" size={40} />
          </div>
          <p className="plain-text" style={{ textAlign: "center" }}>
            {discoveryId
              ? "Looking for devices near you. Make sure the other device is open and on the same Wi-Fi."
              : "Tap below. We'll look for devices near you."}
          </p>
          <button
            type="button"
            className="big-button secondary"
            disabled={sweeping}
            onClick={() => {
              if (discoveryIdRef.current === null) void startDiscovery();
              else void sweepNow();
            }}
          >
            {sweeping ? "Looking…" : "Look again"}
          </button>
        </div>
      ) : (
        <ul className="device-list">
          {peers.map((found) => {
            const selected = peer.trim() === `${found.ip}:${found.port}`;
            return (
              <li key={peerKey(found)}>
                <button
                  type="button"
                  className={`device-card${selected ? " selected" : ""}`}
                  onClick={() => {
                    selectPeer(found);
                    if (goToSend) setSimpleView("send");
                  }}
                >
                  <span className="device-icon" aria-hidden="true">
                    <EtIcon kind={deviceIconKind(found.device_type)} size={28} />
                  </span>
                  <span className="device-text">
                    <strong>{found.alias?.trim() ? found.alias : "Unknown device"}</strong>
                    <small>
                      {deviceTypeLabel(found.device_type)} · Ready
                      {selected ? " · ✓ Selected" : ""}
                    </small>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </>
  );

  const appearanceRow = (
    <div className="appearance-row">
      {(["system", "light", "dark"] as const).map((m) => (
        <button
          key={m}
          type="button"
          className={`appearance-pill${themeMode === m ? " selected" : ""}`}
          onClick={() => setThemeMode(m)}
        >
          {themeMode === m ? "✓ " : ""}
          {m === "system" ? "System" : m === "light" ? "Light" : "Dark"}
        </button>
      ))}
    </div>
  );

  const renderProgressHead = (
    fromKind: IconKind,
    fromName: string,
    toKind: IconKind,
    toName: string,
  ) => (
    <div className="progress-head">
      <div className="ph-side">
        <div className="ph-icon" aria-hidden="true">
          <EtIcon kind={fromKind} size={38} />
        </div>
        <div className="ph-name">{fromName}</div>
      </div>
      <div className="ph-mid" aria-hidden="true">
        <EtIcon kind="wifi" size={26} />
      </div>
      <div className="ph-side">
        <div className="ph-icon" aria-hidden="true">
          <EtIcon kind={toKind} size={38} />
        </div>
        <div className="ph-name">{toName}</div>
      </div>
    </div>
  );

  const renderProgressDetails = (p: TransferProgress) => (
    <div className="details-card">
      <div className="details-row">
        <span className="dk">Done</span>
        <span className="dv">{Math.round(progressPercent(p))}%</span>
      </div>
      {p.files_total > 0 && (
        <div className="details-row">
          <span className="dk">Files</span>
          <span className="dv">{p.files_done} of {p.files_total}</span>
        </div>
      )}
      {p.bytes_total > 0 && (
        <>
          <div className="details-row">
            <span className="dk">Size</span>
            <span className="dv">
              {formatBytes(p.bytes_done)} of {formatBytes(p.bytes_total)}
            </span>
          </div>
          {!p.done && (
            <div className="details-row">
              <span className="dk">Left</span>
              <span className="dv">{formatBytes(Math.max(0, p.bytes_total - p.bytes_done))}</span>
            </div>
          )}
        </>
      )}
    </div>
  );

  return (
    <main className={advanced ? "app advanced-on" : "app with-nav"}>
      <header className="header">
        <div>
          <h1>EasyTransfer</h1>
          <p className="subtitle">Send files between your phone and this laptop.</p>
        </div>
        <div className="header-side">
          <button
            type="button"
            className="mode-toggle"
            onClick={() => setAdvanced((v) => !v)}
          >
            {advanced ? "Back to simple" : "Advanced tools"}
          </button>
          {advanced && <p className="version">Version {version}</p>}
        </div>
      </header>

      {status && (
        <div className="status-line" role="alert">
          <span>{status}</span>
          <button type="button" className="big-button" onClick={() => void tryAgain()}>
            Try again
          </button>
        </div>
      )}

      {!advanced && simpleView === "home" && (
        <>
          <section className="hero-card anim-in" aria-label="Status">
            <div className="hero-row">
              <div>
                <p className="hero-kicker">
                  <span className="ready-dot" aria-hidden="true" />
                  {simpleActiveEntry
                    ? `${simpleActiveEntry.verb} files now`
                    : peers.length > 0
                      ? `${peers.length} ${peers.length === 1 ? "device" : "devices"} nearby`
                      : serveId
                        ? "Ready"
                        : "Getting ready"}
                </p>
                <h2>
                  {simpleActiveEntry
                    ? simpleActiveEntry.p.done
                      ? "All done"
                      : "Your files are on their way"
                    : peers.length > 0
                      ? "Tap a device to send"
                      : "Send a file in seconds"}
                </h2>
                <p className="plain-text">
                  Open EasyTransfer on your phone, then tap Send files there — or tap
                  a device below.
                </p>
              </div>
              <DeviceArt
                left="laptop"
                right={peers[0] ? deviceIconKind(peers[0].device_type) : "phone"}
                leftLabel="This laptop"
                rightLabel={peers[0]?.alias?.trim() ? peers[0].alias : "Your phone"}
              />
            </div>
          </section>

          <div className="choice-grid">
            <button
              type="button"
              className="choice-card send anim-in"
              style={{ animationDelay: "70ms" }}
              onClick={() => setSimpleView("send")}
            >
              <span className="choice-icon" aria-hidden="true">
                <EtIcon kind="send" size={30} />
              </span>
              <strong>Send files</strong>
              <small>To a phone or laptop near you</small>
            </button>
            <button
              type="button"
              className="choice-card receive anim-in"
              style={{ animationDelay: "140ms" }}
              onClick={() => setSimpleView("receive")}
            >
              <span className="choice-icon" aria-hidden="true">
                <EtIcon kind="receive" size={30} />
              </span>
              <strong>Receive files</strong>
              <small>{serveId ? "Ready now — files come to you" : "Tap once, then files come to you"}</small>
            </button>
          </div>

          <div className="bento-grid">
            <button
              type="button"
              className="bento-widget anim-in"
              style={{ animationDelay: "210ms" }}
              onClick={() => setSimpleView("receive")}
            >
              <span className="icon-tile" aria-hidden="true">
                <EtIcon kind="shield" size={26} />
              </span>
              <strong>{serveId ? "Ready to receive" : "Not ready yet"}</strong>
              <small>
                {receiveDir.trim()
                  ? `Files go to ${baseName(receiveDir) || "EasyTransfer"}`
                  : "Files go to the EasyTransfer folder in Downloads"}
              </small>
            </button>
            <button
              type="button"
              className="bento-widget anim-in"
              style={{ animationDelay: "280ms" }}
              onClick={() =>
                document.getElementById("home-hotspot")?.scrollIntoView({ behavior: "smooth" })
              }
            >
              <span className="icon-tile" aria-hidden="true">
                <EtIcon kind="hotspot" size={26} />
              </span>
              <strong>{hotspotStatus?.state === "on" ? "Hotspot is on" : "Hotspot is off"}</strong>
              <small>Fastest when your phone is right here</small>
            </button>
          </div>

          {simpleActiveEntry && (
            <section className="card plain-card anim-in" aria-label="Transfer status">
              <h2>{simpleActiveEntry.p.done ? "Done" : `${simpleActiveEntry.verb}…`}</h2>
              <div
                className="ring-progress"
                aria-hidden="true"
                style={{ "--pct": `${progressPercent(simpleActiveEntry.p)}` } as CSSProperties}
              >
                <span>
                  {simpleActiveEntry.p.done &&
                  simpleActiveEntry.p.ok ? (
                    <svg className="draw-check" width="52" height="52" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                      <path d="M4 12.8l4.8 4.8L20 6.8" />
                    </svg>
                  ) : simpleActiveEntry.p.done ? (
                    <EtIcon kind="x" size={40} />
                  ) : (
                    `${Math.round(progressPercent(simpleActiveEntry.p))}%`
                  )}
                </span>
              </div>
              <p className="plain-text">
                {humanProgressText(simpleActiveEntry.p, simpleActiveEntry.verb)}
              </p>
              {simpleActiveEntry.p.done && simpleActiveEntry.p.ok && (
                <button type="button" className="big-button secondary" onClick={() => void openReceiveFolder()}>
                  Open the folder
                </button>
              )}
            </section>
          )}

          {recentPeers.length > 0 && (
            <section className="card plain-card anim-in" style={{ animationDelay: "120ms" }}>
              <h2>Recent devices</h2>
              <p className="plain-text">Tap one. Then just pick a file.</p>
              <div className="recent-list">
                {recentPeers.map((found) => (
                  <button
                    key={peerKey(found)}
                    type="button"
                    className="device-card"
                    onClick={() => {
                      selectPeer(found);
                      setSimpleView("send");
                    }}
                  >
                    <span className="device-icon" aria-hidden="true">
                      <EtIcon kind={deviceIconKind(found.device_type)} size={28} />
                    </span>
                    <span className="device-text">
                      <strong>{found.alias?.trim() ? found.alias : "Other device"}</strong>
                      <small>{deviceTypeLabel(found.device_type)} · Tap to send again</small>
                    </span>
                  </button>
                ))}
              </div>
            </section>
          )}

          <section className="card plain-card anim-in" style={{ animationDelay: "180ms" }}>
            <h2>Nearby devices</h2>
            {renderDeviceCards(true)}
          </section>

          <section className="card plain-card anim-in" style={{ animationDelay: "240ms" }}>
            <button
              type="button"
              className="device-card"
              onClick={() => setSimpleView("far")}
            >
              <span className="device-icon" aria-hidden="true">
                <EtIcon kind="globe" size={28} />
              </span>
              <span className="device-text">
                <strong>Far away?</strong>
                <small>Send over the internet — show a code, no typing</small>
              </span>
            </button>
          </section>

          <section className="card plain-card anim-in" id="home-hotspot" style={{ animationDelay: "300ms" }}>
            <h2>Fastest way: hotspot</h2>
            <p className="plain-text">
              Turn on this laptop’s hotspot. The phone joins it directly. No router in between.
            </p>
            {hotspotStatus?.state === "on" ? (
              <>
                <p className="plain-text">
                  <strong>Hotspot is on.</strong> On the phone, open EasyTransfer, tap{" "}
                  <strong>Send files</strong>, then <strong>Scan a code</strong>.
                </p>
                {hotspotQrDataUrl && (
                  <img
                    className="wan-qr-img"
                    src={hotspotQrDataUrl}
                    alt="Hotspot code to scan with the phone"
                  />
                )}
                <button
                  type="button"
                  className="big-button secondary"
                  disabled={hotspotBusy}
                  onClick={() => void turnHotspotOff()}
                >
                  Turn off hotspot
                </button>
              </>
            ) : (
              <button
                type="button"
                className="big-button"
                disabled={hotspotBusy || !hotspotStatus}
                onClick={() => void turnHotspotOn()}
              >
                {!hotspotStatus
                  ? "Hotspot is not available here"
                  : hotspotBusy
                    ? "Turning on…"
                    : "Turn on hotspot"}
              </button>
            )}
          </section>

          <section className="card plain-card">
            <h2>Look</h2>
            <p className="plain-text">Same screens either way. Pick light, dark, or follow this computer.</p>
            {appearanceRow}
          </section>
        </>
      )}

      {!advanced && simpleView === "send" && (
        <section className="card plain-card anim-in">
          <button type="button" className="back-button" onClick={() => setSimpleView("home")}>
            <EtIcon kind="chevron-left" size={20} /> Home
          </button>
          <h2>Send files</h2>

          <p className="step-label">1. Add files</p>
          {files.length === 0 ? (
            <p className="plain-text">No files yet.</p>
          ) : (
            <>
              <ul className="file-list plain-files">
                {files.map((f) => (
                  <li key={f}>
                    <span className={`file-tile ${fileTile(baseName(f)).cls}`} aria-hidden="true">
                      {fileTile(baseName(f)).label}
                    </span>
                    <span className="file-name" title={f}>{baseName(f)}</span>
                    <button
                      type="button"
                      aria-label={`Remove ${baseName(f)}`}
                      onClick={() => removeFile(f)}
                    >
                      ×
                    </button>
                  </li>
                ))}
              </ul>
              <p className="plain-text">
                {files.length} {files.length === 1 ? "file" : "files"}
                {filesTotalKnown !== null ? ` · ${formatBytes(filesTotalKnown)}` : ""}
              </p>
            </>
          )}
          <button type="button" className="big-button secondary" onClick={() => void pickSendFiles()}>
            Add files
          </button>

          <p className="step-label">2. Tap the device</p>
          {renderDeviceCards(false)}
          <p className="plain-text">
            {peer.trim()
              ? `Sending to: ${selectedPeerName}`
              : "You haven’t picked a device yet."}
          </p>

          <button
            type="button"
            className="big-button"
            disabled={sending || !peer.trim() || files.length === 0}
            onClick={() => void startSend()}
          >
            {sending ? "Sending…" : "Send now"}
          </button>
          {sending && (
            <button type="button" className="big-button secondary" onClick={() => void cancelSend()}>
              Stop sending
            </button>
          )}

          {sendProgress && (
            <div className="simple-progress">
              {renderProgressHead(
                "laptop",
                "This laptop",
                deviceIconKind(selectedPeerFound?.device_type || ""),
                selectedPeerName || "Other device",
              )}
              <div className="progress-track" aria-hidden="true">
                <div className="progress-fill" style={{ width: `${sendPercent.toFixed(1)}%` }} />
              </div>
              <p className="plain-text">{humanProgressText(sendProgress, "Sending")}</p>
              {renderProgressDetails(sendProgress)}
            </div>
          )}
          <p className="hint plain-note">
            If sending stops, tap Send now again. It continues where it stopped.
          </p>
        </section>
      )}

      {!advanced && simpleView === "receive" && (
        <section className="card plain-card anim-in">
          <button type="button" className="back-button" onClick={() => setSimpleView("home")}>
            <EtIcon kind="chevron-left" size={20} /> Home
          </button>
          <h2>Receive files</h2>
          <p className={`ready-pill${serveId ? " ready" : ""}`}>
            {serveId ? "● Ready. Waiting for files." : "○ Not ready yet"}
          </p>
          <p className="plain-text">
            {serveId
              ? "On the phone, tap Send files and choose this laptop."
              : "Tap the big button. Then send from your phone."}
          </p>
          <button type="button" className="big-button" onClick={() => void toggleReady()}>
            {serveId ? "Stop waiting for files" : "Be ready to receive"}
          </button>
          <p className="plain-text">
            Files go to:{" "}
            <strong>{receiveDir.trim() ? receiveDir : "Downloads\\EasyTransfer"}</strong>
          </p>
          <button type="button" className="big-button secondary" onClick={() => void pickReceiveDir()}>
            Choose a different folder
          </button>

          {receiveProgress && (
            <div className="simple-progress">
              {renderProgressHead("phone", "Other device", "laptop", "This laptop")}
              <div className="progress-track" aria-hidden="true">
                <div className="progress-fill" style={{ width: `${receivePercent.toFixed(1)}%` }} />
              </div>
              <p className="plain-text">{humanProgressText(receiveProgress, "Receiving")}</p>
              {renderProgressDetails(receiveProgress)}
              {receiveProgress.done && receiveProgress.ok && (
                <button type="button" className="big-button secondary" onClick={() => void openReceiveFolder()}>
                  Open the folder
                </button>
              )}
            </div>
          )}
        </section>
      )}

      {!advanced && simpleView === "far" && (
        <section className="card plain-card anim-in">
          <button type="button" className="back-button" onClick={() => setSimpleView("home")}>
            <EtIcon kind="chevron-left" size={20} /> Home
          </button>
          <h2>Far away? Send over the internet</h2>
          <p className="plain-text">
            No typing here. This laptop shows a code. The other device scans it,
            picks a file, and taps Send. Files still come to the EasyTransfer
            folder.
          </p>
          {!signalingUrl.trim() ? (
            <>
              <p className="plain-text">
                Internet sending needs a one-time setup. Tap below, then come
                back here — after that it is just codes and buttons.
              </p>
              <button type="button" className="big-button" onClick={() => setAdvanced(true)}>
                Open one-time setup
              </button>
            </>
          ) : directServeId ? (
            <>
              <p className={`ready-pill ready`}>● Ready. Waiting for files from far away.</p>
              {wanQrDataUrl && (
                <img className="wan-qr-img" src={wanQrDataUrl} alt="Code for the other device to scan" />
              )}
              <p className="plain-text">
                On the other device: open EasyTransfer, tap Send files, then Scan
                a code, pick a file, and tap Send.
              </p>
              <button type="button" className="big-button secondary" onClick={() => void stopDirectReceive()}>
                Stop waiting
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                className="big-button"
                onClick={async () => {
                  await generateWanPairing();
                }}
              >
                Show a code for the other device
              </button>
              {wanQrDataUrl && (
                <img className="wan-qr-img" src={wanQrDataUrl} alt="Code for the other device to scan" />
              )}
              <button
                type="button"
                className="big-button secondary"
                disabled={!wanRoomHex || !wanSecretHex}
                onClick={() => void startDirectReceive(wanRoomHex, wanSecretHex)}
              >
                Be ready to receive from far away
              </button>
            </>
          )}
          {directReceiveProgress && (
            <div className="simple-progress">
              {renderProgressHead("phone", "Other device", "laptop", "This laptop")}
              <div className="progress-track" aria-hidden="true">
                <div className="progress-fill" style={{ width: `${directReceivePercent.toFixed(1)}%` }} />
              </div>
              <p className="plain-text">{humanProgressText(directReceiveProgress, "Receiving")}</p>
              {renderProgressDetails(directReceiveProgress)}
            </div>
          )}
          <p className="hint plain-note">
            Sending from this laptop to a far-away device starts on the phone:
            the phone scans this laptop’s code when this laptop is receiving.
          </p>
        </section>
      )}

      {advanced && (
        <>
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
        </>
      )}

      {!advanced && (
        <nav className="floating-nav" aria-label="Main">
          <button
            type="button"
            className={simpleView === "home" ? "selected" : ""}
            onClick={() => setSimpleView("home")}
          >
            <EtIcon kind="home" size={20} /> Home
          </button>
          <button
            type="button"
            className={simpleView === "send" ? "selected" : ""}
            onClick={() => setSimpleView("send")}
          >
            <EtIcon kind="send" size={20} /> Send
          </button>
          <button
            type="button"
            className={simpleView === "receive" ? "selected" : ""}
            onClick={() => setSimpleView("receive")}
          >
            <EtIcon kind="receive" size={20} /> Receive
          </button>
          <button
            type="button"
            className={simpleView === "far" ? "selected" : ""}
            onClick={() => setSimpleView("far")}
          >
            <EtIcon kind="globe" size={20} /> Far away
          </button>
        </nav>
      )}

      {currentPrepare && (
        <div className="modal-overlay" role="dialog" aria-modal="true" aria-label="Receive files?">
          <div className="modal-card">
            <h2>
              {currentPrepare.sender_alias?.trim() || "Another device"} wants to send you files
            </h2>
            <p className="plain-text">
              {formatBytes(currentPrepare.total_bytes)} in total. They’ll go to the folder you
              chose.
            </p>
            <details className="prepare-details">
              <summary>Details</summary>
              <p className="hint">
                Device code: {currentPrepare.sender_fingerprint}
                <br />
                From: {currentPrepare.peer}
                {currentPrepare.via ? <><br />How it connects: {currentPrepare.via}</> : null}
              </p>
            </details>

            <ul className="file-list prepare-files">
              {(currentPrepare.files ?? []).map((f, i) => (
                <li key={`${f.name}-${i}`}>
                  <span className="file-name">{f.name}</span>
                  <span className="file-size">{formatBytes(f.size)}</span>
                </li>
              ))}
            </ul>

            <p className="hint">
              If nobody taps, this goes away in 2 minutes.
              {prepareQueue.length > 1
                ? ` ${prepareQueue.length - 1} more ${prepareQueue.length - 1 === 1 ? "request is" : "requests are"} waiting.`
                : ""}
            </p>

            <div className="row modal-actions">
              <button type="button" className="big-button" onClick={() => void respondPrepare(true, false)}>
                Yes, receive
              </button>
              <button type="button" className="big-button secondary" onClick={() => void respondPrepare(true, true)}>
                Always receive from this device
              </button>
              <button
                type="button"
                className="big-button danger"
                onClick={() => void respondPrepare(false, false)}
              >
                No
              </button>
            </div>
          </div>
        </div>
      )}
    </main>
  );
}
