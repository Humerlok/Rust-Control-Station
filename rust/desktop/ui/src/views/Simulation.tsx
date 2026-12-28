/**
 * Simulation page: sets up and runs ArduPilot SITL (Copter). Before start: firmware (official build or own
 * executable), frame, optional model `.json` and `.param` from the user's PC (only paths are remembered), takeoff
 * point and simulation settings. Start downloads if needed, launches, connects the link and opens Flight Data;
 * while running the page holds the live controls and the failures (components/sim/RunPanel).
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "../api";
import { ControlInput } from "../components/sim/ControlInput";
import { FrameDiagram } from "../components/sim/FrameDiagram";
import { FRAME_GROUPS, GROUPS } from "../components/sim/groups";
import { HomeMap } from "../components/sim/HomeMap";
import { LogConsole } from "../components/sim/LogConsole";
import { RunPanel } from "../components/sim/RunPanel";
import { loadSetting, saveSetting } from "../storage";
import type { LinkInfo, SitlBinary, SitlCatalog, SitlHome, SitlModel, SitlStartRequest } from "../types";
import type { SitlLive } from "../useSitl";
import { Icon } from "../icons/Icon";
import "../sim.css";

type Props = {
  sitl: SitlLive;
  link: LinkInfo;
  notify: (text: string, ok: boolean) => void;
  /** Opens Flight Data (after a start). */
  onFlightData: () => void;
};

type Location = SitlHome & { name: string };

/** ArduPilot's own default SITL location (Canberra Model Aircraft Club). */
const CMAC: Location = { name: "CMAC (ArduPilot default)", lat: -35.363261, lon: 149.16523, alt: 584, heading: 353 };
const RECENT_MAX = 8;
const fileName = (path: string) => path.split(/[\\/]/).pop() || path;
const SPEEDUP = "speedup";

function usePersisted<T>(key: string, fallback: T): [T, (value: T | ((old: T) => T)) => void] {
  const [value, setValue] = useState<T>(() => loadSetting(key, fallback));
  useEffect(() => saveSetting(key, value), [key, value]);
  return [value, setValue];
}

