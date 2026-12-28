/**
 * The Simulation page while the simulator runs: status bar (Stop, Restart, Flight Data), failure tiles, and the
 * simulation controls applied live as `SIM_*` parameters. Controls the running firmware lacks are disabled.
 */
import { useEffect, useRef, useState } from "react";
import { api } from "../../api";
import type { LinkInfo, SitlCatalog, SitlControl, SitlFailure, SitlFrame, SitlStatus } from "../../types";
import { ControlInput } from "./ControlInput";
import { FrameDiagram } from "./FrameDiagram";
import { GROUPS } from "./groups";
import { Icon } from "../../icons/Icon";

type Props = {
  catalog: SitlCatalog;
  status: SitlStatus;
  /** The app's link: the controls only act while it is the simulator's connection. */
  link: LinkInfo;
  busy: boolean;
  notify: (text: string, ok: boolean) => void;
  onStop: () => void;
  onRestart: () => void;
  onFlightData: () => void;
};

const THRUST_PARAM = "SIM_ENGINE_MUL";

function uptime(startedMs: number | null, now: number): string {
  if (startedMs === null) return "—";
  const s = Math.max(0, Math.floor((now - startedMs) / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  return `${h > 0 ? `${h}:` : ""}${String(m).padStart(h > 0 ? 2 : 1, "0")}:${String(s % 60).padStart(2, "0")}`;
}

/** The parameter a control writes on this firmware, if it has one. */
export function controlParam(control: SitlControl, available: string[]): string | undefined {
  return control.params.find((p) => available.includes(p));
}

function failureUsable(failure: SitlFailure, available: string[]): boolean {
  return failure.variants.some((v) => [...v.on, ...v.off].every(([name]) => available.includes(name)));
}

const STATE_LABEL: Record<SitlStatus["state"], string> = {
  idle: "Stopped",
  downloading: "Downloading",
  starting: "Starting",
  connecting: "Connecting",
  running: "Running",
  stopping: "Stopping",
  exited: "Exited",
};

export function RunPanel({ catalog, status, link, busy, notify, onStop, onRestart, onFlightData }: Props) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  // The status names the frame by its label (the mock by its SITL name).
  const frame = catalog.frames.find((f) => f.label === status.frame || f.name === status.frame) ?? null;
  const attached = link.state === "connected" && status.link !== null && link.description === status.link;
  const running = status.state === "running";
  // Controls write to the link's vehicle: only while that is still the simulator.
  const live: SitlStatus = attached ? status : { ...status, state: running ? "connecting" : status.state };
  const [reconnecting, setReconnecting] = useState(false);

  async function reconnect() {
    setReconnecting(true);
    try {
      await api.sitlReconnect();
      notify("Reconnected to the simulator", true);
    } catch (error) {
      notify(`Reconnect: ${String(error)}`, false);
    } finally {
      setReconnecting(false);
    }
  }

  return (
    <div className="sim-run">
      <section className="panel sim-runbar">
        {frame && <FrameDiagram motors={frame.motors} size={64} compact />}
        <div className="sim-runinfo">
          <div className="sim-runtitle">
            <span className={`sim-state ${status.state}`}>
              <i />
              {STATE_LABEL[status.state]}
            </span>
            <strong>{frame?.label ?? status.frame}</strong>
            {status.model && <span className="badge">{status.model}</span>}
          </div>
          <div className="dim">
            Firmware {status.build ?? "—"} · TCP 127.0.0.1:{status.port} · PID {status.pid ?? "—"} · Uptime {uptime(status.startedMs, now)}
          </div>
        </div>
        <span className="spacer" />
        <button onClick={onFlightData} disabled={!running || !attached}>
          <Icon name="flight-data" />
          Flight Data
        </button>
        <button onClick={onRestart} disabled={busy} title="Stop and start again with the same setup">
          <Icon name="reboot" />
          Restart
        </button>
        <button className="danger" onClick={onStop} disabled={busy && status.state === "stopping"}>
          <Icon name="stop" />
          Stop simulation
        </button>
      </section>

      {running && !attached && (
        <div className="warn-banner sim-detached">
          The simulator is still running, but the link is no longer connected to it, so the controls below are off.
          <button className="primary" onClick={() => void reconnect()} disabled={reconnecting || link.state === "connecting"}>
            <Icon name="connect" />
            {reconnecting ? "Reconnecting…" : "Reconnect"}
          </button>
        </div>
      )}

      {running && attached && status.available.length === 0 && (
        <div className="warn-banner">Reading the simulator's parameters… the controls unlock once they arrive.</div>
      )}

      <div className="sim-run-grid">
        <FailuresPanel catalog={catalog} status={live} frame={frame} notify={notify} />
        <LiveControls catalog={catalog} status={live} notify={notify} />
      </div>
    </div>
  );
}

function FailuresPanel({ catalog, status, frame, notify }: { catalog: SitlCatalog; status: SitlStatus; frame: SitlFrame | null; notify: Props["notify"] }) {
  const [pending, setPending] = useState<string | null>(null);
  const running = status.state === "running";
  const active = new Map(status.failures.map((f) => [f.id, f.value]));
  const toggles = catalog.failures.filter((f) => f.kind === "toggle");
  const kicks = catalog.failures.filter((f) => f.kind === "kick");
  const motor = catalog.failures.find((f) => f.kind === "motors");

  async function run(id: string, call: () => Promise<void>, done?: string) {
    setPending(id);
    try {
      await call();
      if (done) notify(done, true);
    } catch (error) {
      notify(String(error), false);
    } finally {
      setPending(null);
    }
  }

  return (
    <section className="panel sim-failures">
      <header>
        <h2>Failures</h2>
        <button onClick={() => run("clear", () => api.sitlClearFailures(), "All failures cleared")} disabled={!running || status.failures.length === 0 || pending !== null}>
          <Icon name="clear" />
          Clear all
        </button>
      </header>
      <div className="sim-failures-body">
        {motor && frame && (
          <MotorFailure failure={motor} frame={frame} status={status} pending={pending !== null} run={run} />
        )}
        <div className="sim-tiles">
          {toggles.map((f) => {
            const usable = failureUsable(f, status.available);
            const on = active.has(f.id);
            return (
              <button
                key={f.id}
                className={`sim-tile ${on ? "on" : ""}`}
                disabled={!running || !usable || pending !== null}
                aria-pressed={on}
                title={usable ? f.description : `Not in this firmware (${f.variants[0].on.map(([n]) => n).join(", ")})`}
                onClick={() => run(f.id, () => api.sitlSetFailure(f.id, !on, null), `${f.label} ${on ? "cleared" : "started"}`)}
              >
                <strong>{f.label}</strong>
                <span>{usable ? f.description : "Not in this firmware"}</span>
                <em>{on ? "ACTIVE" : pending === f.id ? "…" : "Off"}</em>
              </button>
            );
          })}
        </div>
        {kicks.length > 0 && (
          <div className="sim-kicks">
            <span className="dim">Disturbance</span>
            {kicks.map((f) => {
              const usable = failureUsable(f, status.available);
              return (
                <button
                  key={f.id}
                  disabled={!running || !usable || pending !== null}
                  title={usable ? f.description : "Not in this firmware"}
                  onClick={() => run(f.id, () => api.sitlSetFailure(f.id, true, null), `${f.label} applied`)}
                >
                  {f.label}
                </button>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}

function MotorFailure({
  failure,
  frame,
  status,
  pending,
  run,
}: {
  failure: SitlFailure;
  frame: SitlFrame;
  status: SitlStatus;
  pending: boolean;
  run: (id: string, call: () => Promise<void>, done?: string) => Promise<void>;
}) {
  const [selected, setSelected] = useState<number[]>([1]);
  const [thrust, setThrust] = useState<number | null>(null);
  const running = status.state === "running";
  const usable = failureUsable(failure, status.available);
  const activeMask = status.failures.find((f) => f.id === failure.id)?.value ?? 0;
  const failed = frame.motors.map((m) => m.number).filter((n) => (activeMask & (1 << (n - 1))) !== 0);
  const hasThrust = status.available.includes(THRUST_PARAM);
  const liveThrust = status.values[THRUST_PARAM] ?? 0;
  const shownThrust = thrust ?? liveThrust;
  const mask = selected.reduce((m, n) => m | (1 << (n - 1)), 0);

  function toggle(n: number) {
    setSelected((list) => (list.includes(n) ? list.filter((x) => x !== n) : [...list, n].sort((a, b) => a - b)));
  }

  return (
    <div className={`sim-motor ${failed.length > 0 ? "on" : ""}`}>
      <FrameDiagram motors={frame.motors} size={150} selected={selected} failed={failed} onToggle={usable && running ? toggle : undefined} />
      <div className="sim-motor-side">
        <strong>{failure.label}</strong>
        <span className="dim">{usable ? "Click motors on the diagram, then fail them." : "Not in this firmware (SIM_ENGINE_FAIL)"}</span>
        <div className="dim">
          Selected: <span className="mono">{selected.length ? selected.join(", ") : "none"}</span>
          {failed.length > 0 && (
            <>
              {" "}
              · Failed: <span className="mono err-text">{failed.join(", ")}</span>
            </>
          )}
        </div>
        <label className="sim-thrust" title={hasThrust ? "Thrust left on a failed motor (SIM_ENGINE_MUL)" : "Not in this firmware (SIM_ENGINE_MUL)"}>
          Remaining thrust
          <input
            type="range"
            min={0}
            max={1}
            step={0.05}
            value={shownThrust}
            disabled={!running || !hasThrust}
            onChange={(e) => setThrust(Number(e.target.value))}
            onPointerUp={() => thrust !== null && void run("thrust", () => api.sitlSetParam(THRUST_PARAM, thrust).then(() => setThrust(null)))}
            onKeyUp={() => thrust !== null && void run("thrust", () => api.sitlSetParam(THRUST_PARAM, thrust).then(() => setThrust(null)))}
          />
          <span className="mono">{Math.round(shownThrust * 100)}%</span>
        </label>
        <div className="row">
          <button
            className="danger"
            disabled={!running || !usable || pending || selected.length === 0}
            onClick={() => run(failure.id, () => api.sitlSetFailure(failure.id, true, mask), `Motor ${selected.join(", ")} failed`)}
          >
            <Icon name="warning" />
            Fail selected
          </button>
          <button
            disabled={!running || !usable || pending || failed.length === 0}
            onClick={() => run(failure.id, () => api.sitlSetFailure(failure.id, false, null), "Motors restored")}
          >
            <Icon name="undo" />
            Restore motors
          </button>
        </div>
      </div>
    </div>
  );
}

function LiveControls({ catalog, status, notify }: { catalog: SitlCatalog; status: SitlStatus; notify: Props["notify"] }) {
  const [drafts, setDrafts] = useState<Record<string, number>>({});
  const [advanced, setAdvanced] = useState(false);
  const timers = useRef(new Map<string, number>());
  const running = status.state === "running";

  useEffect(() => {
    const pending = timers.current;
    return () => pending.forEach((t) => window.clearTimeout(t));
  }, []);

  function change(control: SitlControl, value: number) {
    setDrafts((d) => ({ ...d, [control.id]: value }));
    const old = timers.current.get(control.id);
    if (old) window.clearTimeout(old);
    // Sliders fire on every pixel: send the value once the user pauses.
    timers.current.set(
      control.id,
      window.setTimeout(() => {
        timers.current.delete(control.id);
        api
          .sitlSetControl(control.id, value)
          .catch((error) => notify(`${control.label}: ${String(error)}`, false))
          .finally(() =>
            setDrafts((d) => {
              if (d[control.id] !== value) return d;
              const next = { ...d };
              delete next[control.id];
              return next;
            }),
          );
      }, 300),
    );
  }

  const shown = catalog.controls.filter((c) => (advanced || !c.advanced) && (c.group !== "model" || controlParam(c, status.available)));
  return (
    <section className="panel sim-live">
      <header>
        <h2>Simulation (live)</h2>
        <label className="toggle">
          <input type="checkbox" checked={advanced} onChange={(e) => setAdvanced(e.target.checked)} /> Advanced
        </label>
      </header>
      <div className="sim-groups">
        {GROUPS.map(({ id, label }) => {
          const list = shown.filter((c) => c.group === id);
          if (list.length === 0) return null;
          return (
            <div key={id} className="sim-group">
              <h3>{label}</h3>
              {list.map((control) => {
                const param = controlParam(control, status.available);
                const live = param !== undefined ? status.values[param] : undefined;
                const value = drafts[control.id] ?? live ?? control.default;
                return (
                  <ControlInput
                    key={control.id}
                    control={control}
                    value={value}
                    disabled={!running || param === undefined}
                    reason={param === undefined && status.available.length > 0 ? `Not in this firmware (${control.params.join(" / ")})` : undefined}
                    changed={live !== undefined && Math.abs(live - control.default) > 1e-6}
                    onChange={(v) => change(control, v)}
                  />
                );
              })}
            </div>
          );
        })}
      </div>
    </section>
  );
}
