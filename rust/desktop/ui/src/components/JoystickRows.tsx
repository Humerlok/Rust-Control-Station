/**
 * Rows of the joystick setup pop-up: one RC channel (source, detect, live output bar, expo, reverse) and one button
 * (physical button, detect, pressed indicator, action with its parameters inline). Kept apart from JoystickDialog.tsx
 * so the dialog only holds state; these are pure views over the config entry they receive.
 */
import { useRef, useState } from "react";
import {
  axisName,
  buttonName,
  AXIS_SOURCE_LABELS,
  BUTTON_ACTION_LABELS,
  MOUNT_MODES,
  defaultAction,
  defaultAxisSource,
  type AxisSourceType,
  type ButtonActionType,
  type ButtonConfig,
  type ChannelConfig,
} from "../types";

/** The output bar spans this range of PWM (µs); anything outside (0 = not controlled, 65535 = released) draws empty. */
const BAR_MIN = 800;
const BAR_MAX = 2200;

type NumFieldProps = {
  value: number;
  label: string;
  min?: number;
  max?: number;
  step?: number;
  onCommit: (value: number) => void;
};

/**
 * Number input that keeps what the user is typing (a lone "-" or "1." is not a number yet) and only commits valid,
 * clamped values; on blur it shows the committed value again.
 */
export function NumField({ value, label, min, max, step = 1, onCommit }: NumFieldProps) {
  const [text, setText] = useState<string | null>(null);
  const editing = useRef(false);
  return (
    <input
      type="number"
      className="joy-num"
      aria-label={label}
      title={label}
      min={min}
      max={max}
      step={step}
      value={text !== null && editing.current ? text : String(value)}
      onFocus={() => {
        editing.current = true;
        setText(String(value));
      }}
      onChange={(event) => {
        setText(event.target.value);
        const parsed = Number(event.target.value);
        if (event.target.value.trim() === "" || !Number.isFinite(parsed)) return;
        const clamped = Math.min(max ?? Infinity, Math.max(min ?? -Infinity, parsed));
        onCommit(step >= 1 ? Math.round(clamped) : clamped);
      }}
      onBlur={() => {
        editing.current = false;
        setText(null);
      }}
    />
  );
}

type ChannelRowProps = {
  index: number;
  channel: ChannelConfig;
  axisCodes: number[];
  /** PWM to draw in the bar; `preview` says it is only the raw stick position, not what is being sent. */
  pwm: number;
  preview: boolean;
  detecting: boolean;
  onChange: (next: ChannelConfig) => void;
  onDetect: () => void;
};

export function ChannelRow({ index, channel, axisCodes, pwm, preview, detecting, onChange, onDetect }: ChannelRowProps) {
  const n = index + 1;
  const source = channel.source;
  const valid = pwm >= BAR_MIN && pwm <= BAR_MAX;
  const percent = valid ? ((pwm - BAR_MIN) / (BAR_MAX - BAR_MIN)) * 100 : 0;
  // An axis code the device does not report (profile from another joystick) stays selectable so nothing is silently changed.
  const codes = source.type === "axis" && !axisCodes.includes(source.code) ? [...axisCodes, source.code] : axisCodes;
  return (
    <div className="joy-row joy-channel">
      <span className="joy-name">RC {n}</span>
      <span className="joy-source">
        <select
          aria-label={`RC ${n} source`}
          value={source.type}
          onChange={(event) => onChange({ ...channel, source: defaultAxisSource(event.target.value as AxisSourceType, axisCodes[0] ?? 0) })}
        >
          {AXIS_SOURCE_LABELS.map((entry) => (
            <option key={entry.type} value={entry.type}>
              {entry.label}
            </option>
          ))}
        </select>
        {source.type === "axis" && (
          <select
            aria-label={`RC ${n} axis`}
            value={source.code}
            onChange={(event) => onChange({ ...channel, source: { type: "axis", code: Number(event.target.value) } })}
          >
            {codes.map((code) => (
              <option key={code} value={code}>
                {axisName(code, axisCodes)}
                {axisCodes.includes(code) ? "" : " (missing)"}
              </option>
            ))}
          </select>
        )}
      </span>
      <button className={detecting ? "primary" : ""} aria-label={`Detect RC ${n}`} aria-pressed={detecting} onClick={onDetect}>
        Detect
      </button>
      <div
        className={`joy-bar${preview ? " preview" : ""}`}
        role="progressbar"
        aria-label={`RC ${n} output`}
        aria-valuemin={BAR_MIN}
        aria-valuemax={BAR_MAX}
        aria-valuenow={valid ? Math.round(pwm) : undefined}
      >
        <div className="joy-fill" style={{ width: `${percent}%` }} />
        <span>{valid ? Math.round(pwm) : ""}</span>
      </div>
      <NumField label={`RC ${n} expo`} value={channel.expo} min={-100} max={100} onCommit={(expo) => onChange({ ...channel, expo })} />
      <input
        type="checkbox"
        aria-label={`RC ${n} reverse`}
        title="Reverse"
        checked={channel.reverse}
        onChange={(event) => onChange({ ...channel, reverse: event.target.checked })}
      />
    </div>
  );
}

