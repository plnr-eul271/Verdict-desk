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

export type AiMode = "free_start" | "single_key" | "role_matrix" | "offline_demo";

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

export interface ProviderConfig {
  id: string;
  name: string;
  providerType: ProviderType;
  baseUrl: string | null;
  proxyUrl: string | null;
  defaultModel: string | null;
  embeddingModel: string | null;
  enabled: boolean;
  hasApiKey: boolean;
}

export interface OnboardingState {
  completed: boolean;
  workspacePath: string | null;
  aiMode: AiMode;
  offlineDemo: boolean;
  sessionMemory: boolean;
  completedAt: string | null;
}

export interface LlmSettings {
  aiMode: AiMode;
  providers: ProviderConfig[];
  roleRoutes: RoleRouteConfig[];
  onboarding: OnboardingState;
  piiShieldEnabled: boolean;
  piiShieldLocked: boolean;
  singleProviderId: string | null;
  singleModel: string | null;
}

export interface ConnectionTestResult {
  providerId: string;
  ok: boolean;
  latencyMs: number;
  models: string[];
  message: string;
}

export interface WorkspaceFolderResult {
  path: string;
  created: boolean;
}

export interface TestProviderInput {
  providerId: string;
  baseUrl?: string | null;
  proxyUrl?: string | null;
  apiKey?: string | null;
  model?: string | null;
  providerType?: ProviderType;
}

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

export type DocumentFormat = "docx" | "pdf" | "rtf" | "txt" | "markdown" | "image";

export type IngestStep =
  | "parsing"
  | "ocr"
  | "indexing"
  | "pii_scan"
  | "exif"
  | "done"
  | "error";

export interface IngestProgressEvent {
  jobId: string;
  fileName: string;
  step: IngestStep;
  current: number;
  total: number;
  percent: number;
  message: string;
}

export interface DocumentMetadata {
  format: DocumentFormat;
  pageCount: number;
  title: string | null;
  author: string | null;
  createdAt: string | null;
  modifiedAt: string | null;
  fileSizeBytes: number;
  encoding: string | null;
  ocrUsed: boolean;
  scannedPdf: boolean;
  averageCharsPerPage: number;
}

export interface IngestDocumentRequest {
  filePath: string;
  caseId?: string | null;
  asPhoto?: boolean;
  maskPii?: boolean;
}

export interface IngestDocumentResult {
  attachmentId: string;
  caseId: string;
  fileName: string;
  filePath: string;
  markdown: string;
  metadata: DocumentMetadata;
  piiMatches: PiiMatch[];
  piiEntries: PiiVaultEntry[];
  redactedCount: number;
  shieldEnforced: boolean;
  shieldLocked: boolean;
  savedToCase: boolean;
}

export interface PiiVaultEntry {
  id: string;
  caseId: string;
  token: string;
  entityType: string;
  originalValue: string;
}

export interface PiiScanResult {
  caseId: string | null;
  maskedText: string;
  matches: PiiMatch[];
  entries: PiiVaultEntry[];
  redactedCount: number;
  shieldEnforced: boolean;
  shieldLocked: boolean;
}

export interface PiiScanRequest {
  text: string;
  caseId?: string | null;
  persistToVault?: boolean;
}

export interface ManualPiiRequest {
  caseId: string;
  text: string;
  value: string;
  entityType?: string | null;
}

export interface UnmaskRequest {
  caseId: string;
  text: string;
}

export interface UnmaskResult {
  restoredText: string;
  replacedCount: number;
  unresolvedTokens: string[];
}

export interface RemovePiiTokenResult {
  token: string;
  originalValue: string;
  removed: boolean;
}

export type KnowledgeBaseKind = "laws" | "templates";

export interface IndexFolderRequest {
  base: KnowledgeBaseKind;
  folderPath: string;
  maskPii?: boolean;
}

export interface IndexFailure {
  filePath: string;
  message: string;
}

export interface IndexFolderResult {
  base: KnowledgeBaseKind;
  folderPath: string;
  totalFiles: number;
  indexedFiles: number;
  skippedFiles: number;
  removedFiles: number;
  failedFiles: IndexFailure[];
  chunksWritten: number;
  templatesWritten: number;
  durationMs: number;
}

export interface ExifInfo {
  lat: number | null;
  lon: number | null;
  takenAt: string | null;
  camera: string | null;
  make: string | null;
  model: string | null;
}

export interface GeoLink {
  entityId: string;
  entityName: string;
  distanceMeters: number;
}

export interface IngestFieldPhotoRequest {
  filePath: string;
  caseId?: string | null;
  entityId?: string | null;
}

export interface FieldPhotoResult {
  attachmentId: string;
  caseId: string;
  fileName: string;
  filePath: string;
  exif: ExifInfo;
  thumbnailPath: string;
  thumbnailDataUrl: string;
  linkedEntities: GeoLink[];
  savedToCase: boolean;
}

export interface RunOcrRequest {
  filePath: string;
}

export interface OcrTextResult {
  text: string;
  pageCount: number;
  engine: string;
  elapsedMs: number;
}

export interface OcrStatus {
  engine: string;
  loaded: boolean;
  idleTimeoutSecs: number;
  modelDir: string;
  modelsAvailable: boolean;
  tesseractAvailable: boolean;
}
