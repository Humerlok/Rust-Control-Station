/**
 * Joystick setup pop-up (opened from the Flight Data Actions panel): choose the device, map its axes to the 18 RC
 * channels and its buttons to actions, then Enable. The control loop lives in the backend, so closing the pop-up
 * (Escape, backdrop, Close) never stops an active joystick; only Disable / the panel's Stop does.
 * While open it asks the backend to stream live axes and buttons, which drive Detect and the output bars.
 * Edits are remembered per vehicle type (`joystick.last.<type>`); Save keeps a named copy (`joystick.config.<type>`).
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { loadSetting, saveSetting } from "../storage";
import {
  defaultJoystickConfig,
  normalizeJoystickConfig,
  parseJoystickProfile,
  axisName,
  buttonName,
  type ButtonConfig,
  type ChannelConfig,
  type JoystickConfig,
  type JoystickState,
  type Telemetry,
} from "../types";
import { ButtonRow, ChannelRow } from "./JoystickRows";
import { Icon } from "../icons/Icon";

type Props = {
  telemetry: Telemetry;
  state: JoystickState;
  refreshDevices: () => Promise<void>;
  notify: (text: string, ok: boolean) => void;
  onClose: () => void;
};

/** An axis has to sweep this much of its -1..1 scale while Detect is waiting. */
const AXIS_DETECT_SPAN = 0.4;
/** How long Detect waits for the user to move something. */
const DETECT_MS = 10_000;

type Detect =
  | { kind: "axis"; channel: number; pov: [number, number] }
  | { kind: "button"; slot: number; pressed: number[] };

/** What Detect has seen of one axis: its lowest and highest value, and whether it was unknown when Detect started. */
type AxisRange = { min: number; max: number; unknown: boolean };

const configKey = (vehicleType: string) => `joystick.config.${vehicleType}`;
const lastKey = (vehicleType: string) => `joystick.last.${vehicleType}`;

/** The config to start from: what was last edited, else what was saved, else the defaults; always validated. */
function loadConfig(vehicleType: string): JoystickConfig {
  const fresh = normalizeJoystickConfig(loadSetting<unknown>(lastKey(vehicleType), null), vehicleType);
  const saved = normalizeJoystickConfig(loadSetting<unknown>(configKey(vehicleType), null), vehicleType);
  return fresh ?? saved ?? defaultJoystickConfig(vehicleType);
}

/** The device never counts for "unsaved changes": it is chosen on this PC, not part of the mapping. */
const fingerprint = (config: JoystickConfig) => JSON.stringify({ ...config, device: null });

/** A fresh pop-up per vehicle type, because each type has its own mapping (as the legacy screen had per firmware). */
export function JoystickDialog(props: Props) {
  return <JoystickSetup key={props.telemetry.vehicleType} {...props} />;
}

