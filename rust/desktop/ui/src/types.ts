/**
 * TypeScript mirror of the camelCase JSON the Rust backend sends (see crates/link/src/types.rs, whose tests pin
 * the field names). Keep both sides in sync, and mockBackend.ts too.
 */
export type VehicleRef = { systemId: number; componentId: number };
/** One heartbeat source on the link; `component` is the MAV_TYPE label (`QUADROTOR`, `GIMBAL`). */
export type VehicleSummary = VehicleRef & { vehicleType: string; component: string; autopilot: boolean };
export type GeoPoint = { lat: number; lon: number; altM: number };

/** Mirrors `TelemetrySnapshot` in crates/link/src/types.rs; `fields` are the named values of vehicle-state FIELDS. */
export type Telemetry = {
  vehicle: VehicleRef | null;
  connected: boolean;
  armed: boolean;
  mode: string | null;
  vehicleType: string;
  availableModes: string[];
  fields: Record<string, number>;
  position: GeoPoint | null;
  home: GeoPoint | null;
  vehicles: VehicleSummary[];
};

export type LinkStats = {
  bytesRx: number;
  bytesTx: number;
  packetsRx: number;
  packetsLost: number;
  badCrc: number;
  packetsPerSecond: number;
  bytesPerSecond: number;
  qualityPercent: number;
};

export type LinkInfo = {
  state: "disconnected" | "connecting" | "connected";
  description: string;
  error: string | null;
  stats: LinkStats;
};

export type StatusText = {
  timeMs: number;
  severity: number;
  text: string;
  systemId: number;
  componentId: number;
};

export type SerialPortInfo = { name: string; description: string; vid?: number | null; pid?: number | null };
export type FieldInfo = { key: string; label: string; unit: string; group: string };
export type ActionInfo = { name: string; label: string; confirm: boolean; danger: boolean };

/** Mirrors `ConnectionConfig` in crates/link/src/types.rs (tagged by `type`). */
export type ConnectionConfig =
  | { type: "serial"; port: string; baud: number }
  | { type: "tcp"; host: string; port: number }
  | { type: "udp"; port: number }
  | { type: "udpcl"; host: string; port: number }
  | { type: "ws"; url: string }
  | { type: "auto" }
  | { type: "replay"; path: string; speed?: number };

export const emptyStats: LinkStats = {
  bytesRx: 0,
  bytesTx: 0,
  packetsRx: 0,
  packetsLost: 0,
  badCrc: 0,
  packetsPerSecond: 0,
  bytesPerSecond: 0,
  qualityPercent: 0,
};

export const emptyLink: LinkInfo = { state: "disconnected", description: "", error: null, stats: emptyStats };

/** Mirrors `ReplayStatus` in crates/link/src/types.rs: where a log replay is. `null` (no replay) is not a status. */
export type ReplayStatus = {
  fileName: string;
  playing: boolean;
  /** The log played to its last record; it stays paused there until a seek or Play. */
  ended: boolean;
  /** Playback speed multiplier (1 = real time). */
  speed: number;
  /** Seconds from the first replayable record of the log. */
  positionS: number;
  durationS: number;
  /** Counts the jumps in the timeline; what the UI accumulated (map track, messages) is rebuilt when it changes. */
  seekEpoch: number;
};

export const emptyTelemetry: Telemetry = {
  vehicle: null,
  connected: false,
  armed: false,
  mode: null,
  vehicleType: "Unknown",
  availableModes: [],
  fields: {},
  position: null,
  home: null,
  vehicles: [],
};

export type ParamEntry = { name: string; value: number; paramType: string; index: number };

export type ParamMeta = {
  displayName: string;
  description: string;
  units: string;
  min: number | null;
  max: number | null;
  increment: number | null;
  values: Array<{ code: number; label: string }>;
  bitmask: Array<{ bit: number; label: string }>;
  rebootRequired: boolean;
  readOnly: boolean;
  user: "Standard" | "Advanced";
};

export type ParamsProgress = { received: number; total: number; done: boolean; error: string | null };
export type ParsedParamFile = { params: Array<{ name: string; value: number }>; skipped: string[] };

export type CalibrationKind =
  | "accel_full"
  | "accel_level"
  | "accel_simple"
  | "gyro"
  | "baro"
  | "compass"
  | "radio"
  | "esc";

