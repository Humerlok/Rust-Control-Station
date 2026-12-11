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