function JoystickSetup({ telemetry, state, refreshDevices, notify, onClose }: Props) {
  const vehicleType = telemetry.vehicleType;
  const [config, setConfig] = useState<JoystickConfig>(() => loadConfig(vehicleType));
  const [savedPrint, setSavedPrint] = useState<string | null>(() => {
    const saved = normalizeJoystickConfig(loadSetting<unknown>(configKey(vehicleType), null), vehicleType);
    return saved ? fingerprint(saved) : null;
  });
  const [deviceName, setDeviceName] = useState<string | null>(() => loadSetting<string | null>("joystick.device", null));
  const [detect, setDetect] = useState<Detect | null>(null);
  // The input backend only reports an axis after it first moves, so "where it rested" is often unknown. Detect
  // therefore follows how far each axis sweeps while it waits, instead of comparing with a starting value.
  const axisRanges = useRef<Record<number, AxisRange>>({});
  const [hint, setHint] = useState("");
  const [busy, setBusy] = useState(false);

  const editChannel = useCallback((index: number, change: (c: ChannelConfig) => ChannelConfig) => {
    setConfig((current) => ({ ...current, channels: current.channels.map((c, i) => (i === index ? change(c) : c)) }));
  }, []);
  const editButton = useCallback((index: number, change: (b: ButtonConfig) => ButtonConfig) => {
    setConfig((current) => ({ ...current, buttons: current.buttons.map((b, i) => (i === index ? change(b) : b)) }));
  }, []);

  const devices = state.devices;
  const device = devices.find((d) => d.name === deviceName) ?? devices[0] ?? null;
  const selectedName = device?.name ?? null;
  const axisCodes = useMemo(() => device?.axisCodes ?? [], [device]);
  const buttonCodes = useMemo(() => device?.buttonCodes ?? [], [device]);
  const running = state.running;
  const connected = telemetry.connected;

  // What the backend gets: the edited mapping plus the device chosen here.
  const effective = useMemo<JoystickConfig>(() => ({ ...config, device: selectedName }), [config, selectedName]);
  const effectiveJson = useMemo(() => JSON.stringify(effective), [effective]);

  // Remember the last edit so closing and reopening (or restarting the app) brings the mapping back.
  useEffect(() => {
    saveSetting(lastKey(vehicleType), config);
  }, [config, vehicleType]);

  // Hot-plugged devices: ask for the list when the pop-up opens.
  useEffect(() => {
    refreshDevices().catch(() => undefined);
  }, [refreshDevices]);

  // Live axes/buttons are only streamed while this pop-up is open.
  useEffect(() => {
    if (!selectedName) return;
    api.joystickWatch(true, selectedName).catch(() => undefined);
    return () => {
      api.joystickWatch(false, selectedName).catch(() => undefined);
    };
  }, [selectedName]);

  // Edits apply live while running: debounced, and only when the config really differs from what the backend has.
  const sentJson = useRef(running ? effectiveJson : "");
  useEffect(() => {
    if (!running) return;
    if (sentJson.current === effectiveJson) return;
    const timer = setTimeout(() => {
      sentJson.current = effectiveJson;
      api.joystickUpdate(effective).catch((error) => notify(String(error), false));
    }, 150);
    return () => clearTimeout(timer);
  }, [running, effective, effectiveJson, notify]);

  // Escape cancels a Detect in progress first, and only then closes the pop-up.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      if (detect) {
        setDetect(null);
        setHint("");
      } else {
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [detect, onClose]);

  // Detect gives up after DETECT_MS.
  useEffect(() => {
    if (!detect) return;
    const timer = setTimeout(() => {
      setDetect(null);
      setHint("Nothing detected. Press Detect and try again.");
    }, DETECT_MS);
    return () => clearTimeout(timer);
  }, [detect]);

  // Each live update is compared with the snapshot taken when Detect was pressed.
  useEffect(() => {
    if (!detect) return;
    if (detect.kind === "axis") {
      let best: { code: number; score: number } | null = null;
      for (const axis of state.axes) {
        let range = axisRanges.current[axis.code];
        if (!range) {
          range = { min: axis.value, max: axis.value, unknown: true };
          axisRanges.current[axis.code] = range;
        } else {
          range.min = Math.min(range.min, axis.value);
          range.max = Math.max(range.max, axis.value);
        }
        // An axis that was silent until now has just moved from a rest we never saw: a far-off value counts too.
        const score = Math.max(range.max - range.min, range.unknown ? Math.abs(axis.value) * 0.6 : 0);
        if (score >= AXIS_DETECT_SPAN && (!best || score > best.score)) best = { code: axis.code, score };
      }
      const [x, y] = state.pov;
      const hat = x !== detect.pov[0] || y !== detect.pov[1] ? (y !== detect.pov[1] ? "hatUpDown" : "hatLeftRight") : null;
      const source = best ? ({ type: "axis", code: best.code } as const) : hat ? ({ type: hat } as const) : null;
      if (!source) return;
      editChannel(detect.channel, (channel) => ({ ...channel, source }));
      setHint(`RC ${detect.channel + 1}: ${source.type === "axis" ? axisName(source.code, axisCodes) : source.type === "hatUpDown" ? "hat up/down" : "hat left/right"} detected.`);
      setDetect(null);
    } else {
      const fresh = state.buttons.find((code) => !detect.pressed.includes(code));
      if (fresh === undefined) return;
      editButton(detect.slot, (button) => ({ ...button, button: fresh }));
      setHint(`But ${detect.slot + 1}: ${buttonName(fresh, buttonCodes)} detected.`);
      setDetect(null);
    }
  }, [state.axes, state.buttons, state.pov, detect, editChannel, editButton, axisCodes, buttonCodes]);

  function detectAxis(channel: number) {
    if (detect?.kind === "axis" && detect.channel === channel) {
      setDetect(null);
      setHint("");
      return;
    }
    if (!selectedName) return;
    axisRanges.current = Object.fromEntries(state.axes.map((a) => [a.code, { min: a.value, max: a.value, unknown: false }]));
    setDetect({ kind: "axis", channel, pov: [...state.pov] });
    setHint(`RC ${channel + 1}: move the axis (or press the hat) you want to use, within 10 s.`);
  }

  function detectButton(slot: number) {
    if (detect?.kind === "button" && detect.slot === slot) {
      setDetect(null);
      setHint("");
      return;
    }
    if (!selectedName) return;
    setDetect({ kind: "button", slot, pressed: [...state.buttons] });
    setHint(`But ${slot + 1}: press the button you want to use, within 10 s.`);
  }

  function chooseDevice(name: string) {
    setDeviceName(name || null);
    saveSetting("joystick.device", name || null);
    setDetect(null);
  }

  async function enable() {
    setBusy(true);
    try {
      await api.joystickStart(effective);
      sentJson.current = effectiveJson;
      if (selectedName) saveSetting("joystick.device", selectedName);
    } catch (error) {
      notify(String(error), false);
    } finally {
      setBusy(false);
    }
  }

  async function disable() {
    setBusy(true);
    try {
      await api.joystickStop();
    } catch (error) {
      notify(String(error), false);
    } finally {
      setBusy(false);
    }
  }

  function save() {
    saveSetting(configKey(vehicleType), config);
    if (selectedName) saveSetting("joystick.device", selectedName);
    setSavedPrint(fingerprint(config));
    notify(`Joystick settings saved for ${vehicleType}`, true);
  }

  async function exportProfile() {
    try {
      const path = await api.joystickSaveProfile(JSON.stringify(effective, null, 2));
      if (path) notify(`Joystick profile saved to ${path}`, true);
    } catch (error) {
      notify(String(error), false);
    }
  }

  async function importProfile() {
    try {
      const text = await api.joystickLoadProfile();
      if (text === null) return;
      const parsed = parseJoystickProfile(text, vehicleType);
      if (!parsed) {
        notify("That file is not a joystick profile", false);
        return;
      }
      // The device is chosen on this PC, so the file's device name is ignored.
      setConfig({ ...parsed, device: selectedName });
      notify("Joystick profile imported", true);
    } catch (error) {
      notify(String(error), false);
    }
  }

  // Nothing saved yet counts as saved when the mapping is still the untouched default.
  const dirty = (savedPrint ?? fingerprint(defaultJoystickConfig(vehicleType))) !== fingerprint(config);

  // Raw stick position as a dimmed preview while not running, so the bars and Detect give feedback during setup.
  function previewPwm(channel: JoystickConfig["channels"][number]): number {
    const sign = channel.reverse ? -1 : 1;
    const source = channel.source;
    if (source.type === "axis") {
      const value = state.axes.find((a) => a.code === source.code)?.value;
      return value === undefined ? 0 : 1500 + sign * 500 * value;
    }
    if (source.type === "hatUpDown") return 1500 + sign * 500 * state.pov[1];
    if (source.type === "hatLeftRight") return 1500 + sign * 500 * state.pov[0];
    return 0;
  }

  return (
    <div className="modal-back" onMouseDown={onClose}>
      <div className="modal joystick" role="dialog" aria-modal="true" aria-label="Joystick setup" onMouseDown={(event) => event.stopPropagation()}>
        <div className="joy-top">
          <h3>Joystick</h3>
          <select aria-label="Joystick device" value={selectedName ?? ""} onChange={(event) => chooseDevice(event.target.value)}>
            {devices.length === 0 && <option value="">No joystick found</option>}
            {devices.map((d) => (
              <option key={d.name} value={d.name}>
                {d.name}
              </option>
            ))}
          </select>
          <button aria-label="Refresh joystick list" title="Refresh the joystick list" onClick={() => refreshDevices().catch(() => undefined)}>
            <Icon name="refresh" />
            Refresh
          </button>
          {running ? (
            <button className="danger" disabled={busy} onClick={disable}>
              <Icon name="stop" />
              Disable
            </button>
          ) : (
            <button className="primary" disabled={busy || !connected || !selectedName} onClick={enable}>
              <Icon name="play" />
              Enable
            </button>
          )}
          <button onClick={save}>
            <Icon name="save" />
            Save
          </button>
          <label className="toggle">
            <input type="checkbox" checked={config.elevons} onChange={(event) => setConfig({ ...config, elevons: event.target.checked })} />
            Elevons
          </label>
          <label className="toggle" title="Send MANUAL_CONTROL instead of RC_CHANNELS_OVERRIDE">
            <input type="checkbox" checked={config.manualControl} onChange={(event) => setConfig({ ...config, manualControl: event.target.checked })} />
            Manual Control
          </label>
          <button onClick={exportProfile}>
            <Icon name="upload" />
            Export
          </button>
          <button onClick={importProfile}>
            <Icon name="download" />
            Import
          </button>
          <span className="dim joy-profile">
            Profile: {vehicleType}
            {dirty ? " (unsaved changes)" : ""}
          </span>
          <button className="joy-close" aria-label="Close joystick setup" onClick={onClose}>
            <Icon name="close" />
            Close
          </button>
        </div>

        <p className={`joy-status ${running ? (state.stale ? "warn-text" : "ok-text") : "dim"}`} role="status">
          {running && state.stale
            ? `${state.message || "Input lost"}: the override is released until the joystick answers again.`
            : state.message ||
              (!connected ? "Connect to a vehicle to enable the joystick." : !selectedName ? "Plug in a joystick, then press Refresh." : "Joystick is off.")}
          {hint ? `  ${hint}` : ""}
        </p>

        <section className="joy-live" aria-label="Live input">
          <div className="joy-live-axes">
            {axisCodes.map((code) => {
              const value = state.axes.find((a) => a.code === code)?.value;
              return (
                <div key={code} className="joy-axis" title="Live value of this axis (-1 to 1). It shows up after the first move.">
                  <span>{axisName(code, axisCodes)}</span>
                  <div className="joy-axbar">
                    {value !== undefined && (
                      <div className="joy-axfill" style={{ left: `${value < 0 ? 50 + value * 50 : 50}%`, width: `${Math.abs(value) * 50}%` }} />
                    )}
                  </div>
                  <span className="mono">{value === undefined ? "—" : value.toFixed(2)}</span>
                </div>
              );
            })}
          </div>
          <div className="joy-live-buttons">
            {buttonCodes.map((code) => (
              <span key={code} className={state.buttons.includes(code) ? "joy-chip on" : "joy-chip"}>
                {buttonName(code, buttonCodes).replace("Button ", "")}
              </span>
            ))}
            {state.pov[0] !== 0 || state.pov[1] !== 0 ? <span className="joy-chip on">hat {state.pov[0]},{state.pov[1]}</span> : null}
          </div>
          <p className="dim joy-live-hint">
            {selectedName
              ? "Move the sticks and press buttons: the bars and numbers show what the app receives."
              : "No joystick found."}
          </p>
        </section>

        <div className="joy-body">
          <section className="joy-col" aria-label="Channels">
            <div className="joy-row joy-channel joy-head">
              <span>RC</span>
              <span>Source</span>
              <span />
              <span>Output</span>
              <span>Expo</span>
              <span title="Reverse">Rev</span>
            </div>
            {config.channels.map((channel, i) => {
              const live = running && state.channels[i] !== undefined;
              return (
                <ChannelRow
                  key={i}
                  index={i}
                  channel={channel}
                  axisCodes={axisCodes}
                  pwm={live ? state.channels[i] : previewPwm(channel)}
                  preview={!live}
                  detecting={detect?.kind === "axis" && detect.channel === i}
                  onChange={(next) => editChannel(i, () => next)}
                  onDetect={() => detectAxis(i)}
                />
              );
            })}
          </section>
          <section className="joy-col" aria-label="Buttons">
            <div className="joy-row joy-button joy-head">
              <span>But</span>
              <span>Physical</span>
              <span />
              <span />
              <span>Action</span>
            </div>
            {config.buttons.map((button, i) => (
              <ButtonRow
                key={i}
                index={i}
                button={button}
                buttonCodes={buttonCodes}
                pressed={button.button !== null && state.buttons.includes(button.button)}
                modes={telemetry.availableModes}
                vehicleType={vehicleType}
                detecting={detect?.kind === "button" && detect.slot === i}
                onChange={(next) => editButton(i, () => next)}
                onDetect={() => detectButton(i)}
              />
            ))}
          </section>
        </div>
      </div>
    </div>
  );
}
