import { useRef, useState } from "react";
import {
  AlertTriangle,
  Calculator,
  CheckCircle2,
  Circle,
  FileText,
  Gavel,
  Loader2,
  Play,
  Scale,
  ShieldCheck,
  Sparkles,
  XCircle,
} from "lucide-react";
import { runPipeline, upsertPipelineCase } from "../../api/bridge";
import type {
  DeadlineCalculationResult,
  PipelineProgressEvent,
  PipelineResult,
  PipelineStep,
} from "../../types";

type StageKey = "masking" | "rag" | "draft" | "stylizer" | "fact" | "judge" | "unmask";
type StageStatus = "pending" | "active" | "done" | "error";

interface StageDefinition {
  key: StageKey;
  label: string;
  step: PipelineStep;
}

const STAGES: StageDefinition[] = [
  { key: "masking", label: "Masking", step: "pii_scan" },
  { key: "rag", label: "Hybrid RAG", step: "hybrid_rag" },
  { key: "draft", label: "Draft", step: "executor" },
  { key: "stylizer", label: "Anti-Slop", step: "stylizer" },
  { key: "fact", label: "Rust Fact-Check", step: "fact_check" },
  { key: "judge", label: "Blind Judge", step: "judge" },
  { key: "unmask", label: "Unmask", step: "unmask" },
];

const TONES = [
  { value: "Explanation", label: "Explanation" },
  { value: "Refusal", label: "Refusal" },
  { value: "DocumentRequest", label: "Document Request" },
  { value: "JurisdictionReferral", label: "Jurisdiction Referral" },
] as const;

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function initialStageStatuses(): Record<StageKey, StageStatus> {
  return {
    masking: "pending",
    rag: "pending",
    draft: "pending",
    stylizer: "pending",
    fact: "pending",
    judge: "pending",
    unmask: "pending",
  };
}

function allDoneStatuses(): Record<StageKey, StageStatus> {
  return {
    masking: "done",
    rag: "done",
    draft: "done",
    stylizer: "done",
    fact: "done",
    judge: "done",
    unmask: "done",
  };
}

function isCompletionMessage(message: string): boolean {
  const lower = message.toLowerCase();
  return (
    lower.includes("complete") ||
    lower.includes("passed") ||
    lower.includes("verdict:") ||
    lower.includes("finished") ||
    lower.includes("intact") ||
    lower.includes("rolled back") ||
    lower.includes("disabled") ||
    lower.includes("active:")
  );
}

function deadlineBadgeClass(status: string): string {
  switch (status) {
    case "on_track":
      return "border-emerald-200 bg-emerald-50 text-emerald-800";
    case "warning":
      return "border-amber-200 bg-amber-50 text-amber-800";
    case "overdue":
      return "border-rose-200 bg-rose-50 text-rose-800";
    case "expired":
      return "border-rose-300 bg-rose-100 text-rose-900";
    default:
      return "border-slate-200 bg-slate-50 text-slate-700";
  }
}

function stageIcon(status: StageStatus) {
  if (status === "done") {
    return <CheckCircle2 className="h-4 w-4 text-emerald-600" />;
  }
  if (status === "active") {
    return <Loader2 className="h-4 w-4 animate-spin text-indigo-600" />;
  }
  if (status === "error") {
    return <XCircle className="h-4 w-4 text-rose-600" />;
  }
  return <Circle className="h-4 w-4 text-slate-300" />;
}

function severityClass(severity: string): string {
  switch (severity) {
    case "critical":
      return "border-rose-200 bg-rose-50 text-rose-800";
    case "warning":
      return "border-amber-200 bg-amber-50 text-amber-800";
    default:
      return "border-slate-200 bg-slate-50 text-slate-700";
  }
}

