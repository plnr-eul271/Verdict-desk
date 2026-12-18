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
  | "hybrid_rag"
  | "executor"
  | "stylizer"
  | "fact_check"
  | "judge"
  | "unmask"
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

export interface JudgeIssue {
  severity: string;
  message: string;
  citation?: string;
}

export interface JudgeVerdict {
  status: JudgeStatus;
  criticalErrors: string[];
  styleWarnings: string[];
  deterministicChecksPassed: boolean;
  webChecks: WebCheck[];
  issues: JudgeIssue[];
}

export interface PipelineProgressEvent {
  caseId: string;
  step: PipelineStep;
  iteration: number;
  elapsedMs: number;
  message: string;
  streamChunk?: string;
  tokensUsed?: number;
  estimatedCostUsd?: number;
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

export interface RagSearchRequest {
  query: string;
  topK?: number | null;
  includeLaws?: boolean | null;
  includeTemplates?: boolean | null;
  category?: string | null;
}

export interface RagChunk {
  chunkId: string;
  docName: string;
  articleRef: string;
  editionDate: string | null;
  sourceUrl: string | null;
  sourceFile: string;
  content: string;
  score: number;
  ftsRank: number | null;
  vecRank: number | null;
  vectorDistance: number | null;
}

export interface RagCitation {
  chunkId: string;
  docName: string;
  articleRef: string;
  sourceFile: string;
  editionDate?: string | null;
  sourceUrl?: string | null;
  quote: string;
}

export interface TemplateHit {
  templateId: string;
  name: string;
  category: string;
  triggerDescription: string;
  exampleMd: string;
  sourceFile?: string | null;
  isUserApproved: boolean;
  score: number;
}

export interface RagSearchResponse {
  query: string;
  laws: RagChunk[];
  citations: RagCitation[];
  templates: TemplateHit[];
  elapsedMs: number;
}

export interface RagStats {
  lawsChunks: number;
  lawsVectors: number;
  templates: number;
  templateVectors: number;
  embeddingDimensions: number;
}

export type DeadlineCountingMode = "calendar" | "working_days";

export interface DeadlineWindowConfig {
  days: number;
  counting: DeadlineCountingMode;
  rollover: boolean;
}

export interface DeadlineRules {
  citizenAppeal: DeadlineWindowConfig;
  prosecutor: DeadlineWindowConfig;
  court: DeadlineWindowConfig;
  parliamentary: DeadlineWindowConfig;
  warningThresholdDays: number;
  limitationYears: number;
}

export interface DeadlineConfig {
  rules: DeadlineRules;
  extraHolidays: string[];
  workingWeekends: string[];
}

export type InquiryKind =
  | "citizen_appeal"
  | "prosecutor"
  | "court"
  | "parliamentary";

export type DeadlineStatus = "on_track" | "warning" | "overdue" | "expired";

export interface LimitationResult {
  offenseDate: string;
  limitationDate: string;
  today: string;
  daysRemaining: number;
  expired: boolean;
  warningThresholdDays: number;
  limitationWarning?: string | null;
  injectDirective: boolean;
}

export interface DeadlineCalculationRequest {
  caseId?: string | null;
  registrationDate?: string | null;
  headerText?: string | null;
  offenseDate?: string | null;
  today?: string | null;
  config?: DeadlineConfig | null;
}

export interface DeadlineCalculationResult {
  caseId?: string | null;
  inquiryKind: InquiryKind;
  deadlineBasis: string;
  registrationDate: string;
  deadlineDate: string;
  windowDays: number;
  countingMode: DeadlineCountingMode;
  rolloverApplied: boolean;
  shiftedFrom?: string | null;
  shiftDays: number;
  today: string;
  daysRemaining: number;
  deadlineStatus: DeadlineStatus;
  limitation?: LimitationResult | null;
  limitationWarning?: string | null;
  persisted: boolean;
}

export interface FactCheckIssue {
  code: string;
  severity: string;
  message: string;
  detail: string;
}

export interface FactCheckResult {
  passed: boolean;
  checkedFacts: number;
  criticalErrors: string[];
  issues: FactCheckIssue[];
}

export interface PipelineRunOptions {
  enableStylizer?: boolean;
  useWebSearch?: boolean;
  maxIterations?: number | null;
  tone?: string | null;
  theses?: string[];
  hiddenQuestions?: HiddenQuestion[];
  registrationDate?: string | null;
  offenseDate?: string | null;
  today?: string | null;
}

export interface UpsertPipelineCaseRequest {
  caseId?: string | null;
  title: string;
  sourceMd: string;
  category?: string | null;
  tone?: string | null;
  registrationDate?: string | null;
  offenseDate?: string | null;
}

export interface PipelineCaseInfo {
  caseId: string;
  title: string;
  category: string;
  created: boolean;
  deadline?: DeadlineCalculationResult | null;
}

export interface PipelineResult {
  caseId: string;
  iterations: number;
  maskedSourceMd: string;
  initialDraftMd?: string | null;
  finalLetterMaskedMd: string;
  finalLetterMd: string;
  citations: RagCitation[];
  templates: TemplateHit[];
  deadline?: DeadlineCalculationResult | null;
  factCheck: FactCheckResult;
  judgeVerdict: JudgeVerdict;
  piiRedactedCount: number;
  unresolvedTokens: string[];
  tokensUsed: number;
  estimatedCostUsd: number;
  elapsedMs: number;
}
