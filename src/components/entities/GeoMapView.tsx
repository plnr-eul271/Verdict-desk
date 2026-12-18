import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Camera,
  Crosshair,
  ExternalLink,
  Layers,
  Loader2,
  MapPin,
  RefreshCw,
  X,
} from "lucide-react";
import { useGeoMapStore } from "../../store/geomapStore";
import type {
  GeoMapQuery,
  GeoMarker,
  GeoMarkerKind,
} from "../../types";

const WORLD_SIZE = 1000;
const VIEW_WIDTH = 1000;
const VIEW_HEIGHT = 700;

const MARKER_COLORS: Record<GeoMarkerKind, string> = {
  photo: "#10b981",
  entity: "#4f46e5",
  case: "#f59e0b",
};

const OBJECT_TYPES = [
  { value: "", label: "Any object type" },
  { value: "factory", label: "Factory" },
  { value: "landfill", label: "Landfill" },
  { value: "water", label: "Water body" },
  { value: "forest", label: "Forest" },
  { value: "office", label: "Office" },
  { value: "other", label: "Other" },
];

interface Transform {
  x: number;
  y: number;
  k: number;
}

function project(lat: number, lon: number): { x: number; y: number } {
  const clampedLat = Math.max(-85.0511, Math.min(85.0511, lat));
  const x = ((lon + 180) / 360) * WORLD_SIZE;
  const latRad = (clampedLat * Math.PI) / 180;
  const mercator = Math.log(Math.tan(latRad) + 1 / Math.cos(latRad));
  const y = ((1 - mercator / Math.PI) / 2) * WORLD_SIZE;
  return { x, y };
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function fitTransform(markers: GeoMarker[]): Transform {
  if (markers.length === 0) {
    return { x: 150, y: 0, k: 0.7 };
  }
  let minX = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;
  for (const marker of markers) {
    const point = project(marker.lat, marker.lon);
    minX = Math.min(minX, point.x);
    maxX = Math.max(maxX, point.x);
    minY = Math.min(minY, point.y);
    maxY = Math.max(maxY, point.y);
  }
  const spanX = Math.max(maxX - minX, 1);
  const spanY = Math.max(maxY - minY, 1);
  const k = clamp(Math.min(860 / spanX, 540 / spanY), 0.55, 14);
  const centerX = (minX + maxX) / 2;
  const centerY = (minY + maxY) / 2;
  return {
    k,
    x: VIEW_WIDTH / 2 - centerX * k,
    y: VIEW_HEIGHT / 2 - centerY * k,
  };
}

function formatDateTime(raw: string | null): string {
  if (!raw) {
    return "—";
  }
  return raw.replace("T", " ").replace("Z", "").slice(0, 16);
}

export default function GeoMapView({ onOpenCase }: { onOpenCase: (caseId: string) => void }) {
  const payload = useGeoMapStore((state) => state.payload);
  const loading = useGeoMapStore((state) => state.loading);
  const error = useGeoMapStore((state) => state.error);
  const selectedMarkerId = useGeoMapStore((state) => state.selectedMarkerId);
  const loadMap = useGeoMapStore((state) => state.loadMap);
  const selectMarker = useGeoMapStore((state) => state.selectMarker);

  const svgRef = useRef<SVGSVGElement | null>(null);
  const dragRef = useRef<{
    pointerId: number;
    startClientX: number;
    startClientY: number;
    originX: number;
    originY: number;
  } | null>(null);

  const [transform, setTransform] = useState<Transform>({ x: 150, y: 0, k: 0.7 });
  const [centerLat, setCenterLat] = useState("");
  const [centerLon, setCenterLon] = useState("");
  const [radiusKm, setRadiusKm] = useState("50");
  const [clusterEnabled, setClusterEnabled] = useState(true);
  const [clusterRadiusMeters, setClusterRadiusMeters] = useState("250");
  const [includePhotos, setIncludePhotos] = useState(true);
  const [includeEntities, setIncludeEntities] = useState(true);
  const [includeCases, setIncludeCases] = useState(true);
  const [objectType, setObjectType] = useState("");
  const [caseId, setCaseId] = useState("");
  const [localError, setLocalError] = useState<string | null>(null);

  const lonLines = useMemo(
    () => Array.from({ length: 13 }, (_, index) => -180 + index * 30),
    [],
  );
  const latLines = useMemo(
    () => Array.from({ length: 11 }, (_, index) => -75 + index * 15),
    [],
  );

  useEffect(() => {
    void loadMap();
  }, [loadMap]);

  useEffect(() => {
    if (payload) {
      setTransform(fitTransform(payload.markers));
    }
  }, [payload]);

  useEffect(() => {
    const svg = svgRef.current;
    if (!svg) {
      return;
    }
    const toSvgPoint = (clientX: number, clientY: number) => {
      const rect = svg.getBoundingClientRect();
      const scale = Math.min(rect.width / VIEW_WIDTH, rect.height / VIEW_HEIGHT) || 1;
      const offsetX = (rect.width - VIEW_WIDTH * scale) / 2;
      const offsetY = (rect.height - VIEW_HEIGHT * scale) / 2;
      return {
        x: (clientX - rect.left - offsetX) / scale,
        y: (clientY - rect.top - offsetY) / scale,
      };
    };
    const handleWheel = (event: WheelEvent) => {
      event.preventDefault();
      const point = toSvgPoint(event.clientX, event.clientY);
      const factor = event.deltaY < 0 ? 1.15 : 1 / 1.15;
      setTransform((previous) => {
        const k = clamp(previous.k * factor, 0.3, 26);
        const ratio = k / previous.k;
        return {
          k,
          x: point.x - (point.x - previous.x) * ratio,
          y: point.y - (point.y - previous.y) * ratio,
        };
      });
    };
    svg.addEventListener("wheel", handleWheel, { passive: false });
    return () => svg.removeEventListener("wheel", handleWheel);
  }, []);

  const handlePointerDown = (event: React.PointerEvent<SVGRectElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = {
      pointerId: event.pointerId,
      startClientX: event.clientX,
      startClientY: event.clientY,
      originX: transform.x,
      originY: transform.y,
    };
  };

  const handlePointerMove = (event: React.PointerEvent<SVGRectElement>) => {
    const drag = dragRef.current;
    const svg = svgRef.current;
    if (!drag || !svg) {
      return;
    }
    const rect = svg.getBoundingClientRect();
    const scale = Math.min(rect.width / VIEW_WIDTH, rect.height / VIEW_HEIGHT) || 1;
    const dx = (event.clientX - drag.startClientX) / scale;
    const dy = (event.clientY - drag.startClientY) / scale;
    setTransform((previous) => ({
      ...previous,
      x: drag.originX + dx,
      y: drag.originY + dy,
    }));
  };

  const handlePointerUp = (event: React.PointerEvent<SVGRectElement>) => {
    if (dragRef.current?.pointerId === event.pointerId) {
      dragRef.current = null;
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const zoomBy = (factor: number) => {
    setTransform((previous) => {
      const k = clamp(previous.k * factor, 0.3, 26);
      const ratio = k / previous.k;
      return {
        k,
        x: VIEW_WIDTH / 2 - (VIEW_WIDTH / 2 - previous.x) * ratio,
        y: VIEW_HEIGHT / 2 - (VIEW_HEIGHT / 2 - previous.y) * ratio,
      };
    });
  };

  const buildQuery = (): GeoMapQuery | null => {
    const latText = centerLat.trim();
    const lonText = centerLon.trim();
    if ((latText && !lonText) || (!latText && lonText)) {
      setLocalError("Provide both center latitude and longitude, or leave both empty.");
      return null;
    }
    const lat = latText ? Number(latText) : null;
    const lon = lonText ? Number(lonText) : null;
    if ((lat !== null && !Number.isFinite(lat)) || (lon !== null && !Number.isFinite(lon))) {
      setLocalError("Center coordinates must be numeric.");
      return null;
    }
    const radius = radiusKm.trim() ? Number(radiusKm) : null;
    if (radius !== null && (!Number.isFinite(radius) || radius <= 0)) {
      setLocalError("Radius must be a positive number of kilometers.");
      return null;
    }
    const clusterRadius = clusterRadiusMeters.trim() ? Number(clusterRadiusMeters) : 250;
    if (!Number.isFinite(clusterRadius) || clusterRadius <= 0) {
      setLocalError("Cluster radius must be a positive number of meters.");
      return null;
    }
    setLocalError(null);
    return {
      centerLat: lat,
      centerLon: lon,
      radiusMeters: lat !== null && lon !== null && radius !== null ? radius * 1000 : null,
      cluster: clusterEnabled,
      clusterRadiusMeters: clusterRadius,
      includePhotos,
      includeEntities,
      includeCases,
      objectType: objectType || null,
      caseId: caseId.trim() || null,
    };
  };

  const applyQuery = () => {
    const query = buildQuery();
    if (query) {
      void loadMap(query);
    }
  };

  const clearFilters = () => {
    setCenterLat("");
    setCenterLon("");
    setRadiusKm("50");
    setClusterEnabled(true);
    setClusterRadiusMeters("250");
    setIncludePhotos(true);
    setIncludeEntities(true);
    setIncludeCases(true);
    setObjectType("");
    setCaseId("");
    setLocalError(null);
    void loadMap({});
  };

  const selectedMarker = payload?.markers.find((marker) => marker.id === selectedMarkerId) ?? null;
  const linkedCases = selectedMarker
    ? Array.from(
        new Set(
          [selectedMarker.caseId, ...selectedMarker.linkedCaseIds].filter(
            (value): value is string => Boolean(value),
          ),
        ),
      )
    : [];
  const showClusters =
    clusterEnabled && (payload?.clusters.length ?? 0) > 1 && transform.k < 1.8;

  const handleClusterClick = (lat: number, lon: number) => {
    const point = project(lat, lon);
    setTransform((previous) => {
      const k = clamp(Math.max(previous.k * 2, 2.4), 0.5, 20);
      return {
        k,
        x: VIEW_WIDTH / 2 - point.x * k,
        y: VIEW_HEIGHT / 2 - point.y * k,
      };
    });
  };

  return (
    <div className="space-y-5">
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="flex items-center gap-2 text-lg font-semibold tracking-tight text-slate-900">
              <MapPin className="h-5 w-5 text-emerald-600" />
              Offline Geo-Map & EXIF Field Photo Layer
            </h2>
            <p className="mt-1 text-sm text-slate-500">
              Aggregated EXIF-geotagged field photos, geo-linked entities and case pins with
              Haversine radius filtering, clustering and deep-links to cases.
            </p>
          </div>
          <button
            type="button"
            onClick={() => void loadMap()}
            disabled={loading}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            Refresh map
          </button>
        </div>

        <div className="mt-4 grid gap-2 border-t border-slate-100 pt-4 sm:grid-cols-2 lg:grid-cols-6">
          <input
            placeholder="Center latitude"
            value={centerLat}
            onChange={(event) => setCenterLat(event.target.value)}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          />
          <input
            placeholder="Center longitude"
            value={centerLon}
            onChange={(event) => setCenterLon(event.target.value)}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          />
          <label className="flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-500">
            Radius km
            <input
              value={radiusKm}
              onChange={(event) => setRadiusKm(event.target.value)}
              className="ml-auto w-16 bg-transparent text-right text-xs text-slate-800 outline-none"
            />
          </label>
          <label className="flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-500">
            Cluster m
            <input
              value={clusterRadiusMeters}
              onChange={(event) => setClusterRadiusMeters(event.target.value)}
              className="ml-auto w-16 bg-transparent text-right text-xs text-slate-800 outline-none"
            />
          </label>
          <select
            value={objectType}
            onChange={(event) => setObjectType(event.target.value)}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          >
            {OBJECT_TYPES.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <input
            placeholder="Case ID deep-link filter"
            value={caseId}
            onChange={(event) => setCaseId(event.target.value)}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          />
          <div className="flex flex-wrap items-center gap-3 sm:col-span-2 lg:col-span-6">
            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600">
              <input
                type="checkbox"
                checked={includePhotos}
                onChange={(event) => setIncludePhotos(event.target.checked)}
                className="h-3.5 w-3.5 rounded border-slate-300"
              />
              Field photos
            </label>
            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600">
              <input
                type="checkbox"
                checked={includeEntities}
                onChange={(event) => setIncludeEntities(event.target.checked)}
                className="h-3.5 w-3.5 rounded border-slate-300"
              />
              Entities
            </label>
            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600">
              <input
                type="checkbox"
                checked={includeCases}
                onChange={(event) => setIncludeCases(event.target.checked)}
                className="h-3.5 w-3.5 rounded border-slate-300"
              />
              Cases
            </label>
            <label className="inline-flex items-center gap-1.5 text-xs text-slate-600">
              <input
                type="checkbox"
                checked={clusterEnabled}
                onChange={(event) => setClusterEnabled(event.target.checked)}
                className="h-3.5 w-3.5 rounded border-slate-300"
              />
              Cluster markers
            </label>
            <div className="ml-auto flex gap-2">
              <button
                type="button"
                onClick={applyQuery}
                className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
              >
                <Crosshair className="h-3.5 w-3.5" />
                Apply map filters
              </button>
              <button
                type="button"
                onClick={clearFilters}
                className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
              >
                Clear
              </button>
            </div>
          </div>
        </div>

        {(localError || error) && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-xs text-rose-800">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="break-words">{localError ?? error}</span>
          </div>
        )}
      </section>

      <div className="grid gap-5 lg:grid-cols-[1fr_320px]">
        <section className="relative overflow-hidden rounded-2xl border border-slate-200 bg-slate-950 shadow-sm">
          <div className="pointer-events-none absolute left-3 top-3 z-10 flex flex-wrap items-center gap-2 text-[11px] text-slate-200">
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.totalPhotos ?? 0} photos
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.totalEntities ?? 0} entities
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.totalCases ?? 0} cases
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.clusters.length ?? 0} clusters
            </span>
          </div>
          <div className="pointer-events-auto absolute right-3 top-3 z-10 flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => zoomBy(1.3)}
              title="Zoom in"
              className="rounded-lg border border-white/10 bg-black/40 px-2 py-1 text-xs font-semibold text-white transition hover:bg-black/60"
            >
              +
            </button>
            <button
              type="button"
              onClick={() => zoomBy(1 / 1.3)}
              title="Zoom out"
              className="rounded-lg border border-white/10 bg-black/40 px-2 py-1 text-xs font-semibold text-white transition hover:bg-black/60"
            >
              −
            </button>
            <button
              type="button"
              onClick={() => payload && setTransform(fitTransform(payload.markers))}
              title="Fit markers"
              className="rounded-lg border border-white/10 bg-black/40 p-1.5 text-white transition hover:bg-black/60"
            >
              <Layers className="h-3.5 w-3.5" />
            </button>
          </div>

          {loading && !payload ? (
            <div className="flex h-[560px] items-center justify-center gap-2 text-sm text-slate-300">
              <Loader2 className="h-4 w-4 animate-spin" />
              Aggregating geo markers…
            </div>
          ) : (
            <svg
              ref={svgRef}
              viewBox={`0 0 ${VIEW_WIDTH} ${VIEW_HEIGHT}`}
              preserveAspectRatio="xMidYMid meet"
              className="h-[560px] w-full touch-none"
            >
              <defs>
                <radialGradient id="geo-bg" cx="50%" cy="45%" r="75%">
                  <stop offset="0%" stopColor="#0f2740" />
                  <stop offset="100%" stopColor="#020617" />
                </radialGradient>
              </defs>
              <rect
                width={VIEW_WIDTH}
                height={VIEW_HEIGHT}
                fill="url(#geo-bg)"
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                onPointerCancel={handlePointerUp}
                onClick={() => selectMarker(null)}
              />
              <g transform={`translate(${transform.x} ${transform.y}) scale(${transform.k})`}>
                <g pointerEvents="none">
                  {lonLines.map((lon) => {
                    const top = project(85, lon);
                    const bottom = project(-85, lon);
                    return (
                      <g key={`lon-${lon}`}>
                        <line
                          x1={top.x}
                          y1={top.y}
                          x2={bottom.x}
                          y2={bottom.y}
                          stroke="#334155"
                          strokeWidth={1 / transform.k}
                          opacity={0.55}
                        />
                        <text
                          x={top.x + 4 / transform.k}
                          y={top.y + 12 / transform.k}
                          fontSize={9 / transform.k}
                          fill="#64748b"
                        >
                          {lon}°
                        </text>
                      </g>
                    );
                  })}
                  {latLines.map((lat) => {
                    const left = project(lat, -180);
                    const right = project(lat, 180);
                    return (
                      <g key={`lat-${lat}`}>
                        <line
                          x1={left.x}
                          y1={left.y}
                          x2={right.x}
                          y2={right.y}
                          stroke="#334155"
                          strokeWidth={1 / transform.k}
                          opacity={0.55}
                        />
                        <text
                          x={left.x + 4 / transform.k}
                          y={left.y - 3 / transform.k}
                          fontSize={9 / transform.k}
                          fill="#64748b"
                        >
                          {lat}°
                        </text>
                      </g>
                    );
                  })}
                </g>

                {showClusters
                  ? payload?.clusters.map((cluster) => {
                      const point = project(cluster.lat, cluster.lon);
                      const radius = 12 + Math.min(20, Math.sqrt(cluster.count) * 4);
                      return (
                        <g
                          key={cluster.id}
                          transform={`translate(${point.x} ${point.y})`}
                          onClick={(event) => {
                            event.stopPropagation();
                            handleClusterClick(cluster.lat, cluster.lon);
                          }}
                          className="cursor-pointer"
                        >
                          <title>{`${cluster.count} markers`}</title>
                          <circle
                            r={radius}
                            fill="#6366f1"
                            fillOpacity={0.82}
                            stroke="#e0e7ff"
                            strokeWidth={1.5}
                          />
                          <text
                            textAnchor="middle"
                            dominantBaseline="central"
                            fontSize={11}
                            fontWeight={700}
                            fill="#ffffff"
                            className="pointer-events-none select-none"
                          >
                            {cluster.count}
                          </text>
                        </g>
                      );
                    })
                  : payload?.markers.map((marker) => {
                      const point = project(marker.lat, marker.lon);
                      const selected = marker.id === selectedMarkerId;
                      const radius = marker.kind === "photo" ? 7.5 : marker.kind === "entity" ? 8.5 : 7;
                      const color = MARKER_COLORS[marker.kind];
                      return (
                        <g
                          key={marker.id}
                          transform={`translate(${point.x} ${point.y})`}
                          onClick={(event) => {
                            event.stopPropagation();
                            selectMarker(marker.id);
                          }}
                          className="cursor-pointer"
                        >
                          <title>{`${marker.title} (${marker.kind})`}</title>
                          {selected && (
                            <circle
                              r={radius + 6}
                              fill="none"
                              stroke="#f8fafc"
                              strokeWidth={2}
                              opacity={0.75}
                            />
                          )}
                          <circle
                            r={radius}
                            fill={color}
                            stroke={selected ? "#ffffff" : "#0f172a"}
                            strokeWidth={selected ? 2.5 : 1.5}
                          />
                          <circle r={radius / 3} fill="#ffffff" opacity={0.85} />
                        </g>
                      );
                    })}
              </g>
            </svg>
          )}
        </section>

        <aside className="rounded-2xl border border-slate-200 bg-white p-4 shadow-sm">
          {selectedMarker ? (
            <div className="space-y-4">
              <div className="flex items-start justify-between gap-2">
                <div>
                  <span
                    className="inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-semibold text-white"
                    style={{ backgroundColor: MARKER_COLORS[selectedMarker.kind] }}
                  >
                    {selectedMarker.kind}
                  </span>
                  <h3 className="mt-2 break-words text-sm font-semibold text-slate-900">
                    {selectedMarker.title}
                  </h3>
                  {selectedMarker.subtitle && (
                    <p className="text-xs text-slate-500">{selectedMarker.subtitle}</p>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => selectMarker(null)}
                  className="rounded-lg border border-slate-200 p-1 text-slate-500 hover:bg-slate-50"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>

              {selectedMarker.thumbnailDataUrl && (
                <img
                  src={selectedMarker.thumbnailDataUrl}
                  alt={`Field photo ${selectedMarker.title}`}
                  className="h-44 w-full rounded-xl border border-slate-200 object-cover"
                />
              )}

              <dl className="space-y-1.5 rounded-xl border border-slate-200 bg-slate-50 p-3 text-xs">
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Coordinates</dt>
                  <dd className="font-mono text-[11px] text-slate-700">
                    {selectedMarker.lat.toFixed(5)}, {selectedMarker.lon.toFixed(5)}
                  </dd>
                </div>
                {selectedMarker.distanceMeters !== null && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Distance</dt>
                    <dd className="text-slate-700">
                      {Math.round(selectedMarker.distanceMeters).toLocaleString()} m
                    </dd>
                  </div>
                )}
                {selectedMarker.takenAt && (
                  <div className="flex justify-between gap-2">
                    <dt className="flex items-center gap-1 text-slate-400">
                      <Camera className="h-3 w-3" /> Taken
                    </dt>
                    <dd className="text-slate-700">{formatDateTime(selectedMarker.takenAt)}</dd>
                  </div>
                )}
                {selectedMarker.camera && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Camera</dt>
                    <dd className="text-right text-slate-700">{selectedMarker.camera}</dd>
                  </div>
                )}
                {selectedMarker.caseTitle && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Case</dt>
                    <dd className="text-right text-slate-700">{selectedMarker.caseTitle}</dd>
                  </div>
                )}
                {selectedMarker.entityName && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Entity</dt>
                    <dd className="text-right text-slate-700">{selectedMarker.entityName}</dd>
                  </div>
                )}
                {selectedMarker.linkedEntityNames.length > 0 && (
                  <div>
                    <dt className="text-slate-400">Geo-linked entities</dt>
                    <dd className="mt-1 flex flex-wrap gap-1">
                      {selectedMarker.linkedEntityNames.map((name) => (
                        <span
                          key={name}
                          className="rounded-full border border-indigo-200 bg-indigo-50 px-2 py-0.5 text-[10px] font-medium text-indigo-700"
                        >
                          {name}
                        </span>
                      ))}
                    </dd>
                  </div>
                )}
                {selectedMarker.totalFinesRub !== null && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Total fines</dt>
                    <dd className="text-slate-700">
                      {selectedMarker.totalFinesRub.toLocaleString()} ₽
                    </dd>
                  </div>
                )}
                {selectedMarker.filePath && (
                  <div>
                    <dt className="text-slate-400">File</dt>
                    <dd className="mt-0.5 break-all font-mono text-[10px] text-slate-600">
                      {selectedMarker.filePath}
                    </dd>
                  </div>
                )}
              </dl>

              {linkedCases.length > 0 && (
                <div>
                  <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                    Jump to case
                  </p>
                  <div className="space-y-1.5">
                    {linkedCases.map((linkedCaseId) => (
                      <button
                        key={linkedCaseId}
                        type="button"
                        onClick={() => onOpenCase(linkedCaseId)}
                        className="flex w-full items-center justify-between gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-left text-xs font-medium text-amber-800 transition hover:bg-amber-100"
                      >
                        <span className="truncate">{linkedCaseId}</span>
                        <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {selectedMarker.deepLink && (
                <p className="break-all rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 font-mono text-[10px] text-slate-500">
                  {selectedMarker.deepLink}
                </p>
              )}
            </div>
          ) : (
            <div className="flex h-full min-h-[300px] flex-col items-center justify-center text-center">
              <MapPin className="h-8 w-8 text-slate-300" />
              <p className="mt-2 text-sm font-medium text-slate-600">Inspect a map marker</p>
              <p className="mt-1 text-xs text-slate-400">
                Click a photo, entity or case pin to view thumbnail, EXIF metadata and jump to the
                linked case. Scroll to zoom, drag to pan.
              </p>
              <div className="mt-4 w-full space-y-1.5">
                {(["photo", "entity", "case"] as GeoMarkerKind[]).map((kind) => (
                  <div
                    key={kind}
                    className="flex items-center gap-2 rounded-lg border border-slate-100 px-2.5 py-1 text-[11px] text-slate-500"
                  >
                    <span
                      className="h-2.5 w-2.5 rounded-full"
                      style={{ backgroundColor: MARKER_COLORS[kind] }}
                    />
                    {kind === "photo" ? "EXIF field photos" : kind === "entity" ? "Entity sites" : "Case pins"}
                  </div>
                ))}
              </div>
              {payload && payload.markers.length === 0 && (
                <p className="mt-4 text-xs text-slate-400">
                  No geo-tagged markers match the current filters.
                </p>
              )}
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}
