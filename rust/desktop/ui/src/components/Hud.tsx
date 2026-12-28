/**
 * Heads-up display over the map: heading tape, artificial horizon, mode and readouts (battery voltage, current, %;
 * for a Plane also airspeed, throttle and waypoint distance).
 * The user can drag it by the top bar and resize it by the corner handle: the top left corner stays put and the bottom
 * right one follows the pointer. It stays inside the map panel and its
 * place is saved in localStorage ("hud.layout"). Double-click the top bar to reset.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { loadSetting, saveSetting } from "../storage";
import type { Telemetry } from "../types";

const PX_PER_DEG = 3;
const CARDINALS = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];

function normalizeHeading(value: number): number {
  return ((value % 360) + 360) % 360;
}

function HeadingTape({ heading }: { heading: number }) {
  const ticks: JSX.Element[] = [];
  const start = Math.floor((heading - 40) / 5) * 5;
  for (let d = start; d <= heading + 40; d += 5) {
    const x = 100 + (d - heading) * 2.5;
    const wrapped = normalizeHeading(d);
    const major = wrapped % 30 === 0;
    ticks.push(
      <g key={d}>
        <line x1={x} x2={x} y1={major ? 4 : 8} y2={14} stroke="var(--nord4)" strokeWidth={1} />
        {major && (
          <text x={x} y={26} textAnchor="middle" fontSize={9} fill="var(--nord4)">
            {wrapped % 90 === 0 ? CARDINALS[wrapped / 45] : wrapped}
          </text>
        )}
      </g>,
    );
  }
  return (
    <svg viewBox="0 0 200 30" width="100%" aria-label="Heading tape">
      {ticks}
      <path d="M100 7 L95 0 L105 0 Z" fill="var(--nord13)" />
    </svg>
  );
}

const ROLL_TICKS = [-60, -45, -30, -20, -10, 0, 10, 20, 30, 45, 60];

function Horizon({ roll, pitch }: { roll: number; pitch: number }) {
  const ladder: JSX.Element[] = [];
  for (let p = -30; p <= 30; p += 10) {
    if (p === 0) continue;
    const y = 100 - p * PX_PER_DEG;
    ladder.push(
      <g key={p}>
        <line x1={80} x2={120} y1={y} y2={y} stroke="var(--nord6)" strokeWidth={1} />
        <text x={124} y={y + 3} fontSize={8} fill="var(--nord6)">
          {Math.abs(p)}
        </text>
      </g>,
    );
  }
  // Fixed scale outside the ring (not clipped, not rotated) so the roll pointer can be read in degrees.
  const rollTicks = ROLL_TICKS.map((deg) => {
    const rad = (deg * Math.PI) / 180;
    const outer = deg % 30 === 0 ? 99 : 96;
    return (
      <line
        key={deg}
        x1={100 + 92 * Math.sin(rad)}
        y1={100 - 92 * Math.cos(rad)}
        x2={100 + outer * Math.sin(rad)}
        y2={100 - outer * Math.cos(rad)}
        stroke="var(--nord4)"
        strokeWidth={1.5}
      />
    );
  });
  return (
    <svg viewBox="0 0 200 200" width="100%" aria-label="Artificial horizon">
      <defs>
        <clipPath id="hud-clip">
          <circle cx={100} cy={100} r={92} />
        </clipPath>
      </defs>
      <g clipPath="url(#hud-clip)">
        <g transform={`rotate(${-roll} 100 100) translate(0 ${pitch * PX_PER_DEG})`}>
          <rect x={-200} y={-300} width={600} height={400} fill="var(--nord10)" />
          <rect x={-200} y={100} width={600} height={400} fill="#6b5a4e" />
          <line x1={-200} x2={400} y1={100} y2={100} stroke="var(--nord6)" strokeWidth={1.5} />
          {ladder}
        </g>
      </g>
      <circle cx={100} cy={100} r={92} fill="none" stroke="var(--nord4)" strokeWidth={2} />
      {rollTicks}
      <g transform={`rotate(${-roll} 100 100)`}>
        <path d="M100 10 L95 20 L105 20 Z" fill="var(--nord13)" />
      </g>
      <path d="M62 100 H88 M112 100 H138 M100 100 m-3 0 a3 3 0 1 0 6 0 a3 3 0 1 0 -6 0" stroke="var(--nord13)" strokeWidth={3} fill="none" />
    </svg>
  );
}

const fmt = (value: number | undefined, digits = 0) => (value === undefined || !Number.isFinite(value) ? "—" : value.toFixed(digits));

/** How long the flight mode stays highlighted after it changes (legacy HUD: 2 s in red). */
const MODE_CHANGE_MS = 2000;

