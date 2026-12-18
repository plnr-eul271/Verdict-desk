import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Eye,
  EyeOff,
  Lock,
  Plus,
  RefreshCw,
  ShieldCheck,
  Unlock,
} from "lucide-react";
import {
  addManualPii,
  getPiiVault,
  removePiiToken,
  scanPii,
  unmaskPii,
} from "../../api/bridge";
import type { PiiMatch, PiiVaultEntry } from "../../types";

interface PiiShieldPanelProps {
  caseId?: string | null;
  initialMaskedText?: string;
  initialMatches?: PiiMatch[];
  initialEntries?: PiiVaultEntry[];
  locked?: boolean;
}

const ENTITY_TYPES = [
  "PERSON",
  "ORG",
  "INN",
  "OGRN",
  "SNILS",
  "PASSPORT",
  "CADASTRAL",
  "ADDRESS",
  "PHONE",
  "EMAIL",
  "BANK_ACCOUNT",
] as const;

const TOKEN_SPLIT = /(\[[A-Z][A-Z0-9_]*_\d+\])/g;
const EMPTY_MATCHES: PiiMatch[] = [];
const EMPTY_ENTRIES: PiiVaultEntry[] = [];

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function tokenColorClass(token: string): string {
  const upper = token.toUpperCase();
  if (upper.startsWith("[PERSON")) {
    return "border-fuchsia-200 bg-fuchsia-50 text-fuchsia-800";
  }
  if (upper.startsWith("[ORG")) {
    return "border-indigo-200 bg-indigo-50 text-indigo-800";
  }
  if (
    upper.startsWith("[INN") ||
    upper.startsWith("[OGRN") ||
    upper.startsWith("[SNILS") ||
    upper.startsWith("[PASSPORT") ||
    upper.startsWith("[BANK")
  ) {
    return "border-amber-200 bg-amber-50 text-amber-800";
  }
  if (upper.startsWith("[CADASTRAL") || upper.startsWith("[ADDRESS")) {
    return "border-emerald-200 bg-emerald-50 text-emerald-800";
  }
  return "border-sky-200 bg-sky-50 text-sky-800";
}

