import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { EtIcon, type IconKind } from "./Icons";

const reduceMotion = () =>
  typeof window !== "undefined" &&
  !!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

/** Full-screen ambient bloom + fixed dot grid behind every screen. */
export function Backdrop() {
  return (
    <div className="et-backdrop" aria-hidden="true">
      <div className="et-bloom et-bloom-red" />
      <div className="et-bloom et-bloom-warm" />
      <div className="et-bloom et-bloom-mid" />
      <div className="et-dotgrid" />
    </div>
  );
}

/** App mark: red file in flight between laptop and phone (108 grid). */
export function EtLogo({ size = 44 }: { size?: number }) {
  return (
    <svg
      className="et-logo"
      width={size}
      height={size}
      viewBox="0 0 108 108"
      fill="none"
      aria-hidden="true"
    >
      <rect
        x="25.2"
        y="42.5"
        width="17.3"
        height="18.7"
        rx="2.2"
        stroke="currentColor"
        strokeWidth="2.6"
      />
      <path
        d="M23 63.4h21.6l-2.5 3.6H25.5z"
        stroke="currentColor"
        strokeWidth="2.6"
        strokeLinejoin="round"
      />
      <rect
        x="67"
        y="38.2"
        width="15.8"
        height="27.3"
        rx="3.6"
        stroke="currentColor"
        strokeWidth="2.6"
      />
      <rect x="72" y="41.8" width="5.8" height="2" rx="1" fill="currentColor" />
      <circle cx="45.7" cy="53.3" r="1.4" fill="currentColor" opacity="0.45" />
      <g className="et-logo-file">
        <path
          d="M48.2 44.3q0-1.8 1.8-1.8h6.9l4.3 4.3v12.6q0 1.8-1.8 1.8H50q-1.8 0-1.8-1.8z"
          fill="var(--red)"
        />
        <path
          d="M56.9 42.5v4.3h4.3"
          stroke="var(--bg)"
          strokeWidth="1.2"
          fill="none"
        />
      </g>
    </svg>
  );
}

export function BackChip({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      className="et-back-chip"
      aria-label="Back"
      onClick={onClick}
    >
      <span className="et-back-disc">
        <EtIcon kind="chevron-left" size={24} />
      </span>
    </button>
  );
}

export function CircleChip({
  onClick,
  label,
  children,
}: {
  onClick: () => void;
  label: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className="et-circle-chip"
      aria-label={label}
      title={label}
      onClick={onClick}
    >
      {children}
    </button>
  );
}

/** Full-viewport SEND / RECEIVE home tile with press scale + dot burst. */
export function HomeTile({
  title,
  sub,
  icon,
  filled,
  status,
  onClick,
}: {
  title: string;
  sub: string;
  icon: IconKind;
  filled?: boolean;
  status?: { label: string; on: boolean };
  onClick: () => void;
}) {
  const [burst, setBurst] = useState(0);
  const [down, setDown] = useState(false);
  const busy = useRef(false);
  const timer = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    },
    [],
  );
  const fire = () => {
    if (busy.current) return;
    busy.current = true;
    setDown(true);
    setBurst((b) => b + 1);
    // Let the press feedback read before the screen moves on, same
    // 150ms hold the Android tile uses.
    timer.current = window.setTimeout(() => {
      timer.current = null;
      onClick();
      busy.current = false;
      setDown(false);
    }, 150);
  };
  return (
    <button
      type="button"
      className={`et-tile ${filled ? "filled" : "glass"}${down ? " is-pressed" : ""}`}
      onClick={fire}
    >
      <svg className="et-tile-ring" viewBox="0 0 230 230" aria-hidden="true">
        <circle
          cx="115"
          cy="115"
          r="103"
          fill="none"
          stroke="currentColor"
          strokeWidth="6"
          strokeLinecap="round"
          strokeDasharray="0.01 16.18"
          opacity="0.14"
        />
      </svg>
      {burst > 0 && (
        <span className="et-tile-burst" key={burst} aria-hidden="true">
          {Array.from({ length: 12 }, (_, i) => (
            <i
              key={i}
              style={{ "--a": `${i * 30}deg` } as CSSProperties}
            />
          ))}
        </span>
      )}
      <span className="et-tile-icon">
        <EtIcon kind={icon} size={34} />
      </span>
      {status && (
        <span className="et-tile-status">
          <span className={`et-tile-status-dot${status.on ? " on" : ""}`} />
          {status.label}
        </span>
      )}
      <span className="et-tile-bottom">
        <span className="et-tile-word">{title}</span>
        <span className="et-tile-sub">{sub}</span>
      </span>
    </button>
  );
}