export type CalibrationState = {
  kind: string | null;
  state: "idle" | "running" | "waiting" | "succeeded" | "failed";
  message: string;
  accelPosition: { index: number; name: string } | null;
  compass: Array<{ compassId: number; completionPct: number; status: string; fitness: number | null; autosaved: boolean }>;
  radio: Array<{ channel: number; min: number; max: number; value: number }>;
};

export const idleCalibration: CalibrationState = {
  kind: null,
  state: "idle",
  message: "",
  accelPosition: null,
  compass: [],
  radio: [],
};

// ---- Phase 5: motor test ----

export type MotorThrottleType = "percent" | "pwm" | "pilot";
export type SpinParam = "arm" | "min";

export type MotorTestRequest = {
  /** 1-based position in the test order (motor A is 1). Ignored by "all" and "sequence". */
  motor: number;
  throttleType: MotorThrottleType;
  /** Percent, or microseconds for PWM; unused for "pilot". */
  throttle: number;
  seconds: number;
  /** The user confirmed a throttle above 20 %. */
  allowHigh: boolean;
};

export type MotorSlot = {
  label: string;
  testOrder: number;
  output: number | null;
  rotation: string | null;
};

export type MotorFrame = {
  known: boolean;
  className: string | null;
  typeName: string | null;
  motors: MotorSlot[];
};

export type EscReading = {
  index: number;
  rpm: number | null;
  voltage: number | null;
  current: number | null;
  temperature: number | null;
};

export type MotorTestState = {
  escs: EscReading[];
  running: boolean;
  message: string;
};

export const idleMotorTest: MotorTestState = { escs: [], running: false, message: "" };

// ---- Phase 6: DroneCAN ----

export type DroneCanNode = {
  id: number;
  online: boolean;
  name: string | null;
  health: string;
  mode: string;
  uptimeSec: number;
  vendorStatus: number;
  swVersion: string | null;
  swCrc: string | null;
  hwVersion: string | null;
  uniqueId: string | null;
};

export type DroneCanLog = { timeMs: number; node: number; level: string; source: string; text: string };

export type UpdatePhase = "starting" | "sending" | "done" | "failed";

export type FirmwareUpdateState = {
  node: number;
  phase: UpdatePhase;
  sent: number;
  total: number;
  message: string;
};

/** What a firmware file is, before it is sent to a node. */
export type NodeImageInfo = {
  format: "apj" | "bin";
  size: number;
  /** The image CRC from the application descriptor, 16 hex digits; null when the file has none. */
  crc: string | null;
  description: string | null;
};

export type DroneCanAllocation = { uniqueId: string; nodeId: number };

export type DroneCanState = {
  active: boolean;
  /** 1 or 2: the autopilot's CAN bus being relayed. */
  bus: number | null;
  nodes: DroneCanNode[];
  /** Newest first. */
  logs: DroneCanLog[];
  framesRx: number;
  framesTx: number;
  progress: { node: number; received: number } | null;
  update: FirmwareUpdateState | null;
  allocation: { enabled: boolean; recent: DroneCanAllocation[] };
};

export const idleDroneCan: DroneCanState = {
  active: false,
  bus: null,
  nodes: [],
  logs: [],
  framesRx: 0,
  framesTx: 0,
  progress: null,
  update: null,
  allocation: { enabled: false, recent: [] },
};

export type NodeParamValue =
  | { type: "empty" }
  | { type: "integer"; value: number }
  | { type: "real"; value: number }
  | { type: "boolean"; value: boolean }
  | { type: "text"; value: string };

export type NodeParam = {
  index: number;
  name: string;
  value: NodeParamValue;
  default: NodeParamValue | null;
  min: number | null;
  max: number | null;
};

// ---- Phase 3: MAVLink inspector ----

export type InspectorValue = number | string | boolean | Array<number | string | boolean>;
export type InspectorField = { name: string; value: InspectorValue };
export type InspectorMessage = {
  systemId: number;
  componentId: number;
  componentName: string;
  messageId: number;
  name: string;
  count: number;
  hz: number;
  bytesPerSecond: number;
  ageMs: number;
  fields: InspectorField[];
};
/** [timeMs since the inspector was enabled, value] */
export type InspectorPoint = [number, number];
export type InspectorSnapshot = {
  messages: InspectorMessage[];
  /** New points since the previous snapshot, keyed by watch key (see inspectorKey). */
  series: Record<string, InspectorPoint[]>;
};

