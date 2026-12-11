/**
 * Mock SITL simulator: a small catalog (some frames, controls and failures), a fake download, and a start that
 * connects the mock link like a real simulator would. Spread into the mock `Backend` by mockBackend.ts.
 */
import type { Backend, Unlisten } from "./api";
import type {
  ConnectionConfig,
  SitlBuild,
  SitlCatalog,
  SitlControl,
  SitlFailure,
  SitlFrame,
  SitlFrameMotor,
  SitlStatus,
} from "./types";
import { idleSitl } from "./types";

type SitlMock = Pick<
  Backend,
  | "sitlCatalog"
  | "sitlPrepare"
  | "sitlInspectModel"
  | "sitlStart"
  | "sitlStop"
  | "sitlReconnect"
  | "sitlStatus"
  | "sitlLog"
  | "sitlSetControl"
  | "sitlSetParam"
  | "sitlSetFailure"
  | "sitlClearFailures"
  | "sitlPickFile"
  | "onSitl"
  | "onSitlLog"
>;

type Deps = {
  connect: (config: ConnectionConfig) => Promise<void>;
  disconnect: () => Promise<void>;
  emitStatus: (severity: number, text: string) => void;
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function ring(angles: number[], ccw: boolean[], order?: number[]): SitlFrameMotor[] {
  return angles.map((angleDeg, i) => ({ number: i + 1, angleDeg, ccw: ccw[i], testOrder: order?.[i] ?? i + 1, lower: false }));
}

function frame(name: string, label: string, group: SitlFrame["group"], description: string, motors: SitlFrameMotor[]): SitlFrame {
  return { name, label, group, description, motors, defaultParams: ["copter.parm"] };
}

const OCTA_QUAD: SitlFrameMotor[] = [45, -45, -135, 135, -45, 45, 135, -135].map((angleDeg, i) => ({
  number: i + 1,
  angleDeg,
  ccw: [true, false, true, false, true, false, true, false][i],
  testOrder: [1, 7, 5, 3, 8, 2, 4, 6][i],
  lower: i >= 4,
}));

const FRAMES: SitlFrame[] = [
  frame("x", "Quad X", "quad", "Four motors in an X", ring([45, -135, -45, 135], [true, true, false, false], [1, 3, 4, 2])),
  frame("+", "Quad +", "quad", "Four motors in a cross", ring([90, -90, 0, 180], [true, true, false, false], [2, 4, 1, 3])),
  frame("hexax", "Hexa X", "hexa", "Six motors, two at the front", ring([90, -90, -30, 150, 30, -150], [false, true, false, true, true, false])),
  frame("hexa", "Hexa +", "hexa", "Six motors, one at the front", ring([0, 180, -120, 60, -60, 120], [false, true, false, true, true, false])),
  frame("y6", "Y6", "y6", "Three arms with two coaxial motors each", [
    ...ring([-60, 60, 180], [true, true, true]),
    ...ring([-60, 60, 180], [false, false, false]).map((m, i) => ({ ...m, number: i + 4, testOrder: i + 4, lower: true })),
  ]),
  frame("octa", "Octa +", "octa", "Eight motors in a ring", ring([0, 180, 45, 135, -45, -135, -90, 90], [false, false, true, true, true, true, false, false])),
  frame("octa-quad", "Octa-quad X (coaxial)", "octaQuad", "Four arms with two coaxial motors each", OCTA_QUAD),
  frame("octa-quad-cwx", "Octa-quad CW X (coaxial)", "octaQuad", "Coaxial octa, motors numbered clockwise", OCTA_QUAD),
];

function slider(
  id: string,
  group: SitlControl["group"],
  label: string,
  unit: string,
  [min, max, step]: [number, number, number],
  value: number,
  params: string[],
  extra: Partial<SitlControl> = {},
): SitlControl {
  return { id, group, label, description: label, unit, kind: "slider", min, max, step, default: value, options: [], advanced: false, params, ...extra };
}

const CONTROLS: SitlControl[] = [
  slider("wind_speed", "wind", "Wind speed", "m/s", [0, 30, 0.5], 0, ["SIM_WIND_SPD"]),
  slider("wind_dir", "wind", "Wind from", "°", [0, 359, 1], 180, ["SIM_WIND_DIR"], { kind: "direction" }),
  slider("wind_turb", "wind", "Turbulence", "m/s", [0, 10, 0.1], 0, ["SIM_WIND_TURB"]),
  slider("wind_profile", "wind", "Wind profile", "", [0, 2, 1], 0, ["SIM_WIND_T"], {
    kind: "select",
    advanced: true,
    options: [
      { value: 0, label: "Square law" },
      { value: 1, label: "Linear" },
      { value: 2, label: "Constant" },
    ],
  }),
  slider("gps_sats", "gps", "Satellites", "", [0, 30, 1], 10, ["SIM_GPS1_NUMSATS", "SIM_GPS_NUMSATS"]),
  slider("gps_noise", "gps", "Position noise", "m", [0, 10, 0.1], 0, ["SIM_GPS1_NOISE", "SIM_GPS_NOISE"]),
  slider("gps_lag", "gps", "Lag", "ms", [0, 500, 10], 100, ["SIM_GPS1_LAG_MS"], { advanced: true }),
  slider("acc_noise", "sensors", "Accelerometer noise", "m/s²", [0, 5, 0.05], 0, ["SIM_ACC1_RND"]),
  slider("baro_noise", "sensors", "Barometer noise", "m", [0, 5, 0.05], 0, ["SIM_BARO_RND"]),
  slider("vib_x", "vibration", "Frequency X", "Hz", [0, 250, 1], 0, ["SIM_VIB_FREQ_X"]),
  slider("batt_voltage", "battery", "Full voltage", "V", [0, 120, 0.1], 12.6, ["SIM_BATT_VOLTAGE"]),
  slider("batt_capacity", "battery", "Capacity", "Ah", [0, 300, 0.5], 0, ["SIM_BATT_CAP_AH"]),
  slider("speedup", "simulation", "Speed-up", "x", [0.5, 10, 0.5], 1, ["SIM_SPEEDUP"]),
  slider("frm_mass", "model", "Mass", "kg", [0.1, 500, 0.1], 3, ["SIM_FRM_MASS"]),
];

function failure(id: string, label: string, description: string, kind: SitlFailure["kind"], param: string): SitlFailure {
  return { id, label, description, kind, variants: [{ on: [[param, 1]], off: kind === "kick" ? [] : [[param, 0]] }] };
}

const FAILURES: SitlFailure[] = [
  failure("motor", "Motor failure", "Selected motors lose thrust (see Remaining thrust)", "motors", "SIM_ENGINE_FAIL"),
  failure("gps_loss", "GPS loss", "The GPS stops sending fixes", "toggle", "SIM_GPS1_ENABLE"),
  failure("gps_glitch", "GPS glitch", "The GPS position jumps about 60 m north-east", "toggle", "SIM_GPS1_GLTCH_X"),
  failure("gps_jam", "GPS jamming", "Jamming degrades the fix and accuracy", "toggle", "SIM_GPS1_JAM"),
  failure("rc_loss", "RC loss", "The receiver stops sending pulses (radio failsafe)", "toggle", "SIM_RC_FAIL"),
  failure("compass", "Compass failure", "Compass 1 stops reporting", "toggle", "SIM_MAG1_FAIL"),
  failure("baro", "Barometer failure", "The barometer stops reporting", "toggle", "SIM_BARO_DISABLE"),
  failure("baro_freeze", "Barometer frozen", "Not in this firmware (shows the disabled state)", "toggle", "SIM_BARO_FREEZE"),
  failure("imu", "IMU 1 failure", "Accelerometer and gyro 1 fail; the EKF has to switch lanes", "toggle", "SIM_ACC_FAIL_MSK"),
  failure("vibration", "High vibration", "Strong accelerometer noise at 80 Hz on every axis", "toggle", "SIM_VIB_FREQ_Y"),
  failure("shove", "Shove", "A 0.5 s push forward (15 m/s²)", "kick", "SIM_SHOVE_TIME"),
  failure("twist", "Twist", "A 0.5 s yaw twist", "kick", "SIM_TWIST_TIME"),
];

function build(id: string, label: string, kind: SitlBuild["kind"], version: string | null, cached: boolean): SitlBuild {
  return { id, label, kind, version, files: [{ url: `https://firmware.ardupilot.org/mock/${id}`, fileName: "arducopter" }], cached };
}

// `?mock=1&os=linux` shows the Linux version list instead of the three Windows channels.
const OS = typeof window !== "undefined" ? new URLSearchParams(window.location.search).get("os") : null;
const LINUX = OS === "linux" || OS === "linux-arm";

export function createSitlMock({ connect, disconnect, emitStatus }: Deps): SitlMock {
  const listeners = new Set<(s: SitlStatus) => void>();
  const logListeners = new Set<(line: string) => void>();
  const log: string[] = [];
  const cached = new Set<string>(["stable"]);
  let status: SitlStatus = { ...idleSitl };
  let running = false;

  const params: Record<string, number> = {};
  for (const control of CONTROLS) if (control.group !== "model") params[control.params[0]] = control.default;
  for (const f of FAILURES) if (f.id !== "baro_freeze") for (const [name, value] of f.variants[0].off) params[name] = value;
  params.SIM_SHOVE_TIME = 0;
  params.SIM_TWIST_TIME = 0;
  params.SIM_ENGINE_MUL = 0;

  function emit(next: Partial<SitlStatus>) {
    status = { ...status, ...next };
    listeners.forEach((cb) => cb(status));
  }
  function line(text: string) {
    log.push(text);
    if (log.length > 400) log.shift();
    logListeners.forEach((cb) => cb(text));
  }
  function builds(): SitlBuild[] {
    const list = LINUX
      ? [
          build("stable", "Stable (4.7.3)", "stable", "4.7.3", false),
          build("beta", "Beta (4.7.4)", "beta", "4.7.4", false),
          build("dev", "Dev (4.8.0)", "dev", "4.8.0", false),
          ...["4.7.3", "4.6.3", "4.5.7", "4.4.4", "4.3.8", "4.0.7"].map((v) => build(`stable-${v}`, v, "version", v, false)),
        ]
      : [build("stable", "Stable", "stable", null, false), build("beta", "Beta", "beta", null, false), build("dev", "Dev", "dev", null, false)];
    return list.map((b) => ({ ...b, cached: cached.has(b.id) }));
  }
  async function download(id: string) {
    const count = LINUX ? 1 : 11;
    for (let index = 1; index <= count; index += 1) {
      for (let done = 0; done <= 4; done += 1) {
        emit({ state: "downloading", download: { file: index === 1 ? "ArduCopter.exe" : `cyg${index}.dll`, index, count, done: done * 250_000, total: 1_000_000 } });
        await sleep(60);
      }
    }
    cached.add(id);
    emit({ state: "idle", download: null });
  }

  async function stop() {
    emit({ state: "stopping" });
    await sleep(200);
    if (running) await disconnect();
    running = false;
    line("Simulator stopped");
    emit({ ...idleSitl });
  }

  return {
    sitlCatalog: async () => {
      await sleep(200);
      const catalog: SitlCatalog = { platform: OS === "linux-arm" ? "linuxArm" : LINUX ? "linuxX64" : "windows", builds: builds(), frames: FRAMES, controls: CONTROLS, failures: FAILURES, error: null };
      return catalog;
    },
    async sitlPrepare(id, force) {
      if (force) cached.delete(id);
      if (!cached.has(id)) await download(id);
    },
    async sitlInspectModel(path, frameName) {
      await sleep(150);
      const coaxial = frameName?.startsWith("octa-quad") ?? false;
      return {
        fields: [
          { key: "mass", label: "Mass", value: 97 },
          { key: "num_motors", label: "Motors", value: 8 },
          { key: "diagonal_size", label: "Diagonal", value: 2.2 },
          { key: "hoverThrOut", label: "Hover throttle", value: 0.42 },
          { key: "refVoltage", label: "Battery voltage", value: 50.4 },
          { key: "battCapacityAh", label: "Battery capacity", value: 44 },
        ],
        momentInertia: [18.2, 18.2, 32.5],
        motors: [],
        ignored: path.toLowerCase().includes("heavy_octa") ? ["cg_offset", "thrust_curve"] : [],
        errors: [],
        warnings: coaxial ? [] : [`the model has 8 motors but the ${frameName ?? "chosen"} frame has a different count`],
      };
    },
    async sitlStart(request) {
      if (running) await stop();
      const id = request.binary.type === "build" ? request.binary.id : "custom";
      if (request.binary.type === "build" && !cached.has(id)) await download(id);
      const label = request.binary.type === "build" ? (builds().find((b) => b.id === id)?.label ?? id) : request.binary.path.split(/[\\/]/).pop()!;
      const model = request.modelPath ? request.modelPath.split(/[\\/]/).pop()! : null;
      for (const [controlId, value] of Object.entries(request.settings)) {
        const control = CONTROLS.find((c) => c.id === controlId);
        if (control) params[control.params[0]] = value;
      }
      emit({ ...idleSitl, state: "starting", build: label, frame: request.frame, model, pid: 4242 });
      line(`Starting SITL ${request.frame}${model ? ` with ${model}` : ""}`);
      await sleep(500);
      line("bind port 5760 for SERIAL0");
      line("SERIAL0 on TCP port 5760");
      line("Waiting for connection ....");
      emit({ state: "connecting" });
      await connect({ type: "tcp", host: "127.0.0.1", port: 5760 });
      running = true;
      line("Connection on serial port 5760");
      emit({ state: "running", startedMs: Date.now(), available: Object.keys(params), values: { ...params }, link: "Mock tcp link" });
      emitStatus(6, "SITL ready to fly");
      return status;
    },
    sitlStop: stop,
    async sitlReconnect() {
      if (!running) throw "the simulator is not running";
      await connect({ type: "tcp", host: "127.0.0.1", port: 5760 });
    },
    sitlStatus: async () => status,
    sitlLog: async () => [...log],
    async sitlSetControl(id, value) {
      const control = CONTROLS.find((c) => c.id === id);
      if (!control) throw `unknown control '${id}'`;
      const name = control.params.find((p) => p in params);
      if (!name) throw `not in this firmware: ${control.params.join(", ")}`;
      await sleep(80);
      params[name] = value;
      emit({ values: { ...params } });
    },
    async sitlSetParam(name, value) {
      if (!(name in params)) throw `${name} is not in this firmware`;
      await sleep(80);
      params[name] = value;
      emit({ values: { ...params } });
      return value;
    },
    async sitlSetFailure(id, active, value) {
      const f = FAILURES.find((x) => x.id === id);
      if (!f) throw `unknown failure '${id}'`;
      if (!(f.variants[0].on[0][0] in params)) throw `not in this firmware: ${f.variants[0].on[0][0]}`;
      await sleep(80);
      if (f.kind === "kick") {
        emitStatus(4, `${f.label} applied`);
        return;
      }
      const others = status.failures.filter((x) => x.id !== id);
      emit({ failures: active ? [...others, { id, value: value ?? 1 }] : others });
      emitStatus(active ? 2 : 6, `${f.label} ${active ? "started" : "cleared"}`);
    },
    async sitlClearFailures() {
      await sleep(80);
      emit({ failures: [] });
    },
    async sitlPickFile(kind) {
      await sleep(100);
      if (kind === "model") return "C:\\Users\\pilot\\models\\heavy_octa-v2.json";
      if (kind === "params") return "C:\\Users\\pilot\\models\\my_sitl.param";
      return "C:\\Users\\pilot\\ardupilot\\build\\sitl\\bin\\arducopter.exe";
    },
    onSitl: async (cb): Promise<Unlisten> => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    onSitlLog: async (cb): Promise<Unlisten> => {
      logListeners.add(cb);
      return () => logListeners.delete(cb);
    },
  };
}
