import { useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  ExternalLink,
  Loader2,
  Maximize2,
  Network,
  RefreshCw,
  Search,
  Sparkles,
} from "lucide-react";
import { useGraphStore } from "../../store/graphStore";
import type {
  GraphEdge,
  GraphNode,
  GraphNodeType,
  GraphPayload,
} from "../../types";

const NODE_COLORS: Record<GraphNodeType, string> = {
  person: "#f97316",
  organization: "#4f46e5",
  cadastral_object: "#0ea5e9",
  address: "#14b8a6",
  case: "#e11d48",
  document: "#8b5cf6",
};

const NODE_TYPE_OPTIONS: { value: GraphNodeType | ""; label: string }[] = [
  { value: "", label: "All entity types" },
  { value: "person", label: "Persons" },
  { value: "organization", label: "Organizations" },
  { value: "cadastral_object", label: "Cadastral objects" },
  { value: "address", label: "Addresses" },
  { value: "case", label: "Cases" },
  { value: "document", label: "Documents" },
];

interface LayoutPoint {
  x: number;
  y: number;
}

function hashString(value: string): number {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

function computeLayout(nodes: GraphNode[], edges: GraphEdge[]): Map<string, LayoutPoint> {
  const positions = new Map<string, LayoutPoint>();
  if (nodes.length === 0) {
    return positions;
  }
  const width = 1000;
  const height = 700;
  const count = nodes.length;
  const xs = new Float64Array(count);
  const ys = new Float64Array(count);
  const vx = new Float64Array(count);
  const vy = new Float64Array(count);
  const indexById = new Map<string, number>();

  nodes.forEach((node, index) => {
    indexById.set(node.id, index);
    if (count === 1) {
      xs[index] = width / 2;
      ys[index] = height / 2;
      return;
    }
    const hash = hashString(node.id);
    const jitter = ((hash % 1000) / 1000 - 0.5) * 60;
    const angle = (index / count) * Math.PI * 2;
    const radius = 170 + ((hash % 120) - 60);
    xs[index] = width / 2 + Math.cos(angle) * radius + jitter;
    ys[index] = height / 2 + Math.sin(angle) * radius + jitter;
  });

  const edgePairs: Array<[number, number]> = [];
  for (const edge of edges) {
    const source = indexById.get(edge.sourceId);
    const target = indexById.get(edge.targetId);
    if (source !== undefined && target !== undefined && source !== target) {
      edgePairs.push([source, target]);
    }
  }

  const iterations = count > 220 ? 70 : count > 120 ? 110 : 170;
  const fx = new Float64Array(count);
  const fy = new Float64Array(count);

  for (let iteration = 0; iteration < iterations; iteration += 1) {
    fx.fill(0);
    fy.fill(0);
    for (let i = 0; i < count; i += 1) {
      for (let j = i + 1; j < count; j += 1) {
        const xi = xs[i]!;
        const yi = ys[i]!;
        const xj = xs[j]!;
        const yj = ys[j]!;
        const dx = xi - xj;
        const dy = yi - yj;
        const distanceSquared = Math.max(dx * dx + dy * dy, 40);
        const force = 9000 / distanceSquared;
        const distance = Math.sqrt(distanceSquared);
        const fxValue = (dx / distance) * force;
        const fyValue = (dy / distance) * force;
        fx[i] = fx[i]! + fxValue;
        fy[i] = fy[i]! + fyValue;
        fx[j] = fx[j]! - fxValue;
        fy[j] = fy[j]! - fyValue;
      }
    }
    for (const [source, target] of edgePairs) {
      const xsSource = xs[source]!;
      const ysSource = ys[source]!;
      const xsTarget = xs[target]!;
      const ysTarget = ys[target]!;
      const dx = xsTarget - xsSource;
      const dy = ysTarget - ysSource;
      const distance = Math.max(Math.sqrt(dx * dx + dy * dy), 1);
      const force = (distance - 135) * 0.014;
      const fxValue = (dx / distance) * force;
      const fyValue = (dy / distance) * force;
      fx[source] = fx[source]! + fxValue;
      fy[source] = fy[source]! + fyValue;
      fx[target] = fx[target]! - fxValue;
      fy[target] = fy[target]! - fyValue;
    }
    for (let i = 0; i < count; i += 1) {
      const xi = xs[i]!;
      const yi = ys[i]!;
      const nextFx = fx[i]! + (width / 2 - xi) * 0.0025;
      const nextFy = fy[i]! + (height / 2 - yi) * 0.0025;
      const nextVx = (vx[i]! + nextFx) * 0.82;
      const nextVy = (vy[i]! + nextFy) * 0.82;
      vx[i] = nextVx;
      vy[i] = nextVy;
      xs[i] = Math.min(width - 40, Math.max(40, xi + nextVx));
      ys[i] = Math.min(height - 40, Math.max(40, yi + nextVy));
    }
  }

  nodes.forEach((node, index) => {
    positions.set(node.id, { x: xs[index]!, y: ys[index]! });
  });
  return positions;
}

function parseAttributes(raw: string): Array<[string, string]> {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      return Object.entries(parsed as Record<string, unknown>)
        .filter(([, value]) => value !== null && value !== undefined && value !== "")
        .map(([key, value]) => [
          key,
          typeof value === "object" ? JSON.stringify(value) : String(value),
        ]);
    }
  } catch {
    return [];
  }
  return [];
}

