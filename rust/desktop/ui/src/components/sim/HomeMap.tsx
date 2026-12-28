/**
 * Takeoff location picker: a click on the map or a drag of the marker moves the simulator's home. The marker points
 * along the heading. Shares the "map.base" setting with the other maps.
 */
import L from "leaflet";
import "leaflet/dist/leaflet.css";
import { useEffect, useMemo, useRef, useState } from "react";
import { MapContainer, Marker, TileLayer, useMap, useMapEvents } from "react-leaflet";
import { Icon } from "../../icons/Icon";
import { loadSetting, saveSetting } from "../../storage";

// Tiles are fetched live for viewing only. Never bulk-download from tile.openstreetmap.org (AGENTS.md).
const BASE_LAYERS = {
  sat: {
    label: "Satellite",
    icon: "satellite",
    url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}",
    attribution: "Tiles © Esri — Source: Esri, Maxar, Earthstar Geographics, and the GIS User Community",
  },
  osm: {
    label: "Streets",
    icon: "streets",
    url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png",
    attribution: "© OpenStreetMap contributors",
  },
} as const;
type BaseKey = keyof typeof BASE_LAYERS;

type Props = {
  lat: number;
  lon: number;
  heading: number;
  disabled?: boolean;
  /** Bumped to fly the map to the current point (a location was picked from the list). */
  recenter: number;
  onPick: (lat: number, lon: number) => void;
};

function homeIcon(heading: number): L.DivIcon {
  const svg =
    `<svg viewBox="0 0 40 40" width="40" height="40" style="transform: rotate(${heading}deg)">` +
    `<circle cx="20" cy="20" r="9" fill="#ebcb8b" stroke="#2e3440" stroke-width="2"/>` +
    `<path d="M20 1 L26 12 L14 12 Z" fill="#ebcb8b" stroke="#2e3440" stroke-width="1.5" stroke-linejoin="round"/></svg>`;
  return L.divIcon({ className: "sim-home-icon", html: svg, iconSize: [40, 40], iconAnchor: [20, 20] });
}

function Behavior({ lat, lon, recenter, disabled, onPick }: Omit<Props, "heading">) {
  const map = useMap();
  const first = useRef(true);
  useMapEvents({
    click: (event) => {
      if (!disabled) onPick(event.latlng.lat, event.latlng.lng);
    },
  });
  useEffect(() => {
    // The page is hidden while another screen is shown: keep the map sized to its box.
    const observer = new ResizeObserver(() => map.invalidateSize());
    observer.observe(map.getContainer());
    return () => observer.disconnect();
  }, [map]);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      map.setView([lat, lon], 16);
    } else {
      map.flyTo([lat, lon], Math.max(map.getZoom(), 15), { duration: 0.6 });
    }
    // Only a pick from the list re-centres; clicks keep the view where the user put it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recenter]);
  return null;
}

export function HomeMap({ lat, lon, heading, disabled, recenter, onPick }: Props) {
  const [base, setBase] = useState<BaseKey>(() => loadSetting<BaseKey>("map.base", "sat"));
  const icon = useMemo(() => homeIcon(heading), [heading]);
  const layer = BASE_LAYERS[base];
  return (
    <div className="sim-map">
      <MapContainer center={[lat, lon]} zoom={16} minZoom={2} maxZoom={19} zoomControl worldCopyJump className="map">
        <TileLayer key={base} url={layer.url} attribution={layer.attribution} maxZoom={19} />
        <Marker
          position={[lat, lon]}
          icon={icon}
          draggable={!disabled}
          eventHandlers={{
            dragend: (event) => {
              const at = (event.target as L.Marker).getLatLng();
              onPick(at.lat, at.lng);
            },
          }}
        />
        <Behavior lat={lat} lon={lon} recenter={recenter} disabled={disabled} onPick={onPick} />
      </MapContainer>
      <div className="map-controls">
        {(Object.keys(BASE_LAYERS) as BaseKey[]).map((key) => (
          <button
            key={key}
            className={base === key ? "primary" : ""}
            onClick={() => {
              setBase(key);
              saveSetting("map.base", key);
            }}
          >
            <Icon name={BASE_LAYERS[key].icon} />
            {BASE_LAYERS[key].label}
          </button>
        ))}
      </div>
      {!disabled && <div className="sim-map-hint">Click the map or drag the marker to set the takeoff point</div>}
    </div>
  );
}
