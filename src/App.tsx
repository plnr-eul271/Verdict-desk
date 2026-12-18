import { lazy, Suspense, useEffect, useState } from "react";
import { DocumentText24Regular, ShieldCheckmark24Regular } from "@fluentui/react-icons";
import {
  AlertTriangle,
  CheckCircle2,
  Database,
  RefreshCw,
  Scale,
  Settings,
} from "lucide-react";
import { getDbHealth } from "./api/bridge";
import { CasesRegistry } from "./components/cases/CasesRegistry";
import { DocumentDropzone } from "./components/ingestion/DocumentDropzone";
import { KnowledgeFolderIndexer } from "./components/ingestion/KnowledgeFolderIndexer";
import { OnboardingModal } from "./components/onboarding/OnboardingModal";
import { PiiShieldPanel } from "./components/pii/PiiShieldPanel";
import { PipelineRunnerPanel } from "./components/pipeline/PipelineRunnerPanel";
import { SettingsModal } from "./components/settings/SettingsModal";
import { useCasesStore } from "./store/casesStore";
import { useSettingsStore } from "./store/settingsStore";
import type {
  AiMode,
  DbHealth,
  IngestDocumentResult,
  PiiMatch,
  PiiVaultEntry,
} from "./types";

const GraphView = lazy(() => import("./components/entities/GraphView"));
const GeoMapView = lazy(() => import("./components/entities/GeoMapView"));

type AppView = "workbench" | "cases" | "graph" | "geomap";

const EMPTY_MATCHES: PiiMatch[] = [];
const EMPTY_ENTRIES: PiiVaultEntry[] = [];

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function aiModeLabel(mode: AiMode): string {
  switch (mode) {
    case "free_start":
      return "Free Start";
    case "single_key":
      return "Single Key";
    case "role_matrix":
      return "Role Matrix";
    case "offline_demo":
      return "Offline Demo";
  }
}

