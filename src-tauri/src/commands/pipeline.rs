use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use tauri::ipc::Channel;
use tauri::State;
use uuid::Uuid;

use crate::commands::ingestion::IngestionState;
use crate::commands::settings::LlmState;
use crate::db::DbState;
use crate::engine::deadlines::{
    evaluate_deadline, load_deadline_config, persist_deadline_to_case,
};
use crate::error::AppError;
use crate::models::{
    DeadlineCalculationRequest, PipelineCaseInfo, PipelineProgressEvent, PipelineResult,
    PipelineRunOptions, PipelineStep, RagSearchResponse, UpsertPipelineCaseRequest,
};
use crate::pipeline::run_pipeline as run_pipeline_core;
use crate::pipeline::ProgressCallback;
use crate::rag::HybridRag;

#[tauri::command]
pub async fn upsert_pipeline_case(
    request: UpsertPipelineCaseRequest,
    state: State<'_, DbState>,
) -> Result<PipelineCaseInfo, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<PipelineCaseInfo, AppError> {
        let title = request.title.trim();
        if title.is_empty() {
            return Err(AppError::Settings(
                "Pipeline case title cannot be empty".to_string(),
            ));
        }
        if request.source_md.trim().is_empty() {
            return Err(AppError::Settings(
                "Pipeline case source document cannot be empty".to_string(),
            ));
        }
        let requested_id = request
            .case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let case_id = requested_id
            .map(str::to_string)
            .unwrap_or_else(|| format!("pipeline-{}", Uuid::new_v4()));
        let category = request
            .category
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("general")
            .to_string();
        let now = Utc::now().to_rfc3339();
        let connection = db.connection()?;
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM cases WHERE id = ?1)",
            [&case_id],
            |row| row.get(0),
        )?;
        let created = !exists;
        if exists {
            connection.execute(
                "UPDATE cases SET title = ?1, category = ?2, source_md = ?3, updated_at = ?4 WHERE id = ?5",
                rusqlite::params![title, category, request.source_md, now, case_id],
            )?;
        } else {
            connection.execute(
                "INSERT INTO cases (id, title, category, status, source_md, created_at, updated_at) VALUES (?1, ?2, ?3, 'in_progress', ?4, ?5, ?5)",
                rusqlite::params![case_id, title, category, request.source_md, now],
            )?;
        }

        let header: String = request.source_md.chars().take(900).collect();
        let config = load_deadline_config(&db)?;
        let deadline_request = DeadlineCalculationRequest {
            case_id: Some(case_id.clone()),
            registration_date: request
                .registration_date
                .clone()
                .or_else(|| now.get(0..10).map(str::to_string)),
            header_text: Some(header),
            offense_date: request.offense_date.clone(),
            today: None,
            config: Some(config),
        };
        let mut deadline = evaluate_deadline(&deadline_request)?;
        deadline.persisted = persist_deadline_to_case(&connection, &mut deadline)?;

        Ok(PipelineCaseInfo {
            case_id,
            title: title.to_string(),
            category,
            created,
            deadline: Some(deadline),
        })
    })
    .await
    .map_err(|error| AppError::Task(format!("pipeline case upsert task failed: {error}")))?
}

#[tauri::command]
pub async fn run_pipeline(
    case_id: String,
    options: Option<PipelineRunOptions>,
    on_event: Channel<PipelineProgressEvent>,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
    llm: State<'_, LlmState>,
) -> Result<PipelineResult, AppError> {
    let case_id = case_id.trim().to_string();
    if case_id.is_empty() {
        return Err(AppError::Settings("caseId cannot be empty".to_string()));
    }
    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    let router = Arc::clone(&llm.router);
    let rag = HybridRag::new(Arc::clone(router.local_embeddings()));
    let shield_locked = router.is_pii_shield_locked();
    let run_options = options.unwrap_or_default();
    let started = Instant::now();
    let channel = Arc::new(on_event);
    let send_channel = Arc::clone(&channel);

    let callback: Arc<ProgressCallback> = Arc::new(move |event: PipelineProgressEvent| {
        let _ = send_channel.send(event);
    });
    let progress = Arc::clone(&callback);

    let result = run_pipeline_core(
        &db,
        pii.as_ref(),
        &rag,
        router.as_ref(),
        &case_id,
        &run_options,
        shield_locked,
        Some(progress),
    )
    .await;

    match result {
        Ok(result) => Ok(result),
        Err(error) => {
            let _ = channel.send(PipelineProgressEvent {
                case_id: case_id.clone(),
                step: PipelineStep::Error,
                iteration: 0,
                elapsed_ms: started.elapsed().as_millis() as u64,
                message: error.to_string(),
                stream_chunk: None,
                tokens_used: None,
                estimated_cost_usd: None,
            });
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn search_pipeline_rag(
    request: crate::models::RagSearchRequest,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<RagSearchResponse, AppError> {
    let db = state.inner().clone();
    let rag = HybridRag::new(Arc::clone(llm.router.local_embeddings()));
    rag.search(&db, &request).await
}
