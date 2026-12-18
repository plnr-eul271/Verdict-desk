import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Clock,
  Filter,
  FolderOpen,
  Loader2,
  Paperclip,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  X,
} from "lucide-react";
import { useCasesStore } from "../../store/casesStore";
import type { CaseListItem, DeadlineUrgency } from "../../types";
import { CaseDetailView } from "./CaseDetailView";
import { DeadlineBadge } from "./DeadlineBadge";

const STATUS_FILTERS = [
  { value: "", label: "All statuses" },
  { value: "in_progress", label: "In Progress" },
  { value: "review", label: "Under Review" },
  { value: "done", label: "Completed" },
  { value: "sent", label: "Sent" },
];

const URGENCY_FILTERS: { value: DeadlineUrgency | ""; label: string }[] = [
  { value: "", label: "Any urgency" },
  { value: "green", label: "Green (>7d)" },
  { value: "amber", label: "Amber (3–7d)" },
  { value: "red", label: "Red (<=2d / KoAP)" },
  { value: "expired", label: "Expired" },
  { value: "none", label: "No deadline" },
];

function statusClass(status: string): string {
  switch (status) {
    case "in_progress":
      return "border-indigo-200 bg-indigo-50 text-indigo-700";
    case "review":
      return "border-amber-200 bg-amber-50 text-amber-700";
    case "done":
      return "border-emerald-200 bg-emerald-50 text-emerald-700";
    case "sent":
      return "border-sky-200 bg-sky-50 text-sky-700";
    default:
      return "border-slate-200 bg-slate-50 text-slate-600";
  }
}

function statusLabel(status: string): string {
  return STATUS_FILTERS.find((option) => option.value === status)?.label ?? status;
}

