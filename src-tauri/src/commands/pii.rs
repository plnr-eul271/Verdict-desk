use std::sync::Arc;

use tauri::State;

use crate::commands::ingestion::IngestionState;
use crate::commands::settings::LlmState;
use crate::db::DbState;
use crate::error::AppError;
use crate::models::{
    ManualPiiRequest, PiiScanRequest, PiiScanResult, PiiVaultEntry, RemovePiiTokenResult,
    UnmaskRequest, UnmaskResult,
};
use crate::pii::vault::ensure_case_exists;

#[tauri::command]
pub async fn scan_pii(
    request: PiiScanRequest,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
    llm: State<'_, LlmState>,
) -> Result<PiiScanResult, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    let shield_locked = llm.router.is_pii_shield_locked();
    let shield_enabled = llm.router.pii_shield_enabled();
    tokio::task::spawn_blocking(move || -> Result<PiiScanResult, AppError> {
        let connection = db.connection()?;
        let case_id = request
            .case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        if request.persist_to_vault {
            if let Some(case_id) = case_id {
                ensure_case_exists(&connection, case_id, "PII Shield")?;
            }
        }
        pii.scan_text(
            Some(&connection),
            case_id,
            &request.text,
            request.persist_to_vault && case_id.is_some(),
            shield_enabled || shield_locked,
            shield_locked,
        )
    })
    .await
    .map_err(|error| AppError::Task(format!("PII scan task failed: {error}")))?
}

#[tauri::command]
pub async fn add_manual_pii(
    request: ManualPiiRequest,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
) -> Result<PiiScanResult, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    tokio::task::spawn_blocking(move || -> Result<PiiScanResult, AppError> {
        let connection = db.connection()?;
        pii.add_manual(
            &connection,
            request.case_id.trim(),
            &request.text,
            &request.value,
            request.entity_type.as_deref(),
        )
    })
    .await
    .map_err(|error| AppError::Task(format!("manual PII task failed: {error}")))?
}

#[tauri::command]
pub async fn remove_pii_token(
    case_id: String,
    token: String,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
) -> Result<RemovePiiTokenResult, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    tokio::task::spawn_blocking(move || -> Result<RemovePiiTokenResult, AppError> {
        let connection = db.connection()?;
        pii.remove_token(&connection, case_id.trim(), token.trim())
    })
    .await
    .map_err(|error| AppError::Task(format!("remove PII token task failed: {error}")))?
}

#[tauri::command]
pub async fn unmask_pii(
    request: UnmaskRequest,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
) -> Result<UnmaskResult, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    tokio::task::spawn_blocking(move || -> Result<UnmaskResult, AppError> {
        let connection = db.connection()?;
        pii.unmask(&connection, request.case_id.trim(), &request.text)
    })
    .await
    .map_err(|error| AppError::Task(format!("PII unmask task failed: {error}")))?
}

#[tauri::command]
pub async fn get_pii_vault(
    case_id: String,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
) -> Result<Vec<PiiVaultEntry>, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    tokio::task::spawn_blocking(move || -> Result<Vec<PiiVaultEntry>, AppError> {
        let connection = db.connection()?;
        pii.list_vault(&connection, case_id.trim())
    })
    .await
    .map_err(|error| AppError::Task(format!("PII vault load task failed: {error}")))?
}

#[tauri::command]
pub async fn prepare_outbound_text(
    request: PiiScanRequest,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
    llm: State<'_, LlmState>,
) -> Result<PiiScanResult, AppError> {
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    let shield_locked = llm.router.is_pii_shield_locked();
    let shield_enabled = llm.router.pii_shield_enabled();
    tokio::task::spawn_blocking(move || -> Result<PiiScanResult, AppError> {
        let connection = db.connection()?;
        let case_id = request
            .case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("outbound-shield");
        ensure_case_exists(&connection, case_id, "Outbound PII Shield")?;
        if !shield_enabled && !shield_locked {
            return Ok(PiiScanResult {
                case_id: Some(case_id.to_string()),
                masked_text: request.text,
                matches: Vec::new(),
                entries: Vec::new(),
                redacted_count: 0,
                shield_enforced: false,
                shield_locked,
            });
        }
        pii.scan_text(
            Some(&connection),
            Some(case_id),
            &request.text,
            true,
            true,
            shield_locked,
        )
    })
    .await
    .map_err(|error| AppError::Task(format!("outbound PII shield task failed: {error}")))?
}
