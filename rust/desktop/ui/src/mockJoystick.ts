/**
 * Mock joystick for the UI-only loop: a synthetic "Mock Joystick" whose axes move one at a time (so "Detect" has
 * something to find within its 10 s window) and whose buttons press in turn, plus the same refusals as the real
 * JoystickService and a simple linear PWM mapping so the output bars react to the config.
 * Spread into the mock `Backend` by mockBackend.ts.
 */
import type { Backend, Unlisten } from "./api";
import { idleJoystick, JOYSTICK_CHANNELS, type DeviceInfo, type JoystickConfig, type JoystickState } from "./types";

type Context = {
  isConnected: () => boolean;
};

type JoystickMock = Pick<
  Backend,
  | "joystickDevices"
  | "joystickStatus"
  | "joystickStart"
  | "joystickUpdate"
  | "joystickStop"
  | "joystickWatch"
  | "joystickSaveProfile"
  | "joystickLoadProfile"
  | "onJoystick"
>;

const DEVICE: DeviceInfo = {
  name: "Mock Joystick",
  axisCodes: [0, 1, 2, 3, 4, 5],
  buttonCodes: Array.from({ length: 12 }, (_, i) => i),
};

// Each axis (then the hat, vertical then horizontal) gets this long to sweep; a full cycle is a little over 10 s.
const SLOT_S = 1.5;
const SLOTS = DEVICE.axisCodes.length + 2;
// A button is held for 1 s out of every 2 s, in turn.
const BUTTON_PERIOD_S = 2;
const TICK_MS = 100;

type Pose = Pick<JoystickState, "axes" | "buttons" | "pov">;

/** The fake stick position `t` seconds in: one axis at a time sweeps -1..1..-1, the hat follows, buttons press in turn. */
function pose(t: number): Pose {
  const slot = Math.floor(t / SLOT_S) % SLOTS;
  const phase = (t % SLOT_S) / SLOT_S;
  const axes = DEVICE.axisCodes.map((code) => ({ code, value: code === slot ? Math.sin(phase * 2 * Math.PI) : 0 }));
  const hatOn = phase >= 0.25 && phase < 0.75;
  const pov: [number, number] = [slot === DEVICE.axisCodes.length + 1 && hatOn ? 1 : 0, slot === DEVICE.axisCodes.length && hatOn ? 1 : 0];
  const held = t % BUTTON_PERIOD_S < 1;
  const buttons = held ? [Math.floor(t / BUTTON_PERIOD_S) % DEVICE.buttonCodes.length] : [];
  return { axes, buttons, pov };
}

const clampPwm = (value: number) => Math.max(1000, Math.min(2000, Math.round(value)));

/** PWM per channel from the config: linear 1000..2000 with reverse (expo is not modelled in the mock). */
function outputs(config: JoystickConfig, now: Pose): number[] {
  const out = Array.from({ length: JOYSTICK_CHANNELS }, (_, i) => {
    const channel = config.channels[i];
    if (!channel) return 0;
    const sign = channel.reverse ? -1 : 1;
    const source = channel.source;
    switch (source.type) {
      case "pass":
        return 1500;
      case "axis":
        return clampPwm(1500 + sign * 500 * (now.axes.find((a) => a.code === source.code)?.value ?? 0));
      case "hatUpDown":
        return clampPwm(1500 + sign * 500 * now.pov[1]);
      case "hatLeftRight":
        return clampPwm(1500 + sign * 500 * now.pov[0]);
      case "buttonAxis0":
      case "buttonAxis1": {
        // The button axes are driven by the buttons whose action is the same button-axis: pressed = max, released = min.
        const driver = config.buttons.find((b) => b.action.type === source.type && b.button !== null);
        if (!driver || (driver.action.type !== "buttonAxis0" && driver.action.type !== "buttonAxis1")) return 1500;
        const pressed = now.buttons.includes(driver.button as number);
        return clampPwm(pressed ? driver.action.max : driver.action.min);
      }
      default:
        // "none" is not controlled; "release" hands the channel back to the pilot, which the UI shows as empty too.
        return 0;
    }
  });
  if (config.elevons && out[0] && out[1]) {
    const roll = out[0] - 1500;
    const pitch = out[1] - 1500;
    out[0] = clampPwm((pitch - roll) / 2 + 1500);
    out[1] = clampPwm((pitch + roll) / 2 + 1500);
  }
  return out;
}

export function createJoystickMock({ isConnected }: Context): JoystickMock {
  const listeners = new Set<(s: JoystickState) => void>();
  let watching: string | null = null;
  let running = false;
  let config: JoystickConfig | null = null;
  let message = "";
  let startedAt = Date.now();
  let timer: ReturnType<typeof setInterval> | null = null;
  let savedProfile: string | null = null;
  // What the last emitted state held, to emit on change only when nobody is watching.
  let live: Pose = { axes: [], buttons: [], pov: [0, 0] };

  const nowS = () => (Date.now() - startedAt) / 1000;

  function snapshot(): JoystickState {
    const active = watching !== null || running;
    return {
      ...idleJoystick,
      devices: [DEVICE],
      device: running ? (config?.device ?? null) : watching,
      running,
      watching: watching !== null,
      message,
      axes: active ? live.axes : [],
      buttons: active ? live.buttons : [],
      pov: active ? live.pov : [0, 0],
      channels: running && config ? outputs(config, live) : Array.from({ length: JOYSTICK_CHANNELS }, () => 0),
    };
  }

  function emit() {
    const state = snapshot();
    listeners.forEach((cb) => cb(state));
  }

  function tick() {
    if (running && !isConnected()) {
      running = false;
      message = "Released: vehicle disconnected";
      emit();
    }
    if (watching === null && !running) {
      if (timer) clearInterval(timer);
      timer = null;
      return;
    }
    live = pose(nowS());
    // The real service emits ~10 Hz only while watching; otherwise just on a change of running/message.
    if (watching !== null) emit();
  }

  function ensureTimer() {
    if (!timer) {
      startedAt = Date.now();
      timer = setInterval(tick, TICK_MS);
    }
  }

  const check = (next: JoystickConfig) => {
    if (!isConnected()) throw "no vehicle connected";
    if (next.device === null) throw "no joystick selected";
    if (next.device !== DEVICE.name) throw "joystick not found";
  };

  return {
    joystickDevices: async () => [DEVICE],
    joystickStatus: async () => snapshot(),
    async joystickStart(next) {
      check(next);
      config = next;
      running = true;
      message = "Joystick active";
      ensureTimer();
      emit();
    },
    async joystickUpdate(next) {
      // Like the service, an update only makes sense while running; it never starts anything.
      if (!running) return;
      config = next;
      emit();
    },
    async joystickStop() {
      if (!running) return;
      running = false;
      message = "Joystick stopped";
      emit();
    },
    async joystickWatch(enabled, device) {
      if (enabled) {
        if (device !== DEVICE.name) throw "joystick not found";
        watching = device;
        ensureTimer();
      } else {
        watching = null;
      }
      emit();
    },
    async joystickSaveProfile(json) {
      savedProfile = json;
      return "mock-joystick-profile.json";
    },
    // Null (cancelled) until something was saved, like closing the native dialog.
    joystickLoadProfile: async () => savedProfile,
    async onJoystick(cb: (s: JoystickState) => void): Promise<Unlisten> {
      listeners.add(cb);
      return () => {
        listeners.delete(cb);
      };
    },
  };
}