export function FrostedPanel({
  className = "",
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return <div className={`et-frosted ${className}`}>{children}</div>;
}

export function DestinationBadge({
  label,
  path,
}: {
  label: string;
  path: string;
}) {
  const clean = path.replace(/[\\/]+$/, "");
  const folderName = clean.split(/[\\/]/).filter(Boolean).pop() || path;
  return (
    <FrostedPanel className="et-destination">
      <span className="et-destination-tile">
        <EtIcon kind="folder" size={24} />
      </span>
      <span className="et-destination-text">
        <span className="et-destination-label">{label}</span>
        <strong>{folderName}</strong>
        <span className="et-destination-path">{path}</span>
      </span>
    </FrostedPanel>
  );
}

export function shapeWidth(kind: string): number {
  if (kind === "phone") return 44;
  if (kind === "laptop" || kind === "tv") return 116;
  return 60;
}

export function DeviceShape({ kind }: { kind: string }) {
  const stroke = { stroke: "currentColor", strokeWidth: 1.6, fill: "none" };
  if (kind === "phone") {
    return (
      <svg
        className="et-device-shape"
        width={44}
        height={88}
        viewBox="0 0 44 88"
        aria-hidden="true"
      >
        <rect x="2" y="2" width="40" height="84" rx="9" {...stroke} />
        <rect x="16" y="7" width="12" height="3.5" rx="1.75" fill="currentColor" />
      </svg>
    );
  }
  if (kind === "tv") {
    return (
      <svg
        className="et-device-shape"
        width={116}
        height={88}
        viewBox="0 0 116 88"
        aria-hidden="true"
      >
        <rect x="6" y="2" width="104" height="58" rx="4" {...stroke} />
        <path d="M58 60v12M36 72h44" {...stroke} strokeLinecap="round" />
      </svg>
    );
  }
  return (
    <svg
      className="et-device-shape"
      width={116}
      height={88}
      viewBox="0 0 116 88"
      aria-hidden="true"
    >
      <rect x="7" y="2" width="102" height="64" rx="4" {...stroke} />
      <path d="M1 69h114l-4 9H5z" {...stroke} strokeLinejoin="round" />
    </svg>
  );
}

/** Animated dotted track + Wi-Fi beacon between the two device shapes. */
export function DeviceLink({ active }: { active: boolean }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const reduce = reduceMotion();
    let raf = 0;
    let w = 0;
    const h = 88;
    const resize = () => {
      const parent = canvas.parentElement;
      const rect = parent ? parent.getBoundingClientRect() : canvas.getBoundingClientRect();
      w = Math.max(20, Math.floor(rect.width));
      const dpr = window.devicePixelRatio || 1;
      canvas.width = Math.floor(w * dpr);
      canvas.height = Math.floor(h * dpr);
      canvas.style.width = `${w}px`;
      canvas.style.height = `${h}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();
    const ro = new ResizeObserver(resize);
    if (canvas.parentElement) ro.observe(canvas.parentElement);
    const ink = getComputedStyle(canvas).color || "#111";
    const draw = (now: number) => {
      const period = active ? 1100 : 2600;
      const wave = reduce ? 0 : (now % period) / period;
      ctx.clearRect(0, 0, w, h);
      ctx.fillStyle = ink;
      ctx.strokeStyle = ink;
      const cy = h / 2;
      const midX = w / 2;
      const gap = 11;
      const count = Math.max(3, Math.floor((w - gap) / gap) + 1);
      const span = (count - 1) * gap;
      const startX = (w - span) / 2;
      const clear = 22;
      for (let i = 0; i < count; i++) {
        const x = startX + i * gap;
        if (Math.abs(x - midX) < clear) continue;
        const frac = count > 1 ? i / (count - 1) : 0.5;
        let alpha = 0.3;
        let radius = 1.8;
        if (active && !reduce) {
          let wgt = 0;
          for (let k = 0; k < 2; k++) {
            const ph = (wave + k * 0.5) % 1;
            const d = (((ph - frac) % 1) + 1) % 1;
            wgt = Math.max(wgt, Math.max(0, 1 - Math.min(d, 1 - d) * 3));
          }
          alpha += wgt * 0.72;
          radius *= 1 + wgt * 0.6;
        }
        ctx.globalAlpha = Math.min(1, alpha);
        ctx.beginPath();
        ctx.arc(x, cy, radius, 0, Math.PI * 2);
        ctx.fill();
      }
      const bx = midX;
      const baseY = cy + 9;
      const strength = active ? 1 : 0.62;
      if (active) {
        const glow = reduce
          ? 0.5
          : 0.5 + 0.5 * Math.sin(wave * Math.PI * 2);
        const grad = ctx.createRadialGradient(bx, cy, 0, bx, cy, 20);
        grad.addColorStop(0, inkWithAlpha(ink, 0.1 * glow));
        grad.addColorStop(1, inkWithAlpha(ink, 0));
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(bx, cy, 20, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.fillStyle = ink;
      ctx.strokeStyle = ink;
      const radii = [8, 13.5, 19];
      radii.forEach((r, i) => {
        let pulse = 0.55;
        if (!reduce) {
          const t = (((wave + i * 0.2) % 1) + 1) % 1;
          pulse = 0.5 - 0.5 * Math.cos(t * Math.PI * 2);
        }
        const alpha = Math.min(1, 0.26 + (0.36 + 0.38 * strength) * pulse * strength);
        ctx.globalAlpha = alpha;
        ctx.lineWidth = 2.2 + 0.5 * pulse;
        ctx.lineCap = "round";
        ctx.beginPath();
        ctx.arc(bx, baseY, r, (225 * Math.PI) / 180, (315 * Math.PI) / 180);
        ctx.stroke();
      });
      const dotAlpha = reduce
        ? 0.72
        : 0.55 + 0.45 * (0.5 - 0.5 * Math.cos(((wave + 0.55) % 1) * Math.PI * 2));
      ctx.globalAlpha = Math.min(1, dotAlpha);
      ctx.beginPath();
      ctx.arc(bx, baseY, 2.4, 0, Math.PI * 2);
      ctx.fill();
      ctx.globalAlpha = 1;
      if (!reduce) raf = requestAnimationFrame(draw);
    };
    draw(performance.now());
    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [active]);
  return <canvas ref={canvasRef} className="et-device-link" aria-hidden="true" />;
}

function inkWithAlpha(color: string, alpha: number): string {
  const c = color.trim();
  let r = 17;
  let g = 17;
  let b = 17;
  if (c.startsWith("#")) {
    const hex = c.length === 4 ? c.replace(/#(.)(.)(.)/, "#$1$1$2$2$3$3") : c;
    r = parseInt(hex.slice(1, 3), 16);
    g = parseInt(hex.slice(3, 5), 16);
    b = parseInt(hex.slice(5, 7), 16);
  } else {
    const m = c.match(/rgba?\(([^)]+)\)/);
    if (!m) return c;
    const parts = m[1].split(",").map((s) => parseFloat(s));
    r = parts[0] ?? 17;
    g = parts[1] ?? 17;
    b = parts[2] ?? 17;
  }
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function cssVarColor(el: Element, name: string, fallback: string): string {
  const v = getComputedStyle(el).getPropertyValue(name).trim();
  return v || fallback;
}

export function DeviceArt({
  left,
  right,
  leftLabel,
  rightLabel,
  active = false,
}: {
  left: string;
  right: string;
  leftLabel: string;
  rightLabel: string;
  active?: boolean;
}) {
  return (
    <div className="et-device-art">
      <div className="et-device-row">
        <div
          className="et-device-side"
          style={{ width: `${shapeWidth(left)}px` }}
        >
          <DeviceShape kind={left} />
        </div>
        <div className="et-device-link-wrap">
          <DeviceLink active={active} />
        </div>
        <div
          className="et-device-side"
          style={{ width: `${shapeWidth(right)}px` }}
        >
          <DeviceShape kind={right} />
        </div>
      </div>
      <div className="et-device-labels">
        <span>{leftLabel}</span>
        <span>{rightLabel}</span>
      </div>
    </div>
  );
}

/** 48-dot progress/waiting ring, Doto percent is passed as children. */
export function GlyphRing({
  progress,
  size = 230,
  children,
}: {
  progress: number | null;
  size?: number;
  children?: ReactNode;
}) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(size * dpr);
    canvas.height = Math.floor(size * dpr);
    canvas.style.width = `${size}px`;
    canvas.style.height = `${size}px`;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const reduce = reduceMotion();
    const ink = getComputedStyle(canvas).color || "#111";
    const variant = cssVarColor(canvas, "--on-surface-variant", "#63615a");
    const dim = inkWithAlpha(variant, 0.35);
    const red = cssVarColor(canvas, "--red", "#D71921");
    const dotCount = 48;
    let raf = 0;
    const draw = (now: number) => {
      ctx.clearRect(0, 0, size, size);
      const cx = size / 2;
      const cy = size / 2;
      const ringRadius = size / 2 - 14;
      const chase = reduce ? 0 : (now % 2400) / 2400;
      const ripple = reduce ? 0 : (now % 3600) / 3600;
      if (progress === null) {
        for (let k = 0; k < 2; k++) {
          const t = (ripple + k * 0.5) % 1;
          ctx.globalAlpha = (1 - t) * 0.16;
          ctx.strokeStyle = ink;
          ctx.lineWidth = 2;
          ctx.beginPath();
          ctx.arc(cx, cy, ringRadius * (0.45 + 0.62 * t), 0, Math.PI * 2);
          ctx.stroke();
        }
      }
      const filled =
        progress === null
          ? null
          : Math.max(0, Math.min(dotCount, Math.floor(progress * dotCount)));
      const head = chase * dotCount;
      for (let i = 0; i < dotCount; i++) {
        const angle = (2 * Math.PI * i) / dotCount - Math.PI / 2;
        const x = cx + ringRadius * Math.cos(angle);
        const y = cy + ringRadius * Math.sin(angle);
        const isCurrent = filled !== null && i === filled && filled < dotCount;
        const isFilled = filled !== null && i < filled;
        const behind = (((head - i) % dotCount) + dotCount) % dotCount;
        const chaseAlpha = behind < 14 ? 1 - behind / 14 : 0;
        let color = dim;
        let alpha = 1;
        if (isCurrent) color = red;
        else if (isFilled) color = ink;
        else if (progress === null && chaseAlpha > 0) {
          color = ink;
          alpha = 0.12 + chaseAlpha * 0.88;
        }
        ctx.globalAlpha = alpha;
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(x, y, isCurrent ? 7.5 : 5.5, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.globalAlpha = 1;
      ctx.strokeStyle = inkWithAlpha(ink, 0.55);
      ctx.lineWidth = 2;
      ctx.lineCap = "round";
      for (const tick of [-Math.PI / 2, Math.PI / 6, (5 * Math.PI) / 6]) {
        ctx.beginPath();
        ctx.moveTo(
          cx + Math.cos(tick) * (ringRadius - 13),
          cy + Math.sin(tick) * (ringRadius - 13),
        );
        ctx.lineTo(
          cx + Math.cos(tick) * (ringRadius - 4),
          cy + Math.sin(tick) * (ringRadius - 4),
        );
        ctx.stroke();
      }
      ctx.fillStyle = red;
      ctx.beginPath();
      ctx.arc(cx, cy, 5, 0, Math.PI * 2);
      ctx.fill();
      if (!reduce && progress === null) raf = requestAnimationFrame(draw);
    };
    draw(performance.now());
    return () => cancelAnimationFrame(raf);
  }, [progress, size]);
  return (
    <div className="et-ring" style={{ width: size, height: size }}>
      <canvas ref={canvasRef} aria-hidden="true" />
      {children ? <div className="et-ring-center">{children}</div> : null}
    </div>
  );
}

/** Expanding pulse rings while searching for devices. */
export function SearchPulse({ size = 54 }: { size?: number }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(size * dpr);
    canvas.height = Math.floor(size * dpr);
    canvas.style.width = `${size}px`;
    canvas.style.height = `${size}px`;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const reduce = reduceMotion();
    const ink = getComputedStyle(canvas).color || "#111";
    let raf = 0;
    const draw = (now: number) => {
      ctx.clearRect(0, 0, size, size);
      const phase = reduce ? 0 : (now % 1800) / 1800;
      const c = size / 2;
      for (let k = 0; k < 2; k++) {
        const t = (phase + k * 0.5) % 1;
        ctx.globalAlpha = (1 - t) * 0.5;
        ctx.strokeStyle = ink;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.arc(c, c, c * t, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
      ctx.fillStyle = ink;
      ctx.beginPath();
      ctx.arc(c, c, 4, 0, Math.PI * 2);
      ctx.fill();
      if (!reduce) raf = requestAnimationFrame(draw);
    };
    draw(performance.now());
    return () => cancelAnimationFrame(raf);
  }, [size]);
  return <canvas ref={canvasRef} className="et-search-pulse" aria-hidden="true" />;
}

function easeOutBack(t: number): number {
  if (t <= 0) return 0;
  if (t >= 1) return 1;
  const c = 1.70158;
  const u = t - 1;
  return 1 + (c + 1) * u * u * u + c * u * u;
}

/** Done celebration: sealing dot ring, dot-matrix check, halo, burst. */
export function DoneHero({ size = 224 }: { size?: number }) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.floor(size * dpr);
    canvas.height = Math.floor(size * dpr);
    canvas.style.width = `${size}px`;
    canvas.style.height = `${size}px`;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const reduce = reduceMotion();
    const ink = getComputedStyle(canvas).color || "#111";
    const red = cssVarColor(canvas, "--red", "#D71921");
    const dim = inkWithAlpha(cssVarColor(canvas, "--on-surface-variant", "#63615a"), 0.35);
    const scale = size / 260;
    const center = size / 2;
    const ringR = size / 2 - 16;
    const start = performance.now();
    let raf = 0;
    const drawCheck = (progress: number) => {
      const checkSize = size * 0.6;
      const ox = (size - checkSize) / 2;
      const oy = (size - checkSize) / 2;
      const a = { x: checkSize * 0.15, y: checkSize * 0.53 };
      const b = { x: checkSize * 0.4, y: checkSize * 0.75 };
      const c = { x: checkSize * 0.87, y: checkSize * 0.23 };
      const len1 = Math.hypot(b.x - a.x, b.y - a.y);
      const len2 = Math.hypot(c.x - b.x, c.y - b.y);
      const total = len1 + len2;
      const count = 21;
      const baseR = 4.6 * (checkSize / 124);
      for (let idx = 0; idx < count; idx++) {
        const local = Math.max(0, Math.min(1, progress * count - idx));
        if (local <= 0) continue;
        const d = (total * idx) / (count - 1);
        let px: number;
        let py: number;
        if (d <= len1) {
          const t = len1 === 0 ? 0 : d / len1;
          px = a.x + (b.x - a.x) * t;
          py = a.y + (b.y - a.y) * t;
        } else {
          const t = len2 === 0 ? 0 : (d - len1) / len2;
          px = b.x + (c.x - b.x) * t;
          py = b.y + (c.y - b.y) * t;
        }
        const eased = easeOutBack(local);
        const isTip = idx === count - 1;
        const tipMix = isTip ? Math.max(0, Math.min(1, (local - 0.7) / 0.3)) : 0;
        ctx.globalAlpha = local;
        ctx.fillStyle = tipMix > 0 ? red : ink;
        ctx.beginPath();
        ctx.arc(
          ox + px,
          oy + py,
          baseR * (0.3 + 0.7 * eased) * (1 + 0.18 * tipMix),
          0,
          Math.PI * 2,
        );
        ctx.fill();
      }
      ctx.globalAlpha = 1;
    };
    const draw = (now: number) => {
      const elapsed = reduce ? 5000 : now - start;
      const prog = (a: number, b: number) =>
        Math.max(0, Math.min(1, (elapsed - a) / (b - a)));
      const ring = prog(0, 700);
      const check = prog(300, 1050);
      const halo = prog(950, 1750);
      const burst = prog(1000, 1750);
      ctx.clearRect(0, 0, size, size);
      if (halo > 0 && halo < 1) {
        const peak = Math.sin(Math.PI * halo);
        const grad = ctx.createRadialGradient(center, center, 0, center, center, ringR * (0.45 + 0.55 * halo));
        grad.addColorStop(0, inkWithAlpha(red, 0.2 * peak));
        grad.addColorStop(1, inkWithAlpha(red, 0));
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(center, center, ringR * (0.45 + 0.55 * halo), 0, Math.PI * 2);
        ctx.fill();
      }
      const count = 48;
      const filledF = ring * count;
      const filled = Math.floor(filledF);
      for (let i = 0; i < count; i++) {
        const a = (2 * Math.PI * i) / count - Math.PI / 2;
        const x = center + ringR * Math.cos(a);
        const y = center + ringR * Math.sin(a);
        const isLead = i === filled && filled < count;
        if (isLead) {
          ctx.globalAlpha = 0.25;
          ctx.fillStyle = red;
          ctx.beginPath();
          ctx.arc(x, y, 13 * scale, 0, Math.PI * 2);
          ctx.fill();
        }
        const local = Math.max(0, Math.min(1, filledF - i));
        const eased = easeOutBack(local);
        let color = dim;
        let radius = 5.2 * scale * (0.55 + 0.45 * eased);
        if (isLead) {
          color = red;
          radius = 7.5 * scale;
        } else if (filled < count && i === filled - 1) {
          color = inkWithAlpha(red, 0.55);
        } else if (filled < count && i === filled - 2) {
          color = inkWithAlpha(red, 0.28);
        } else if (i < filled) color = ink;
        ctx.globalAlpha = 1;
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.arc(x, y, radius, 0, Math.PI * 2);
        ctx.fill();
      }
      if (burst > 0 && burst < 1) {
        const rings: Array<[number, string]> = [
          [burst, ink],
          [Math.max(0, Math.min(1, (burst - 0.28) / 0.72)), red],
        ];
        for (const [p, col] of rings) {
          if (p > 0) {
            ctx.globalAlpha = (1 - p) * 0.4;
            ctx.strokeStyle = col;
            ctx.lineWidth = 2 - 1.2 * p;
            ctx.beginPath();
            ctx.arc(center, center, ringR + 8 + 54 * p, 0, Math.PI * 2);
            ctx.stroke();
          }
        }
        const u = 1 - burst;
        const dec = 1 - u * u * u;
        for (let i = 0; i < 14; i++) {
          const a = (2 * Math.PI * i) / 14 + 0.22 + 0.18 * burst;
          const r = ringR - 4 + 38 * dec;
          ctx.globalAlpha = (1 - burst) * 0.85;
          ctx.fillStyle = i % 4 === 0 ? red : ink;
          ctx.beginPath();
          ctx.arc(
            center + r * Math.cos(a),
            center + r * Math.sin(a),
            3 * (1 - 0.35 * burst) * scale,
            0,
            Math.PI * 2,
          );
          ctx.fill();
        }
        ctx.globalAlpha = 1;
      }
      drawCheck(check);
      if (!reduce && elapsed < 1800) raf = requestAnimationFrame(draw);
    };
    draw(performance.now());
    return () => cancelAnimationFrame(raf);
  }, [size]);
  return <canvas ref={canvasRef} className="et-done-hero" aria-hidden="true" />;
}

/** "Done" word in Doto with per-letter spring pop. */
export function DoneWord() {
  return (
    <div className="et-done-word" aria-label="Done">
      {"Done".split("").map((ch, i) => (
        <span
          key={i}
          aria-hidden="true"
          style={{ animationDelay: `${650 + i * 62}ms` }}
        >
          {ch}
        </span>
      ))}
    </div>
  );
}

export function SegmentedPick<T extends string>({
  options,
  value,
  onChange,
}: {
  options: Array<{ value: T; label: string }>;
  value: T;
  onChange: (v: T) => void;
}) {
  const idx = Math.max(
    0,
    options.findIndex((o) => o.value === value),
  );
  const seg = 100 / options.length;
  return (
    <div
      className="et-segment"
      style={{ "--seg-w": `${seg}%`, "--seg-i": idx } as CSSProperties}
    >
      <span className="et-segment-thumb" aria-hidden="true" />
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          className={`et-segment-btn${o.value === value ? " selected" : ""}`}
          onClick={() => onChange(o.value)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function DeviceCardRow({
  kind,
  name,
  sub,
  selected = false,
  onClick,
}: {
  kind: IconKind;
  name: string;
  sub: string;
  selected?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={`et-device-card glass${selected ? " selected" : ""}`}
      onClick={onClick}
    >
      <span className="et-device-card-icon">
        <EtIcon kind={kind} size={26} />
      </span>
      <span className="et-device-card-text">
        <strong>{name}</strong>
        <span className={sub.length <= 12 ? "micro" : "body"}>
          {sub.length <= 12 ? sub.toUpperCase() : sub}
        </span>
      </span>
      <EtIcon kind="chevron-right" size={24} className="et-muted-icon" />
    </button>
  );
}

export function SettingsGroupLabel({ children }: { children: ReactNode }) {
  return <div className="et-settings-label">{children}</div>;
}

export function SettingsRow({
  icon,
  label,
  sub,
  onClick,
}: {
  icon: IconKind;
  label: string;
  sub: string;
  onClick: () => void;
}) {
  return (
    <div className="et-settings-row-wrap">
      <button type="button" className="et-settings-row" onClick={onClick}>
        <span className="et-settings-icon">
          <EtIcon kind={icon} size={24} />
        </span>
        <span className="et-settings-text">
          <strong>{label}</strong>
          <span>{sub}</span>
        </span>
        <EtIcon kind="chevron-right" size={22} className="et-muted-icon" />
      </button>
    </div>
  );
}

export function GlassDialog({
  children,
  onDismiss,
  label,
}: {
  children: ReactNode;
  onDismiss: () => void;
  label?: string;
}) {
  return (
    <div
      className="et-dialog-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={label}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onDismiss();
      }}
    >
      <div className="et-dialog-card">{children}</div>
    </div>
  );
}
