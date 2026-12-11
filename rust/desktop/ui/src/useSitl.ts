/** Simulator status and output, kept current from the `sitl` and `sitl-log` events. Used by App (SIM badge) and the Simulation page. */
import { useEffect, useState } from "react";
import { api } from "./api";
import type { SitlStatus } from "./types";
import { idleSitl } from "./types";

const LOG_LINES = 400;

export type SitlLive = { status: SitlStatus; log: string[]; clearLog: () => void };

export function useSitl(): SitlLive {
  const [status, setStatus] = useState<SitlStatus>(idleSitl);
  const [log, setLog] = useState<string[]>([]);

  useEffect(() => {
    let alive = true;
    const unlisten: Array<() => void> = [];
    api.onSitl((next) => alive && setStatus(next)).then((u) => (alive ? unlisten.push(u) : u()));
    api
      .onSitlLog((line) => alive && setLog((lines) => (lines.length >= LOG_LINES ? [...lines.slice(1 - LOG_LINES), line] : [...lines, line])))
      .then((u) => (alive ? unlisten.push(u) : u()));
    api.sitlStatus().then((s) => alive && setStatus(s)).catch(() => undefined);
    api.sitlLog().then((lines) => alive && setLog(lines)).catch(() => undefined);
    return () => {
      alive = false;
      unlisten.forEach((u) => u());
    };
  }, []);

  return { status, log, clearLog: () => setLog([]) };
}