/** Watch key: `${systemId}/${componentId}/${messageId}/${field}`, array elements as `field[3]`. */
export const inspectorKey = (m: { systemId: number; componentId: number; messageId: number }, field: string) =>
  `${m.systemId}/${m.componentId}/${m.messageId}/${field}`;

// ---- Phase 3: missions ----

export type MissionKind = "mission" | "fence" | "rally";

/** A MISSION_ITEM_INT in friendly units: x/y are degrees for global frames, z is metres. */
export type MissionItem = {
  seq: number;
  /** MAV_FRAME number: 0 global (absolute), 3 relative to home, 10 terrain. */
  frame: number;
  /** MAV_CMD number. */
  command: number;
  param1: number;
  param2: number;
  param3: number;
  param4: number;
  x: number;
  y: number;
  z: number;
  autocontinue: boolean;
};

/** Labels of the grid columns for one command; null means the field is unused by the command. */
export type MissionCommandInfo = {
  id: number;
  name: string;
  description: string;
  p1: string | null;
  p2: string | null;
  p3: string | null;
  p4: string | null;
  x: string | null;
  y: string | null;
  z: string | null;
};

export type MissionProgress = {
  kind: MissionKind;
  phase: "download" | "upload";
  done: number;
  total: number;
  finished: boolean;
  error: string | null;
};

export type FtpEntry = {
  name: string;
  isDir: boolean;
  size: number;
  /** Seconds since the Unix epoch, when the vehicle reports one. */
  modified: number | null;
};

export type FtpProgress = {
  op: string;
  path: string;
  done: number;
  total: number;
  finished: boolean;
  error: string | null;
};

export type BoardSummary = { boardId: number; platform: string; brandName: string; manufacturer: string };

export type FirmwareBuild = {
  boardId: number | null;
  platform: string;
  vehicleType: string;
  format: string;
  url: string;
  version: string;
  /** OFFICIAL, BETA or DEV. */
  versionType: string;
  latest: boolean;
  gitSha: string;
  brandName: string;
};

export type FirmwareQuery = {
  boardId?: number;
  vehicleType?: string;
  versionType?: string;
  latestOnly?: boolean;
};

export type LoadedFirmware = {
  boardId: number;
  description: string;
  version: string;
  gitHash: string;
  size: number;
};

export type BoardInfo = {
  bootloaderRev: number;
  boardId: number;
  boardRev: number;
  flashSize: number;
  extfSize: number;
  chip: number | null;
  chipDescription: string | null;
  serial: string | null;
};

export type FlashProgress = {
  /** sync, identify, erase, program, verify, reboot, done */
  phase: string;
  done: number;
  total: number;
  finished: boolean;
  error: string | null;
};

// ---------------------------------------------------------------- SpeedLOG (Tools > SpeedLOG)
// Mirrors crates/speedlog/src/types.rs.

export type SpeedLogLang = "en" | "pt";

export type SpeedLogInfo = {
  fileName: string;
  size: number;
  firmware: string | null;
  firmwareHash: string | null;
  os: string | null;
  board: string | null;
  boardId: number | null;
  vehicle: string;
  tStart: number;
  tEnd: number;
  duration: number;
  typeCount: number;
  recordCount: number;
};

export type SpeedLogField = { name: string; unit: string | null; doc: string };

export type SpeedLogType = {
  /** `ATT`, or one instance such as `IMU[1]`. */
  name: string;
  base: string;
  instance: string | null;
  count: number;
  /** False when the type has no TimeUS/TimeMS and cannot be plotted. */
  timed: boolean;
  doc: string;
  fields: SpeedLogField[];
};

export type SpeedLogTrace = { type: string; field: string };

export type SpeedLogStats = { min: number; max: number; mean: number };

export type SpeedLogSeries = {
  t: number[];
  v: number[];
  stats: SpeedLogStats | null;
  tFirst: number | null;
  tLast: number | null;
  /** True when the points are min/max buckets (other samples are hidden between them). */
  reduced: boolean;
};

