import { useEffect, useState } from "react";
import {
  AlertTriangle,
  ArrowLeft,
  Building2,
  Camera,
  CheckCircle2,
  Clock,
  FileText,
  Image as ImageIcon,
  MapPin,
  Paperclip,
  Plus,
  RefreshCw,
  Star,
  Trash2,
  X,
} from "lucide-react";
import { useCasesStore } from "../../store/casesStore";
import type {
  CaseAttachmentRecord,
  CaseDocumentRecord,
  CaseTimelineEvent,
} from "../../types";
import { DeadlineBadge } from "./DeadlineBadge";

const STATUS_OPTIONS = [
  { value: "in_progress", label: "In Progress" },
  { value: "review", label: "Under Review" },
  { value: "done", label: "Completed" },
  { value: "sent", label: "Sent" },
];

const DOC_TYPES = [
  "complaint",
  "request",
  "response",
  "protocol",
  "letter",
  "inspection_act",
  "other",
];

const EVENT_TYPES = [
  "note",
  "call",
  "meeting",
  "deadline",
  "status_change",
  "document",
  "attachment",
  "other",
];

function formatDateTime(raw: string): string {
  return raw.replace("T", " ").replace("Z", "").slice(0, 16);
}

function eventTypeClass(eventType: string): string {
  switch (eventType) {
    case "deadline":
      return "border-rose-200 bg-rose-50 text-rose-700";
    case "document":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "attachment":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "status_change":
      return "border-amber-200 bg-amber-50 text-amber-700";
    default:
      return "border-slate-200 bg-slate-50 text-slate-600";
  }
}

