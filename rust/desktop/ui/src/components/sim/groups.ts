import type { SitlControlGroup, SitlFrameGroup } from "../../types";

/** Order and titles of the simulation control sections. */
export const GROUPS: Array<{ id: SitlControlGroup; label: string }> = [
  { id: "wind", label: "Wind" },
  { id: "gps", label: "GPS" },
  { id: "sensors", label: "Sensors" },
  { id: "vibration", label: "Vibration" },
  { id: "battery", label: "Battery" },
  { id: "simulation", label: "Simulation" },
  { id: "model", label: "Model overrides" },
];

export const FRAME_GROUPS: Array<{ id: SitlFrameGroup; label: string }> = [
  { id: "quad", label: "Quad" },
  { id: "hexa", label: "Hexa" },
  { id: "y6", label: "Y6 (coaxial)" },
  { id: "octa", label: "Octa" },
  { id: "octaQuad", label: "Octa-quad (coaxial)" },
];