export type SpeedLogMode= { t0: number; t1: number | null; name: string; number: number; slot: number };

export type SpeedLogParam = {
  name: string;
  value: number;
  first: number;
  changed: boolean;
  title: string;
  doc: string;
  units: string | null;
  range: string | null;
  meaning: string;
  firstMeaning: string;
};

export type SpeedLogMessage = { t: number; kind: "MSG" | "ERR" | "EV"; text: string };

export type SpeedLogPreset = { id: string; fields: SpeedLogTrace[] };

// Vehicle onboard logs (crates/link/src/logs.rs)
export type LogSource = { type: "ftp"; path: string } | { type: "mavlink"; id: number };

export type VehicleLogEntry = {
  /** `00000042.BIN` over MAVFTP, `Log <id>` over LOG_*. */
  name: string;
  size: number;
  /** Seconds since the Unix epoch, when the vehicle knows it. */
  timeUtc: number | null;
  source: LogSource;
};

export type VehicleLogProgress = {
  op: "list" | "download";
  name: string;
  done: number;
  total: number;
  method: "ftp" | "mavlink";
  /** Bytes per second. */
  rate: number;
  finished: boolean;
  error: string | null;
};

// ---- SITL simulator (crates/sitl, crates/link/src/sitl.rs) ----

export type SitlPlatform = "windows" | "linuxX64" | "linuxArm" | "unsupported";
export type SitlBuildKind = "stable" | "beta" | "dev" | "version";

export interface SitlBuild {
  id: string;
  label: string;
  kind: SitlBuildKind;
  version: string | null;
  files: Array<{ url: string; fileName: string }>;
  /** Already downloaded. */
  cached: boolean;
}

export type SitlFrameGroup = "quad" | "hexa" | "y6" | "octa" | "octaQuad";

export interface SitlFrameMotor {
  number: number;
  /** Clockwise from the nose. */
  angleDeg: number;
  ccw: boolean;
  testOrder: number;
  /** Lower motor of a coaxial pair. */
  lower: boolean;
}

export interface SitlFrame {
  /** SITL frame name (`-M`). */
  name: string;
  label: string;
  group: SitlFrameGroup;
  description: string;
  motors: SitlFrameMotor[];
  defaultParams: string[];
}

export type SitlControlGroup = "wind" | "gps" | "sensors" | "vibration" | "battery" | "simulation" | "model";

export interface SitlControl {
  id: string;
  group: SitlControlGroup;
  label: string;
  description: string;
  unit: string;
  kind: "slider" | "direction" | "select";
  min: number;
  max: number;
  step: number;
  default: number;
  options: Array<{ value: number; label: string }>;
  advanced: boolean;
  /** Parameter names, newest first (older firmware uses the later ones). */
  params: string[];
}

export interface SitlFailure {
  id: string;
  label: string;
  description: string;
  kind: "toggle" | "kick" | "motors";
  variants: Array<{ on: Array<[string, number]>; off: Array<[string, number]> }>;
}

export interface SitlCatalog {
  platform: SitlPlatform;
  builds: SitlBuild[];
  frames: SitlFrame[];
  controls: SitlControl[];
  failures: SitlFailure[];
  error: string | null;
}

export interface SitlModel {
  fields: Array<{ key: string; label: string; value: number }>;
  momentInertia: [number, number, number] | null;
  motors: Array<{ number: number; position: [number, number, number] | null; vector: [number, number, number] | null; yaw: number | null }>;
  /** Keys SITL does not read. */
  ignored: string[];
  /** Would make SITL refuse or crash. */
  errors: string[];
  warnings: string[];
}

export type SitlState = "idle" | "downloading" | "starting" | "connecting" | "running" | "stopping" | "exited";

export interface SitlStatus {
  state: SitlState;
  build: string | null;
  frame: string | null;
  model: string | null;
  pid: number | null;
  port: number;
  startedMs: number | null;
  download: { file: string; index: number; count: number; done: number; total: number | null } | null;
  error: string | null;
  exitCode: number | null;
  /** SIM_* parameters the running simulator has. */
  available: string[];
  values: Record<string, number>;
  failures: Array<{ id: string; value: number }>;
  /** Description of the link connected to the simulator; the link's own differs once the user connected elsewhere. */
  link: string | null;
}