/** True for a short while after `mode` changes, not on the first value seen. */
function useRecentChange(mode: string | null): boolean {
  const previous = useRef(mode);
  const [changed, setChanged] = useState(false);
  useEffect(() => {
    const before = previous.current;
    previous.current = mode;
    if (before === null || mode === null || before === mode) return;
    setChanged(true);
    const timer = window.setTimeout(() => setChanged(false), MODE_CHANGE_MS);
    return () => window.clearTimeout(timer);
  }, [mode]);
  return changed;
}

/** HUD box inside the map panel: `left`/`top` offsets and width, in px; the height follows from the width. */
type HudLayout = { x: number; y: number; w: number };

const HUD_KEY = "hud.layout";
const HUD_DEFAULT: HudLayout = { x: 10, y: 10, w: 210 };
const HUD_MIN_W = 160;

function validLayout(value: Partial<HudLayout>): HudLayout {
  const ok = (n: unknown, fallback: number) => (typeof n === "number" && Number.isFinite(n) ? n : fallback);
  return { x: ok(value.x, HUD_DEFAULT.x), y: ok(value.y, HUD_DEFAULT.y), w: ok(value.w, HUD_DEFAULT.w) };
}

/** Keeps the HUD fully inside `bounds` (the map panel). */
function clampLayout(layout: HudLayout, bounds: { width: number; height: number }, hudHeight: number): HudLayout {
  const w = Math.max(HUD_MIN_W, Math.min(layout.w, bounds.width));
  const x = Math.max(0, Math.min(layout.x, bounds.width - w));
  const y = Math.max(0, Math.min(layout.y, bounds.height - hudHeight));
  return { x, y, w };
}

/** The largest width up to `maxWidth` whose height is at most `maxHeight`. */
function widthFor(hud: HTMLElement, maxWidth: number, maxHeight: number): number {
  const before = hud.style.width;
  const fits = (w: number) => {
    hud.style.width = `${w}px`;
    return hud.offsetHeight <= maxHeight;
  };
  let high = Math.max(HUD_MIN_W, Math.floor(maxWidth));
  if (!fits(high)) {
    // The height is not proportional to the width (font sizes have limits), so it is measured, not computed.
    let low = HUD_MIN_W;
    while (high - low > 1) {
      const middle = Math.floor((low + high) / 2);
      if (fits(middle)) low = middle;
      else high = middle;
    }
    high = low;
  }
  hud.style.width = before;
  return high;
}

type Drag = { mode: "move" | "resize"; startX: number; startY: number; origin: HudLayout; height: number };

