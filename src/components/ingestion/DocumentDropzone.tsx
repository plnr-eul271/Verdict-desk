import { useState, type DragEvent } from "react";
import {
  AlertTriangle,
  Camera,
  CheckCircle2,
  FileText,
  FolderInput,
  Loader2,
  ShieldCheck,
  UploadCloud,
} from "lucide-react";
import { ingestDocument, ingestFieldPhoto } from "../../api/bridge";
import type {
  FieldPhotoResult,
  IngestDocumentResult,
  IngestProgressEvent,
} from "../../types";
import { ExifPhotoBadges } from "./ExifPhotoBadges";

interface DocumentDropzoneProps {
  onDocumentIngested?: (result: IngestDocumentResult) => void;
  onPhotoIngested?: (result: FieldPhotoResult) => void;
}

type IngestMode = "document" | "photo";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function DocumentDropzone({
  onDocumentIngested,
  onPhotoIngested,
}: DocumentDropzoneProps) {
  const [mode, setMode] = useState<IngestMode>("document");
  const [filePath, setFilePath] = useState("");
  const [caseId, setCaseId] = useState("");
  const [maskPii, setMaskPii] = useState(true);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [progress, setProgress] = useState<IngestProgressEvent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [docResult, setDocResult] = useState<IngestDocumentResult | null>(null);
  const [photoResult, setPhotoResult] = useState<FieldPhotoResult | null>(null);

  const handleFiles = (files: FileList | null) => {
    const file = files?.[0];
    if (!file) {
      return;
    }
    const withPath = file as File & { path?: string };
    setFilePath(withPath.path ?? file.name);
  };

  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    handleFiles(event.dataTransfer.files);
  };

  const runIngest = async () => {
    const trimmedPath = filePath.trim();
    if (!trimmedPath) {
      setError("Enter or drop a file path first.");
      return;
    }
    setBusy(true);
    setError(null);
    setProgress(null);
    setDocResult(null);
    setPhotoResult(null);
    const trimmedCaseId = caseId.trim() || null;
    try {
      if (mode === "photo") {
        const result = await ingestFieldPhoto(
          { filePath: trimmedPath, caseId: trimmedCaseId },
          setProgress,
        );
        setPhotoResult(result);
        onPhotoIngested?.(result);
      } else {
        const result = await ingestDocument(
          { filePath: trimmedPath, caseId: trimmedCaseId, maskPii },
          setProgress,
        );
        setDocResult(result);
        onDocumentIngested?.(result);
      }
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
            <UploadCloud className="h-5 w-5 text-indigo-600" />
            Document Ingestion & Local OCR
          </h2>
          <p className="mt-1 text-sm text-slate-500">
            DOCX, PDF, RTF, TXT, Markdown, and scanned documents. Heavy parsing
            and OCR run off the UI thread with live progress.
          </p>
        </div>
        <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-1 text-xs font-medium">
          <button
            type="button"
            onClick={() => setMode("document")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 transition ${
              mode === "document"
                ? "bg-white text-indigo-700 shadow-sm"
                : "text-slate-500 hover:text-slate-700"
            }`}
          >
            <FileText className="h-3.5 w-3.5" />
            Document
          </button>
          <button
            type="button"
            onClick={() => setMode("photo")}
            className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 transition ${
              mode === "photo"
                ? "bg-white text-emerald-700 shadow-sm"
                : "text-slate-500 hover:text-slate-700"
            }`}
          >
            <Camera className="h-3.5 w-3.5" />
            Field Photo
          </button>
        </div>
      </div>

      <div
        onDragOver={(event) => {
          event.preventDefault();
          setDragging(true);
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={handleDrop}
        className={`rounded-xl border-2 border-dashed p-5 transition ${
          dragging
            ? "border-indigo-400 bg-indigo-50"
            : "border-slate-200 bg-slate-50/60"
        }`}
      >
        <div className="flex flex-col items-center gap-2 text-center">
          <div
            className={`flex h-11 w-11 items-center justify-center rounded-xl ${
              mode === "photo"
                ? "bg-emerald-50 text-emerald-600"
                : "bg-indigo-50 text-indigo-600"
            }`}
          >
            {mode === "photo" ? (
              <Camera className="h-5 w-5" />
            ) : (
              <FolderInput className="h-5 w-5" />
            )}
          </div>
          <p className="text-sm font-medium text-slate-700">
            Drop a {mode === "photo" ? "field photo" : "document"} here or paste
            its local path
          </p>
          <label className="mt-1 inline-flex cursor-pointer items-center gap-2 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50">
            Browse local file
            <input
              type="file"
              className="hidden"
              onChange={(event) => handleFiles(event.target.files)}
            />
          </label>
        </div>

        <div className="mt-4 grid gap-3 sm:grid-cols-[1fr_auto]">
          <input
            type="text"
            value={filePath}
            onChange={(event) => setFilePath(event.target.value)}
            placeholder={
              mode === "photo"
                ? "/path/to/field-photo.jpg"
                : "/path/to/document.docx | scan.pdf | note.txt | letter.rtf"
            }
            className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
          <button
            type="button"
            onClick={() => void runIngest()}
            disabled={busy}
            className="inline-flex items-center justify-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
          >
            {busy ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : mode === "photo" ? (
              <Camera className="h-4 w-4" />
            ) : (
              <UploadCloud className="h-4 w-4" />
            )}
            {mode === "photo" ? "Parse & Geo-Tag" : "Ingest Document"}
          </button>
        </div>

        <div className="mt-3 grid gap-3 sm:grid-cols-2">
          <input
            type="text"
            value={caseId}
            onChange={(event) => setCaseId(event.target.value)}
            placeholder="Optional case ID (standalone if empty)"
            className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
          {mode === "document" && (
            <label className="flex items-center gap-2 rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-700">
              <input
                type="checkbox"
                checked={maskPii}
                onChange={(event) => setMaskPii(event.target.checked)}
                className="h-4 w-4 accent-indigo-600"
              />
              <ShieldCheck className="h-4 w-4 text-indigo-600" />
              Run local PII Shield before storage
            </label>
          )}
        </div>
      </div>

      {progress && (
        <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50 p-3">
          <div className="flex items-center justify-between gap-2 text-xs font-medium text-slate-600">
            <span className="inline-flex items-center gap-2">
              {busy ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin text-indigo-600" />
              ) : (
                <CheckCircle2 className="h-3.5 w-3.5 text-emerald-600" />
              )}
              <span className="uppercase tracking-wide">{progress.step}</span>
              <span className="font-normal text-slate-500">
                {progress.fileName}
              </span>
            </span>
            <span>{Math.round(progress.percent)}%</span>
          </div>
          <div className="mt-2 h-2 overflow-hidden rounded-full bg-slate-200">
            <div
              className="h-full rounded-full bg-indigo-600 transition-all"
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

      {docResult && (
        <div className="mt-4 rounded-xl border border-indigo-200 bg-indigo-50/50 p-4">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-full border border-indigo-200 bg-white px-2.5 py-1 text-xs font-medium text-indigo-800">
              <CheckCircle2 className="h-3.5 w-3.5" />
              {docResult.fileName}
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 uppercase">
              {docResult.metadata.format}
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700">
              {docResult.metadata.pageCount} page(s)
            </span>
            {docResult.metadata.ocrUsed && (
              <span className="rounded-full border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs font-medium text-amber-800">
                OCR: {docResult.metadata.encoding ?? "local"}
              </span>
            )}
            {docResult.metadata.scannedPdf && (
              <span className="rounded-full border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs font-medium text-amber-800">
                Scanned PDF detected
              </span>
            )}
            <span className="rounded-full border border-emerald-200 bg-emerald-50 px-2.5 py-1 text-xs font-medium text-emerald-800">
              PII redacted: {docResult.piiEntries.length} token(s) /{" "}
              {docResult.redactedCount} match(es)
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2.5 py-1 text-xs font-medium text-slate-700">
              {formatBytes(docResult.metadata.fileSizeBytes)}
            </span>
          </div>
          <p className="mt-3 text-xs text-slate-500">
            Case: <span className="font-mono">{docResult.caseId}</span> · Avg{" "}
            {docResult.metadata.averageCharsPerPage.toFixed(1)} chars/page
          </p>
          <div className="mt-3 max-h-40 overflow-auto rounded-lg border border-indigo-100 bg-white p-3 font-mono text-xs whitespace-pre-wrap text-slate-700">
            {docResult.markdown.slice(0, 1500)}
            {docResult.markdown.length > 1500 ? "\n…" : ""}
          </div>
        </div>
      )}

      {photoResult && (
        <div className="mt-4">
          <ExifPhotoBadges result={photoResult} />
        </div>
      )}
    </section>
  );
}