type ButtonRowProps = {
  index: number;
  button: ButtonConfig;
  buttonCodes: number[];
  pressed: boolean;
  modes: string[];
  vehicleType: string;
  detecting: boolean;
  onChange: (next: ButtonConfig) => void;
  onDetect: () => void;
};

export function ButtonRow({ index, button, buttonCodes, pressed, modes, vehicleType, detecting, onChange, onDetect }: ButtonRowProps) {
  const n = index + 1;
  const action = button.action;
  const codes = button.button !== null && !buttonCodes.includes(button.button) ? [...buttonCodes, button.button] : buttonCodes;
  const set = (next: ButtonConfig["action"]) => onChange({ ...button, action: next });

  // The parameters each action needs, inline (the legacy screen used a sub-dialog for them).
  let params = null;
  switch (action.type) {
    case "changeMode":
      params = (
        <select aria-label={`But ${n} mode`} value={action.mode} onChange={(event) => set({ type: "changeMode", mode: event.target.value })}>
          <option value="">Choose mode...</option>
          {action.mode !== "" && !modes.includes(action.mode) && <option value={action.mode}>{action.mode}</option>}
          {modes.map((mode) => (
            <option key={mode} value={mode}>
              {mode}
            </option>
          ))}
        </select>
      );
      break;
    case "setRelay":
      params = <NumField label={`But ${n} relay`} value={action.relay} min={0} onCommit={(relay) => set({ ...action, relay })} />;
      break;
    case "repeatRelay":
      params = (
        <>
          <NumField label={`But ${n} relay`} value={action.relay} min={0} onCommit={(relay) => set({ ...action, relay })} />
          <NumField label={`But ${n} repeat count`} value={action.repeat} min={1} onCommit={(repeat) => set({ ...action, repeat })} />
          <NumField label={`But ${n} repeat time (s)`} value={action.time} min={0} step={0.1} onCommit={(time) => set({ ...action, time })} />
        </>
      );
      break;
    case "setServo":
      params = (
        <>
          <NumField label={`But ${n} servo`} value={action.servo} min={1} onCommit={(servo) => set({ ...action, servo })} />
          <NumField label={`But ${n} PWM`} value={action.pwm} min={0} max={3000} onCommit={(pwm) => set({ ...action, pwm })} />
        </>
      );
      break;
    case "repeatServo":
      params = (
        <>
          <NumField label={`But ${n} servo`} value={action.servo} min={1} onCommit={(servo) => set({ ...action, servo })} />
          <NumField label={`But ${n} PWM`} value={action.pwm} min={0} max={3000} onCommit={(pwm) => set({ ...action, pwm })} />
          <NumField label={`But ${n} repeat count`} value={action.repeat} min={1} onCommit={(repeat) => set({ ...action, repeat })} />
          <NumField label={`But ${n} delay (ms)`} value={action.delayMs} min={0} onCommit={(delayMs) => set({ ...action, delayMs })} />
        </>
      );
      break;
    case "takeOff":
      params = (
        <>
          <NumField label={`But ${n} take-off altitude (m)`} value={action.altitude} min={0} step={0.5} onCommit={(altitude) => set({ ...action, altitude })} />
          <span className="dim">m</span>
        </>
      );
      break;
    case "mountMode":
      params = (
        <select aria-label={`But ${n} mount mode`} value={action.mode} onChange={(event) => set({ type: "mountMode", mode: Number(event.target.value) })}>
          {MOUNT_MODES.map((mode) => (
            <option key={mode.value} value={mode.value}>
              {mode.label}
            </option>
          ))}
        </select>
      );
      break;
    case "buttonAxis0":
    case "buttonAxis1":
      params = (
        <>
          <NumField label={`But ${n} released PWM`} value={action.min} min={0} max={3000} onCommit={(min) => set({ ...action, min })} />
          <NumField label={`But ${n} pressed PWM`} value={action.max} min={0} max={3000} onCommit={(max) => set({ ...action, max })} />
        </>
      );
      break;
    default:
      break;
  }

  return (
    <div className="joy-row joy-button">
      <span className="joy-name">But {n}</span>
      <select
        aria-label={`But ${n} button`}
        value={button.button === null ? "" : String(button.button)}
        onChange={(event) => onChange({ ...button, button: event.target.value === "" ? null : Number(event.target.value) })}
      >
        <option value="">None</option>
        {codes.map((code) => (
          <option key={code} value={code}>
            {buttonName(code, buttonCodes)}
            {buttonCodes.includes(code) ? "" : " (missing)"}
          </option>
        ))}
      </select>
      <button className={detecting ? "primary" : ""} aria-label={`Detect But ${n}`} aria-pressed={detecting} onClick={onDetect}>
        Detect
      </button>
      <span className={`joy-dot${pressed ? " on" : ""}`} role="img" aria-label={pressed ? `But ${n} pressed` : `But ${n} released`} />
      <span className="joy-action">
        <select
          aria-label={`But ${n} action`}
          value={action.type}
          onChange={(event) => {
            const type = event.target.value as ButtonActionType;
            onChange({ ...button, action: defaultAction(type, vehicleType) });
          }}
        >
          {BUTTON_ACTION_LABELS.map((entry) => (
            <option key={entry.type} value={entry.type}>
              {entry.label}
            </option>
          ))}
        </select>
        {params}
      </span>
    </div>
  );
}