export function CasesRegistry() {
  const cases = useCasesStore((state) => state.cases);
  const filter = useCasesStore((state) => state.filter);
  const loading = useCasesStore((state) => state.loading);
  const error = useCasesStore((state) => state.error);
  const selectedCaseId = useCasesStore((state) => state.selectedCaseId);
  const detail = useCasesStore((state) => state.detail);
  const detailLoading = useCasesStore((state) => state.detailLoading);
  const setFilter = useCasesStore((state) => state.setFilter);
  const loadCases = useCasesStore((state) => state.loadCases);
  const openCase = useCasesStore((state) => state.openCase);
  const createCase = useCasesStore((state) => state.createCase);
  const updateCase = useCasesStore((state) => state.updateCase);
  const deleteCase = useCasesStore((state) => state.deleteCase);

  const [createOpen, setCreateOpen] = useState(false);
  const [newTitle, setNewTitle] = useState("");
  const [newCategory, setNewCategory] = useState("complaints");
  const [newSummary, setNewSummary] = useState("");
  const [newDeadlineDate, setNewDeadlineDate] = useState("");
  const [newSourceMd, setNewSourceMd] = useState("");
  const [newEntityId, setNewEntityId] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    void loadCases();
  }, [loadCases]);

  useEffect(() => {
    if (
      selectedCaseId &&
      (!detail || detail.case.id !== selectedCaseId) &&
      !detailLoading &&
      !error
    ) {
      void openCase(selectedCaseId);
    }
  }, [selectedCaseId, detail, detailLoading, error, openCase]);

  const handleToggleCompleted = async (item: CaseListItem) => {
    try {
      await updateCase({ id: item.id, isCompleted: !item.isCompleted });
    } catch {
      // error state is populated by the store
    }
  };

  const handleDelete = async (item: CaseListItem) => {
    if (!window.confirm(`Delete case "${item.title}" and its timeline/documents?`)) {
      return;
    }
    try {
      await deleteCase(item.id);
    } catch {
      // error state is populated by the store
    }
  };

  const submitCreate = async () => {
    if (!newTitle.trim()) {
      setFormError("Case title is required");
      return;
    }
    setSubmitting(true);
    setFormError(null);
    try {
      const created = await createCase({
        title: newTitle.trim(),
        category: newCategory.trim() || "general",
        summary: newSummary.trim() || null,
        deadlineDate: newDeadlineDate.trim() || null,
        sourceMd: newSourceMd.trim() || null,
        entityId: newEntityId.trim() || null,
      });
      setNewTitle("");
      setNewSummary("");
      setNewDeadlineDate("");
      setNewSourceMd("");
      setNewEntityId("");
      setCreateOpen(false);
      await openCase(created.case.id);
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSubmitting(false);
    }
  };

  if (selectedCaseId) {
    return <CaseDetailView />;
  }

  return (
    <div className="space-y-5">
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-lg font-semibold tracking-tight text-slate-900">My Cases Registry</h2>
            <p className="mt-1 text-sm text-slate-500">
              Local case dossiers with statutory deadline radar, linked correspondence, attachments and
              chronological timelines.
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void loadCases()}
              disabled={loading}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              Refresh
            </button>
            <button
              type="button"
              onClick={() => setCreateOpen((value) => !value)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-700"
            >
              {createOpen ? <X className="h-3.5 w-3.5" /> : <Plus className="h-3.5 w-3.5" />}
              {createOpen ? "Close form" : "New case"}
            </button>
          </div>
        </div>

        <div className="mt-4 grid gap-2 border-t border-slate-100 pt-4 sm:grid-cols-2 lg:grid-cols-5">
          <label className="relative sm:col-span-2">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
            <input
              placeholder="Ctrl+K style keyword search (FTS5)"
              value={filter.keyword ?? ""}
              onChange={(event) => setFilter({ keyword: event.target.value || null })}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  void loadCases();
                }
              }}
              className="w-full rounded-lg border border-slate-200 bg-white py-1.5 pl-8 pr-2.5 text-xs text-slate-800"
            />
          </label>
          <select
            value={filter.status ?? ""}
            onChange={(event) => setFilter({ status: event.target.value || null })}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          >
            {STATUS_FILTERS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <select
            value={filter.urgency ?? ""}
            onChange={(event) =>
              setFilter({
                urgency: (event.target.value || null) as DeadlineUrgency | null,
              })
            }
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          >
            {URGENCY_FILTERS.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <input
            placeholder="Entity name / INN / cadastral"
            value={filter.entityQuery ?? ""}
            onChange={(event) => setFilter({ entityQuery: event.target.value || null })}
            className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
          />
          <div className="flex gap-2 sm:col-span-2 lg:col-span-5">
            <button
              type="button"
              onClick={() => void loadCases()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
            >
              <Filter className="h-3.5 w-3.5" />
              Apply filters
            </button>
            <button
              type="button"
              onClick={() => void loadCases({})}
              className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              Reset
            </button>
            <span className="ml-auto self-center text-[11px] text-slate-500">
              {loading ? "Searching…" : `${cases.length} case${cases.length === 1 ? "" : "s"}`}
            </span>
          </div>
        </div>

        {createOpen && (
          <div className="mt-4 grid gap-2 rounded-xl border border-indigo-200 bg-indigo-50/40 p-4 sm:grid-cols-2">
            <input
              placeholder="Case title"
              value={newTitle}
              onChange={(event) => setNewTitle(event.target.value)}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
            />
            <input
              placeholder="Category (complaints, inspections, refusals, requests…)"
              value={newCategory}
              onChange={(event) => setNewCategory(event.target.value)}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            />
            <input
              type="date"
              value={newDeadlineDate}
              onChange={(event) => setNewDeadlineDate(event.target.value)}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            />
            <input
              placeholder="Entity ID (optional)"
              value={newEntityId}
              onChange={(event) => setNewEntityId(event.target.value)}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            />
            <input
              placeholder="Summary"
              value={newSummary}
              onChange={(event) => setNewSummary(event.target.value)}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
            />
            <textarea
              placeholder="Incoming source text (auto-calculates Step 4 statutory deadline)"
              value={newSourceMd}
              onChange={(event) => setNewSourceMd(event.target.value)}
              rows={3}
              className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
            />
            {formError && (
              <p className="text-xs font-medium text-rose-700 sm:col-span-2">{formError}</p>
            )}
            <button
              type="button"
              disabled={submitting}
              onClick={() => void submitCreate()}
              className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:opacity-50 sm:col-span-2"
            >
              {submitting ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Plus className="h-3.5 w-3.5" />}
              Create case
            </button>
          </div>
        )}

        {error && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-xs text-rose-800">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="break-words">{error}</span>
          </div>
        )}
      </section>

      {loading && cases.length === 0 ? (
        <div className="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 shadow-sm">
          Loading cases…
        </div>
      ) : cases.length === 0 ? (
        <div className="rounded-2xl border border-dashed border-slate-300 bg-white p-8 text-center shadow-sm">
          <FolderOpen className="mx-auto h-8 w-8 text-slate-300" />
          <p className="mt-2 text-sm font-medium text-slate-600">No cases match the current filters.</p>
          <p className="mt-1 text-xs text-slate-400">
            Create a case or ingest documents from the Workbench tab.
          </p>
        </div>
      ) : (
        <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
          {cases.map((item) => (
            <article
              key={item.id}
              onClick={() => void openCase(item.id)}
              className="cursor-pointer rounded-2xl border border-slate-200 bg-white p-4 shadow-sm transition hover:-translate-y-0.5 hover:border-indigo-300 hover:shadow-md"
            >
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <h3 className="line-clamp-2 text-sm font-semibold text-slate-900">{item.title}</h3>
                  <p className="mt-1 font-mono text-[11px] text-slate-400">{item.id}</p>
                </div>
                <button
                  type="button"
                  onClick={(event) => {
                    event.stopPropagation();
                    void handleDelete(item);
                  }}
                  title="Delete case"
                  className="rounded-lg border border-slate-200 bg-white p-1.5 text-slate-400 transition hover:border-rose-200 hover:bg-rose-50 hover:text-rose-600"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>

              <div className="mt-3 flex flex-wrap items-center gap-2">
                <DeadlineBadge deadline={item.deadline} />
                <span
                  className={`rounded-full border px-2 py-0.5 text-[11px] font-semibold ${statusClass(item.status)}`}
                >
                  {statusLabel(item.status)}
                </span>
                <span className="rounded-full border border-slate-200 bg-slate-50 px-2 py-0.5 text-[11px] text-slate-500">
                  {item.category}
                </span>
              </div>

              {item.summary && (
                <p className="mt-3 line-clamp-2 text-xs leading-relaxed text-slate-600">{item.summary}</p>
              )}

              <div className="mt-3 flex flex-wrap items-center gap-3 border-t border-slate-100 pt-3 text-[11px] text-slate-500">
                <label
                  className="inline-flex items-center gap-1.5"
                  onClick={(event) => event.stopPropagation()}
                >
                  <input
                    type="checkbox"
                    checked={item.isCompleted}
                    onChange={() => void handleToggleCompleted(item)}
                    className="h-3.5 w-3.5 rounded border-slate-300"
                  />
                  Completed
                </label>
                {item.entityName && <span className="truncate">{item.entityName}</span>}
                <span className="inline-flex items-center gap-1">
                  <Paperclip className="h-3 w-3" />
                  {item.attachmentCount}
                </span>
                <span className="inline-flex items-center gap-1">
                  <CheckCircle2 className="h-3 w-3" />
                  {item.documentCount}
                </span>
                <span className="inline-flex items-center gap-1">
                  <Clock className="h-3 w-3" />
                  {item.childCount}
                </span>
              </div>
            </article>
          ))}
        </div>
      )}
    </div>
  );
}
