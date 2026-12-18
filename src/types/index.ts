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

export type DeadlineUrgency = "none" | "green" | "amber" | "red" | "expired";

export interface CaseDeadlineInfo {
  status: DeadlineStatus;
  urgency: DeadlineUrgency;
  daysRemaining: number;
  deadlineDate: string;
  deadlineBasis: string;
  today: string;
  limitationWarning?: string | null;
}

export interface CaseRecord {
  id: string;
  parentCaseId: string | null;
  entityId: string | null;
  isStandalone: boolean;
  externalFilePath: string | null;
  title: string;
  category: string;
  status: string;
  isCompleted: boolean;
  summary: string | null;
  plainSummary: string | null;
  deadlineDate: string | null;
  deadlineBasis: string | null;
  limitationWarning: string | null;
  hiddenQuestionsJson: string | null;
  sourceMd: string;
  initialDraftMd: string | null;
  finalLetterMd: string | null;
  editorDocJson: string | null;
  judgeReportJson: string | null;
  prosecutorReportJson: string | null;
  userRating: number | null;
  supervisorFeedback: string | null;
  tokensUsed: number;
  estimatedCostUsd: number;
  createdAt: string;
  updatedAt: string;
}

export interface CaseListItem {
  id: string;
  title: string;
  category: string;
  status: string;
  isCompleted: boolean;
  isStandalone: boolean;
  parentCaseId: string | null;
  entityId: string | null;
  entityName: string | null;
  summary: string | null;
  plainSummary: string | null;
  deadlineDate: string | null;
  deadlineBasis: string | null;
  limitationWarning: string | null;
  deadline: CaseDeadlineInfo | null;
  userRating: number | null;
  createdAt: string;
  updatedAt: string;
  attachmentCount: number;
  documentCount: number;
  childCount: number;
}

export interface EntityDossier {
  id: string;
  name: string;
  inn: string | null;
  ogrn: string | null;
  cadastralNumber: string | null;
  address: string | null;
  objectType: string;
  lat: number | null;
  lon: number | null;
  totalFinesRub: number;
  notes: string | null;
  createdAt: string;
}

export interface CaseAttachmentRecord {
  id: string;
  caseId: string;
  fileName: string;
  filePath: string;
  fileType: string;
  pageCount: number;
  extractedMd: string | null;
  exifLat: number | null;
  exifLon: number | null;
  exifTakenAt: string | null;
  exifCamera: string | null;
  thumbnailPath: string | null;
}