export function PiiShieldPanel({
  caseId,
  initialMaskedText = "",
  initialMatches = EMPTY_MATCHES,
  initialEntries = EMPTY_ENTRIES,
  locked = false,
}: PiiShieldPanelProps) {
  const [workspaceCaseId, setWorkspaceCaseId] = useState(
    caseId?.trim() || "local-inspector",
  );
  const [maskedText, setMaskedText] = useState(initialMaskedText);
  const [matches, setMatches] = useState<PiiMatch[]>(initialMatches);
  const [entries, setEntries] = useState<PiiVaultEntry[]>(initialEntries);
  const [restoredText, setRestoredText] = useState<string | null>(null);
  const [selectedToken, setSelectedToken] = useState<string | null>(null);
  const [showOriginals, setShowOriginals] = useState(true);
  const [manualValue, setManualValue] = useState("");
  const [manualEntityType, setManualEntityType] =
    useState<(typeof ENTITY_TYPES)[number]>("PERSON");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);

  useEffect(() => {
    setWorkspaceCaseId(caseId?.trim() || "local-inspector");
    setMaskedText(initialMaskedText);
    setMatches(initialMatches);
    setEntries(initialEntries);
    setRestoredText(null);
    setSelectedToken(null);
    setError(null);
  }, [caseId, initialMaskedText, initialMatches, initialEntries]);

  const entryByToken = useMemo(() => {
    const map = new Map<string, PiiVaultEntry>();
    for (const entry of entries) {
      map.set(entry.token, entry);
    }
    return map;
  }, [entries]);

  const tokenSegments = useMemo(() => maskedText.split(TOKEN_SPLIT), [maskedText]);

  const runAction = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setBusy(false);
    }
  };

  const handleScan = () =>
    runAction(async () => {
      const result = await scanPii({
        text: maskedText,
        caseId: workspaceCaseId,
        persistToVault: true,
      });
      setMaskedText(result.maskedText);
      setMatches(result.matches);
      setEntries(result.entries);
      setRestoredText(null);
      setInfo(
        `Local scan complete: ${result.redactedCount} match(es), ${result.entries.length} vault token(s).`,
      );
    });

  const handleManualMask = () =>
    runAction(async () => {
      const value = manualValue.trim();
      if (!value) {
        setError("Select text in the editor or type a value to mask.");
        return;
      }
      const result = await addManualPii({
        caseId: workspaceCaseId,
        text: maskedText,
        value,
        entityType: manualEntityType,
      });
      setMaskedText(result.maskedText);
      setMatches(result.matches);
      setEntries(result.entries);
      setManualValue("");
      setInfo(`Masked "${value}" as ${manualEntityType}.`);
    });

  const handleUnmaskEntry = (entry: PiiVaultEntry) =>
    runAction(async () => {
      let original = entry.originalValue;
      try {
        const removed = await removePiiToken(workspaceCaseId, entry.token);
        if (removed.originalValue) {
          original = removed.originalValue;
        }
      } catch {
        // Local-only inspector entries may not exist in the vault yet.
      }
      setMaskedText((current) => current.split(entry.token).join(original));
      setEntries((current) =>
        current.filter((item) => item.token !== entry.token),
      );
      setMatches((current) =>
        current.filter((item) => item.token !== entry.token),
      );
      setSelectedToken(null);
      setInfo(`Unmasked ${entry.token} locally.`);
    });

  const handleUnmaskAll = () =>
    runAction(async () => {
      const result = await unmaskPii({
        caseId: workspaceCaseId,
        text: maskedText,
      });
      setRestoredText(result.restoredText);
      setInfo(
        `Restored ${result.replacedCount} token(s)${
          result.unresolvedTokens.length > 0
            ? `; unresolved: ${result.unresolvedTokens.join(", ")}`
            : ""
        }.`,
      );
    });

  const handleRefreshVault = () =>
    runAction(async () => {
      const vault = await getPiiVault(workspaceCaseId);
      setEntries(vault);
      setInfo(`Loaded ${vault.length} vault token(s) from SQLite.`);
    });

  const handleSelect = (target: HTMLTextAreaElement) => {
    if (target.selectionEnd > target.selectionStart) {
      const selected = target.value
        .slice(target.selectionStart, target.selectionEnd)
        .trim();
      if (selected) {
        setManualValue(selected);
      }
    }
  };

  return (
    <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
            <ShieldCheck className="h-5 w-5 text-indigo-600" />
            PII Shield Inspector
          </h2>
          <p className="mt-1 text-sm text-slate-500">
            Deterministic local detection with AES-256-GCM vault storage. Review
            placeholders against local originals before any cloud request.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {locked && (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-rose-200 bg-rose-50 px-2.5 py-1 text-xs font-semibold text-rose-700">
              <Lock className="h-3.5 w-3.5" />
              Locked ON
            </span>
          )}
          <button
            type="button"
            onClick={() => setShowOriginals((value) => !value)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            {showOriginals ? (
              <EyeOff className="h-3.5 w-3.5" />
            ) : (
              <Eye className="h-3.5 w-3.5" />
            )}
            {showOriginals ? "Hide originals" : "Show originals"}
          </button>
          <button
            type="button"
            onClick={() => void handleScan()}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-60"
          >
            <ShieldCheck className="h-3.5 w-3.5" />
            Scan locally
          </button>
          <button
            type="button"
            onClick={() => void handleRefreshVault()}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            Vault
          </button>
        </div>
      </div>

      <div className="mb-3 flex flex-wrap items-center gap-2">
        <label className="text-xs font-medium text-slate-500" htmlFor="pii-case-id">
          Case scope
        </label>
        <input
          id="pii-case-id"
          type="text"
          value={workspaceCaseId}
          onChange={(event) => setWorkspaceCaseId(event.target.value)}
          className="w-64 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 font-mono text-xs text-slate-700 outline-none focus:border-indigo-400"
        />
        <span className="text-xs text-slate-400">
          {matches.length} match(es) · {entries.length} vault token(s)
        </span>
      </div>

      {error && (
        <div className="mb-3 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-sm text-rose-700">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <span className="break-words">{error}</span>
        </div>
      )}
      {info && (
        <div className="mb-3 rounded-xl border border-indigo-200 bg-indigo-50 p-2.5 text-xs text-indigo-700">
          {info}
        </div>
      )}

      <div className="grid gap-4 lg:grid-cols-[1.15fr_0.85fr]">
        <div className="min-w-0">
          <div className="mb-2 flex items-center justify-between">
            <h3 className="text-xs font-semibold uppercase tracking-wide text-slate-400">
              Source text & placeholders
            </h3>
            <span className="text-[11px] text-slate-400">
              Select text in the editor, then “Mask value”
            </span>
          </div>
          <textarea
            value={maskedText}
            onChange={(event) => setMaskedText(event.target.value)}
            onSelect={(event) => handleSelect(event.currentTarget)}
            placeholder="Paste source text here or ingest a document to inspect its masked output…"
            rows={10}
            className="w-full resize-y rounded-xl border border-slate-200 bg-white p-3 font-mono text-xs leading-relaxed text-slate-700 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
          <div className="mt-2 max-h-44 overflow-auto rounded-xl border border-slate-200 bg-slate-50 p-3 text-xs leading-relaxed text-slate-700 whitespace-pre-wrap break-words">
            {tokenSegments.map((segment, index) => {
              if (segment.match(/^\[[A-Z][A-Z0-9_]*_\d+\]$/)) {
                const entry = entryByToken.get(segment);
                return (
                  <button
                    key={`${index}-${segment}`}
                    type="button"
                    onClick={() => setSelectedToken(segment)}
                    title={
                      entry && showOriginals
                        ? `${entry.entityType}: ${entry.originalValue}`
                        : segment
                    }
                    className={`mx-0.5 inline-flex items-center rounded border px-1.5 py-0.5 font-mono text-[11px] font-semibold transition ${tokenColorClass(
                      segment,
                    )} ${
                      selectedToken === segment
                        ? "ring-2 ring-indigo-300"
                        : ""
                    }`}
                  >
                    {segment}
                  </button>
                );
              }
              return <span key={`${index}-text`}>{segment}</span>;
            })}
          </div>
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <input
              type="text"
              value={manualValue}
              onChange={(event) => setManualValue(event.target.value)}
              placeholder="Rare name / missed entity"
              className="min-w-[180px] flex-1 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs text-slate-700 outline-none focus:border-indigo-400"
            />
            <select
              value={manualEntityType}
              onChange={(event) =>
                setManualEntityType(
                  event.target.value as (typeof ENTITY_TYPES)[number],
                )
              }
              className="rounded-lg border border-slate-200 bg-white px-2 py-1.5 text-xs text-slate-700"
            >
              {ENTITY_TYPES.map((type) => (
                <option key={type} value={type}>
                  {type}
                </option>
              ))}
            </select>
            <button
              type="button"
              onClick={() => void handleManualMask()}
              disabled={busy}
              className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 bg-indigo-50 px-3 py-1.5 text-xs font-medium text-indigo-700 hover:bg-indigo-100 disabled:opacity-60"
            >
              <Plus className="h-3.5 w-3.5" />
              Mask value
            </button>
            <button
              type="button"
              onClick={() => void handleUnmaskAll()}
              disabled={busy}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
            >
              <Unlock className="h-3.5 w-3.5" />
              Unmask all
            </button>
          </div>
        </div>

        <div className="min-w-0">
          <h3 className="mb-2 text-xs font-semibold uppercase tracking-wide text-slate-400">
            Vault mapping (local originals)
          </h3>
          <div className="max-h-80 overflow-auto rounded-xl border border-slate-200">
            {entries.length === 0 ? (
              <p className="p-4 text-xs text-slate-500">
                No PII tokens mapped yet for this case.
              </p>
            ) : (
              <table className="w-full border-collapse text-left text-xs">
                <thead className="sticky top-0 bg-slate-50 text-[11px] uppercase tracking-wide text-slate-500">
                  <tr>
                    <th className="px-3 py-2 font-medium">Token</th>
                    <th className="px-3 py-2 font-medium">Original</th>
                    <th className="px-3 py-2 font-medium" />
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100">
                  {entries.map((entry) => (
                    <tr
                      key={`${entry.id}-${entry.token}`}
                      className={
                        selectedToken === entry.token ? "bg-indigo-50/60" : ""
                      }
                    >
                      <td className="px-3 py-2 align-top">
                        <button
                          type="button"
                          onClick={() => setSelectedToken(entry.token)}
                          className={`inline-flex rounded border px-1.5 py-0.5 font-mono text-[11px] font-semibold ${tokenColorClass(
                            entry.token,
                          )}`}
                        >
                          {entry.token}
                        </button>
                        <div className="mt-1 text-[10px] text-slate-400">
                          {entry.entityType}
                        </div>
                      </td>
                      <td className="px-3 py-2 align-top break-words text-slate-700">
                        {showOriginals ? entry.originalValue : "•••"}
                      </td>
                      <td className="px-3 py-2 align-top text-right">
                        <button
                          type="button"
                          onClick={() => void handleUnmaskEntry(entry)}
                          disabled={busy}
                          className="rounded-md border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-60"
                        >
                          Unmask
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          {restoredText !== null && (
            <div className="mt-3">
              <h3 className="mb-1.5 text-xs font-semibold uppercase tracking-wide text-slate-400">
                Deterministically restored draft
              </h3>
              <div className="max-h-40 overflow-auto rounded-xl border border-emerald-200 bg-emerald-50/60 p-3 text-xs leading-relaxed text-slate-800 whitespace-pre-wrap break-words">
                {restoredText}
              </div>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
