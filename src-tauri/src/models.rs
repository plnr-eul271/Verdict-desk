use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStep {
    Parsing,
    Ocr,
    PiiScan,
    Triage,
    Executor,
    Stylizer,
    Judge,
    Export,
    Done,
    Error,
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
pub struct JudgeVerdict {
    pub status: JudgeStatus,
    pub critical_errors: Vec<String>,
    pub style_warnings: Vec<String>,
    pub deterministic_checks_passed: bool,
    pub web_checks: Vec<WebCheck>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PipelineProgressEvent {
    pub case_id: String,
    pub step: PipelineStep,
    pub iteration: u32,
    pub elapsed_ms: u64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_chunk: Option<String>,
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