export type SitlBinary = { type: "build"; id: string } | { type: "custom"; path: string };

export interface SitlHome {
  lat: number;
  lon: number;
  /** AMSL, metres. */
  alt: number;
  heading: number;
}

export interface SitlStartRequest {
  binary: SitlBinary;
  frame: string;
  modelPath: string | null;
  paramPath: string | null;
  home: SitlHome;
  speedup: number;
  wipe: boolean;
  /** Control id -> value. */
  settings: Record<string, number>;
}

export const idleSitl: SitlStatus = {
  state: "idle",
  build: null,
  frame: null,
  model: null,
  pid: null,
  port: 5760,
  startedMs: null,
  download: null,
  error: null,
  exitCode: null,
  available: [],
  values: {},
  failures: [],
  link: null,
};

// ---- Joystick (crates/joystick, crates/link/src/joystick.rs) ----
// The JSON contract is camelCase with `type`-tagged enums; Rust pads/truncates to these sizes.

export const JOYSTICK_CHANNELS = 18;
export const JOYSTICK_BUTTONS = 16;

export type AxisSource =
  | { type: "none" }
  | { type: "pass" }
  | { type: "release" }
  | { type: "axis"; code: number }
  | { type: "hatUpDown" }
  | { type: "hatLeftRight" }
  | { type: "buttonAxis0" }
  | { type: "buttonAxis1" };

export type AxisSourceType = AxisSource["type"];

export type ChannelConfig = { source: AxisSource; reverse: boolean; expo: number };

export type ButtonAction =
  | { type: "changeMode"; mode: string }
  | { type: "setRelay"; relay: number }
  | { type: "repeatRelay"; relay: number; repeat: number; time: number }
  | { type: "setServo"; servo: number; pwm: number }
  | { type: "repeatServo"; servo: number; pwm: number; repeat: number; delayMs: number }
  | { type: "arm" }
  | { type: "disarm" }
  | { type: "digicamControl" }
  | { type: "takeOff"; altitude: number }
  | { type: "mountMode"; mode: number }
  | { type: "togglePanStab" }
  | { type: "gimbalPntTrack" }
  | { type: "mountControl0" }
  | { type: "buttonAxis0"; min: number; max: number }
  | { type: "buttonAxis1"; min: number; max: number };

export type ButtonActionType = ButtonAction["type"];

/** `button` is the raw device button code; null means unassigned. */
export type ButtonConfig = { button: number | null; action: ButtonAction };

export type JoystickConfig = {
  device: string | null;
  elevons: boolean;
  /** true sends MANUAL_CONTROL instead of RC_CHANNELS_OVERRIDE. */
  manualControl: boolean;
  channels: ChannelConfig[];
  buttons: ButtonConfig[];
};

export type DeviceInfo = { name: string; axisCodes: number[]; buttonCodes: number[] };

export type JoystickState = {
  devices: DeviceInfo[];
  device: string | null;
  running: boolean;
  watching: boolean;
  /** Running, but the input is obsolete: the override is released until it returns. */
  stale: boolean;
  message: string;
  axes: Array<{ code: number; value: number }>;
  /** Codes of the buttons that are pressed. */
  buttons: number[];
  /** Hat [x, y], each -1, 0 or 1. */
  pov: [number, number];
  /** Output PWM (µs) per channel; 0 = channel not controlled. */
  channels: number[];
};

export const idleJoystick: JoystickState = {
  devices: [],
  device: null,
  running: false,
  watching: false,
  stale: false,
  message: "",
  axes: [],
  buttons: [],
  pov: [0, 0],
  channels: [],
};

/** Choices offered in the UI, in the order of the legacy Mission Planner screen. */
export const AXIS_SOURCE_LABELS: Array<{ type: AxisSourceType; label: string }> = [
  { type: "none", label: "Not controlled (ignore)" },
  { type: "axis", label: "Joystick axis" },
  { type: "hatUpDown", label: "Hat up/down" },
  { type: "hatLeftRight", label: "Hat left/right" },
  { type: "buttonAxis0", label: "Button axis 1" },
  { type: "buttonAxis1", label: "Button axis 2" },
  { type: "pass", label: "Pass (hold at trim)" },
  { type: "release", label: "Release to the pilot" },
];

