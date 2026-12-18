export type AgentRole =
  | "triage"
  | "embeddings"
  | "executor"
  | "judge"
  | "stylizer"
  | "inline_edit"
  | "prosecutor";

export type ProviderType =
  | "free_rotator"
  | "gemini"
  | "anthropic"
  | "openai_compat"
  | "ollama";

export type TriggerReason = "timer" | "pre_ai_edit" | "manual_checkpoint";

export type SmartQuotesMode = "tab_confirm" | "auto" | "off";

export type JudgeStatus = "APPROVE" | "REJECT";

export type PipelineStep =
  | "parsing"
  | "ocr"
  | "pii_scan"
  | "triage"
  | "executor"
  | "stylizer"
  | "judge"
  | "export"
  | "done"
  | "error";

export interface RoleRouteConfig {
  role: AgentRole;
  providerId: string;
  modelName: string;
  temperature: number;
}

export interface AutosaveConfig {
  enabled: boolean;
  intervalMinutes: number;
  maxSlots: number;
  clearOnManualSave: boolean;
  keepLastSlotAfterSave: boolean;
}

export interface TypographyConfig {
  defaultFont: string;
  defaultFontSizePt: number;
  autoCapitalize: boolean;
  smartQuotesMode: SmartQuotesMode;
  autoNonBreakingSpaces: boolean;
  offlineSpellcheck: boolean;
}

export interface DraftSnapshotMeta {
  id: number;
  caseId: string;
  triggerReason: TriggerReason;
  wordCount: number;
  createdAt: string;
}

export interface PiiMatch {
  token: string;
  maskedPreview: string;
  entityType: string;
  startOffset: number;
  endOffset: number;
}

export interface HiddenQuestion {
  id: string;
  questionText: string;
  sourceParagraphIndex: number;
  isAnswered: boolean;
  matchedDraftParagraphIndex?: number;
}

export interface CitationRef {
  chunkId: string;
  docName: string;
  articleRef: string;
  quote: string;
}

export interface WebCheck {
  citation: string;
  isActive: boolean;
  editionDate: string;
  sourceUrl: string;
}

export interface JudgeVerdict {
  status: JudgeStatus;
  criticalErrors: string[];
  styleWarnings: string[];
  deterministicChecksPassed: boolean;
  webChecks: WebCheck[];
}

export interface PipelineProgressEvent {
  caseId: string;
  step: PipelineStep;
  iteration: number;
  elapsedMs: number;
  message: string;
  streamChunk?: string;
}

export interface DbHealth {
  ok: boolean;
  dbPath: string;
  sqliteVersion: string;
  sqliteVecVersion: string;
  tableCount: number;
  requiredTableCount: number;
  tables: string[];
}
