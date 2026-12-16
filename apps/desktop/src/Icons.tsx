// One consistent premium line-icon set for the simple screens.
// Rounded strokes, currentColor, no emoji. Same shapes as the Android
// vector drawables (res/drawable/et_*.xml) so both apps read alike.

export type IconKind =
  | "phone"
  | "laptop"
  | "tv"
  | "wifi"
  | "hotspot"
  | "shield"
  | "check"
  | "send"
  | "receive"
  | "folder"
  | "radar"
  | "globe"
  | "home"
  | "history"
  | "chevron-left"
  | "chevron-right"
  | "x"
  | "file"
  | "image"
  | "video"
  | "gear"
  | "download";

const PATHS: Record<IconKind, React.ReactNode> = {
  phone: (
    <>
      <rect x="7" y="2.5" width="10" height="19" rx="2.5" />
      <path d="M10.5 18.5h3" />
    </>
  ),
  laptop: (
    <>
      <rect x="4" y="3.5" width="16" height="11" rx="2" />
      <path d="M2.5 20.5h19l-2-4.5H4.5z" />
    </>
  ),
  tv: (
    <>
      <rect x="3" y="5" width="18" height="12.5" rx="2" />
      <path d="M9 20.5h6M12 17.5v3" />
    </>
  ),
  wifi: (
    <>
      <path d="M2.5 9.5a14 14 0 0 1 19 0M5.5 13a9.5 9.5 0 0 1 13 0M8.6 16.4a5 5 0 0 1 6.8 0" />
      <circle cx="12" cy="19.4" r="1.3" fill="currentColor" stroke="none" />
    </>
  ),
  hotspot: (
    <>
      <circle cx="12" cy="12" r="2" />
      <path d="M12 7.5a4.5 4.5 0 0 1 4.5 4.5M12 16.5a4.5 4.5 0 0 1-4.5-4.5M12 4a8 8 0 0 1 8 8M12 20a8 8 0 0 1-8-8" />
    </>
  ),
  shield: (
    <>
      <path d="M12 3l7 2.8V11c0 4.8-3 8-7 10-4-2-7-5.2-7-10V5.8z" />
      <path d="M9 11.8l2.2 2.2L15.5 9.5" />
    </>
  ),
  check: <path d="M4 12.8l4.8 4.8L20 6.8" />,
  send: (
    <>
      <path d="M21 3L10.8 13.2" />
      <path d="M21 3l-6.8 18-3.8-7.8L2.6 9.4z" />
    </>
  ),
  receive: (
    <>
      <path d="M12 3v11M7.5 9.8L12 14.3l4.5-4.5M4 17v2.2A1.8 1.8 0 0 0 5.8 21h12.4A1.8 1.8 0 0 0 20 19.2V17" />
    </>
  ),
  folder: (
    <path d="M3 7.5A1.8 1.8 0 0 1 4.8 5.7h4.4a2 2 0 0 1 1.6.8l1.7 2.2h6.7A1.8 1.8 0 0 1 21 10.5v8A1.8 1.8 0 0 1 19.2 20.3H4.8A1.8 1.8 0 0 1 3 18.5z" />
  ),
  radar: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <circle cx="12" cy="12" r="4.5" />
      <circle cx="12" cy="12" r="1.2" fill="currentColor" stroke="none" />
      <path d="M12 12L16.5 7.5" />
    </>
  ),
  globe: (
    <>
      <circle cx="12" cy="12" r="8.8" />
      <path d="M3.2 12h17.6M12 3.2a15 15 0 0 1 0 17.6M12 3.2a15 15 0 0 0 0 17.6" />
    </>
  ),
  home: (
    <>
      <path d="M4 11.2L12 4l8 7.2" />
      <path d="M6.2 9.8V20h11.6V9.8" />
      <path d="M10 20v-5h4v5" />
    </>
  ),
  history: (
    <>
      <path d="M6.3 6.3A8 8 0 1 1 4 12" />
      <path d="M3.2 5.2L6.3 6.3L5.2 9.4" />
      <path d="M12 8.8V12l2.6 1.8" />
    </>
  ),
  "chevron-left": <path d="M14.5 5L8 12l6.5 7" />,
  "chevron-right": <path d="M9.5 5L16 12l-6.5 7" />,
  x: <path d="M6 6l12 12M18 6L6 18" />,
  file: (
    <>
      <path d="M6.5 2.5h7L19 8v11a1.8 1.8 0 0 1-1.8 1.8H6.5A1.8 1.8 0 0 1 4.7 19V4.3a1.8 1.8 0 0 1 1.8-1.8z" />
      <path d="M13.5 2.5V8H19" />
    </>
  ),
  image: (
    <>
      <rect x="3" y="5" width="18" height="14" rx="1.8" />
      <path d="M4 18.5l5-5 3 3 4-4 4 4" />
    </>
  ),
  video: (
    <>
      <rect x="3" y="6" width="13" height="12" rx="1.8" />
      <path d="M16 10.8l5-3v8.4l-5-3" />
    </>
  ),
  gear: (
    <>
      <g>
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(45 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(90 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(135 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(180 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(225 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(270 12 12)" />
        <rect x="10.3" y="2.9" width="5.2" height="6.4" rx="0.9" transform="rotate(315 12 12)" />
      </g>
      <circle cx="12" cy="12" r="4.6" />
      <circle cx="12" cy="12" r="1.3" />
    </>
  ),
  download: (
    <>
      <path d="M12 3v11M7.5 9.8L12 14.3l4.5-4.5" />
      <path d="M4 17v2.2A1.8 1.8 0 0 0 5.8 21h12.4A1.8 1.8 0 0 0 20 19.2V17" />
    </>
  ),
};

export function EtIcon({
  kind,
  size = 26,
  className,
}: {
  kind: IconKind;
  size?: number;
  className?: string;
}) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {PATHS[kind]}
    </svg>
  );
}

/** Map an engine device_type string to an icon kind. */
export function deviceIconKind(deviceType: string): IconKind {
  const t = deviceType.toLowerCase();
  if (t.includes("mobile") || t.includes("phone") || t.includes("android")) return "phone";
  if (t.includes("tv")) return "tv";
  return "laptop";
}

/** Type-aware bare glyph for a file name (photo/video/file), same
 *  extension rules as the Android `fileIconForName`. */
export function fileIconKind(name: string): IconKind {
  const ext = name.includes(".") ? name.split(".").pop()!.toLowerCase() : "";
  if (["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "heif", "svg", "avif"].includes(ext)) {
    return "image";
  }
  if (["mp4", "mov", "mkv", "webm", "avi", "3gp", "m4v"].includes(ext)) return "video";
  return "file";
}

/** Phone ··· Wi-Fi ··· laptop line art for progress / hero screens. */
export function DeviceArt({
  left,
  right,
  leftLabel,
  rightLabel,
}: {
  left: IconKind;
  right: IconKind;
  leftLabel?: string;
  rightLabel?: string;
}) {
  return (
    <div className="device-art" aria-hidden="true">
      <div className="da-side">
        <span className="da-tile">
          <EtIcon kind={left} size={34} />
        </span>
        {leftLabel ? <span className="da-label">{leftLabel}</span> : null}
      </div>
      <div className="da-link">
        <span className="da-dot" />
        <span className="da-dot d2" />
        <EtIcon kind="wifi" size={24} className="da-wifi" />
        <span className="da-dot d3" />
        <span className="da-dot d4" />
      </div>
      <div className="da-side">
        <span className="da-tile">
          <EtIcon kind={right} size={34} />
        </span>
        {rightLabel ? <span className="da-label">{rightLabel}</span> : null}
      </div>
    </div>
  );
}