export const BUTTON_ACTION_LABELS: Array<{ type: ButtonActionType; label: string }> = [
  { type: "changeMode", label: "Change mode" },
  { type: "setRelay", label: "Set relay (while pressed)" },
  { type: "repeatRelay", label: "Repeat relay" },
  { type: "setServo", label: "Set servo" },
  { type: "repeatServo", label: "Repeat servo" },
  { type: "arm", label: "Arm" },
  { type: "disarm", label: "Disarm" },
  { type: "digicamControl", label: "Digicam control" },
  { type: "takeOff", label: "Take off" },
  { type: "mountMode", label: "Mount mode" },
  { type: "togglePanStab", label: "Toggle pan stabilize" },
  { type: "gimbalPntTrack", label: "Gimbal point tracking" },
  { type: "mountControl0", label: "Mount control (reset)" },
  { type: "buttonAxis0", label: "Button axis 1" },
  { type: "buttonAxis1", label: "Button axis 2" },
];

/** MAV_MOUNT_MODE values for the "mountMode" action. */
export const MOUNT_MODES: Array<{ value: number; label: string }> = [
  { value: 0, label: "Retract" },
  { value: 1, label: "Neutral" },
  { value: 2, label: "MAVLink targeting" },
  { value: 3, label: "RC targeting" },
  { value: 4, label: "GPS point" },
  { value: 5, label: "System ID target" },
  { value: 6, label: "Home location" },
];

/** Copters take off to a low hover by default, everything else to a safer cruise height (as the legacy screen). */
export function defaultTakeOffAltitude(vehicleType: string): number {
  return vehicleType === "Copter" ? 2 : 20;
}

export function defaultChannel(): ChannelConfig {
  return { source: { type: "none" }, reverse: false, expo: 0 };
}

/** "Axis 3": a raw device code means nothing to a person, so axes are numbered by their place in the device's list. */
export function axisName(code: number, codes: number[]): string {
  const position = codes.indexOf(code);
  return position < 0 ? `Axis ? (${code})` : `Axis ${position + 1}`;
}

/** "Button 5", numbered by place in the device's list like `axisName`. */
export function buttonName(code: number, codes: number[]): string {
  const position = codes.indexOf(code);
  return position < 0 ? `Button ? (${code})` : `Button ${position + 1}`;
}

export function defaultAxisSource(type: AxisSourceType, axisCode = 0): AxisSource {
  return type === "axis" ? { type, code: axisCode } : ({ type } as AxisSource);
}

/** The action of type `type` with its parameters at the values the legacy screen starts with. */
export function defaultAction(type: ButtonActionType, vehicleType: string): ButtonAction {
  switch (type) {
    case "changeMode":
      return { type, mode: "" };
    case "setRelay":
      return { type, relay: 0 };
    case "repeatRelay":
      return { type, relay: 0, repeat: 1, time: 1 };
    case "setServo":
      return { type, servo: 5, pwm: 1500 };
    case "repeatServo":
      return { type, servo: 5, pwm: 1500, repeat: 1, delayMs: 1000 };
    case "takeOff":
      return { type, altitude: defaultTakeOffAltitude(vehicleType) };
    case "mountMode":
      return { type, mode: 0 };
    case "buttonAxis0":
    case "buttonAxis1":
      return { type, min: 1000, max: 2000 };
    default:
      return { type };
  }
}

export function defaultButton(): ButtonConfig {
  return { button: null, action: { type: "changeMode", mode: "" } };
}

export function defaultJoystickConfig(_vehicleType: string, device: string | null = null): JoystickConfig {
  // Take-off altitude is the only vehicle-dependent default and is applied when that action is chosen (defaultAction),
  // so the stored default buttons are the same for every vehicle.
  return {
    device,
    elevons: false,
    manualControl: false,
    channels: Array.from({ length: JOYSTICK_CHANNELS }, defaultChannel),
    buttons: Array.from({ length: JOYSTICK_BUTTONS }, defaultButton),
  };
}

// ---- Validation of untrusted configs (localStorage, imported profile files) ----