export function PipelineRunnerPanel() {
  const [caseId, setCaseId] = useState("");
  const [title, setTitle] = useState("Проверка обращения");
  const [category, setCategory] = useState("environment");
  const [sourceMd, setSourceMd] = useState("");
  const [tone, setTone] = useState<(typeof TONES)[number]["value"]>("Explanation");
  const [thesesText, setThesesText] = useState("");
  const [registrationDate, setRegistrationDate] = useState("");
  const [offenseDate, setOffenseDate] = useState("");
  const [enableStylizer, setEnableStylizer] = useState(true);
  const [useWebSearch, setUseWebSearch] = useState(true);
  const [maxIterations, setMaxIterations] = useState(3);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [stageStatuses, setStageStatuses] = useState(initialStageStatuses);
  const [currentMessage, setCurrentMessage] = useState<string>("");
  const [iteration, setIteration] = useState(0);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [tokensUsed, setTokensUsed] = useState(0);
  const [estimatedCostUsd, setEstimatedCostUsd] = useState(0);
  const [streamedDraft, setStreamedDraft] = useState("");
  const [result, setResult] = useState<PipelineResult | null>(null);
  const [deadlinePreview, setDeadlinePreview] = useState<DeadlineCalculationResult | null>(null);
  const lastStreamIteration = useRef(0);

  const handleEvent = (event: PipelineProgressEvent) => {
    setCurrentMessage(event.message);
    setElapsedMs(event.elapsedMs);
    if (event.iteration > 0) {
      setIteration(event.iteration);
    }
    if (typeof event.tokensUsed === "number") {
      setTokensUsed(event.tokensUsed);
    }
    if (typeof event.estimatedCostUsd === "number") {
      setEstimatedCostUsd(event.estimatedCostUsd);
    }
    if (event.step === "executor" && event.streamChunk) {
      const chunk = event.streamChunk;
      if (lastStreamIteration.current !== event.iteration) {
        lastStreamIteration.current = event.iteration;
        setStreamedDraft(chunk);
      } else {
        setStreamedDraft((previous) => previous + chunk);
      }
    }
    if (event.step === "error") {
      setStageStatuses((previous) => {
        const next = { ...previous };
        const activeKey = STAGES.find((stage) => next[stage.key] === "active")?.key;
        if (activeKey) {
          next[activeKey] = "error";
        }
        return next;
      });
      return;
    }
    if (event.step === "done") {
      setStageStatuses(allDoneStatuses());
      return;
    }
    const stageIndex = STAGES.findIndex((stage) => stage.step === event.step);
    if (stageIndex < 0) {
      return;
    }
    setStageStatuses((previous) => {
      const next = { ...previous };
      for (let index = 0; index < stageIndex; index += 1) {
        const key = STAGES[index]?.key;
        if (key && next[key] !== "error") {
          next[key] = "done";
        }
      }
      const currentKey = STAGES[stageIndex]?.key;
      if (currentKey) {
        next[currentKey] = isCompletionMessage(event.message) ? "done" : "active";
      }
      return next;
    });
  };

  const execute = async () => {
    if (!sourceMd.trim()) {
      setError("Paste the incoming document text before running the pipeline.");
      return;
    }
    if (!title.trim()) {
      setError("Enter a case title.");
      return;
    }
    setRunning(true);
    setError(null);
    setResult(null);
    setStageStatuses(initialStageStatuses());
    setCurrentMessage("");
    setIteration(0);
    setElapsedMs(0);
    setTokensUsed(0);
    setEstimatedCostUsd(0);
    setStreamedDraft("");
    setDeadlinePreview(null);
    lastStreamIteration.current = 0;
    try {
      const theses = thesesText
        .split("\n")
        .map((line) => line.trim())
        .filter((line) => line.length > 0);
      const caseInfo = await upsertPipelineCase({
        caseId: caseId.trim() || null,
        title: title.trim(),
        sourceMd,
        category: category.trim() || "general",
        tone,
        registrationDate: registrationDate.trim() || null,
        offenseDate: offenseDate.trim() || null,
      });
      setCaseId(caseInfo.caseId);
      if (caseInfo.deadline) {
        setDeadlinePreview(caseInfo.deadline);
      }
      const pipelineResult = await runPipeline(
        caseInfo.caseId,
        {
          enableStylizer,
          useWebSearch,
          maxIterations,
          tone,
          theses,
          registrationDate: registrationDate.trim() || null,
          offenseDate: offenseDate.trim() || null,
        },
        handleEvent,
      );
      setResult(pipelineResult);
      setStageStatuses(allDoneStatuses());
      setStreamedDraft(pipelineResult.finalLetterMd);
    } catch (caught) {
      setError(errorMessage(caught));
    } finally {
      setRunning(false);
    }
  };

  const deadline = result?.deadline ?? deadlinePreview;

  return (
    <section className="rounded-2xl border border-slate-200 bg-white p-6 shadow-sm">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="flex items-center gap-2 text-base font-semibold text-slate-900">
            <Sparkles className="h-5 w-5 text-indigo-600" />
            Live Adversarial Pipeline Runner
          </h2>
          <p className="mt-1 text-sm text-slate-500">
            Masking → Hybrid RAG → Draft → Anti-Slop → Rust Fact-Check → Blind Judge → Unmask
          </p>
        </div>
        <button
          type="button"
          onClick={() => void execute()}
          disabled={running}
          className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
        >
          {running ? <Loader2 className="h-4 w-4 animate-spin" /> : <Play className="h-4 w-4" />}
          Run Pipeline
        </button>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <label className="text-xs font-medium text-slate-600">
          Case ID (optional)
          <input
            value={caseId}
            onChange={(event) => setCaseId(event.target.value)}
            placeholder="Auto-generated if empty"
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600">
          Title
          <input
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600">
          Category
          <input
            value={category}
            onChange={(event) => setCategory(event.target.value)}
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600">
          Tone
          <select
            value={tone}
            onChange={(event) =>
              setTone(event.target.value as (typeof TONES)[number]["value"])
            }
            className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          >
            {TONES.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
        </label>
        <label className="text-xs font-medium text-slate-600">
          Registration date (YYYY-MM-DD)
          <input
            value={registrationDate}
            onChange={(event) => setRegistrationDate(event.target.value)}
            placeholder="2025-05-01"
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600">
          Offense date for Art. 4.5 KoAP RF (YYYY-MM-DD)
          <input
            value={offenseDate}
            onChange={(event) => setOffenseDate(event.target.value)}
            placeholder="2025-01-01"
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600 sm:col-span-2">
          Incoming document text (will be masked before any outbound call)
          <textarea
            value={sourceMd}
            onChange={(event) => setSourceMd(event.target.value)}
            rows={5}
            placeholder="Вставьте текст входящего обращения, акта или запроса…"
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 font-mono text-xs text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
        <label className="text-xs font-medium text-slate-600 sm:col-span-2">
          Approved theses (one per line, optional)
          <textarea
            value={thesesText}
            onChange={(event) => setThesesText(event.target.value)}
            rows={3}
            placeholder="Привлечь к ответственности по ст. 8.2 КоАП РФ"
            className="mt-1 w-full rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-800 outline-none focus:border-indigo-400 focus:ring-2 focus:ring-indigo-100"
          />
        </label>
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-4 text-xs text-slate-600">
        <label className="inline-flex items-center gap-2">
          <input
            type="checkbox"
            checked={enableStylizer}
            onChange={(event) => setEnableStylizer(event.target.checked)}
            className="h-4 w-4 accent-indigo-600"
          />
          Anti-Slop Stylizer
        </label>
        <label className="inline-flex items-center gap-2">
          <input
            type="checkbox"
            checked={useWebSearch}
            onChange={(event) => setUseWebSearch(event.target.checked)}
            className="h-4 w-4 accent-indigo-600"
          />
          Blind Judge web grounding
        </label>
        <label className="inline-flex items-center gap-2">
          Max iterations
          <input
            type="number"
            min={1}
            max={3}
            value={maxIterations}
            onChange={(event) =>
              setMaxIterations(Math.max(1, Math.min(3, Number(event.target.value) || 1)))
            }
            className="w-16 rounded-lg border border-slate-200 px-2 py-1 text-xs text-slate-800 outline-none focus:border-indigo-400"
          />
        </label>
      </div>

      {error && (
        <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-sm text-rose-700">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <span className="break-words">{error}</span>
        </div>
      )}

      <div className="mt-5 grid gap-5 lg:grid-cols-[0.9fr_1.1fr]">
        <div className="space-y-4">
          <div className="rounded-xl border border-slate-200 bg-slate-50/70 p-4">
            <div className="mb-3 flex items-center justify-between text-xs font-medium text-slate-500">
              <span className="inline-flex items-center gap-1.5">
                <Gavel className="h-4 w-4 text-indigo-600" />
                Pipeline stages
              </span>
              <span>
                Iteration {iteration || 1} · {elapsedMs} ms · {tokensUsed} tok · $
                {estimatedCostUsd.toFixed(4)}
              </span>
            </div>
            <ol className="space-y-2">
              {STAGES.map((stage) => {
                const status = stageStatuses[stage.key];
                return (
                  <li
                    key={stage.key}
                    className={`flex items-center justify-between rounded-lg border px-3 py-2 text-sm ${
                      status === "active"
                        ? "border-indigo-200 bg-indigo-50 text-indigo-800"
                        : status === "done"
                          ? "border-emerald-200 bg-emerald-50/60 text-emerald-800"
                          : status === "error"
                            ? "border-rose-200 bg-rose-50 text-rose-800"
                            : "border-slate-200 bg-white text-slate-500"
                    }`}
                  >
                    <span className="inline-flex items-center gap-2">
                      {stageIcon(status)}
                      {stage.label}
                    </span>
                    <span className="text-[11px] uppercase tracking-wide opacity-70">
                      {status}
                    </span>
                  </li>
                );
              })}
            </ol>
            {currentMessage && (
              <p className="mt-3 break-words rounded-lg bg-white px-3 py-2 text-xs text-slate-600">
                {currentMessage}
              </p>
            )}
          </div>

          {deadline && (
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Calculator className="h-4 w-4 text-indigo-600" />
                Statutory deadline
              </h3>
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className={`rounded-full border px-2.5 py-1 text-xs font-semibold ${deadlineBadgeClass(
                    deadline.deadlineStatus,
                  )}`}
                >
                  {deadline.deadlineStatus.replace("_", " ").toUpperCase()}
                </span>
                <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-700">
                  Deadline: {deadline.deadlineDate}
                </span>
                <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-700">
                  {deadline.daysRemaining} day(s) remaining
                </span>
                {deadline.rolloverApplied && (
                  <span className="rounded-full border border-amber-200 bg-amber-50 px-2.5 py-1 text-xs text-amber-800">
                    Rolled over {deadline.shiftDays} day(s)
                  </span>
                )}
              </div>
              <p className="mt-2 text-xs text-slate-500">
                Basis: {deadline.deadlineBasis} · window {deadline.windowDays} ·{" "}
                {deadline.countingMode}
              </p>
              {deadline.limitation && (
                <p className="mt-1 text-xs text-slate-500">
                  Art. 4.5 KoAP RF limitation: {deadline.limitation.limitationDate} (
                  {deadline.limitation.expired ? "expired" : `${deadline.limitation.daysRemaining} days left`})
                </p>
              )}
              {deadline.limitationWarning && (
                <div className="mt-2 flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 p-2.5 text-xs text-rose-800">
                  <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
                  <span>{deadline.limitationWarning}</span>
                </div>
              )}
            </div>
          )}

          {result && (
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Scale className="h-4 w-4 text-indigo-600" />
                Blind Judge audit
              </h3>
              <div className="flex flex-wrap items-center gap-2">
                <span
                  className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs font-semibold ${
                    result.judgeVerdict.status === "APPROVE"
                      ? "border-emerald-200 bg-emerald-50 text-emerald-800"
                      : "border-rose-200 bg-rose-50 text-rose-800"
                  }`}
                >
                  {result.judgeVerdict.status === "APPROVE" ? (
                    <CheckCircle2 className="h-3.5 w-3.5" />
                  ) : (
                    <XCircle className="h-3.5 w-3.5" />
                  )}
                  {result.judgeVerdict.status}
                </span>
                <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-700">
                  Iterations: {result.iterations}
                </span>
                <span
                  className={`rounded-full border px-2.5 py-1 text-xs font-medium ${
                    result.factCheck.passed
                      ? "border-emerald-200 bg-emerald-50 text-emerald-800"
                      : "border-rose-200 bg-rose-50 text-rose-800"
                  }`}
                >
                  Fact-check: {result.factCheck.passed ? "PASSED" : "FAILED"} (
                  {result.factCheck.checkedFacts} facts)
                </span>
              </div>
              {result.judgeVerdict.issues.length > 0 && (
                <ul className="mt-3 space-y-2">
                  {result.judgeVerdict.issues.map((issue, index) => (
                    <li
                      key={`${issue.message}-${index}`}
                      className={`rounded-lg border px-3 py-2 text-xs ${severityClass(
                        issue.severity,
                      )}`}
                    >
                      <span className="font-semibold uppercase">{issue.severity}</span>:{" "}
                      {issue.message}
                      {issue.citation ? (
                        <span className="ml-1 opacity-70">[{issue.citation}]</span>
                      ) : null}
                    </li>
                  ))}
                </ul>
              )}
              {result.judgeVerdict.criticalErrors.length > 0 && (
                <div className="mt-3 space-y-1 text-xs text-rose-700">
                  {result.judgeVerdict.criticalErrors.map((critical, index) => (
                    <p key={`${critical}-${index}`}>• {critical}</p>
                  ))}
                </div>
              )}
              {result.judgeVerdict.webChecks.length > 0 && (
                <div className="mt-3 space-y-1 text-xs text-slate-600">
                  {result.judgeVerdict.webChecks.map((check, index) => (
                    <p key={`${check.citation}-${index}`}>
                      {check.isActive ? "✓" : "✗"} {check.citation} · edition{" "}
                      {check.editionDate || "n/a"} · {check.sourceUrl || "no source URL"}
                    </p>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>

        <div className="space-y-4">
          {result && result.citations.length > 0 && (
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
                <FileText className="h-4 w-4 text-indigo-600" />
                Retrieved citations (Base #1)
              </h3>
              <div className="space-y-2">
                {result.citations.map((citation) => (
                  <article
                    key={citation.chunkId}
                    className="rounded-lg border border-slate-200 bg-slate-50/70 p-3"
                  >
                    <div className="flex flex-wrap items-center gap-2 text-xs font-semibold text-slate-800">
                      <span>{citation.docName}</span>
                      <span className="rounded-full bg-indigo-50 px-2 py-0.5 text-indigo-700">
                        {citation.articleRef || "section"}
                      </span>
                      {citation.editionDate && (
                        <span className="text-slate-500">edition {citation.editionDate}</span>
                      )}
                    </div>
                    <p className="mt-1 break-all text-[11px] text-slate-500">
                      {citation.sourceFile} · chunk {citation.chunkId}
                    </p>
                    <p className="mt-2 text-xs leading-relaxed text-slate-700">
                      {citation.quote}
                    </p>
                  </article>
                ))}
              </div>
            </div>
          )}

          {result && result.templates.length > 0 && (
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <h3 className="mb-2 flex items-center gap-2 text-sm font-semibold text-slate-800">
                <ShieldCheck className="h-4 w-4 text-emerald-600" />
                Base #2 style references
              </h3>
              <div className="flex flex-wrap gap-2">
                {result.templates.map((template) => (
                  <span
                    key={template.templateId}
                    className="rounded-full border border-emerald-200 bg-emerald-50 px-2.5 py-1 text-xs text-emerald-800"
                  >
                    {template.name} · {template.category}
                    {template.isUserApproved ? " · approved" : ""}
                  </span>
                ))}
              </div>
            </div>
          )}

          <div className="rounded-xl border border-slate-200 bg-white p-4">
            <div className="mb-2 flex items-center justify-between">
              <h3 className="text-sm font-semibold text-slate-800">
                {result ? "Final unmasked letter" : "Live streamed draft"}
              </h3>
              {result && result.piiRedactedCount > 0 && (
                <span className="rounded-full border border-fuchsia-200 bg-fuchsia-50 px-2.5 py-0.5 text-[11px] font-medium text-fuchsia-800">
                  {result.piiRedactedCount} PII masked → restored
                </span>
              )}
            </div>
            {result && result.unresolvedTokens.length > 0 && (
              <p className="mb-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-1.5 text-xs text-amber-800">
                Unresolved tokens: {result.unresolvedTokens.join(", ")}
              </p>
            )}
            <pre className="max-h-[420px] overflow-auto whitespace-pre-wrap rounded-lg border border-slate-200 bg-slate-50 p-3 font-mono text-xs leading-relaxed text-slate-800">
              {result ? result.finalLetterMd : streamedDraft || "Streaming output will appear here…"}
            </pre>
            {result && (
              <p className="mt-2 text-[11px] text-slate-500">
                {result.tokensUsed} tokens · ${result.estimatedCostUsd.toFixed(4)} ·{" "}
                {result.elapsedMs} ms · {result.iterations} iteration(s)
              </p>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
