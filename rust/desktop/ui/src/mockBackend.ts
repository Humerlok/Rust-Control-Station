/**
 * Fake `Backend` for the UI-only loop (`npm run dev`, open `/?mock=1`): simulates a copter circling a point.
 * Chosen in api.ts; basic commands live here, other areas are spread in from the mock*.ts factories.
 */
import type { Backend, Unlisten } from "./api";
import type {
  ActionInfo,
  ConnectionConfig,
  FieldInfo,
  LinkInfo,
  StatusText,
  Telemetry,
} from "./types";
import { emptyLink, emptyTelemetry } from "./types";
import { createInspectorMock } from "./mockInspector";
import { createFirmwareMock } from "./mockFirmware";
import { createSpeedLogMock } from "./mockSpeedLog";
import { createFtpMock } from "./mockFtp";
import { createMissionMock } from "./mockMission";
import { createDroneCanMock } from "./mockDroneCan";
import { createJoystickMock } from "./mockJoystick";
import { createMotorMock } from "./mockMotor";
import { createParamsCalibrationMock } from "./mockParamsCalibration";
import { createReplayMock, MOCK_LOG_PATH } from "./mockReplay";
import { createSitlMock } from "./mockSitl";

// Simulated circle: centre of the flight path and its radius in degrees of latitude.
const CENTER = { lat: -21.92, lon: -47.93 };
const RADIUS_DEG = 0.0012;

/** Where the simulated vehicle is on its circle `t` seconds into the flight. */
function circlePoint(t: number): { lat: number; lon: number } {
  const a = t * 0.15;
  return {
    lat: CENTER.lat + RADIUS_DEG * Math.sin(a),
    lon: CENTER.lon + (RADIUS_DEG * Math.cos(a)) / Math.cos((CENTER.lat * Math.PI) / 180),
  };
}
const MODES = ["Stabilize", "Acro", "AltHold", "Auto", "Guided", "Loiter", "RTL", "Circle", "Land", "PosHold", "Brake", "Smart_RTL"];
const PLANE_MODES = ["Manual", "Circle", "Stabilize", "FlyByWireA", "FlyByWireB", "Cruise", "Auto", "RTL", "Loiter", "Takeoff", "Guided", "QHover", "QLoiter", "QLand", "QRTL"];
// `?mock=1&vehicle=plane` simulates a fixed-wing vehicle (HUD airspeed/throttle/waypoint readouts, Plane modes).
const SIM_PLANE = typeof window !== "undefined" && new URLSearchParams(window.location.search).get("vehicle") === "plane";

const QUICK_FIELDS: FieldInfo[] = [
  { key: "alt", label: "Altitude (rel)", unit: "m", group: "Position" },
  { key: "altasl", label: "Altitude (MSL)", unit: "m", group: "Position" },
  { key: "groundspeed", label: "Ground speed", unit: "m/s", group: "Position" },
  { key: "airspeed", label: "Air speed", unit: "m/s", group: "Position" },
  { key: "verticalspeed", label: "Vertical speed", unit: "m/s", group: "Position" },
  { key: "roll", label: "Roll", unit: "deg", group: "Attitude" },
  { key: "pitch", label: "Pitch", unit: "deg", group: "Attitude" },
  { key: "yaw", label: "Yaw", unit: "deg", group: "Attitude" },
  { key: "heading", label: "Heading", unit: "deg", group: "Position" },
  { key: "wp_dist", label: "Distance to WP", unit: "m", group: "NAV" },
  { key: "wpno", label: "Current WP", unit: "", group: "NAV" },
  { key: "nav_bearing", label: "Nav bearing", unit: "deg", group: "NAV" },
  { key: "dist_to_home", label: "Distance to home", unit: "m", group: "Position" },
  { key: "battery_voltage", label: "Battery voltage", unit: "V", group: "Battery" },
  { key: "battery_current", label: "Battery current", unit: "A", group: "Battery" },
  { key: "battery_remaining", label: "Battery remaining", unit: "%", group: "Battery" },
  { key: "gpsstatus", label: "GPS fix type", unit: "", group: "Position" },
  { key: "satcount", label: "Satellites", unit: "", group: "Position" },
  { key: "gpshdop", label: "GPS HDOP", unit: "", group: "Position" },
  { key: "gpsstatus2", label: "GPS2 fix type", unit: "", group: "Position" },
  { key: "satcount2", label: "GPS2 satellites", unit: "", group: "Position" },
  { key: "gpshdop2", label: "GPS2 HDOP", unit: "", group: "Position" },
  { key: "ekfstatus", label: "EKF status (max variance)", unit: "", group: "EKF" },
  { key: "throttle", label: "Throttle", unit: "%", group: "Attitude" },
];