type Raw = Record<string, unknown>;
const isObject = (value: unknown): value is Raw => typeof value === "object" && value !== null && !Array.isArray(value);
const finite = (value: unknown, fallback: number): number => (typeof value === "number" && Number.isFinite(value) ? value : fallback);
const integer = (value: unknown, fallback: number): number => Math.round(finite(value, fallback));

function normalizeSource(raw: unknown): AxisSource {
  if (!isObject(raw)) return { type: "none" };
  switch (raw.type) {
    case "pass":
    case "release":
    case "hatUpDown":
    case "hatLeftRight":
    case "buttonAxis0":
    case "buttonAxis1":
      return { type: raw.type };
    case "axis":
      return typeof raw.code === "number" && Number.isInteger(raw.code) && raw.code >= 0 ? { type: "axis", code: raw.code } : { type: "none" };
    default:
      return { type: "none" };
  }
}

function normalizeAction(raw: unknown, vehicleType: string): ButtonAction {
  if (!isObject(raw) || typeof raw.type !== "string") return defaultAction("changeMode", vehicleType);
  const type = BUTTON_ACTION_LABELS.find((entry) => entry.type === raw.type)?.type;
  if (!type) return defaultAction("changeMode", vehicleType);
  const base = defaultAction(type, vehicleType);
  switch (base.type) {
    case "changeMode":
      return { type: "changeMode", mode: typeof raw.mode === "string" ? raw.mode : "" };
    case "setRelay":
      return { type: "setRelay", relay: integer(raw.relay, base.relay) };
    case "repeatRelay":
      return {
        type: "repeatRelay",
        relay: integer(raw.relay, base.relay),
        repeat: integer(raw.repeat, base.repeat),
        time: finite(raw.time, base.time),
      };
    case "setServo":
      return { type: "setServo", servo: integer(raw.servo, base.servo), pwm: integer(raw.pwm, base.pwm) };
    case "repeatServo":
      return {
        type: "repeatServo",
        servo: integer(raw.servo, base.servo),
        pwm: integer(raw.pwm, base.pwm),
        repeat: integer(raw.repeat, base.repeat),
        delayMs: integer(raw.delayMs, base.delayMs),
      };
    case "takeOff":
      return { type: "takeOff", altitude: finite(raw.altitude, base.altitude) };
    case "mountMode":
      return { type: "mountMode", mode: integer(raw.mode, base.mode) };
    case "buttonAxis0":
    case "buttonAxis1":
      return { type: base.type, min: integer(raw.min, base.min), max: integer(raw.max, base.max) };
    default:
      return base;
  }
}

/**
 * Turns untrusted JSON into a well-formed config: always 18 channels and 16 buttons, invalid entries replaced by
 * their defaults. Returns null when `raw` is not an object at all (nothing worth keeping).
 */
export function normalizeJoystickConfig(raw: unknown, vehicleType: string): JoystickConfig | null {
  if (!isObject(raw)) return null;
  const channels = Array.isArray(raw.channels) ? raw.channels : [];
  const buttons = Array.isArray(raw.buttons) ? raw.buttons : [];
  return {
    device: typeof raw.device === "string" ? raw.device : null,
    elevons: raw.elevons === true,
    manualControl: raw.manualControl === true,
    channels: Array.from({ length: JOYSTICK_CHANNELS }, (_, i) => {
      const entry = channels[i];
      if (!isObject(entry)) return defaultChannel();
      return {
        source: normalizeSource(entry.source),
        reverse: entry.reverse === true,
        expo: Math.max(-100, Math.min(100, integer(entry.expo, 0))),
      };
    }),
    buttons: Array.from({ length: JOYSTICK_BUTTONS }, (_, i) => {
      const entry = buttons[i];
      if (!isObject(entry)) return defaultButton();
      const code = entry.button;
      return {
        button: typeof code === "number" && Number.isInteger(code) && code >= 0 ? code : null,
        action: normalizeAction(entry.action, vehicleType),
      };
    }),
  };
}

/** Parses the text of an imported profile file; null when it is not JSON or not a profile. */
export function parseJoystickProfile(text: string, vehicleType: string): JoystickConfig | null {
  try {
    return normalizeJoystickConfig(JSON.parse(text), vehicleType);
  } catch {
    return null;
  }
}