export function CaseDetailView() {
  const detail = useCasesStore((state) => state.detail);
  const detailLoading = useCasesStore((state) => state.detailLoading);
  const error = useCasesStore((state) => state.error);
  const closeCase = useCasesStore((state) => state.closeCase);
  const openCase = useCasesStore((state) => state.openCase);
  const refreshDetail = useCasesStore((state) => state.refreshDetail);
  const updateCase = useCasesStore((state) => state.updateCase);
  const deleteCase = useCasesStore((state) => state.deleteCase);
  const createDocument = useCasesStore((state) => state.createDocument);
  const updateDocument = useCasesStore((state) => state.updateDocument);
  const deleteDocument = useCasesStore((state) => state.deleteDocument);
  const createAttachment = useCasesStore((state) => state.createAttachment);
  const deleteAttachment = useCasesStore((state) => state.deleteAttachment);
  const createTimelineEvent = useCasesStore((state) => state.createTimelineEvent);
  const deleteTimelineEvent = useCasesStore((state) => state.deleteTimelineEvent);

  const [editOpen, setEditOpen] = useState(false);
  const [editTitle, setEditTitle] = useState("");
  const [editCategory, setEditCategory] = useState("");
  const [editSummary, setEditSummary] = useState("");
  const [editDeadlineDate, setEditDeadlineDate] = useState("");
  const [editDeadlineBasis, setEditDeadlineBasis] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);

  const [editingDocumentId, setEditingDocumentId] = useState<string | null>(null);
  const [docDirection, setDocDirection] = useState("incoming");
  const [docType, setDocType] = useState("letter");
  const [docTitle, setDocTitle] = useState("");
  const [docRegNumber, setDocRegNumber] = useState("");
  const [docDate, setDocDate] = useState("");
  const [docCounterparty, setDocCounterparty] = useState("");
  const [docContent, setDocContent] = useState("");

  const [attName, setAttName] = useState("");
  const [attPath, setAttPath] = useState("");
  const [attType, setAttType] = useState("document");
  const [attPages, setAttPages] = useState("1");
  const [attMd, setAttMd] = useState("");
  const [attLat, setAttLat] = useState("");
  const [attLon, setAttLon] = useState("");
  const [attTakenAt, setAttTakenAt] = useState("");
  const [attCamera, setAttCamera] = useState("");

  const [eventType, setEventType] = useState("note");
  const [eventTitle, setEventTitle] = useState("");
  const [eventDate, setEventDate] = useState("");
  const [eventDescription, setEventDescription] = useState("");

  useEffect(() => {
    setEditOpen(false);
    setEditingDocumentId(null);
    setFormError(null);
  }, [detail?.case.id]);

  if (!detail) {
    return (
      <div className="rounded-2xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-500 shadow-sm">
        {detailLoading ? (
          "Loading case dossier…"
        ) : (
          <div className="space-y-3">
            <p>{error ?? "Select a case to inspect its dossier."}</p>
            <button
              type="button"
              onClick={closeCase}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              Back to registry
            </button>
          </div>
        )}
      </div>
    );
  }

  const caseRecord = detail.case;

  const runAction = async (action: () => Promise<unknown>) => {
    setSubmitting(true);
    setFormError(null);
    try {
      await action();
    } catch (caught) {
      setFormError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setSubmitting(false);
    }
  };

  const openEdit = () => {
    setEditTitle(caseRecord.title);
    setEditCategory(caseRecord.category);
    setEditSummary(caseRecord.summary ?? "");
    setEditDeadlineDate(caseRecord.deadlineDate ?? "");
    setEditDeadlineBasis(caseRecord.deadlineBasis ?? "");
    setEditOpen(true);
  };

  const submitEdit = () =>
    runAction(async () => {
      if (!editTitle.trim() || !editCategory.trim()) {
        throw new Error("Title and category are required");
      }
      await updateCase({
        id: caseRecord.id,
        title: editTitle.trim(),
        category: editCategory.trim(),
        summary: editSummary.trim() ? editSummary.trim() : "",
        deadlineDate: editDeadlineDate.trim(),
        deadlineBasis: editDeadlineBasis.trim(),
      });
      setEditOpen(false);
    });

  const submitDocument = () =>
    runAction(async () => {
      if (!docTitle.trim()) {
        throw new Error("Document title is required");
      }
      if (editingDocumentId) {
        await updateDocument({
          id: editingDocumentId,
          direction: docDirection,
          docType,
          title: docTitle.trim(),
          regNumber: docRegNumber.trim(),
          documentDate: docDate.trim(),
          counterparty: docCounterparty.trim(),
          contentMd: docContent.trim(),
        });
        setEditingDocumentId(null);
      } else {
        await createDocument({
          caseId: caseRecord.id,
          direction: docDirection,
          docType,
          title: docTitle.trim(),
          regNumber: docRegNumber.trim() || null,
          documentDate: docDate.trim() || null,
          counterparty: docCounterparty.trim() || null,
          contentMd: docContent.trim() || null,
        });
      }
      setDocTitle("");
      setDocRegNumber("");
      setDocDate("");
      setDocCounterparty("");
      setDocContent("");
    });

  const startEditDocument = (document: CaseDocumentRecord) => {
    setEditingDocumentId(document.id);
    setDocDirection(document.direction);
    setDocType(document.docType);
    setDocTitle(document.title);
    setDocRegNumber(document.regNumber ?? "");
    setDocDate(document.documentDate ?? "");
    setDocCounterparty(document.counterparty ?? "");
    setDocContent(document.contentMd ?? "");
  };

  const submitAttachment = () =>
    runAction(async () => {
      if (!attName.trim() || !attPath.trim()) {
        throw new Error("Attachment name and path are required");
      }
      const lat = attLat.trim() ? Number(attLat) : null;
      const lon = attLon.trim() ? Number(attLon) : null;
      if ((lat !== null && !Number.isFinite(lat)) || (lon !== null && !Number.isFinite(lon))) {
        throw new Error("EXIF coordinates must be numeric");
      }
      await createAttachment({
        caseId: caseRecord.id,
        fileName: attName.trim(),
        filePath: attPath.trim(),
        fileType: attType,
        pageCount: Math.max(1, Number.parseInt(attPages, 10) || 1),
        extractedMd: attMd.trim() || null,
        exifLat: lat,
        exifLon: lon,
        exifTakenAt: attTakenAt.trim() || null,
        exifCamera: attCamera.trim() || null,
      });
      setAttName("");
      setAttPath("");
      setAttPages("1");
      setAttMd("");
      setAttLat("");
      setAttLon("");
      setAttTakenAt("");
      setAttCamera("");
    });

  const submitEvent = () =>
    runAction(async () => {
      if (!eventTitle.trim()) {
        throw new Error("Timeline event title is required");
      }
      await createTimelineEvent({
        caseId: caseRecord.id,
        eventType,
        title: eventTitle.trim(),
        description: eventDescription.trim() || null,
        occurredAt: eventDate.trim() || null,
      });
      setEventTitle("");
      setEventDate("");
      setEventDescription("");
    });

  const updateStatus = (status: string) =>
    runAction(() => updateCase({ id: caseRecord.id, status }));

  const toggleCompleted = () =>
    runAction(() => updateCase({ id: caseRecord.id, isCompleted: !caseRecord.isCompleted }));

  const setRating = (rating: number) =>
    runAction(() => updateCase({ id: caseRecord.id, userRating: rating }));

  const removeCase = () =>
    runAction(async () => {
      if (!window.confirm(`Delete case "${caseRecord.title}" and its documents/timeline?`)) {
        return;
      }
      await deleteCase(caseRecord.id);
    });

  const renderAttachment = (attachment: CaseAttachmentRecord) => {
    const hasExif = attachment.exifLat !== null && attachment.exifLon !== null;
    return (
      <li
        key={attachment.id}
        className="flex flex-col gap-2 rounded-xl border border-slate-200 bg-slate-50/60 p-3 sm:flex-row sm:items-center sm:justify-between"
      >
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            {attachment.fileType === "photo" ? (
              <ImageIcon className="h-4 w-4 text-violet-600" />
            ) : (
              <FileText className="h-4 w-4 text-sky-600" />
            )}
            <span className="truncate text-sm font-medium text-slate-800">
              {attachment.fileName}
            </span>
            <span className="rounded-full border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-500">
              {attachment.fileType}
            </span>
            {attachment.fileType === "document" && (
              <span className="text-[11px] text-slate-500">
                {attachment.pageCount} p.
              </span>
            )}
          </div>
          <p className="mt-1 break-all font-mono text-[11px] text-slate-500">
            {attachment.filePath}
          </p>
          {hasExif && (
            <div className="mt-2 flex flex-wrap gap-1.5 text-[11px] text-emerald-700">
              <span className="inline-flex items-center gap-1 rounded-full border border-emerald-200 bg-white px-2 py-0.5">
                <MapPin className="h-3 w-3" />
                {attachment.exifLat?.toFixed(5)}, {attachment.exifLon?.toFixed(5)}
              </span>
              {attachment.exifTakenAt && (
                <span className="inline-flex items-center gap-1 rounded-full border border-emerald-200 bg-white px-2 py-0.5">
                  <Clock className="h-3 w-3" />
                  {formatDateTime(attachment.exifTakenAt)}
                </span>
              )}
              {attachment.exifCamera && (
                <span className="inline-flex items-center gap-1 rounded-full border border-emerald-200 bg-white px-2 py-0.5">
                  <Camera className="h-3 w-3" />
                  {attachment.exifCamera}
                </span>
              )}
            </div>
          )}
        </div>
        <button
          type="button"
          onClick={() => void runAction(() => deleteAttachment(attachment.id))}
          className="inline-flex shrink-0 items-center gap-1.5 self-start rounded-lg border border-rose-200 bg-white px-2.5 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-50 sm:self-center"
        >
          <Trash2 className="h-3.5 w-3.5" />
          Remove
        </button>
      </li>
    );
  };

  const renderEvent = (event: CaseTimelineEvent) => (
    <li key={event.id} className="relative border-l-2 border-indigo-200 pb-5 pl-4 last:pb-0">
      <span className="absolute -left-[5px] top-1.5 h-2 w-2 rounded-full bg-indigo-500" />
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-xs font-medium text-slate-500">{formatDateTime(event.occurredAt)}</span>
        <span
          className={`rounded-full border px-2 py-0.5 text-[11px] font-semibold ${eventTypeClass(event.eventType)}`}
        >
          {event.eventType}
        </span>
        <button
          type="button"
          onClick={() => void runAction(() => deleteTimelineEvent(event.id))}
          className="ml-auto inline-flex items-center gap-1 text-[11px] font-medium text-slate-400 transition hover:text-rose-600"
        >
          <X className="h-3 w-3" />
          remove
        </button>
      </div>
      <p className="mt-1 text-sm font-semibold text-slate-800">{event.title}</p>
      {event.description && <p className="mt-0.5 text-sm text-slate-600">{event.description}</p>}
    </li>
  );

  return (
    <div className="space-y-5">
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <button
              type="button"
              onClick={closeCase}
              className="mb-3 inline-flex items-center gap-1.5 text-xs font-medium text-indigo-600 transition hover:text-indigo-800"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              Back to registry
            </button>
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="break-words text-xl font-semibold tracking-tight text-slate-900">
                {caseRecord.title}
              </h2>
              <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-0.5 font-mono text-[11px] text-slate-500">
                {caseRecord.id}
              </span>
            </div>
            <div className="mt-3 flex flex-wrap items-center gap-2">
              <DeadlineBadge deadline={detail.deadline} />
              <span className="rounded-full border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-xs font-medium text-indigo-700">
                {caseRecord.category}
              </span>
              {caseRecord.isStandalone && (
                <span className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-500">
                  Standalone
                </span>
              )}
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => void refreshDetail()}
              disabled={detailLoading || submitting}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:opacity-50"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${detailLoading ? "animate-spin" : ""}`} />
              Refresh
            </button>
            <button
              type="button"
              onClick={openEdit}
              className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              Edit case
            </button>
            <button
              type="button"
              onClick={() => void removeCase()}
              disabled={submitting}
              className="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-3 py-1.5 text-xs font-medium text-rose-700 transition hover:bg-rose-100 disabled:opacity-50"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Delete
            </button>
          </div>
        </div>

        <div className="mt-4 grid gap-3 border-t border-slate-100 pt-4 sm:grid-cols-2 lg:grid-cols-4">
          <label className="text-xs font-medium text-slate-500">
            Workflow status
            <select
              value={caseRecord.status}
              disabled={submitting}
              onChange={(event) => void updateStatus(event.target.value)}
              className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
            >
              {STATUS_OPTIONS.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </select>
          </label>
          <label className="flex items-center gap-2 self-end rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-700">
            <input
              type="checkbox"
              checked={caseRecord.isCompleted}
              onChange={() => void toggleCompleted()}
              className="h-4 w-4 rounded border-slate-300"
            />
            Mark as completed
          </label>
          <div className="text-xs font-medium text-slate-500">
            Supervisor rating
            <div className="mt-1 flex items-center gap-1">
              {[1, 2, 3, 4, 5].map((value) => (
                <button
                  key={value}
                  type="button"
                  onClick={() => void setRating(value)}
                  title={`${value} star${value > 1 ? "s" : ""}`}
                  className="rounded p-0.5 transition hover:bg-amber-50"
                >
                  <Star
                    className={`h-4 w-4 ${
                      caseRecord.userRating !== null && value <= caseRecord.userRating
                        ? "fill-amber-400 text-amber-500"
                        : "text-slate-300"
                    }`}
                  />
                </button>
              ))}
            </div>
          </div>
          <div className="text-xs font-medium text-slate-500">
            Deadline basis
            <p className="mt-1 text-sm font-normal text-slate-700">
              {caseRecord.deadlineBasis ?? "—"}
            </p>
            <p className="mt-0.5 text-[11px] text-slate-500">
              {caseRecord.deadlineDate ?? "No deadline date"}
            </p>
          </div>
        </div>

        {detail.deadline?.limitationWarning && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-xs text-rose-800">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>{detail.deadline.limitationWarning}</span>
          </div>
        )}

        {editOpen && (
          <div className="mt-4 grid gap-3 rounded-xl border border-indigo-200 bg-indigo-50/40 p-4 sm:grid-cols-2">
            <label className="text-xs font-medium text-slate-600">
              Title
              <input
                value={editTitle}
                onChange={(event) => setEditTitle(event.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
              />
            </label>
            <label className="text-xs font-medium text-slate-600">
              Category
              <input
                value={editCategory}
                onChange={(event) => setEditCategory(event.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
              />
            </label>
            <label className="text-xs font-medium text-slate-600 sm:col-span-2">
              Summary
              <textarea
                value={editSummary}
                onChange={(event) => setEditSummary(event.target.value)}
                rows={2}
                className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
              />
            </label>
            <label className="text-xs font-medium text-slate-600">
              Deadline date
              <input
                type="date"
                value={editDeadlineDate}
                onChange={(event) => setEditDeadlineDate(event.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
              />
            </label>
            <label className="text-xs font-medium text-slate-600">
              Deadline basis
              <input
                value={editDeadlineBasis}
                onChange={(event) => setEditDeadlineBasis(event.target.value)}
                className="mt-1 w-full rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-sm text-slate-800"
              />
            </label>
            <div className="flex gap-2 sm:col-span-2">
              <button
                type="button"
                disabled={submitting}
                onClick={() => void submitEdit()}
                className="rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:opacity-50"
              >
                Save changes
              </button>
              <button
                type="button"
                onClick={() => setEditOpen(false)}
                className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
              >
                Cancel
              </button>
            </div>
          </div>
        )}

        {(formError || error) && (
          <div className="mt-4 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 p-3 text-xs text-rose-800">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="break-words">{formError ?? error}</span>
          </div>
        )}

        {caseRecord.summary && (
          <p className="mt-4 text-sm leading-relaxed text-slate-600">{caseRecord.summary}</p>
        )}
      </section>

      <div className="grid gap-5 lg:grid-cols-[1fr_1.1fr]">
        <div className="space-y-5">
          <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
            <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
              <Building2 className="h-4 w-4 text-indigo-600" />
              Linked entity dossier
            </h3>
            {detail.entity ? (
              <dl className="grid gap-2 text-sm sm:grid-cols-2">
                <div className="sm:col-span-2">
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Name</dt>
                  <dd className="font-medium text-slate-800">{detail.entity.name}</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">INN</dt>
                  <dd className="text-slate-700">{detail.entity.inn ?? "—"}</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">OGRN</dt>
                  <dd className="text-slate-700">{detail.entity.ogrn ?? "—"}</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Cadastral</dt>
                  <dd className="text-slate-700">{detail.entity.cadastralNumber ?? "—"}</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Object type</dt>
                  <dd className="text-slate-700">{detail.entity.objectType}</dd>
                </div>
                <div className="sm:col-span-2">
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Address</dt>
                  <dd className="text-slate-700">{detail.entity.address ?? "—"}</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Total fines</dt>
                  <dd className="text-slate-700">{detail.entity.totalFinesRub.toLocaleString()} ₽</dd>
                </div>
                <div>
                  <dt className="text-[11px] font-medium uppercase tracking-wide text-slate-400">Coordinates</dt>
                  <dd className="text-slate-700">
                    {detail.entity.lat !== null && detail.entity.lon !== null
                      ? `${detail.entity.lat.toFixed(5)}, ${detail.entity.lon.toFixed(5)}`
                      : "—"}
                  </dd>
                </div>
              </dl>
            ) : (
              <p className="text-sm text-slate-500">No entity dossier is linked to this case.</p>
            )}
            {detail.children.length > 0 && (
              <div className="mt-4 border-t border-slate-100 pt-3">
                <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-slate-400">
                  Follow-up cases in thread
                </p>
                <div className="space-y-1.5">
                  {detail.children.map((child) => (
                    <button
                      key={child.id}
                      type="button"
                      onClick={() => void openCase(child.id)}
                      className="flex w-full items-center justify-between gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-left text-xs text-slate-700 transition hover:border-indigo-200 hover:bg-indigo-50"
                    >
                      <span className="truncate font-medium">{child.title}</span>
                      <span className="shrink-0 text-slate-400">{child.status}</span>
                    </button>
                  ))}
                </div>
              </div>
            )}
          </section>

          <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
            <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
              <Paperclip className="h-4 w-4 text-violet-600" />
              Attachments & field photos
              <span className="ml-auto rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
                {detail.attachments.length}
              </span>
            </h3>
            {detail.attachments.length > 0 ? (
              <ul className="space-y-2">{detail.attachments.map(renderAttachment)}</ul>
            ) : (
              <p className="text-sm text-slate-500">No attachments yet.</p>
            )}
            <div className="mt-4 grid gap-2 rounded-xl border border-violet-200 bg-violet-50/40 p-3 sm:grid-cols-2">
              <input
                placeholder="File name"
                value={attName}
                onChange={(event) => setAttName(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              <input
                placeholder="File path"
                value={attPath}
                onChange={(event) => setAttPath(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              <select
                value={attType}
                onChange={(event) => setAttType(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              >
                <option value="document">Document</option>
                <option value="photo">Field photo</option>
              </select>
              <input
                type="number"
                min={1}
                value={attPages}
                onChange={(event) => setAttPages(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              {attType === "photo" && (
                <>
                  <input
                    placeholder="EXIF lat"
                    value={attLat}
                    onChange={(event) => setAttLat(event.target.value)}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
                  />
                  <input
                    placeholder="EXIF lon"
                    value={attLon}
                    onChange={(event) => setAttLon(event.target.value)}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
                  />
                  <input
                    placeholder="Taken at (ISO)"
                    value={attTakenAt}
                    onChange={(event) => setAttTakenAt(event.target.value)}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
                  />
                  <input
                    placeholder="Camera"
                    value={attCamera}
                    onChange={(event) => setAttCamera(event.target.value)}
                    className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
                  />
                </>
              )}
              <textarea
                placeholder="Extracted text (optional)"
                value={attMd}
                onChange={(event) => setAttMd(event.target.value)}
                rows={2}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <button
                type="button"
                disabled={submitting}
                onClick={() => void submitAttachment()}
                className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-violet-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-violet-700 disabled:opacity-50 sm:col-span-2"
              >
                <Plus className="h-3.5 w-3.5" />
                Add attachment
              </button>
            </div>
          </section>
        </div>

        <div className="space-y-5">
          <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
            <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
              <FileText className="h-4 w-4 text-sky-600" />
              Linked incoming / outgoing documents
              <span className="ml-auto rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
                {detail.documents.length}
              </span>
            </h3>
            {detail.documents.length > 0 ? (
              <ul className="space-y-2">
                {detail.documents.map((document) => (
                  <li
                    key={document.id}
                    className="rounded-xl border border-slate-200 bg-slate-50/60 p-3"
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className={`rounded-full border px-2 py-0.5 text-[11px] font-semibold ${
                          document.direction === "incoming"
                            ? "border-sky-200 bg-sky-50 text-sky-700"
                            : "border-emerald-200 bg-emerald-50 text-emerald-700"
                        }`}
                      >
                        {document.direction}
                      </span>
                      <span className="text-sm font-semibold text-slate-800">{document.title}</span>
                      <span className="rounded-full border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-500">
                        {document.docType}
                      </span>
                      <div className="ml-auto flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => startEditDocument(document)}
                          className="rounded border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 transition hover:bg-slate-50"
                        >
                          Edit
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            if (window.confirm(`Delete document "${document.title}"?`)) {
                              void runAction(() => deleteDocument(document.id));
                            }
                          }}
                          className="rounded border border-rose-200 bg-white px-2 py-0.5 text-[11px] font-medium text-rose-700 transition hover:bg-rose-50"
                        >
                          Delete
                        </button>
                      </div>
                    </div>
                    <div className="mt-1.5 flex flex-wrap gap-2 text-[11px] text-slate-500">
                      {document.regNumber && <span>№ {document.regNumber}</span>}
                      {document.documentDate && <span>{document.documentDate}</span>}
                      {document.counterparty && <span>{document.counterparty}</span>}
                    </div>
                    {document.contentMd && (
                      <p className="mt-2 line-clamp-3 whitespace-pre-wrap text-xs text-slate-600">
                        {document.contentMd}
                      </p>
                    )}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-sm text-slate-500">No correspondence documents linked yet.</p>
            )}

            <div className="mt-4 grid gap-2 rounded-xl border border-sky-200 bg-sky-50/40 p-3 sm:grid-cols-2">
              <select
                value={docDirection}
                onChange={(event) => setDocDirection(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              >
                <option value="incoming">Incoming</option>
                <option value="outgoing">Outgoing</option>
              </select>
              <select
                value={docType}
                onChange={(event) => setDocType(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              >
                {DOC_TYPES.map((value) => (
                  <option key={value} value={value}>
                    {value}
                  </option>
                ))}
              </select>
              <input
                placeholder="Document title"
                value={docTitle}
                onChange={(event) => setDocTitle(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <input
                placeholder="Reg. number"
                value={docRegNumber}
                onChange={(event) => setDocRegNumber(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              <input
                type="date"
                value={docDate}
                onChange={(event) => setDocDate(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              <input
                placeholder="Counterparty"
                value={docCounterparty}
                onChange={(event) => setDocCounterparty(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <textarea
                placeholder="Content / summary"
                value={docContent}
                onChange={(event) => setDocContent(event.target.value)}
                rows={2}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <div className="flex gap-2 sm:col-span-2">
                <button
                  type="button"
                  disabled={submitting}
                  onClick={() => void submitDocument()}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-sky-700 disabled:opacity-50"
                >
                  <Plus className="h-3.5 w-3.5" />
                  {editingDocumentId ? "Save document" : "Link document"}
                </button>
                {editingDocumentId && (
                  <button
                    type="button"
                    onClick={() => {
                      setEditingDocumentId(null);
                      setDocTitle("");
                      setDocRegNumber("");
                      setDocDate("");
                      setDocCounterparty("");
                      setDocContent("");
                    }}
                    className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
                  >
                    Cancel edit
                  </button>
                )}
              </div>
            </div>
          </section>

          <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-sm">
            <h3 className="mb-3 flex items-center gap-2 text-sm font-semibold text-slate-800">
              <CheckCircle2 className="h-4 w-4 text-indigo-600" />
              Chronological case timeline
              <span className="ml-auto rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-500">
                {detail.timeline.length}
              </span>
            </h3>
            {detail.timeline.length > 0 ? (
              <ol className="space-y-0">{detail.timeline.map(renderEvent)}</ol>
            ) : (
              <p className="text-sm text-slate-500">Timeline is empty.</p>
            )}
            <div className="mt-4 grid gap-2 rounded-xl border border-indigo-200 bg-indigo-50/40 p-3 sm:grid-cols-2">
              <select
                value={eventType}
                onChange={(event) => setEventType(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              >
                {EVENT_TYPES.map((value) => (
                  <option key={value} value={value}>
                    {value}
                  </option>
                ))}
              </select>
              <input
                type="datetime-local"
                value={eventDate}
                onChange={(event) => setEventDate(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800"
              />
              <input
                placeholder="Event title"
                value={eventTitle}
                onChange={(event) => setEventTitle(event.target.value)}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <textarea
                placeholder="Description (optional)"
                value={eventDescription}
                onChange={(event) => setEventDescription(event.target.value)}
                rows={2}
                className="rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 sm:col-span-2"
              />
              <button
                type="button"
                disabled={submitting}
                onClick={() => void submitEvent()}
                className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:opacity-50 sm:col-span-2"
              >
                <Plus className="h-3.5 w-3.5" />
                Add timeline event
              </button>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