export function Hud({ telemetry }: { telemetry: Telemetry }) {
  const f = telemetry.fields;
  const live = telemetry.connected;
  const mode = live ? telemetry.mode : null;
  const modeChanged = useRecentChange(mode);
  const heading = normalizeHeading(f.heading ?? f.yaw ?? 0);
  // Fixed-wing extras: airspeed, throttle and the distance to the active waypoint.
  const plane = live && telemetry.vehicleType === "Plane";

  const rootRef = useRef<HTMLDivElement>(null);
  const drag = useRef<Drag | null>(null);
  const [layout, setLayout] = useState<HudLayout>(() => validLayout(loadSetting<Partial<HudLayout>>(HUD_KEY, {})));

  const bounds = useCallback(() => {
    const parent = rootRef.current?.parentElement;
    return parent ? { width: parent.clientWidth, height: parent.clientHeight } : null;
  }, []);

  /** Re-clamps after the panel or the HUD itself changes size. */
  const reclamp = useCallback(() => {
    const box = bounds();
    const hud = rootRef.current;
    if (!box || !hud || box.width === 0) return;
    setLayout((current) => {
      const next = clampLayout(current, box, hud.offsetHeight);
      return next.x === current.x && next.y === current.y && next.w === current.w ? current : next;
    });
  }, [bounds]);

  useLayoutEffect(() => {
    reclamp();
    const hud = rootRef.current;
    const parent = hud?.parentElement;
    if (!hud || !parent) return;
    const observer = new ResizeObserver(reclamp);
    observer.observe(parent);
    observer.observe(hud);
    return () => observer.disconnect();
  }, [reclamp]);

  const start = (event: React.PointerEvent<HTMLElement>, kind: Drag["mode"]) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { mode: kind, startX: event.clientX, startY: event.clientY, origin: layout, height: rootRef.current?.offsetHeight ?? 0 };
  };

  const move = (event: React.PointerEvent<HTMLElement>) => {
    const d = drag.current;
    const box = bounds();
    const hud = rootRef.current;
    if (!d || !box || !hud) return;
    const dx = event.clientX - d.startX;
    const dy = event.clientY - d.startY;
    if (d.mode === "move") {
      setLayout(clampLayout({ ...d.origin, x: d.origin.x + dx, y: d.origin.y + dy }, box, hud.offsetHeight));
      return;
    }
    // The shape is fixed, so the corner follows whichever direction the pointer moved most.
    // Its top left corner never moves: growth stops at the edges of the panel.
    const limit = widthFor(hud, box.width - d.origin.x, box.height - d.origin.y);
    const across = d.origin.w + dx;
    const down = widthFor(hud, limit, d.height + dy);
    const w = Math.abs(dx) > Math.abs(down - d.origin.w) ? across : down;
    setLayout({ ...d.origin, w: Math.max(HUD_MIN_W, Math.min(w, limit)) });
  };

  const layoutRef = useRef(layout);
  layoutRef.current = layout;
  const end = () => {
    if (!drag.current) return;
    drag.current = null;
    saveSetting(HUD_KEY, layoutRef.current);
  };

  const reset = () => {
    saveSetting(HUD_KEY, HUD_DEFAULT);
    setLayout(HUD_DEFAULT);
  };

  return (
    <div className={live ? "hud" : "hud offline"} ref={rootRef} aria-label="Heads-up display" style={{ left: layout.x, top: layout.y, width: layout.w }}>
      <div
        className="hud-badges hud-handle"
        title="Drag to move the HUD, double-click to reset"
        onPointerDown={(e) => start(e, "move")}
        onPointerMove={move}
        onPointerUp={end}
        onPointerCancel={end}
        onDoubleClick={reset}
      >
        <span className={`badge ${live ? (telemetry.armed ? "danger" : "ok") : ""}`}>{live ? (telemetry.armed ? "ARMED" : "DISARMED") : "NO LINK"}</span>
        <span className="hud-type dim">{live ? telemetry.vehicleType : ""}</span>
      </div>
      <HeadingTape heading={heading} />
      <Horizon roll={f.roll ?? 0} pitch={f.pitch ?? 0} />
      <div className={`hud-mode${modeChanged ? " changed" : ""}`} aria-label="Flight mode" title="Flight mode">
        {mode ?? "—"}
      </div>
      <div className="hud-readouts mono">
        <span>
          {live ? `HDG ${fmt(heading)}° ${CARDINALS[Math.round(heading / 45) % 8]}` : "HDG —"}
        </span>
        <span>GS {fmt(f.groundspeed, 1)} m/s</span>
        {plane && <span>AS {fmt(f.airspeed, 1)} m/s</span>}
        <span>ALT {fmt(f.alt, 1)} m</span>
        {plane && <span>THR {fmt(f.throttle)}%</span>}
        {plane && <span>WP {fmt(f.wp_dist)} m</span>}
        <span className="hud-bat">
          BAT {fmt(f.battery_voltage, 1)} V · {fmt(f.battery_current, 1)} A
          {f.battery_remaining !== undefined ? ` · ${fmt(f.battery_remaining)}%` : ""}
        </span>
      </div>
      <div
        className="hud-resize"
        title="Drag to resize"
        onPointerDown={(e) => start(e, "resize")}
        onPointerMove={move}
        onPointerUp={end}
        onPointerCancel={end}
      />
    </div>
  );
}
