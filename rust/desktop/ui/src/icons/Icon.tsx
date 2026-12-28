/** Icons and illustrations drawn in VectorCraft (sources in `design/`, see design/README.md). */
import { ART, ICONS } from "./generated";

export type IconName = keyof typeof ICONS;
export type ArtName = keyof typeof ART;

/** A 24x24 icon that follows the text colour. Decorative: the button or element around it carries the label. */
export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" dangerouslySetInnerHTML={{ __html: ICONS[name] }} />
  );
}

/** An illustration for an empty screen. */
export function Illustration({ name, width = 200 }: { name: ArtName; width?: number }) {
  return <svg className="illustration" viewBox={ART[name].viewBox} width={width} aria-hidden="true" dangerouslySetInnerHTML={{ __html: ART[name].body }} />;
}

/** Markup of a map marker, for Leaflet's `divIcon`; `heading` turns it clockwise, in degrees. */
export function markerSvg(name: ArtName, size: number, heading = 0): string {
  const { viewBox, body } = ART[name];
  return `<svg viewBox="${viewBox}" width="${size}" height="${size}" style="transform: rotate(${heading}deg)">${body}</svg>`;
}
