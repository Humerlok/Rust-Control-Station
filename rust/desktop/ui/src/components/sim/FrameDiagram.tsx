/**
 * Top view of a copter frame: arms, motors with their number and spin direction (blue counter-clockwise, orange
 * clockwise), the lower motor of a coaxial pair drawn under and outside the upper one. Motors can be clickable
 * (motor failure picker) and highlighted.
 */
import type { SitlFrameMotor } from "../../types";

type Props = {
  motors: SitlFrameMotor[];
  size?: number;
  /** Motor numbers drawn as selected. */
  selected?: number[];
  /** Motor numbers drawn as failed. */
  failed?: number[];
  onToggle?: (motor: number) => void;
  /** Hide the numbers (small cards). */
  compact?: boolean;
};

const CCW = "#88c0d0";
const CW = "#d08770";

export function FrameDiagram({ motors, size = 120, selected = [], failed = [], onToggle, compact = false }: Props) {
  const c = 50;
  const coaxial = motors.some((m) => m.lower);
  // Coaxial pairs share an arm: the upper motor sits inboard and the lower one at the tip, so both stay visible.
  const arm = coaxial ? 24 : 32;
  const tip = 39;
  const radius = (m: SitlFrameMotor) => (coaxial ? (m.lower ? 8.5 : 9.5) : motors.length > 6 ? 8.5 : 11);
  const place = (m: SitlFrameMotor) => {
    const a = (m.angleDeg * Math.PI) / 180;
    const d = m.lower ? tip : arm;
    return { x: c + d * Math.sin(a), y: c - d * Math.cos(a) };
  };
  const ordered = [...motors].sort((a, b) => Number(b.lower) - Number(a.lower));
  return (
    <svg className="frame-diagram" viewBox="0 0 100 100" width={size} height={size} role="img" aria-label={`${motors.length} motor frame`}>
      {motors
        .filter((m) => m.lower || !coaxial)
        .map((m) => {
          const p = place(m);
          return <line key={`arm-${m.number}`} x1={c} y1={c} x2={p.x} y2={p.y} className="frame-arm" />;
        })}
      <path d={`M${c} ${c - 12} L${c + 7} ${c + 6} L${c} ${c + 2} L${c - 7} ${c + 6} Z`} className="frame-body" />
      {ordered.map((m) => {
        const p = place(m);
        const r = radius(m);
        const isSelected = selected.includes(m.number);
        const isFailed = failed.includes(m.number);
        const color = m.ccw ? CCW : CW;
        const classes = ["frame-motor", m.lower ? "lower" : "", isSelected ? "selected" : "", isFailed ? "failed" : "", onToggle ? "clickable" : ""].join(" ");
        // A short arc with an arrow head shows the spin direction.
        const sweep = m.ccw ? 0 : 1;
        const ax = p.x + (m.ccw ? -1 : 1) * r * 0.75;
        return (
          <g
            key={m.number}
            className={classes}
            onClick={onToggle ? () => onToggle(m.number) : undefined}
            role={onToggle ? "button" : undefined}
            aria-pressed={onToggle ? isSelected : undefined}
            aria-label={onToggle ? `Motor ${m.number}` : undefined}
          >
            <title>{`Motor ${m.number}${m.lower ? " (lower)" : ""}, ${m.ccw ? "counter-clockwise" : "clockwise"}`}</title>
            <circle cx={p.x} cy={p.y} r={r} stroke={color} />
            {!compact && (
              <path d={`M${p.x - r * 0.75 * (m.ccw ? -1 : 1)} ${p.y - r * 0.45} A ${r * 0.85} ${r * 0.85} 0 0 ${sweep} ${ax} ${p.y - r * 0.45}`} stroke={color} className="frame-spin" />
            )}
            {!compact && (
              <text x={p.x} y={p.y + 3.2} textAnchor="middle">
                {m.number}
              </text>
            )}
          </g>
        );
      })}
    </svg>
  );
}
