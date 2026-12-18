import { useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Database,
  FolderOpen,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { indexKnowledgeFolder } from "../../api/bridge";
import type {
  IndexFolderResult,
  IngestProgressEvent,
  KnowledgeBaseKind,
} from "../../types";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function KnowledgeFolderIndexer() {
  const [base, setBase] = useState<KnowledgeBaseKind>("laws");
  const [folderPath, setFolderPath] = useState("");
  const [maskPii, setMaskPii] = useState(true);
  const [busy, setBusy] = useState(false);
  const [progress, setProgress] = useState<IngestProgressEvent | null>(null);
  const [result, setResult] = useState<IndexFolderResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const runIndex = async () => {
    const trimmed = folderPath.trim();
    if (!trimmed) {
      setError("Enter a folder path to index.");
      return;
    }
    setBusy(true);
    setError(null);
    setResult(null);
    setProgress(null);
    try {
      const indexed = await indexKnowledgeFolder(
        { base, folderPath: trimmed, maskPii },
        setProgress,
      );
      setResult(indexed);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="mb-4">
        <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
          <Database className="h-5 w-5 text-emerald-600" />
          Knowledge Base Folder Indexing
        </h2>
        <p className="mt-1 text-sm text-slate-500">
          Incremental indexing with SHA-256 + mtime change detection. Base #1
          stores legal chunks in FTS5; Base #2 stores anonymized reference
          letters and templates.
        </p>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-1 text-xs font-medium sm:col-span-2">
          <button
            type="button"
            onClick={() => setBase("laws")}
            className={`flex-1 rounded-md px-3 py-1.5 transition ${
              base === "laws"
                ? "bg-white text-emerald-700 shadow-sm"
                : "text-slate-500 hover:text-slate-700"
            }`}
          >
            Base #1 · Laws & Regulations
          </button>
          <button
            type="button"
            onClick={() => setBase("templates")}
            className={`flex-1 rounded-md px-3 py-1.5 transition ${
              base === "templates"
                ? "bg-white text-indigo-700 shadow-sm"
                : "text-slate-500 hover:text-slate-700"
            }`}
          >
            Base #2 · Reference Letters
          </button>
        </div>
        <input
          type="text"
          value={folderPath}
          onChange={(event) => setFolderPath(event.target.value)}
          placeholder="/path/to/knowledge-folder"
          className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-800 outline-none focus:border-emerald-400 focus:ring-2 focus:ring-emerald-100"
        />
        <button
          type="button"
          onClick={() => void runIndex()}
          disabled={busy}
          className="inline-flex items-center justify-center gap-2 rounded-lg bg-emerald-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <RefreshCw className="h-4 w-4" />
          )}
          Index Folder
        </button>
        <label className="flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-700 sm:col-span-2">
          <input
            type="checkbox"
            checked={maskPii}
            onChange={(event) => setMaskPii(event.target.checked)}
            className="h-4 w-4 accent-emerald-600"
          />
          <FolderOpen className="h-4 w-4 text-emerald-600" />
          Anonymize extracted text with local PII Shield before persisting
        </label>
      </div>

      {progress && (
        <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50 p-3">
          <div className="flex items-center justify-between gap-2 text-xs font-medium text-slate-600">
            <span className="inline-flex items-center gap-2">
              {busy ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin text-emerald-600" />
              ) : (
                <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
              )}
              <span className="uppercase tracking-wide">{progress.step}</span>
              <span className="max-w-[220px] truncate font-normal text-slate-500">
                {progress.fileName}
              </span>
            </span>
            <span>
              {progress.current} / {progress.total}
            </span>
          </div>
          <div className="mt-2 h-2 overflow-hidden rounded-full bg-slate-200">
            <div
              className="h-full rounded-full bg-emerald-600 transition-all"
              style={{ width: `${Math.max(4, Math.min(100, progress.percent))}%` }}
            />
          </div>
          <p className="mt-1.5 text-xs text-slate-500">{progress.message}</p>
        </div>
      )}

      {error && (
        <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-sm text-rose-700">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <span className="break-words">{error}</span>
        </div>
      )}

      {result && (
        <div className="mt-4 rounded-xl border border-emerald-200 bg-emerald-50/60 p-4">
          <div className="flex flex-wrap gap-2 text-xs font-medium">
            <span className="rounded-full border border-emerald-200 bg-white px-2.5 py-1 text-emerald-800">
              {result.totalFiles} file(s) scanned
            </span>
            <span className="rounded-full border border-emerald-200 bg-white px-2.5 py-1 text-emerald-800">
              {result.indexedFiles} updated
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-slate-700">
              {result.skippedFiles} unchanged
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-slate-700">
              {result.removedFiles} removed
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-slate-700">
              {result.base === "laws"
                ? `${result.chunksWritten} chunks`
                : `${result.templatesWritten} templates`}
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-slate-700">
              {result.durationMs} ms
            </span>
          </div>
          {result.failedFiles.length > 0 && (
            <div className="mt-3 space-y-1">
              {result.failedFiles.map((failure) => (
                <p
                  key={failure.filePath}
                  className="break-all text-xs text-rose-700"
                >
                  {failure.filePath}: {failure.message}
                </p>
              ))}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