const ACTIONS: ActionInfo[] = [
  { name: "Loiter_Unlim", label: "Loiter Unlimited", confirm: true, danger: false },
  { name: "Return_To_Launch", label: "Return To Launch", confirm: true, danger: false },
  { name: "Preflight_Calibration", label: "Preflight Calibration", confirm: true, danger: false },
  { name: "Mission_Start", label: "Mission Start", confirm: true, danger: false },
  { name: "Trigger_Camera", label: "Trigger Camera", confirm: false, danger: false },
  { name: "Battery_Reset", label: "Battery Reset", confirm: true, danger: false },
  { name: "Do_Parachute", label: "Parachute", confirm: true, danger: true },
  { name: "Terminate_Flight", label: "Terminate Flight", confirm: true, danger: true },
  { name: "Format_SD_Card", label: "Format SD Card", confirm: true, danger: true },
  { name: "Reboot_Mass_Storage", label: "Reboot Mass Storage", confirm: true, danger: false },
];

const MESSAGES: Array<[number, string]> = [
  [6, "ArduCopter V4.5.7 (2a3dc4b7)"],
  [6, "Frame: QUAD/X"],
  [5, "EKF3 IMU0 is using GPS"],
  [4, "PreArm: Compasses inconsistent"],
  [6, "Mission: 5 WP"],
  [3, "Battery 1 is low 21.8V used 8420 mAh"],
  [6, "Reached waypoint #3"],
  [7, "AHRS: EKF3 active"],
];

type Listeners = { telemetry: Set<(t: Telemetry) => void>; statustext: Set<(m: StatusText) => void>; link: Set<(l: LinkInfo) => void> };

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