function linkedCaseIds(payload: GraphPayload, selectedNode: GraphNode): string[] {
  const caseIds = new Set<string>();
  if (selectedNode.nodeType === "case" && selectedNode.refId) {
    caseIds.add(selectedNode.refId);
  }
  if (selectedNode.nodeType === "document") {
    for (const [key, value] of parseAttributes(selectedNode.attributesJson)) {
      if (key === "caseId" && value) {
        caseIds.add(value);
      }
    }
  }
  for (const edge of payload.edges) {
    const otherId =
      edge.sourceId === selectedNode.id
        ? edge.targetId
        : edge.targetId === selectedNode.id
          ? edge.sourceId
          : null;
    if (!otherId) {
      continue;
    }
    const other = payload.nodes.find((node) => node.id === otherId);
    if (other?.nodeType === "case" && other.refId) {
      caseIds.add(other.refId);
    }
  }
  return Array.from(caseIds);
}

interface GraphViewProps {
  onOpenCase: (caseId: string) => void;
}

export default function GraphView({ onOpenCase }: GraphViewProps) {
  const payload = useGraphStore((state) => state.payload);
  const request = useGraphStore((state) => state.request);
  const loading = useGraphStore((state) => state.loading);
  const error = useGraphStore((state) => state.error);
  const selectedNodeId = useGraphStore((state) => state.selectedNodeId);
  const loadGraph = useGraphStore((state) => state.loadGraph);
  const extractCase = useGraphStore((state) => state.extractCase);
  const selectNode = useGraphStore((state) => state.selectNode);

  const svgRef = useRef<SVGSVGElement | null>(null);
  const dragRef = useRef<{
    pointerId: number;
    startClientX: number;
    startClientY: number;
    originX: number;
    originY: number;
  } | null>(null);

  const [transform, setTransform] = useState({ x: 0, y: 0, k: 1 });
  const [searchInput, setSearchInput] = useState("");
  const [typeFilter, setTypeFilter] = useState<GraphNodeType | "">("");
  const [depth, setDepth] = useState(2);
  const [extracting, setExtracting] = useState(false);

  const layout = useMemo(
    () => (payload ? computeLayout(payload.nodes, payload.edges) : new Map<string, LayoutPoint>()),
    [payload],
  );

  useEffect(() => {
    void loadGraph();
  }, [loadGraph]);

  useEffect(() => {
    const svg = svgRef.current;
    if (!svg) {
      return;
    }
    const toSvgPoint = (clientX: number, clientY: number) => {
      const rect = svg.getBoundingClientRect();
      const scale = Math.min(rect.width / 1000, rect.height / 700) || 1;
      const offsetX = (rect.width - 1000 * scale) / 2;
      const offsetY = (rect.height - 700 * scale) / 2;
      return {
        x: (clientX - rect.left - offsetX) / scale,
        y: (clientY - rect.top - offsetY) / scale,
      };
    };
    const handleWheel = (event: WheelEvent) => {
      event.preventDefault();
      const point = toSvgPoint(event.clientX, event.clientY);
      const factor = event.deltaY < 0 ? 1.12 : 1 / 1.12;
      setTransform((previous) => {
        const k = Math.min(8, Math.max(0.35, previous.k * factor));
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

  const applyFilters = (nextType: GraphNodeType | "", nextSearch: string, nextDepth: number) => {
    void loadGraph({
      ...request,
      entityType: nextType || null,
      search: nextSearch.trim() || null,
      depth: nextDepth,
      cluster: true,
    });
  };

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
    const scale = Math.min(rect.width / 1000, rect.height / 700) || 1;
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

  const selectedNode = payload?.nodes.find((node) => node.id === selectedNodeId) ?? null;
  const selectedCases = payload && selectedNode ? linkedCaseIds(payload, selectedNode) : [];
  const selectedAttributes = selectedNode ? parseAttributes(selectedNode.attributesJson) : [];
  const neighborNodes: GraphNode[] =
    payload && selectedNode
      ? payload.edges
          .filter((edge) => edge.sourceId === selectedNode.id || edge.targetId === selectedNode.id)
          .map((edge) => {
            const otherId = edge.sourceId === selectedNode.id ? edge.targetId : edge.sourceId;
            return payload.nodes.find((node) => node.id === otherId) ?? null;
          })
          .filter((node): node is GraphNode => node !== null)
      : [];
  const showLabels = (payload?.nodes.length ?? 0) <= 60;

  const handleExtract = async (caseId: string) => {
    setExtracting(true);
    try {
      await extractCase(caseId);
    } catch {
      // store error already populated
    } finally {
      setExtracting(false);
    }
  };

  return (
    <div className="space-y-5">
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="flex items-center gap-2 text-lg font-semibold tracking-tight text-slate-900">
              <Network className="h-5 w-5 text-indigo-600" />
              Entity & Relationship Connection Web
            </h2>
            <p className="mt-1 text-sm text-slate-500">
              Cross-case graph of persons, organizations, cadastral objects, addresses, cases and
              correspondence documents. Pan, zoom, filter by entity type and open linked cases.
            </p>
          </div>
          <button
            type="button"
            onClick={() => void loadGraph()}
            disabled={loading}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            Refresh graph
          </button>
        </div>

        <div className="mt-4 grid gap-2 border-t border-slate-100 pt-4 sm:grid-cols-2 lg:grid-cols-5">
          <label className="relative sm:col-span-2">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
            <input
              placeholder="Organization, cadastral number, person, case title…"
              value={searchInput}
              onChange={(event) => setSearchInput(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  applyFilters(typeFilter, searchInput, depth);
                }
              }}
              className="w-full rounded-lg border border-slate-200 bg-white py-1.5 pl-8 pr-2.5 text-xs text-slate-800"
            />
          </label>
          <select
            value={typeFilter}
            onChange={(event) => {
              const next = event.target.value as GraphNodeType | "";
              setTypeFilter(next);
              applyFilters(next, searchInput, depth);
            }}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          >
            {NODE_TYPE_OPTIONS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <label className="flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-600">
            Depth
            <select
              value={depth}
              onChange={(event) => {
                const next = Number(event.target.value);
                setDepth(next);
                applyFilters(typeFilter, searchInput, next);
              }}
              className="ml-auto bg-transparent text-xs font-semibold text-slate-800 outline-none"
            >
              {[1, 2, 3, 4].map((value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ))}
            </select>
          </label>
          <button
            type="button"
            onClick={() => applyFilters(typeFilter, searchInput, depth)}
            className="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
          >
            Apply graph filter
          </button>
        </div>

        {error && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-xs text-rose-800">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}
      </section>

      <div className="grid gap-5 lg:grid-cols-[1fr_320px]">
        <section className="relative overflow-hidden rounded-2xl border border-slate-200 bg-slate-950 shadow-sm">
          <div className="pointer-events-none absolute left-3 top-3 z-10 flex flex-wrap items-center gap-2 text-[11px] text-slate-300">
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.nodes.length ?? 0} nodes
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.edges.length ?? 0} edges
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              {payload?.clusters.length ?? 0} clusters
            </span>
            <span className="rounded-full border border-white/10 bg-black/40 px-2.5 py-1">
              total {payload?.totalNodes ?? 0}/{payload?.totalEdges ?? 0}
            </span>
          </div>
          <div className="pointer-events-auto absolute right-3 top-3 z-10 flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setTransform((prev) => ({ ...prev, k: Math.min(8, prev.k * 1.25) }))}
              title="Zoom in"
              className="rounded-lg border border-white/10 bg-black/40 px-2 py-1 text-xs font-semibold text-white transition hover:bg-black/60"
            >
              +
            </button>
            <button
              type="button"
              onClick={() => setTransform((prev) => ({ ...prev, k: Math.max(0.35, prev.k / 1.25) }))}
              title="Zoom out"
              className="rounded-lg border border-white/10 bg-black/40 px-2 py-1 text-xs font-semibold text-white transition hover:bg-black/60"
            >
              −
            </button>
            <button
              type="button"
              onClick={() => setTransform({ x: 0, y: 0, k: 1 })}
              title="Reset view"
              className="rounded-lg border border-white/10 bg-black/40 p-1.5 text-white transition hover:bg-black/60"
            >
              <Maximize2 className="h-3.5 w-3.5" />
            </button>
          </div>

          {loading && !payload ? (
            <div className="flex h-[560px] items-center justify-center gap-2 text-sm text-slate-300">
              <Loader2 className="h-4 w-4 animate-spin" />
              Building relationship graph…
            </div>
          ) : (
            <svg
              ref={svgRef}
              viewBox="0 0 1000 700"
              preserveAspectRatio="xMidYMid meet"
              className="h-[560px] w-full touch-none"
            >
              <defs>
                <pattern id="graph-grid" width="40" height="40" patternUnits="userSpaceOnUse">
                  <path d="M 40 0 L 0 0 0 40" fill="none" stroke="#1e293b" strokeWidth="1" />
                </pattern>
                <radialGradient id="graph-glow" cx="50%" cy="50%" r="65%">
                  <stop offset="0%" stopColor="#1e293b" />
                  <stop offset="100%" stopColor="#020617" />
                </radialGradient>
              </defs>
              <rect
                width="1000"
                height="700"
                fill="url(#graph-glow)"
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                onPointerCancel={handlePointerUp}
                onClick={() => selectNode(null)}
              />
              <rect width="1000" height="700" fill="url(#graph-grid)" opacity="0.35" pointerEvents="none" />
              <g transform={`translate(${transform.x} ${transform.y}) scale(${transform.k})`}>
                {payload?.edges.map((edge) => {
                  const source = layout.get(edge.sourceId);
                  const target = layout.get(edge.targetId);
                  if (!source || !target) {
                    return null;
                  }
                  const active =
                    selectedNodeId !== null &&
                    (edge.sourceId === selectedNodeId || edge.targetId === selectedNodeId);
                  return (
                    <line
                      key={edge.id}
                      x1={source.x}
                      y1={source.y}
                      x2={target.x}
                      y2={target.y}
                      stroke={active ? "#818cf8" : "#475569"}
                      strokeWidth={active ? 2.4 : 1}
                      opacity={active ? 0.95 : 0.45}
                    />
                  );
                })}
                {payload?.nodes.map((node) => {
                  const point = layout.get(node.id);
                  if (!point) {
                    return null;
                  }
                  const selected = node.id === selectedNodeId;
                  const radius = 6 + Math.min(12, node.degree * 1.8);
                  const color = NODE_COLORS[node.nodeType];
                  const labelVisible = showLabels || selected || node.degree >= 2;
                  return (
                    <g
                      key={node.id}
                      transform={`translate(${point.x} ${point.y})`}
                      onClick={(event) => {
                        event.stopPropagation();
                        selectNode(node.id);
                      }}
                      className="cursor-pointer"
                    >
                      <title>{`${node.label} (${node.nodeType})`}</title>
                      {selected && (
                        <circle r={radius + 6} fill="none" stroke="#e0e7ff" strokeWidth={1.5} opacity={0.6} />
                      )}
                      <circle
                        r={radius}
                        fill={color}
                        stroke={selected ? "#f8fafc" : "#0f172a"}
                        strokeWidth={selected ? 2.5 : 1.5}
                      />
                      {labelVisible && (
                        <text
                          y={radius + 13}
                          textAnchor="middle"
                          fontSize={11}
                          fill="#e2e8f0"
                          className="pointer-events-none select-none"
                        >
                          {node.label.length > 28 ? `${node.label.slice(0, 27)}…` : node.label}
                        </text>
                      )}
                    </g>
                  );
                })}
              </g>
            </svg>
          )}
        </section>

        <aside className="rounded-2xl border border-slate-200 bg-white p-4 shadow-sm">
          {selectedNode ? (
            <div className="space-y-4">
              <div className="flex items-start justify-between gap-2">
                <div>
                  <span
                    className="inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-semibold text-white"
                    style={{ backgroundColor: NODE_COLORS[selectedNode.nodeType] }}
                  >
                    {selectedNode.nodeType}
                  </span>
                  <h3 className="mt-2 break-words text-sm font-semibold text-slate-900">
                    {selectedNode.label}
                  </h3>
                  {selectedNode.sublabel && (
                    <p className="text-xs text-slate-500">{selectedNode.sublabel}</p>
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => selectNode(null)}
                  className="rounded-lg border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-500 hover:bg-slate-50"
                >
                  Close
                </button>
              </div>

              <dl className="space-y-1.5 rounded-xl border border-slate-200 bg-slate-50 p-3 text-xs">
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Node ID</dt>
                  <dd className="truncate font-mono text-[10px] text-slate-600">{selectedNode.id}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Ref ID</dt>
                  <dd className="truncate font-mono text-[10px] text-slate-600">
                    {selectedNode.refId ?? "—"}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Degree</dt>
                  <dd className="text-slate-700">{selectedNode.degree}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Normalized key</dt>
                  <dd className="truncate text-slate-600">{selectedNode.normalizedKey}</dd>
                </div>
              </dl>

              {selectedCases.length > 0 && (
                <div>
                  <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                    Linked cases
                  </p>
                  <div className="space-y-1.5">
                    {selectedCases.map((caseId) => (
                      <button
                        key={caseId}
                        type="button"
                        onClick={() => onOpenCase(caseId)}
                        className="flex w-full items-center justify-between gap-2 rounded-lg border border-indigo-200 bg-indigo-50 px-2.5 py-1.5 text-left text-xs font-medium text-indigo-700 transition hover:bg-indigo-100"
                      >
                        <span className="truncate">{caseId}</span>
                        <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {selectedNode.nodeType === "case" && selectedNode.refId && (
                <button
                  type="button"
                  disabled={extracting}
                  onClick={() => void handleExtract(selectedNode.refId ?? "")}
                  className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-indigo-200 bg-white px-3 py-1.5 text-xs font-semibold text-indigo-700 transition hover:bg-indigo-50 disabled:opacity-50"
                >
                  {extracting ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Sparkles className="h-3.5 w-3.5" />
                  )}
                  Re-extract entities from case text
                </button>
              )}

              {selectedAttributes.length > 0 && (
                <div>
                  <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                    Attributes
                  </p>
                  <dl className="space-y-1 rounded-xl border border-slate-200 p-2.5 text-[11px]">
                    {selectedAttributes.map(([key, value]) => (
                      <div key={key} className="flex justify-between gap-2">
                        <dt className="shrink-0 text-slate-400">{key}</dt>
                        <dd className="break-all text-right text-slate-600">{value}</dd>
                      </div>
                    ))}
                  </dl>
                </div>
              )}

              {neighborNodes.length > 0 && (
                <div>
                  <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wide text-slate-400">
                    Connected nodes ({neighborNodes.length})
                  </p>
                  <div className="max-h-48 space-y-1 overflow-y-auto pr-1">
                    {neighborNodes.map((node) => (
                      <button
                        key={node.id}
                        type="button"
                        onClick={() => selectNode(node.id)}
                        className="flex w-full items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 px-2 py-1.5 text-left text-[11px] text-slate-700 transition hover:border-indigo-200 hover:bg-indigo-50"
                      >
                        <span
                          className="h-2 w-2 shrink-0 rounded-full"
                          style={{ backgroundColor: NODE_COLORS[node.nodeType] }}
                        />
                        <span className="truncate">{node.label}</span>
                        <span className="ml-auto shrink-0 text-slate-400">{node.nodeType}</span>
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          ) : (
            <div className="flex h-full min-h-[300px] flex-col items-center justify-center text-center">
              <Network className="h-8 w-8 text-slate-300" />
              <p className="mt-2 text-sm font-medium text-slate-600">Inspect a graph node</p>
              <p className="mt-1 text-xs text-slate-400">
                Click any node to view its attributes, connected entities and linked cases.
              </p>
              <div className="mt-4 w-full space-y-1.5">
                {NODE_TYPE_OPTIONS.filter((option) => option.value !== "").map((option) => (
                  <div
                    key={option.value}
                    className="flex items-center gap-2 rounded-lg border border-slate-100 px-2.5 py-1 text-[11px] text-slate-500"
                  >
                    <span
                      className="h-2.5 w-2.5 rounded-full"
                      style={{ backgroundColor: NODE_COLORS[option.value as GraphNodeType] }}
                    />
                    {option.label}
                  </div>
                ))}
              </div>
            </div>
          )}
        </aside>
      </div>
    </div>
  );
}
