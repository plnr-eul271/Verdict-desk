import { AlertTriangle, Clock } from "lucide-react";
import type { CaseDeadlineInfo } from "../../types";

interface DeadlineBadgeProps {
  deadline: CaseDeadlineInfo | null | undefined;
}

function badgeClasses(deadline: CaseDeadlineInfo): string {
  if (deadline.status === "expired") {
    return "border-rose-300 bg-rose-100 text-rose-900";
  }
  switch (deadline.urgency) {
    case "red":
      return "border-rose-200 bg-rose-50 text-rose-800";
    case "amber":
      return "border-amber-200 bg-amber-50 text-amber-800";
    case "green":
      return "border-emerald-200 bg-emerald-50 text-emerald-800";
    default:
      return "border-slate-200 bg-slate-50 text-slate-700";
  }
}

function badgeLabel(deadline: CaseDeadlineInfo): string {
  if (deadline.status === "expired") {
    return `Expired · ${deadline.deadlineDate}`;
  }
  if (deadline.daysRemaining < 0) {
    return `${Math.abs(deadline.daysRemaining)}d overdue`;
  }
  if (deadline.daysRemaining === 0) {
    return `Due today · ${deadline.deadlineDate}`;
  }
  return `${deadline.daysRemaining}d left · ${deadline.deadlineDate}`;
}

export function DeadlineBadge({ deadline }: DeadlineBadgeProps) {
  if (!deadline) {
    return (
      <span className="inline-flex items-center gap-1.5 rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs font-medium text-slate-500">
        <Clock className="h-3.5 w-3.5" />
        No deadline
      </span>
    );
  }
  const urgent = deadline.status === "expired" || deadline.urgency === "red";
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-semibold ${badgeClasses(deadline)}`}
    >
      {urgent ? <AlertTriangle className="h-3.5 w-3.5" /> : <Clock className="h-3.5 w-3.5" />}
      {badgeLabel(deadline)}
    </span>
  );
}