export function Simulation({ sitl, link, notify, onFlightData }: Props) {
  const { status, log, clearLog } = sitl;
  const [catalog, setCatalog] = useState<SitlCatalog | null>(null);
  const [catalogBusy, setCatalogBusy] = useState(false);
  const [binary, setBinary] = usePersisted<SitlBinary | null>("sitl.binary", null);
  const [frameName, setFrameName] = usePersisted("sitl.frame", "x");
  const [modelPath, setModelPath] = usePersisted<string | null>("sitl.model", null);
  const [recentModels, setRecentModels] = usePersisted<string[]>("sitl.recentModels", []);
  // The parameter file chosen for each model ("" = no model).
  const [paramFor, setParamFor] = usePersisted<Record<string, string>>("sitl.paramFor", {});
  const [home, setHome] = usePersisted<SitlHome>("sitl.home", { lat: CMAC.lat, lon: CMAC.lon, alt: CMAC.alt, heading: CMAC.heading });
  const [locations, setLocations] = usePersisted<Location[]>("sitl.locations", []);
  const [settings, setSettings] = usePersisted<Record<string, number>>("sitl.settings", {});
  const [lastStart, setLastStart] = usePersisted<SitlStartRequest | null>("sitl.lastStart", null);
  const [wipe, setWipe] = useState(true);
  const [model, setModel] = useState<SitlModel | null>(null);
  const [modelError, setModelError] = useState<string | null>(null);
  const [advanced, setAdvanced] = useState(false);
  const [recenter, setRecenter] = useState(0);
  const [starting, setStarting] = useState(false);
  // Name typed for "Save location"; null while the field is closed.
  const [naming, setNaming] = useState<string | null>(null);

  const loadCatalog = useCallback(
    (refresh: boolean) => {
      setCatalogBusy(true);
      api
        .sitlCatalog(refresh)
        .then(setCatalog)
        .catch((error) => notify(`Simulator: ${String(error)}`, false))
        .finally(() => setCatalogBusy(false));
    },
    [notify],
  );
  useEffect(() => loadCatalog(false), [loadCatalog]);

  const frame = catalog?.frames.find((f) => f.name === frameName) ?? catalog?.frames[0] ?? null;
  const paramPath = paramFor[modelPath ?? ""] ?? null;
  const builds = catalog?.builds ?? [];
  // Without a choice yet, the first build (Stable) is used.
  const chosen: SitlBinary | null = binary ?? (builds[0] ? { type: "build", id: builds[0].id } : null);
  const chosenBuild = chosen?.type === "build" ? builds.find((b) => b.id === chosen.id) : undefined;

  // Read the model again when it or the frame changes (motor count check).
  useEffect(() => {
    setModel(null);
    setModelError(null);
    if (!modelPath) return;
    let alive = true;
    api
      .sitlInspectModel(modelPath, frame?.name ?? null)
      .then((m) => alive && setModel(m))
      .catch((error) => alive && setModelError(String(error)));
    return () => {
      alive = false;
    };
  }, [modelPath, frame?.name]);

  // A different vehicle starts from clean parameters; the same one keeps what was tuned last time.
  useEffect(() => {
    const same = lastStart !== null && lastStart.frame === frame?.name && lastStart.modelPath === modelPath && lastStart.paramPath === paramPath;
    setWipe(!same);
  }, [frame?.name, modelPath, paramPath, lastStart]);

  const controls = useMemo(() => (catalog?.controls ?? []).filter((c) => c.group !== "model"), [catalog]);
  const valueOf = (id: string) => settings[id] ?? controls.find((c) => c.id === id)?.default ?? 0;

  const active = ["downloading", "starting", "connecting", "running", "stopping"].includes(status.state);
  const blocked = !catalog
    ? "Loading…"
    : !chosen
      ? catalog.platform === "unsupported"
        ? "No official SITL for this computer: choose your own executable."
        : "Choose a firmware."
      : !frame
        ? "Choose a frame."
        : model && model.errors.length > 0
          ? "The model has errors (see the Model card)."
          : modelError
            ? "The model file cannot be read."
            : null;

  function addRecent(path: string) {
    setRecentModels((list) => [path, ...list.filter((p) => p !== path)].slice(0, RECENT_MAX));
  }

  async function pickModel() {
    const path = await api.sitlPickFile("model").catch((error) => {
      notify(String(error), false);
      return null;
    });
    if (!path) return;
    setModelPath(path);
    addRecent(path);
  }

  async function pickParams() {
    const path = await api.sitlPickFile("params").catch((error) => {
      notify(String(error), false);
      return null;
    });
    if (path) setParamFor((map) => ({ ...map, [modelPath ?? ""]: path }));
  }

  async function pickBinary() {
    const path = await api.sitlPickFile("binary").catch((error) => {
      notify(String(error), false);
      return null;
    });
    if (path) setBinary({ type: "custom", path });
  }

  async function download(force: boolean) {
    if (!chosenBuild) return;
    try {
      await api.sitlPrepare(chosenBuild.id, force);
      notify(`${chosenBuild.label} downloaded`, true);
      loadCatalog(false);
    } catch (error) {
      notify(`Download failed: ${String(error)}`, false);
    }
  }

  function buildRequest(): SitlStartRequest | null {
    if (!chosen || !frame) return null;
    const changed = Object.fromEntries(
      controls.filter((c) => c.id !== SPEEDUP && settings[c.id] !== undefined && settings[c.id] !== c.default).map((c) => [c.id, settings[c.id]]),
    );
    const { lat, lon, alt, heading } = home;
    return { binary: chosen, frame: frame.name, modelPath, paramPath, home: { lat, lon, alt, heading }, speedup: valueOf(SPEEDUP), wipe, settings: changed };
  }

  async function start(request: SitlStartRequest | null) {
    if (!request) return;
    setStarting(true);
    try {
      await api.sitlStart(request);
      setLastStart({ ...request, wipe: false });
      notify("Simulator connected", true);
      onFlightData();
      loadCatalog(false);
    } catch (error) {
      notify(`Simulator: ${String(error)}`, false);
    } finally {
      setStarting(false);
    }
  }

  async function stop() {
    try {
      await api.sitlStop();
    } catch (error) {
      notify(String(error), false);
    }
  }

  function saveLocation() {
    const name = (naming ?? "").trim();
    if (!name) return;
    const { lat, lon, alt, heading } = home;
    setLocations((list) => [...list.filter((l) => l.name !== name), { name, lat, lon, alt, heading }]);
    setNaming(null);
  }

  function goTo(l: Location) {
    setHome({ lat: l.lat, lon: l.lon, alt: l.alt, heading: l.heading });
    setRecenter((n) => n + 1);
  }

  if (!catalog) {
    return (
      <div className="sim-view">
        <p className="empty dim">{catalogBusy ? "Loading the simulator…" : "The simulator could not be loaded."}</p>
      </div>
    );
  }

  if (active && status.state !== "downloading" && !(starting && status.state !== "running")) {
    return (
      <div className="sim-view">
        <RunPanel
          catalog={catalog}
          status={status}
          link={link}
          busy={starting}
          notify={notify}
          onStop={stop}
          onRestart={() => void start(lastStart ? { ...lastStart, wipe: false } : buildRequest())}
          onFlightData={onFlightData}
        />
        <LogConsole lines={log} open onClear={clearLog} />
      </div>
    );
  }

  const download_ = status.state === "downloading" ? status.download : null;
  const downloadPct = download_?.total ? Math.round(((download_.index - 1 + download_.done / download_.total) / download_.count) * 100) : null;
  const allLocations = [CMAC, ...locations];

  return (
    <div className="sim-view">
      {status.state === "exited" && (
        <div className="sim-exited">
          <strong>The simulator stopped{status.exitCode !== null ? ` (exit code ${status.exitCode})` : ""}.</strong>
          {status.error && <pre className="mono">{status.error}</pre>}
        </div>
      )}
      {(starting || status.state === "starting" || status.state === "connecting") && (
        <div className="sim-starting">
          <span className="spinner" /> {status.state === "connecting" ? "Connecting to the simulator…" : "Starting the simulator…"}
        </div>
      )}

      <div className="sim-setup">
        <div className="sim-col">
          <section className="panel sim-card">
            <header>
              <h2>Firmware</h2>
              <button onClick={() => loadCatalog(true)} disabled={catalogBusy} title="Read the list of builds again from firmware.ardupilot.org">
                <Icon name="refresh" />
                {catalogBusy ? "Refreshing…" : "Refresh"}
              </button>
            </header>
            <div className="sim-card-body">
              {catalog.platform === "windows" ? (
                <div className="segmented" role="group" aria-label="Firmware channel">
                  {builds.map((b) => (
                    <button key={b.id} className={chosen?.type === "build" && chosen.id === b.id ? "active" : ""} onClick={() => setBinary({ type: "build", id: b.id })}>
                      {b.label}
                    </button>
                  ))}
                  <button className={chosen?.type === "custom" ? "active" : ""} onClick={() => void pickBinary()}>
                    Own executable…
                  </button>
                </div>
              ) : (
                <div className="row">
                  <select
                    value={chosen?.type === "build" ? chosen.id : "custom"}
                    onChange={(e) => (e.target.value === "custom" ? void pickBinary() : setBinary({ type: "build", id: e.target.value }))}
                  >
                    {builds.map((b) => (
                      <option key={b.id} value={b.id}>
                        {b.label}
                        {b.cached ? " ✓" : ""}
                      </option>
                    ))}
                    <option value="custom">Own executable…</option>
                  </select>
                </div>
              )}
              {chosen?.type === "custom" && (
                <div className="sim-file">
                  <span className="mono ellipsis" title={chosen.path}>
                    {chosen.path}
                  </span>
                  <button onClick={() => void pickBinary()}>
                    <Icon name="edit" />
                    Change…
                  </button>
                </div>
              )}
              {chosenBuild && (
                <div className="sim-build-state">
                  {chosenBuild.cached ? (
                    <>
                      <span className="badge ok">Downloaded</span>
                      <button onClick={() => void download(true)} disabled={active} title="Download this build again (picks up a newer one)">
                        <Icon name="refresh" />
                        Update
                      </button>
                    </>
                  ) : (
                    <>
                      <span className="badge warn">Not downloaded</span>
                      <span className="dim">{chosenBuild.files.length} file{chosenBuild.files.length > 1 ? "s" : ""}, downloaded on start</span>
                      <button onClick={() => void download(false)} disabled={active}>
                        <Icon name="download" />
                        Download now
                      </button>
                    </>
                  )}
                </div>
              )}
              {download_ && (
                <div className="progress">
                  <div style={{ width: `${downloadPct ?? 0}%` }} />
                  <span>
                    {download_.file} ({download_.index}/{download_.count}){downloadPct !== null ? ` · ${downloadPct}%` : ""}
                  </span>
                </div>
              )}
              {catalog.error && <p className="warn-text status-line">{catalog.error}</p>}
              {catalog.platform === "windows" && <p className="dim status-line">Windows offers the Mission Planner SITL builds (Stable, Beta, Dev).</p>}
              {catalog.platform === "linuxArm" && (
                <p className="warn-text status-line" role="note">
                  ARM warning: the official Linux ARM simulators are 32-bit (armhf). They only start on computers that can run 32-bit ARM programs; many
                  64-bit ARM computers cannot (the Start fails with "Exec format error"). If that happens, there is no official 64-bit ARM build: choose your
                  own with "Own executable…".
                </p>
              )}
            </div>
          </section>

          <section className="panel sim-card">
            <header>
              <h2>Frame</h2>
              {frame && <span className="dim">{frame.motors.length} motors · -M {frame.name}</span>}
            </header>
            <div className="sim-card-body sim-frame-groups">
              {FRAME_GROUPS.map((group) => {
                const list = catalog.frames.filter((f) => f.group === group.id);
                if (list.length === 0) return null;
                return (
                  <div key={group.id} className="sim-frame-group">
                    <h3>{group.label}</h3>
                    <div className="sim-frames">
                      {list.map((f) => (
                        <button key={f.name} className={`sim-frame ${f.name === frame?.name ? "active" : ""}`} onClick={() => setFrameName(f.name)} title={f.description}>
                          <FrameDiagram motors={f.motors} size={64} compact />
                          <span>{f.label}</span>
                        </button>
                      ))}
                    </div>
                  </div>
                );
              })}
            </div>
          </section>

          <section className="panel sim-card">
            <header>
              <h2>Model</h2>
              <button onClick={() => void pickModel()}>
                <Icon name="plus" />
                Add model…
              </button>
            </header>
            <div className="sim-card-body sim-model">
              <div className="row">
                <select
                  value={modelPath ?? ""}
                  onChange={(e) => {
                    const next = e.target.value || null;
                    setModelPath(next);
                    if (next) addRecent(next);
                  }}
                >
                  <option value="">Built-in SITL model for the frame</option>
                  {recentModels.map((p) => (
                    <option key={p} value={p}>
                      {fileName(p)}
                    </option>
                  ))}
                </select>
                {modelPath && (
                  <button onClick={() => setRecentModels((list) => list.filter((p) => p !== modelPath))} title="Remove from this list (the file is not touched)">
                    <Icon name="trash" />
                    Forget
                  </button>
                )}
              </div>
              {modelPath && (
                <p className="mono dim ellipsis status-line" title={modelPath}>
                  {modelPath}
                </p>
              )}
              {modelError && <p className="err-text status-line">{modelError}</p>}
              {model && (
                <div className="sim-model-info">
                  {frame && <FrameDiagram motors={frame.motors} size={110} />}
                  <dl>
                    {model.fields.slice(0, 8).map((f) => (
                      <div key={f.key}>
                        <dt>{f.label}</dt>
                        <dd className="mono">{Number(f.value.toFixed(3))}</dd>
                      </div>
                    ))}
                    {model.momentInertia && (
                      <div>
                        <dt>Inertia</dt>
                        <dd className="mono">{model.momentInertia.map((v) => Number(v.toFixed(2))).join(" / ")}</dd>
                      </div>
                    )}
                  </dl>
                </div>
              )}
              {model?.errors.map((e) => (
                <p key={e} className="err-text status-line">
                  <Icon name="error" /> {e}
                </p>
              ))}
              {model?.warnings.map((w) => (
                <p key={w} className="warn-text status-line">
                  <Icon name="warning" /> {w}
                </p>
              ))}
              {model && model.ignored.length > 0 && (
                <p className="dim status-line" title="SITL reads only flat keys it knows; these are skipped">
                  Not used by SITL: <span className="mono">{model.ignored.join(", ")}</span>
                </p>
              )}
              <div className="sim-file">
                <span className="dim">Parameters</span>
                <span className="mono ellipsis" title={paramPath ?? undefined}>
                  {paramPath ? fileName(paramPath) : "frame defaults only"}
                </span>
                <button onClick={() => void pickParams()}>
                  <Icon name={paramPath ? "edit" : "plus"} />
                  {paramPath ? "Change…" : "Add .param…"}
                </button>
                {paramPath && (
                  <button
                    onClick={() =>
                      setParamFor((map) => {
                        const next = { ...map };
                        delete next[modelPath ?? ""];
                        return next;
                      })
                    }
                  >
                    <Icon name="trash" />
                    Remove
                  </button>
                )}
              </div>
              <label className="toggle" title="Start from the frame defaults and the files above, forgetting parameters saved by earlier runs">
                <input type="checkbox" checked={wipe} onChange={(e) => setWipe(e.target.checked)} /> Reset vehicle parameters on start
              </label>
            </div>
          </section>
        </div>

        <div className="sim-col">
          <section className="panel sim-card sim-location">
            <header>
              <h2>Takeoff location</h2>
              {naming === null ? (
                <button onClick={() => setNaming("")} title="Remember this point with a name">
                  <Icon name="set-wp" />
                  Save location…
                </button>
              ) : (
                <form
                  className="row"
                  onSubmit={(e) => {
                    e.preventDefault();
                    saveLocation();
                  }}
                >
                  <input autoFocus placeholder="Location name" value={naming} onChange={(e) => setNaming(e.target.value)} onKeyDown={(e) => e.key === "Escape" && setNaming(null)} />
                  <button type="submit" className="primary" disabled={naming.trim() === ""}>
                    <Icon name="save" />
                    Save
                  </button>
                  <button type="button" onClick={() => setNaming(null)}>
                    <Icon name="close" />
                    Cancel
                  </button>
                </form>
              )}
            </header>
            <HomeMap lat={home.lat} lon={home.lon} heading={home.heading} recenter={recenter} onPick={(lat, lon) => setHome((h) => ({ ...h, lat, lon }))} />
            <div className="sim-home-fields">
              <NumberField label="Latitude" value={home.lat} digits={7} min={-90} max={90} onChange={(lat) => setHome((h) => ({ ...h, lat }))} onCommit={() => setRecenter((n) => n + 1)} />
              <NumberField label="Longitude" value={home.lon} digits={7} min={-180} max={180} onChange={(lon) => setHome((h) => ({ ...h, lon }))} onCommit={() => setRecenter((n) => n + 1)} />
              <NumberField label="Altitude AMSL (m)" value={home.alt} digits={1} min={-500} max={9000} onChange={(alt) => setHome((h) => ({ ...h, alt }))} />
              <NumberField label="Heading (°)" value={home.heading} digits={0} min={0} max={359} onChange={(heading) => setHome((h) => ({ ...h, heading }))} />
            </div>
            <div className="sim-locations" aria-label="Saved locations">
              {allLocations.map((l) => {
                const here = Math.abs(l.lat - home.lat) < 1e-7 && Math.abs(l.lon - home.lon) < 1e-7;
                return (
                  <span key={l.name} className={`sim-chip ${here ? "active" : ""}`}>
                    <button onClick={() => goTo(l)} title={`${l.lat.toFixed(6)}, ${l.lon.toFixed(6)} · ${l.alt} m · ${l.heading}°`}>
                      {l.name}
                    </button>
                    {l.name !== CMAC.name && (
                      <button className="sim-chip-x" onClick={() => setLocations((list) => list.filter((x) => x.name !== l.name))} aria-label={`Forget ${l.name}`} title="Forget this location">
                        <Icon name="close" size={12} />
                      </button>
                    )}
                  </span>
                );
              })}
            </div>
          </section>

          <section className="panel sim-card">
            <header>
              <h2>Simulation settings</h2>
              <div className="row">
                <label className="toggle">
                  <input type="checkbox" checked={advanced} onChange={(e) => setAdvanced(e.target.checked)} /> Advanced
                </label>
                <button onClick={() => setSettings({})} disabled={Object.keys(settings).length === 0} title="Back to the SITL defaults">
                  <Icon name="undo" />
                  Reset
                </button>
              </div>
            </header>
            <div className="sim-groups">
              {GROUPS.map(({ id, label }) => {
                const list = controls.filter((c) => c.group === id && (advanced || !c.advanced));
                if (list.length === 0) return null;
                return (
                  <div key={id} className="sim-group">
                    <h3>{label}</h3>
                    {list.map((control) => (
                      <ControlInput
                        key={control.id}
                        control={control}
                        value={valueOf(control.id)}
                        changed={settings[control.id] !== undefined && settings[control.id] !== control.default}
                        onChange={(v) => setSettings((s) => ({ ...s, [control.id]: v }))}
                      />
                    ))}
                  </div>
                );
              })}
            </div>
            <p className="dim status-line sim-note">These apply from boot. Failures and live changes are on this page once the simulation runs.</p>
          </section>
        </div>
      </div>

      <div className="panel sim-startbar">
        <div className="sim-summary">
          <strong>{frame?.label ?? "—"}</strong>
          <span className="dim">
            {chosen?.type === "custom" ? fileName(chosen.path) : (chosenBuild?.label ?? "—")}
            {modelPath ? ` · ${fileName(modelPath)}` : ""}
            {paramPath ? ` · ${fileName(paramPath)}` : ""} · {home.lat.toFixed(5)}, {home.lon.toFixed(5)} · {valueOf(SPEEDUP)}x
          </span>
          {blocked && <span className="warn-text">{blocked}</span>}
        </div>
        <span className="spacer" />
        <button className="primary sim-start" disabled={blocked !== null || active || starting} onClick={() => void start(buildRequest())}>
          <Icon name="play" />
          {starting || active ? "Starting…" : "Start simulation"}
        </button>
      </div>

      {log.length > 0 && <LogConsole lines={log} open={status.state === "exited"} onClear={clearLog} />}
    </div>
  );
}

function NumberField({
  label,
  value,
  digits,
  min,
  max,
  onChange,
  onCommit,
}: {
  label: string;
  value: number;
  digits: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
  onCommit?: () => void;
}) {
  const [text, setText] = useState(value.toFixed(digits));
  const [editing, setEditing] = useState(false);
  useEffect(() => {
    if (!editing) setText(value.toFixed(digits));
  }, [value, digits, editing]);
  const parsed = Number(text);
  const valid = text.trim() !== "" && Number.isFinite(parsed) && parsed >= min && parsed <= max;
  return (
    <label className="field">
      {label}
      <input
        className={valid ? "" : "invalid"}
        value={text}
        inputMode="decimal"
        onFocus={() => setEditing(true)}
        onChange={(e) => {
          setText(e.target.value);
          const next = Number(e.target.value);
          if (e.target.value.trim() !== "" && Number.isFinite(next) && next >= min && next <= max) onChange(next);
        }}
        onBlur={() => {
          setEditing(false);
          onCommit?.();
        }}
        onKeyDown={(e) => e.key === "Enter" && (e.currentTarget as HTMLInputElement).blur()}
      />
    </label>
  );
}
