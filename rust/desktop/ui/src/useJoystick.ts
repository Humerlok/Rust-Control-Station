/**
 * Joystick state: one snapshot (`api.joystickStatus`) then live updates (`api.onJoystick`). Used by the Actions panel
 * (always mounted, so the ON/OFF badge is right even with the setup pop-up closed) and by the pop-up itself.
 * The control loop runs in the backend; closing the pop-up never touches it.
 */
import { useCallback, useEffect, useState } from "react";
import { api, type Unlisten } from "./api";
import { idleJoystick, type JoystickState } from "./types";

export function useJoystick(): { state: JoystickState; refreshDevices: () => Promise<void> } {
  const [state, setState] = useState<JoystickState>(idleJoystick);

  useEffect(() => {
    // `alive` guards against the effect being cleaned up while the async setup is still awaiting
    let alive = true;
    let unlisten: Unlisten | null = null;
    (async () => {
      try {
        const initial = await api.joystickStatus();
        if (alive) setState(initial);
      } catch {
        // the first event will fill the state
      }
      const stop = await api.onJoystick(setState);
      if (alive) unlisten = stop;
      else stop();
    })();
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  // Events only carry the device list when it changes, so a manual "refresh" asks for it and patches the state.
  const refreshDevices = useCallback(async () => {
    const devices = await api.joystickDevices();
    setState((current) => ({ ...current, devices }));
  }, []);

  return { state, refreshDevices };
}
