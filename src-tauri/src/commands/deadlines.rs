use chrono::NaiveDate;
use tauri::State;

use crate::db::DbState;
use crate::engine::deadlines::{
    evaluate_deadline, load_deadline_config, parse_flexible_date, persist_deadline_to_case,
    read_case_deadline, save_deadline_config as persist_deadline_config,
};
use crate::error::AppError;
use crate::models::{
    DeadlineCalculationRequest, DeadlineCalculationResult, DeadlineConfig,
};
use crate::pii::vault::ensure_case_exists;

#[tauri::command]
pub async fn calculate_deadline(
    request: DeadlineCalculationRequest,
) -> Result<DeadlineCalculationResult, AppError> {
    tokio::task::spawn_blocking(move || evaluate_deadline(&request))
        .await
        .map_err(|error| AppError::Task(format!("deadline calculation task failed: {error}")))?
}

#[tauri::command]
pub async fn save_case_deadline(
    request: DeadlineCalculationRequest,
    state: State<'_, DbState>,
) -> Result<DeadlineCalculationResult, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<DeadlineCalculationResult, AppError> {
        let case_id = request
            .case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AppError::Settings("caseId is required to save a case deadline".to_string())
            })?
            .to_string();
        let mut evaluation = evaluate_deadline(&request)?;
        evaluation.case_id = Some(case_id.clone());
        let connection = db.connection()?;
        ensure_case_exists(&connection, &case_id, "Deadline case")?;
        persist_deadline_to_case(&connection, &mut evaluation)?;
        Ok(evaluation)
    })
    .await
    .map_err(|error| AppError::Task(format!("deadline persistence task failed: {error}")))?
}

#[tauri::command]
pub async fn get_case_deadline(
    case_id: String,
    today: Option<String>,
    state: State<'_, DbState>,
) -> Result<Option<DeadlineCalculationResult>, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<Option<DeadlineCalculationResult>, AppError> {
        let connection = db.connection()?;
        let today_date: Option<NaiveDate> = match today
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(raw) => Some(parse_flexible_date(raw)?),
            None => None,
        };
        read_case_deadline(&connection, case_id.trim(), today_date)
    })
    .await
    .map_err(|error| AppError::Task(format!("case deadline load task failed: {error}")))?
}

#[tauri::command]
pub async fn get_deadline_config(
    state: State<'_, DbState>,
) -> Result<DeadlineConfig, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || load_deadline_config(&db))
        .await
        .map_err(|error| AppError::Task(format!("deadline config load task failed: {error}")))?
}

#[tauri::command]
pub async fn save_deadline_config(
    config: DeadlineConfig,
    state: State<'_, DbState>,
) -> Result<DeadlineConfig, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<DeadlineConfig, AppError> {
        persist_deadline_config(&db, &config)?;
        Ok(config)
    })
    .await
    .map_err(|error| AppError::Task(format!("deadline config save task failed: {error}")))?
}
