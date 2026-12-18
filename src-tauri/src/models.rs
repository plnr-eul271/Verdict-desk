use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    Triage,
    Embeddings,
    Executor,
    Judge,
    Stylizer,
    InlineEdit,
    Prosecutor,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderType {
    FreeRotator,
    Gemini,
    Anthropic,
    OpenaiCompat,
    Ollama,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiMode {
    #[default]
    FreeStart,
    SingleKey,
    RoleMatrix,
    OfflineDemo,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TriggerReason {
    Timer,
    PreAiEdit,
    ManualCheckpoint,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SmartQuotesMode {
    TabConfirm,
    Auto,
    Off,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "UPPERCASE")]
pub enum JudgeStatus {
    Approve,
    Reject,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStep {
    Parsing,
    Ocr,
    PiiScan,
    Triage,
    HybridRag,
    Executor,
    Stylizer,
    FactCheck,
    Judge,
    Unmask,
    Export,
    Done,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub provider_type: ProviderType,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub embedding_model: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub has_api_key: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub workspace_path: Option<String>,
    #[serde(default)]
    pub ai_mode: AiMode,
    #[serde(default)]
    pub offline_demo: bool,
    #[serde(default)]
    pub session_memory: bool,
    #[serde(default)]
    pub completed_at: Option<String>,
}

impl Default for OnboardingState {
    fn default() -> Self {
        Self {
            completed: false,
            workspace_path: None,
            ai_mode: AiMode::FreeStart,
            offline_demo: false,
            session_memory: true,
            completed_at: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LlmSettings {
    pub ai_mode: AiMode,
    pub providers: Vec<ProviderConfig>,
    pub role_routes: Vec<RoleRouteConfig>,
    pub onboarding: OnboardingState,
    pub pii_shield_enabled: bool,
    pub pii_shield_locked: bool,
    #[serde(default)]
    pub single_provider_id: Option<String>,
    #[serde(default)]
    pub single_model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTestResult {
    pub provider_id: String,
    pub ok: bool,
    pub latency_ms: u64,
    pub models: Vec<String>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFolderResult {
    pub path: String,
    pub created: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoleRouteConfig {
    pub role: AgentRole,
    pub provider_id: String,
    pub model_name: String,
    pub temperature: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AutosaveConfig {
    pub enabled: bool,
    pub interval_minutes: u32,
    pub max_slots: u32,
    pub clear_on_manual_save: bool,
    pub keep_last_slot_after_save: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TypographyConfig {
    pub default_font: String,
    pub default_font_size_pt: f64,
    pub auto_capitalize: bool,
    pub smart_quotes_mode: SmartQuotesMode,
    pub auto_non_breaking_spaces: bool,
    pub offline_spellcheck: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DraftSnapshotMeta {
    pub id: i64,
    pub case_id: String,
    pub trigger_reason: TriggerReason,
    pub word_count: i64,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PiiMatch {
    pub token: String,
    pub masked_preview: String,
    pub entity_type: String,
    pub start_offset: usize,
    pub end_offset: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HiddenQuestion {
    pub id: String,
    pub question_text: String,
    pub source_paragraph_index: i64,
    pub is_answered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_draft_paragraph_index: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CitationRef {
    pub chunk_id: String,
    pub doc_name: String,
    pub article_ref: String,
    pub quote: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebCheck {
    pub citation: String,
    pub is_active: bool,
    pub edition_date: String,
    pub source_url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JudgeIssue {
    pub severity: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub citation: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JudgeVerdict {
    pub status: JudgeStatus,
    pub critical_errors: Vec<String>,
    pub style_warnings: Vec<String>,
    pub deterministic_checks_passed: bool,
    pub web_checks: Vec<WebCheck>,
    #[serde(default)]
    pub issues: Vec<JudgeIssue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineProgressEvent {
    pub case_id: String,
    pub step: PipelineStep,
    pub iteration: u32,
    pub elapsed_ms: u64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_chunk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_used: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DbHealth {
    pub ok: bool,
    pub db_path: String,
    pub sqlite_version: String,
    pub sqlite_vec_version: String,
    pub table_count: usize,
    pub required_table_count: usize,
    pub tables: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DocumentFormat {
    Docx,
    Pdf,
    Rtf,
    Txt,
    Markdown,
    Image,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IngestStep {
    Parsing,
    Ocr,
    Indexing,
    PiiScan,
    Exif,
    Done,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IngestProgressEvent {
    pub job_id: String,
    pub file_name: String,
    pub step: IngestStep,
    pub current: u32,
    pub total: u32,
    pub percent: f64,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMetadata {
    pub format: DocumentFormat,
    pub page_count: u32,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub modified_at: Option<String>,
    pub file_size_bytes: u64,
    #[serde(default)]
    pub encoding: Option<String>,
    pub ocr_used: bool,
    pub scanned_pdf: bool,
    pub average_chars_per_page: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IngestDocumentRequest {
    pub file_path: String,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub as_photo: bool,
    #[serde(default = "default_true")]
    pub mask_pii: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PiiVaultEntry {
    pub id: String,
    pub case_id: String,
    pub token: String,
    pub entity_type: String,
    pub original_value: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PiiScanResult {
    #[serde(default)]
    pub case_id: Option<String>,
    pub masked_text: String,
    pub matches: Vec<PiiMatch>,
    pub entries: Vec<PiiVaultEntry>,
    pub redacted_count: usize,
    pub shield_enforced: bool,
    pub shield_locked: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PiiScanRequest {
    pub text: String,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default = "default_true")]
    pub persist_to_vault: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManualPiiRequest {
    pub case_id: String,
    pub text: String,
    pub value: String,
    #[serde(default)]
    pub entity_type: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UnmaskRequest {
    pub case_id: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UnmaskResult {
    pub restored_text: String,
    pub replaced_count: usize,
    pub unresolved_tokens: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemovePiiTokenResult {
    pub token: String,
    pub original_value: String,
    pub removed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IngestDocumentResult {
    pub attachment_id: String,
    pub case_id: String,
    pub file_name: String,
    pub file_path: String,
    pub markdown: String,
    pub metadata: DocumentMetadata,
    pub pii_matches: Vec<PiiMatch>,
    pub pii_entries: Vec<PiiVaultEntry>,
    pub redacted_count: usize,
    pub shield_enforced: bool,
    pub shield_locked: bool,
    pub saved_to_case: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeBaseKind {
    Laws,
    Templates,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexFolderRequest {
    pub base: KnowledgeBaseKind,
    pub folder_path: String,
    #[serde(default = "default_true")]
    pub mask_pii: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexFailure {
    pub file_path: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexFolderResult {
    pub base: KnowledgeBaseKind,
    pub folder_path: String,
    pub total_files: u32,
    pub indexed_files: u32,
    pub skipped_files: u32,
    pub removed_files: u32,
    pub failed_files: Vec<IndexFailure>,
    pub chunks_written: u32,
    pub templates_written: u32,
    pub duration_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExifInfo {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub taken_at: Option<String>,
    pub camera: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeoLink {
    pub entity_id: String,
    pub entity_name: String,
    pub distance_meters: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IngestFieldPhotoRequest {
    pub file_path: String,
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub entity_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FieldPhotoResult {
    pub attachment_id: String,
    pub case_id: String,
    pub file_name: String,
    pub file_path: String,
    pub exif: ExifInfo,
    pub thumbnail_path: String,
    pub thumbnail_data_url: String,
    pub linked_entities: Vec<GeoLink>,
    pub saved_to_case: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunOcrRequest {
    pub file_path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrTextResult {
    pub text: String,
    pub page_count: u32,
    pub engine: String,
    pub elapsed_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrStatus {
    pub engine: String,
    pub loaded: bool,
    pub idle_timeout_secs: u64,
    pub model_dir: String,
    pub models_available: bool,
    pub tesseract_available: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RagSearchRequest {
    pub query: String,
    #[serde(default)]
    pub top_k: Option<usize>,
    #[serde(default)]
    pub include_laws: Option<bool>,
    #[serde(default)]
    pub include_templates: Option<bool>,
    #[serde(default)]
    pub category: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RagChunk {
    pub chunk_id: String,
    pub doc_name: String,
    pub article_ref: String,
    pub edition_date: Option<String>,
    pub source_url: Option<String>,
    pub source_file: String,
    pub content: String,
    pub score: f64,
    pub fts_rank: Option<u32>,
    pub vec_rank: Option<u32>,
    pub vector_distance: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RagCitation {
    pub chunk_id: String,
    pub doc_name: String,
    pub article_ref: String,
    pub source_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    pub quote: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TemplateHit {
    pub template_id: String,
    pub name: String,
    pub category: String,
    pub trigger_description: String,
    pub example_md: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_file: Option<String>,
    pub is_user_approved: bool,
    pub score: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RagSearchResponse {
    pub query: String,
    pub laws: Vec<RagChunk>,
    pub citations: Vec<RagCitation>,
    pub templates: Vec<TemplateHit>,
    pub elapsed_ms: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RagStats {
    pub laws_chunks: u64,
    pub laws_vectors: u64,
    pub templates: u64,
    pub template_vectors: u64,
    pub embedding_dimensions: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeadlineCountingMode {
    Calendar,
    WorkingDays,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeadlineWindowConfig {
    pub days: u32,
    pub counting: DeadlineCountingMode,
    pub rollover: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeadlineRules {
    pub citizen_appeal: DeadlineWindowConfig,
    pub prosecutor: DeadlineWindowConfig,
    pub court: DeadlineWindowConfig,
    pub parliamentary: DeadlineWindowConfig,
    pub warning_threshold_days: i64,
    pub limitation_years: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeadlineConfig {
    pub rules: DeadlineRules,
    #[serde(default)]
    pub extra_holidays: Vec<String>,
    #[serde(default)]
    pub working_weekends: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InquiryKind {
    CitizenAppeal,
    Prosecutor,
    Court,
    Parliamentary,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeadlineStatus {
    OnTrack,
    Warning,
    Overdue,
    Expired,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LimitationResult {
    pub offense_date: String,
    pub limitation_date: String,
    pub today: String,
    pub days_remaining: i64,
    pub expired: bool,
    pub warning_threshold_days: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation_warning: Option<String>,
    pub inject_directive: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeadlineCalculationRequest {
    #[serde(default)]
    pub case_id: Option<String>,
    #[serde(default)]
    pub registration_date: Option<String>,
    #[serde(default)]
    pub header_text: Option<String>,
    #[serde(default)]
    pub offense_date: Option<String>,
    #[serde(default)]
    pub today: Option<String>,
    #[serde(default)]
    pub config: Option<DeadlineConfig>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeadlineCalculationResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub inquiry_kind: InquiryKind,
    pub deadline_basis: String,
    pub registration_date: String,
    pub deadline_date: String,
    pub window_days: u32,
    pub counting_mode: DeadlineCountingMode,
    pub rollover_applied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shifted_from: Option<String>,
    pub shift_days: i64,
    pub today: String,
    pub days_remaining: i64,
    pub deadline_status: DeadlineStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<LimitationResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation_warning: Option<String>,
    pub persisted: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FactCheckIssue {
    pub code: String,
    pub severity: String,
    pub message: String,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FactCheckResult {
    pub passed: bool,
    pub checked_facts: usize,
    pub critical_errors: Vec<String>,
    pub issues: Vec<FactCheckIssue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineRunOptions {
    #[serde(default = "default_true")]
    pub enable_stylizer: bool,
    #[serde(default = "default_true")]
    pub use_web_search: bool,
    #[serde(default)]
    pub max_iterations: Option<u32>,
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub theses: Vec<String>,
    #[serde(default)]
    pub hidden_questions: Vec<HiddenQuestion>,
    #[serde(default)]
    pub registration_date: Option<String>,
    #[serde(default)]
    pub offense_date: Option<String>,
    #[serde(default)]
    pub today: Option<String>,
}

impl Default for PipelineRunOptions {
    fn default() -> Self {
        Self {
            enable_stylizer: true,
            use_web_search: true,
            max_iterations: None,
            tone: None,
            theses: Vec::new(),
            hidden_questions: Vec::new(),
            registration_date: None,
            offense_date: None,
            today: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpsertPipelineCaseRequest {
    #[serde(default)]
    pub case_id: Option<String>,
    pub title: String,
    pub source_md: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub tone: Option<String>,
    #[serde(default)]
    pub registration_date: Option<String>,
    #[serde(default)]
    pub offense_date: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineCaseInfo {
    pub case_id: String,
    pub title: String,
    pub category: String,
    pub created: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<DeadlineCalculationResult>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineResult {
    pub case_id: String,
    pub iterations: u32,
    pub masked_source_md: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_draft_md: Option<String>,
    pub final_letter_masked_md: String,
    pub final_letter_md: String,
    pub citations: Vec<RagCitation>,
    pub templates: Vec<TemplateHit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<DeadlineCalculationResult>,
    pub fact_check: FactCheckResult,
    pub judge_verdict: JudgeVerdict,
    pub pii_redacted_count: u32,
    pub unresolved_tokens: Vec<String>,
    pub tokens_used: u32,
    pub estimated_cost_usd: f64,
    pub elapsed_ms: u64,
}
