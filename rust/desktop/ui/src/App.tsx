/** App shell: top bar, navigation and all screens; owns live telemetry (`useLive`) and the toast shown by `notify`. */
import { useCallback, useEffect, useRef, useState } from "react";
import { isMockBackend } from "./api";
import { loadSetting, saveSetting } from "./storage";
import { ConnectBar } from "./components/ConnectBar";
import { RebootButton } from "./components/RebootButton";
import { paramStore } from "./useParams";
import { useLive } from "./useLive";
import { useReplay } from "./useReplay";
import { useSitl } from "./useSitl";
import { Calibration } from "./views/Calibration";
import { ExtendedTuning } from "./views/ExtendedTuning";
import { DroneCan } from "./views/DroneCan";
import { FlightData } from "./views/FlightData";
import { FlightPlan } from "./views/FlightPlan";
import { Inspector } from "./views/Inspector";
import { Firmware } from "./views/Firmware";
import { MavFtp } from "./views/MavFtp";
import { MotorTest } from "./views/MotorTest";
import { Parameters } from "./views/Parameters";
import { Simulation } from "./views/Simulation";
import { SpeedLog } from "./views/SpeedLog";

type NavItem = { id: string; label: string };
const NAV: Array<{ group: string; items: NavItem[] }> = [
  {
    group: "Flight",
    items: [
      { id: "flight-data", label: "Flight Data" },
      { id: "flight-plan", label: "Flight Plan" },
      { id: "simulation", label: "Simulation" },
    ],
  },
  {
    group: "Setup",
    items: [
      { id: "calibration", label: "Calibration" },
      { id: "motor-test", label: "Motor Test" },
      { id: "dronecan", label: "DroneCAN" },
      { id: "firmware", label: "Firmware" },
    ],
  },
  {
    group: "Config",
    items: [
      { id: "parameters", label: "Parameters" },
      { id: "ext-tuning", label: "Extended Tuning" },
      { id: "mavftp", label: "MAVFTP" },
    ],
  },
  {
    group: "Tools",
    items: [
      { id: "inspector", label: "Inspector" },
      { id: "speedlog", label: "SpeedLOG" },
    ],
  },
];

type Toast = { text: string; ok: boolean; id: number };

export function App() {
  const { telemetry, link, messages, clearMessages } = useLive();
  // A new replay or a jump in its timeline invalidates the message list (and the map track, see FlightMap).
  const replay = useReplay(clearMessages);
  const sitl = useSitl();
  const simRunning = sitl.status.state === "running";
  const [view, setView] = useState("flight-data");
  const [toast, setToast] = useState<Toast | null>(null);
  const toastId = useRef(0);
  // The left menu can be hidden to give the screens more room; the choice is remembered (Ctrl+B toggles it).
  const [navHidden, setNavHidden] = useState(() => loadSetting("nav.hidden", false));

  useEffect(() => saveSetting("nav.hidden", navHidden), [navHidden]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "b") {
        event.preventDefault();
        setNavHidden((hidden) => !hidden);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const notify = useCallback((text: string, ok: boolean) => {
    toastId.current += 1;
    setToast({ text, ok, id: toastId.current });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), 5000);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const connected = link.state === "connected" && telemetry.connected;

  const selectedKey = telemetry.vehicle ? `${telemetry.vehicle.systemId}:${telemetry.vehicle.componentId}` : null;

  // Parameter cache is per vehicle: tell the store when the link or the selected system:component changes
  useEffect(() => {
    paramStore.setConnection(link.state === "connected", telemetry.connected, telemetry.vehicleType, selectedKey);
  }, [link.state, telemetry.connected, telemetry.vehicleType, selectedKey]);

  return (
    <div className={navHidden ? "shell nav-hidden" : "shell"}>
      <header className="topbar">
        <button
          className="nav-toggle"
          onClick={() => setNavHidden((hidden) => !hidden)}
          aria-pressed={!navHidden}
          aria-label={navHidden ? "Show the menu" : "Hide the menu"}
          title={navHidden ? "Show the menu (Ctrl+B)" : "Hide the menu (Ctrl+B)"}
        >
          ☰
        </button>
        <div className="brand">
          <span>ARDUPILOT</span>
          <strong>Control Station</strong>
        </div>
        <ConnectBar link={link} telemetry={telemetry} notify={notify} />
        <div className="spacer" />
        {simRunning && (
          <button className="sim-badge" onClick={() => setView("simulation")} title="A SITL simulator is running: open its controls">
            SIM
          </button>
        )}
        {isMockBackend && <span className="badge warn" title="No Tauri backend: showing simulated data">SIMULATED</span>}
        <RebootButton connected={connected} armed={telemetry.armed} notify={notify} />
      </header>

      <nav className="nav" aria-label="Screens" hidden={navHidden}>
        {NAV.map((group) => (
          <div key={group.group}>
            <div className="group">{group.group}</div>
            {group.items.map((item) => (
              <button key={item.id} className={view === item.id ? "active" : ""} onClick={() => setView(item.id)}>
                {item.label}
                {item.id === "simulation" && simRunning && <i className="nav-sim-dot" aria-label="running" />}
              </button>
            ))}
          </div>
        ))}
      </nav>

      <main className="content">
        {/* Every screen stays mounted and is only hidden, so unsaved edits and scroll positions survive navigation. */}
        <div className="view" hidden={view !== "flight-data"}>
          <FlightData telemetry={telemetry} messages={messages} onClearMessages={clearMessages} notify={notify} replay={replay} />
        </div>
        <div className="view" hidden={view !== "simulation"}>
          <Simulation sitl={sitl} link={link} notify={notify} onFlightData={() => setView("flight-data")} />
        </div>
        <div className="view" hidden={view !== "flight-plan"}>
          <FlightPlan telemetry={telemetry} notify={notify} />
        </div>
        <div className="view" hidden={view !== "mavftp"}>
          <MavFtp connected={connected} active={view === "mavftp"} notify={notify} />
        </div>
        <div className="view" hidden={view !== "firmware"}>
          <Firmware connected={connected} notify={notify} />
        </div>
        <div className="view" hidden={view !== "inspector"}>
          <Inspector active={view === "inspector"} notify={notify} />
        </div>
        <div className="view" hidden={view !== "speedlog"}>
          <SpeedLog active={view === "speedlog"} connected={connected} notify={notify} />
        </div>
        <div className="view" hidden={view !== "calibration"}>
          <Calibration telemetry={telemetry} messages={messages} notify={notify} />
        </div>
        <div className="view" hidden={view !== "motor-test"}>
          <MotorTest telemetry={telemetry} active={view === "motor-test"} notify={notify} />
        </div>
        <div className="view" hidden={view !== "dronecan"}>
          <DroneCan telemetry={telemetry} active={view === "dronecan"} notify={notify} />
        </div>
        <div className="view" hidden={view !== "parameters"}>
          <Parameters notify={notify} />
        </div>
        <div className="view" hidden={view !== "ext-tuning"}>
          <ExtendedTuning telemetry={telemetry} notify={notify} />
        </div>
      </main>

      {toast && (
        <div key={toast.id} className={`toast ${toast.ok ? "" : "err"}`} role="status">
          {toast.text}
        </div>
      )}
    </div>
  );
}