export interface CaseDocumentRecord {
  id: string;
  caseId: string;
  direction: string;
  docType: string;
  title: string;
  regNumber: string | null;
  documentDate: string | null;
  counterparty: string | null;
  contentMd: string | null;
  filePath: string | null;
  attachmentId: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface CaseTimelineEvent {
  id: string;
  caseId: string;
  eventType: string;
  title: string;
  description: string | null;
  occurredAt: string;
  sourceType: string | null;
  sourceId: string | null;
  metadataJson: string;
  createdAt: string;
  updatedAt: string;
}

export interface CaseDetail {
  case: CaseRecord;
  entity: EntityDossier | null;
  attachments: CaseAttachmentRecord[];
  documents: CaseDocumentRecord[];
  timeline: CaseTimelineEvent[];
  deadline: CaseDeadlineInfo | null;
  children: CaseListItem[];
}

export interface CreateCaseRequest {
  id?: string | null;
  parentCaseId?: string | null;
  entityId?: string | null;
  isStandalone?: boolean;
  externalFilePath?: string | null;
  title: string;
  category?: string | null;
  status?: string | null;
  isCompleted?: boolean;
  summary?: string | null;
  plainSummary?: string | null;
  deadlineDate?: string | null;
  deadlineBasis?: string | null;
  limitationWarning?: string | null;
  hiddenQuestionsJson?: string | null;
  sourceMd?: string | null;
  initialDraftMd?: string | null;
  finalLetterMd?: string | null;
  editorDocJson?: string | null;
  judgeReportJson?: string | null;
  prosecutorReportJson?: string | null;
  userRating?: number | null;
  supervisorFeedback?: string | null;
  registrationDate?: string | null;
  offenseDate?: string | null;
  today?: string | null;
  autoCalculateDeadline?: boolean;
}

export interface UpdateCaseRequest {
  id: string;
  parentCaseId?: string | null;
  entityId?: string | null;
  isStandalone?: boolean | null;
  externalFilePath?: string | null;
  title?: string | null;
  category?: string | null;
  status?: string | null;
  isCompleted?: boolean | null;
  summary?: string | null;
  plainSummary?: string | null;
  deadlineDate?: string | null;
  deadlineBasis?: string | null;
  limitationWarning?: string | null;
  hiddenQuestionsJson?: string | null;
  sourceMd?: string | null;
  initialDraftMd?: string | null;
  finalLetterMd?: string | null;
  editorDocJson?: string | null;
  judgeReportJson?: string | null;
  prosecutorReportJson?: string | null;
  userRating?: number | null;
  supervisorFeedback?: string | null;
  tokensUsed?: number | null;
  estimatedCostUsd?: number | null;
  today?: string | null;
}

export interface CaseFilter {
  status?: string | null;
  urgency?: DeadlineUrgency | null;
  deadlineStatus?: DeadlineStatus | null;
  entityId?: string | null;
  entityQuery?: string | null;
  category?: string | null;
  isCompleted?: boolean | null;
  parentCaseId?: string | null;
  standalone?: boolean | null;
  keyword?: string | null;
  today?: string | null;
  limit?: number | null;
  offset?: number | null;
}

export interface CaseTreeRequest {
  rootCaseId?: string | null;
  includeStandalone?: boolean | null;
  today?: string | null;
}

export interface CaseTreeNode {
  case: CaseListItem;
  children: CaseTreeNode[];
}

export interface CreateCaseDocumentRequest {
  caseId: string;
  direction: string;
  docType?: string | null;
  title: string;
  regNumber?: string | null;
  documentDate?: string | null;
  counterparty?: string | null;
  contentMd?: string | null;
  filePath?: string | null;
  attachmentId?: string | null;
}

export interface UpdateCaseDocumentRequest {
  id: string;
  direction?: string | null;
  docType?: string | null;
  title?: string | null;
  regNumber?: string | null;
  documentDate?: string | null;
  counterparty?: string | null;
  contentMd?: string | null;
  filePath?: string | null;
  attachmentId?: string | null;
}

export interface CreateCaseAttachmentRequest {
  caseId: string;
  fileName: string;
  filePath: string;
  fileType: string;
  pageCount?: number | null;
  extractedMd?: string | null;
  exifLat?: number | null;
  exifLon?: number | null;
  exifTakenAt?: string | null;
  exifCamera?: string | null;
}

export interface UpdateCaseAttachmentRequest {
  id: string;
  fileName?: string | null;
  filePath?: string | null;
  fileType?: string | null;
  pageCount?: number | null;
  extractedMd?: string | null;
  exifLat?: number | null;
  exifLon?: number | null;
  exifTakenAt?: string | null;
  exifCamera?: string | null;
}

export interface CreateTimelineEventRequest {
  caseId: string;
  eventType?: string | null;
  title: string;
  description?: string | null;
  occurredAt?: string | null;
  sourceType?: string | null;
  sourceId?: string | null;
  metadataJson?: string | null;
}

export interface UpdateTimelineEventRequest {
  id: string;
  eventType?: string | null;
  title?: string | null;
  description?: string | null;
  occurredAt?: string | null;
  sourceType?: string | null;
  sourceId?: string | null;
  metadataJson?: string | null;
}

export type GraphNodeType =
  | "person"
  | "organization"
  | "cadastral_object"
  | "address"
  | "case"
  | "document";

export type GraphRelationType =
  | "involved_in"
  | "has_document"
  | "mentioned_in"
  | "located_at"
  | "linked_to"
  | "party_to"
  | "incoming_for"
  | "outgoing_for"
  | "same_entity"
  | "owns";

export interface GraphNode {
  id: string;
  nodeType: GraphNodeType;
  normalizedKey: string;
  label: string;
  sublabel: string | null;
  refId: string | null;
  attributesJson: string;
  degree: number;
  createdAt: string;
  updatedAt: string;
}

export interface GraphEdge {
  id: string;
  sourceId: string;
  targetId: string;
  relationType: GraphRelationType;
  caseId: string | null;
  weight: number;
  metadataJson: string;
  createdAt: string;
  updatedAt: string;
}

export interface GraphCluster {
  id: string;
  label: string;
  nodeTypes: GraphNodeType[];
  nodeIds: string[];
  size: number;
}

export interface GraphQueryRequest {
  nodeId?: string | null;
  entityId?: string | null;
  organization?: string | null;
  cadastralNumber?: string | null;
  caseId?: string | null;
  entityType?: GraphNodeType | null;
  search?: string | null;
  depth?: number | null;
  includeIsolated?: boolean | null;
  cluster?: boolean | null;
  maxNodes?: number | null;
}

export interface GraphPayload {
  nodes: GraphNode[];
  edges: GraphEdge[];
  clusters: GraphCluster[];
  seedNodeIds: string[];
  totalNodes: number;
  totalEdges: number;
}

export interface ExtractCaseGraphRequest {
  caseId: string;
}

export interface GraphExtractionResult {
  caseId: string;
  nodesCreated: number;
  nodesUpdated: number;
  edgesCreated: number;
  edgesUpdated: number;
  totalNodes: number;
  totalEdges: number;
  nodeIds: string[];
}

export interface UpsertGraphNodeRequest {
  nodeType: GraphNodeType;
  label: string;
  sublabel?: string | null;
  refId?: string | null;
  attributesJson?: string | null;
}

export interface UpsertGraphEdgeRequest {
  sourceId: string;
  targetId: string;
  relationType: GraphRelationType;
  caseId?: string | null;
  weight?: number | null;
  metadataJson?: string | null;
}

export interface GraphDeleteResult {
  id: string;
  deleted: boolean;
}

export type GeoMarkerKind = "photo" | "entity" | "case";

export interface GeoMapQuery {
  centerLat?: number | null;
  centerLon?: number | null;
  radiusMeters?: number | null;
  cluster?: boolean | null;
  clusterRadiusMeters?: number | null;
  includePhotos?: boolean | null;
  includeEntities?: boolean | null;
  includeCases?: boolean | null;
  objectType?: string | null;
  caseId?: string | null;
}

export interface GeoMarker {
  id: string;
  kind: GeoMarkerKind;
  lat: number;
  lon: number;
  title: string;
  subtitle: string | null;
  caseId: string | null;
  caseTitle: string | null;
  linkedCaseIds: string[];
  entityId: string | null;
  entityName: string | null;
  attachmentId: string | null;
  thumbnailDataUrl: string | null;
  takenAt: string | null;
  camera: string | null;
  fileName: string | null;
  filePath: string | null;
  objectType: string | null;
  totalFinesRub: number | null;
  linkedEntityIds: string[];
  linkedEntityNames: string[];
  deepLink: string | null;
  distanceMeters: number | null;
}

export interface GeoBounds {
  south: number;
  west: number;
  north: number;
  east: number;
}

export interface GeoCluster {
  id: string;
  lat: number;
  lon: number;
  count: number;
  kinds: GeoMarkerKind[];
  markerIds: string[];
  radiusMeters: number;
  bounds: GeoBounds;
}

export interface GeoJsonGeometry {
  type: string;
  coordinates: [number, number];
}

export interface GeoJsonFeatureProperties {
  markerId: string;
  kind: GeoMarkerKind;
  title: string;
  caseId: string | null;
  entityId: string | null;
  deepLink: string | null;
}

export interface GeoJsonFeature {
  type: string;
  id: string;
  geometry: GeoJsonGeometry;
  properties: GeoJsonFeatureProperties;
}

export interface GeoJsonFeatureCollection {
  type: string;
  features: GeoJsonFeature[];
}

export interface GeoMapPayload {
  markers: GeoMarker[];
  clusters: GeoCluster[];
  geojson: GeoJsonFeatureCollection;
  bounds: GeoBounds | null;
  totalPhotos: number;
  totalEntities: number;
  totalCases: number;
  radiusMeters: number | null;
  clusterRadiusMeters: number;
}