export default function App() {
  const [health, setHealth] = useState<DbHealth | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [view, setView] = useState<AppView>("workbench");
  const [ingestResult, setIngestResult] = useState<IngestDocumentResult | null>(
    null,
  );
  const settings = useSettingsStore((state) => state.settings);
  const settingsLoading = useSettingsStore((state) => state.loading);
  const settingsError = useSettingsStore((state) => state.error);
  const loadSettings = useSettingsStore((state) => state.loadSettings);

  useEffect(() => {
    void loadSettings();
  }, [loadSettings]);

  const loadHealth = async () => {
    setLoading(true);
    setError(null);

    try {
      const result = await getDbHealth();
      setHealth(result);
    } catch (caught) {
      setHealth(null);
      setError(errorMessage(caught));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    let cancelled = false;

    const run = async () => {
      try {
        const result = await getDbHealth();
        if (!cancelled) {
          setHealth(result);
          setError(null);
        }
      } catch (caught) {
        if (!cancelled) {
          setHealth(null);
          setError(errorMessage(caught));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    };

    void run();

    return () => {
      cancelled = true;
    };
  }, []);

  const allTablesReady = health?.ok === true;

  const openCaseFromVisualization = (caseId: string) => {
    setView("cases");
    void useCasesStore.getState().openCase(caseId);
  };

  return (
    <div className="min-h-screen bg-slate-50 text-slate-900">
      <header className="border-b border-slate-200 bg-white/90 backdrop-blur">
        <div className="mx-auto flex max-w-7xl items-center justify-between px-6 py-4">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-indigo-600 text-white shadow-sm">
              <Scale className="h-5 w-5" />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <DocumentText24Regular className="text-indigo-600" />
                <h1 className="text-lg font-semibold tracking-tight">LexDesk</h1>
              </div>
              <p className="text-xs text-slate-500">Verdict Desk · Local-first legal workbench</p>
            </div>
          </div>
          <div className="flex items-center gap-2">
            <span className="rounded-full border border-indigo-200 bg-indigo-50 px-3 py-1 text-xs font-medium text-indigo-700">
              {settings
                ? `AI: ${aiModeLabel(settings.aiMode)}`
                : settingsLoading
                  ? "Loading AI settings…"
                  : "AI: not configured"}
            </span>
            <button
              type="button"
              onClick={() => setSettingsOpen(true)}
              className="inline-flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 transition hover:bg-slate-50"
            >
              <Settings className="h-4 w-4" />
              Settings
            </button>
          </div>
        </div>
      </header>

      <nav className="border-b border-slate-200 bg-white/70">
        <div className="mx-auto flex max-w-7xl flex-wrap items-center gap-1 px-6 py-2">
          {(
            [
              { id: "workbench", label: "Workbench" },
              { id: "cases", label: "Cases Registry" },
              { id: "graph", label: "Connection Web" },
              { id: "geomap", label: "Geo-Map" },
            ] as Array<{ id: AppView; label: string }>
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setView(item.id)}
              className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                view === item.id
                  ? "bg-indigo-600 text-white shadow-sm"
                  : "text-slate-600 hover:bg-slate-100"
              }`}
            >
              {item.label}
            </button>
          ))}
        </div>
      </nav>

      <main className="mx-auto max-w-7xl px-6 py-8">
        {view === "workbench" && (
          <>
        {settingsError && (
          <section className="mb-6 flex items-start gap-3 rounded-2xl border border-amber-200 bg-amber-50 p-4 text-sm text-amber-800 shadow-sm">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="break-words">{settingsError}</span>
          </section>
        )}
        <section className="mb-6 flex flex-col gap-4 rounded-2xl border border-slate-200 bg-white p-6 shadow-sm sm:flex-row sm:items-center sm:justify-between">
          <div className="flex items-start gap-4">
            <div
              className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-xl ${
                allTablesReady
                  ? "bg-emerald-50 text-emerald-600"
                  : "bg-amber-50 text-amber-600"
              }`}
            >
              <ShieldCheckmark24Regular />
            </div>
            <div>
              <h2 className="text-base font-semibold">Database Health</h2>
              <p className="mt-1 text-sm text-slate-500">
                Verifies the local <code className="rounded bg-slate-100 px-1">app_data.db</code>{" "}
                schema, FTS5 indexes, and sqlite-vec extension.
              </p>
            </div>
          </div>

          <button
            type="button"
            onClick={() => void loadHealth()}
            disabled={loading}
            className="inline-flex items-center justify-center gap-2 rounded-lg border border-slate-200 bg-white px-4 py-2 text-sm font-medium text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-60"
          >
            <RefreshCw className={`h-4 w-4 ${loading ? "animate-spin" : ""}`} />
            Refresh
          </button>
        </section>

        {loading && (
          <section className="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 shadow-sm">
            Initializing local database and checking schema…
          </section>
        )}

        {!loading && error && (
          <section className="rounded-2xl border border-rose-200 bg-rose-50 p-6 shadow-sm">
            <div className="flex items-start gap-3">
              <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-rose-600" />
              <div>
                <h2 className="text-sm font-semibold text-rose-800">Database check failed</h2>
                <p className="mt-1 break-words text-sm text-rose-700">{error}</p>
              </div>
            </div>
          </section>
        )}

        {!loading && !error && health && (
          <div className="grid gap-6 lg:grid-cols-[1.1fr_0.9fr]">
            <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
              <div className="mb-5 flex items-center justify-between">
                <h2 className="flex items-center gap-2 text-base font-semibold">
                  <Database className="h-5 w-5 text-indigo-600" />
                  Initialized Tables
                </h2>
                <span
                  className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-semibold ${
                    allTablesReady
                      ? "bg-emerald-50 text-emerald-700"
                      : "bg-amber-50 text-amber-700"
                  }`}
                >
                  {allTablesReady ? (
                    <CheckCircle2 className="h-3.5 w-3.5" />
                  ) : (
                    <AlertTriangle className="h-3.5 w-3.5" />
                  )}
                  {health.tableCount} / {health.requiredTableCount} tables
                </span>
              </div>

              <div className="grid gap-2 sm:grid-cols-2">
                {health.tables.map((table) => (
                  <div
                    key={table}
                    className="flex items-center justify-between rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 font-mono text-xs text-slate-700"
                  >
                    <span>{table}</span>
                    <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                  </div>
                ))}
              </div>

              {!allTablesReady && (
                <p className="mt-4 text-sm text-amber-700">
                  Some required tables are missing. Re-run migrations before continuing.
                </p>
              )}
            </section>

            <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
              <h2 className="mb-5 text-base font-semibold">Runtime Details</h2>
              <dl className="space-y-4 text-sm">
                <div>
                  <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                    Database Path
                  </dt>
                  <dd className="mt-1 break-all font-mono text-xs text-slate-700">
                    {health.dbPath}
                  </dd>
                </div>
                <div className="grid grid-cols-2 gap-4">
                  <div>
                    <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                      SQLite
                    </dt>
                    <dd className="mt-1 font-mono text-slate-700">{health.sqliteVersion}</dd>
                  </div>
                  <div>
                    <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                      sqlite-vec
                    </dt>
                    <dd className="mt-1 font-mono text-slate-700">{health.sqliteVecVersion}</dd>
                  </div>
                </div>
                <div>
                  <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                    Status
                  </dt>
                  <dd className="mt-1">
                    {allTablesReady ? (
                      <span className="font-medium text-emerald-700">
                        All {health.tableCount} core tables initialized
                      </span>
                    ) : (
                      <span className="font-medium text-amber-700">
                        Schema requires attention
                      </span>
                    )}
                  </dd>
                </div>
              </dl>
            </section>
          </div>
        )}

        <div className="mt-8 space-y-6">
          <DocumentDropzone onDocumentIngested={setIngestResult} />
          <KnowledgeFolderIndexer />
          <PiiShieldPanel
            caseId={ingestResult?.caseId ?? null}
            initialMaskedText={ingestResult?.markdown ?? ""}
            initialMatches={ingestResult?.piiMatches ?? EMPTY_MATCHES}
            initialEntries={ingestResult?.piiEntries ?? EMPTY_ENTRIES}
            locked={ingestResult?.shieldLocked ?? false}
          />
          <PipelineRunnerPanel />
        </div>
          </>
        )}

        {view === "cases" && <CasesRegistry />}

        {view === "graph" && (
          <Suspense
            fallback={
              <div className="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 shadow-sm">
                Loading relationship graph bundle…
              </div>
            }
          >
            <GraphView onOpenCase={openCaseFromVisualization} />
          </Suspense>
        )}

        {view === "geomap" && (
          <Suspense
            fallback={
              <div className="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 shadow-sm">
                Loading offline geo-map bundle…
              </div>
            }
          >
            <GeoMapView onOpenCase={openCaseFromVisualization} />
          </Suspense>
        )}
      </main>

      {settings && !settings.onboarding.completed && <OnboardingModal />}
      <SettingsModal open={settingsOpen} onClose={() => setSettingsOpen(false)} />
    </div>
  );
}
