/**
 * One simulation control: a slider with a number box, a compass dial for directions, or a dropdown. `onChange`
 * fires while dragging; the caller decides when to send it (before start it is only stored).
 */
import type { SitlControl } from "../../types";

type Props = {
  control: SitlControl;
  value: number;
  disabled?: boolean;
  /** Why it is disabled (shown as the tooltip). */
  reason?: string;
  changed?: boolean;
  onChange: (value: number) => void;
};

const decimals = (step: number) => (step >= 1 ? 0 : Math.min(4, Math.ceil(-Math.log10(step))));

function Dial({ value, disabled, onChange }: { value: number; disabled?: boolean; onChange: (v: number) => void }) {
  const a = (value * Math.PI) / 180;
  // The arrow shows where the wind goes, so it points away from the "from" direction.
  const tip = { x: 20 - 13 * Math.sin(a), y: 20 + 13 * Math.cos(a) };
  const tail = { x: 20 + 13 * Math.sin(a), y: 20 - 13 * Math.cos(a) };
  function pick(event: React.PointerEvent<SVGSVGElement>) {
    if (disabled || (event.type === "pointermove" && event.buttons !== 1)) return;
    const box = event.currentTarget.getBoundingClientRect();
    const dx = event.clientX - (box.left + box.width / 2);
    const dy = event.clientY - (box.top + box.height / 2);
    onChange(Math.round(((Math.atan2(dx, -dy) * 180) / Math.PI + 360) % 360));
  }
  return (
    <svg className={`sim-dial ${disabled ? "disabled" : ""}`} viewBox="0 0 40 40" width={46} height={46} onPointerDown={pick} onPointerMove={pick} aria-hidden>
      <circle cx="20" cy="20" r="18" />
      <text x="20" y="7.5" textAnchor="middle">N</text>
      <line x1={tail.x} y1={tail.y} x2={tip.x} y2={tip.y} />
      <circle cx={tail.x} cy={tail.y} r="2.4" className="sim-dial-from" />
    </svg>
  );
}

export function ControlInput({ control, value, disabled, reason, changed, onChange }: Props) {
  const digits = decimals(control.step);
  const title = reason ?? `${control.description} (${control.params[0]})`;
  return (
    <div className={`sim-control ${changed ? "changed" : ""} ${disabled ? "disabled" : ""}`} title={title}>
      <label>
        <span>{control.label}</span>
        <span className="mono dim">{control.params[0]}</span>
      </label>
      {control.kind === "select" ? (
        <select value={value} disabled={disabled} onChange={(e) => onChange(Number(e.target.value))}>
          {control.options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      ) : (
        <div className="sim-control-row">
          {control.kind === "direction" && <Dial value={value} disabled={disabled} onChange={onChange} />}
          <input
            type="range"
            min={control.min}
            max={control.max}
            step={control.step}
            value={value}
            disabled={disabled}
            onChange={(e) => onChange(Number(e.target.value))}
          />
          <span className="sim-control-value">
            <input
              type="number"
              min={control.min}
              max={control.max}
              step={control.step}
              value={Number(value.toFixed(digits))}
              disabled={disabled}
              onChange={(e) => {
                const next = Number(e.target.value);
                if (e.target.value.trim() !== "" && Number.isFinite(next)) onChange(next);
              }}
            />
            <span className="dim">{control.unit}</span>
          </span>
        </div>
      )}
    </div>
  );
}