export function createMockBackend(): Backend {
  const listeners: Listeners = { telemetry: new Set(), statustext: new Set(), link: new Set() };
  let connected = true;
  let connecting = false;
  let armed = true;
  let mode = "Auto";
  let selectedVehicle = { systemId: 1, componentId: 1 };
  let description = "Mock link (simulated copter)";
  let t = 0;
  let packets = 0;
  let lastTelemetry: Telemetry = emptyTelemetry;
  let lastLink: LinkInfo = emptyLink;

  function buildTelemetry(): Telemetry {
    if (!connected) return emptyTelemetry;
    // `t` advances 0.1 per 100 ms tick; `a` is the angle around the circle.
    const a = t * 0.15;
    const { lat, lon } = circlePoint(t);
    const heading = (((-a * 180) / Math.PI) % 360 + 360) % 360;
    const alt = armed ? 42 + 6 * Math.sin(t * 0.2) : 0;
    const distHome = Math.hypot(RADIUS_DEG * 111_000 * Math.sin(a), RADIUS_DEG * 111_000 * Math.cos(a));
    return {
      vehicle: { ...selectedVehicle },
      connected: true,
      armed,
      mode,
      vehicleType: SIM_PLANE ? "Plane" : "Copter",
      availableModes: SIM_PLANE ? PLANE_MODES : MODES,
      fields: {
        roll: armed ? 18 * Math.sin(t * 0.5) : 0,
        pitch: armed ? 6 * Math.sin(t * 0.3) : 0,
        yaw: heading,
        heading,
        alt,
        altasl: alt + 580,
        groundspeed: armed ? 8.5 + Math.sin(t * 0.4) : 0,
        airspeed: armed ? 8.4 : 0,
        verticalspeed: armed ? 1.2 * Math.cos(t * 0.2) : 0,
        battery_voltage: 22.4 - (t % 600) * 0.001,
        battery_current: armed ? 18.5 : 0.4,
        battery_remaining: 78,
        gpsstatus: 4,
        satcount: 14,
        gpshdop: 0.8,
        gpsstatus2: 6,
        satcount2: 22,
        gpshdop2: 0.6,
        ekfstatus: 0.05,
        wp_dist: 120 + 40 * Math.sin(t * 0.3),
        wpno: 3,
        nav_bearing: heading,
        throttle: armed ? 52 : 0,
        dist_to_home: distHome,
        ...Object.fromEntries(
          Array.from({ length: 8 }, (_, i) => [`ch${i + 1}in`, Math.round(1500 + (i < 4 ? 300 : 0) * Math.sin(t * 0.3 + i))]),
        ),
      },
      position: { lat, lon, altM: alt },
      home: { lat: CENTER.lat, lon: CENTER.lon, altM: 580 },
      vehicles: [
        { systemId: 1, componentId: 1, vehicleType: SIM_PLANE ? "Plane" : "Copter", component: SIM_PLANE ? "FIXED WING" : "QUADROTOR", autopilot: true },
        { systemId: 1, componentId: 154, vehicleType: "Unknown", component: "GIMBAL", autopilot: false },
      ],
    };
  }

  function buildLink(): LinkInfo {
    return {
      state: connecting ? "connecting" : connected ? "connected" : "disconnected",
      description: connected ? description : "",
      error: null,
      stats: {
        bytesRx: packets * 38,
        bytesTx: Math.floor(packets / 20) * 21,
        packetsRx: packets,
        packetsLost: Math.floor(packets / 800),
        badCrc: 0,
        packetsPerSecond: connected ? 62 : 0,
        bytesPerSecond: connected ? 2350 : 0,
        qualityPercent: connected ? 99 : 0,
      },
    };
  }

  function emitStatus(severity: number, text: string) {
    const message: StatusText = { timeMs: Date.now(), severity, text, systemId: 1, componentId: 1 };
    listeners.statustext.forEach((cb) => cb(message));
  }

  function emitLink() {
    lastLink = buildLink();
    listeners.link.forEach((cb) => cb(lastLink));
  }

  // "Replay (log)": a timeline over the same flight. While one is active it decides where in the flight `t` is.
  const {
    start: startReplay,
    stop: stopReplay,
    active: replayActive,
    advance: advanceReplay,
    ...replay
  } = createReplayMock({
    pathAt: (seconds) => {
      const point = circlePoint(seconds);
      return [point.lat, point.lon];
    },
  });
  // `?mock=1&replay=1` opens already replaying a log, to look at the playback bar without clicking through.
  if (typeof window !== "undefined" && new URLSearchParams(window.location.search).has("replay")) {
    description = "Replay mock-flight.BIN";
    startReplay(MOCK_LOG_PATH);
  }

  let messageIndex = 0;
  // 10 Hz telemetry; link stats and a rotating STATUSTEXT every 2.5 s.
  setInterval(() => {
    t = replayActive() ? advanceReplay(0.1) : t + 0.1;
    packets += 6;
    lastTelemetry = buildTelemetry();
    listeners.telemetry.forEach((cb) => cb(lastTelemetry));
  }, 100);
  setInterval(() => {
    emitLink();
    if (connected) {
      const [severity, text] = MESSAGES[messageIndex % MESSAGES.length];
      messageIndex += 1;
      emitStatus(severity, text);
    }
  }, 2500);

  lastTelemetry = buildTelemetry();
  lastLink = buildLink();

  function requireConnected() {
    if (!connected) throw "no vehicle connected";
  }

  // Params and calibration come from mockParamsCalibration.ts; DroneCAN is spread below but also needs a reset on (dis)connect.
  const paramsCal = createParamsCalibrationMock({ isConnected: () => connected, isArmed: () => armed, emitStatus });
  const { reset: resetDroneCan, ...dronecan } = createDroneCanMock({ isConnected: () => connected });

  async function command(label: string): Promise<string> {
    await sleep(150);
    requireConnected();
    emitStatus(6, `${label} accepted`);
    return "Accepted";
  }

  function subscribe<T>(set: Set<(payload: T) => void>) {
    return async (cb: (payload: T) => void): Promise<Unlisten> => {
      set.add(cb);
      return () => {
        set.delete(cb);
      };
    };
  }

  const backend: Backend = {
    listSerialPorts: async () => [
      { name: "COM3", description: "USB Serial Device (CubeOrange+)" },
      { name: "COM7", description: "Standard Serial over Bluetooth link" },
    ],
    async connect(config: ConnectionConfig) {
      if (config.type === "replay" && config.path.trim() === "") throw "choose a log file";
      stopReplay();
      paramsCal.reset();
      resetDroneCan();
      connecting = true;
      connected = false;
      emitLink();
      await sleep(600);
      connecting = false;
      connected = true;
      if (config.type === "replay") {
        t = 0;
        startReplay(config.path);
        description = `Replay ${config.path.split(/[\\/]/).pop() || config.path}`;
      } else {
        description = `Mock ${config.type} link`;
      }
      emitLink();
      emitStatus(6, "Heartbeat received from system 1");
    },
    async disconnect() {
      connected = false;
      connecting = false;
      stopReplay();
      paramsCal.reset();
      resetDroneCan();
      emitLink();
    },
    linkStatus: async () => lastLink,
    telemetrySnapshot: async () => lastTelemetry,
    async selectVehicle(systemId, componentId) {
      selectedVehicle = { systemId, componentId };
    },
    quickFields: async () => QUICK_FIELDS,
    listActions: async () => ACTIONS,
    async arm() {
      await sleep(150);
      requireConnected();
      armed = true;
      emitStatus(6, "Arming motors");
      return "Accepted";
    },
    async disarm(force) {
      await sleep(150);
      requireConnected();
      if (!force && lastTelemetry.fields.alt > 2) throw "Denied: vehicle is flying";
      armed = false;
      emitStatus(6, "Disarming motors");
      return "Accepted";
    },
    async setMode(next) {
      await sleep(100);
      requireConnected();
      mode = next;
      emitStatus(6, `Mode changed to ${next}`);
      return "Accepted";
    },
    setWaypoint: (seq) => command(`Set WP ${seq}`),
    restartMission: () => command("Restart mission"),
    doAction: (name) => command(name),
    async reboot() {
      await sleep(150);
      requireConnected();
      armed = false;
      emitStatus(4, "Rebooting autopilot");
      return "Accepted";
    },
    takeoff: (altitudeM) => command(`Takeoff to ${altitudeM} m`),
    flyTo: () => command("Fly to here"),
    setHomeHere: () => command("Set home here"),
    paramsRefresh: paramsCal.paramsRefresh,
    paramsList: paramsCal.paramsList,
    paramSet: paramsCal.paramSet,
    paramsMetadata: paramsCal.paramsMetadata,
    paramsParseFile: paramsCal.paramsParseFile,
    paramsSaveFile: paramsCal.paramsSaveFile,
    calibrationStart: paramsCal.calibrationStart,
    calibrationAccelConfirm: paramsCal.calibrationAccelConfirm,
    calibrationCompassAccept: paramsCal.calibrationCompassAccept,
    calibrationCompassCancel: paramsCal.calibrationCompassCancel,
    calibrationCancel: paramsCal.calibrationCancel,
    radioCalibrationFinish: paramsCal.radioCalibrationFinish,
    calibrationStatus: paramsCal.calibrationStatus,
    onTelemetry: subscribe(listeners.telemetry),
    onStatusText: subscribe(listeners.statustext),
    onLink: subscribe(listeners.link),
    onParamsProgress: paramsCal.onParamsProgress,
    onCalibration: paramsCal.onCalibration,
    ...dronecan,
    ...replay,
    ...createMotorMock({ isConnected: () => connected, isArmed: () => armed, emitStatus }),
    ...createJoystickMock({ isConnected: () => connected }),
    ...createInspectorMock(),
    ...createMissionMock(),
    ...createFtpMock(),
    ...createFirmwareMock(),
    ...createSpeedLogMock(),
    // The simulator connects and disconnects this mock link (called only after `backend` exists).
    ...createSitlMock({ connect: (config) => backend.connect(config), disconnect: () => backend.disconnect(), emitStatus }),
  };
  return backend;
}
