use tauri::State;

use crate::cases;
use crate::db::DbState;
use crate::engine::deadlines::load_deadline_config;
use crate::error::AppError;
use crate::models::{
    CaseAttachmentRecord, CaseDetail, CaseDocumentRecord, CaseFilter, CaseListItem,
    CaseTimelineEvent, CaseTreeNode, CaseTreeRequest, CreateCaseAttachmentRequest,
    CreateCaseDocumentRequest, CreateCaseRequest, CreateTimelineEventRequest,
    UpdateCaseAttachmentRequest, UpdateCaseDocumentRequest, UpdateCaseRequest,
    UpdateTimelineEventRequest,
};

#[tauri::command]
pub async fn list_cases(
    filter: Option<CaseFilter>,
    state: State<'_, DbState>,
) -> Result<Vec<CaseListItem>, AppError> {
    let db = state.inner().clone();
    let filter = filter.unwrap_or_default();
    tokio::task::spawn_blocking(move || -> Result<Vec<CaseListItem>, AppError> {
        let connection = db.connection()?;
        cases::list_cases(&connection, &filter)
    })
    .await
    .map_err(|error| AppError::Task(format!("case list task failed: {error}")))?
}

#[tauri::command]
pub async fn create_case(
    request: CreateCaseRequest,
    state: State<'_, DbState>,
) -> Result<CaseDetail, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseDetail, AppError> {
        let config = load_deadline_config(&db)?;
        let connection = db.connection()?;
        cases::create_case(&connection, &config, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("case create task failed: {error}")))?
}

#[tauri::command]
pub async fn get_case_detail(
    case_id: String,
    today: Option<String>,
    state: State<'_, DbState>,
) -> Result<CaseDetail, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseDetail, AppError> {
        let connection = db.connection()?;
        cases::get_case_detail(&connection, &case_id, today.as_deref())
    })
    .await
    .map_err(|error| AppError::Task(format!("case detail task failed: {error}")))?
}

#[tauri::command]
pub async fn update_case(
    request: UpdateCaseRequest,
    state: State<'_, DbState>,
) -> Result<CaseDetail, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseDetail, AppError> {
        let connection = db.connection()?;
        cases::update_case(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("case update task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_case(case_id: String, state: State<'_, DbState>) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        cases::delete_case(&connection, &case_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("case delete task failed: {error}")))?
}

#[tauri::command]
pub async fn get_case_tree(
    request: Option<CaseTreeRequest>,
    state: State<'_, DbState>,
) -> Result<Vec<CaseTreeNode>, AppError> {
    let db = state.inner().clone();
    let request = request.unwrap_or_default();
    tokio::task::spawn_blocking(move || -> Result<Vec<CaseTreeNode>, AppError> {
        let connection = db.connection()?;
        cases::get_case_tree(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("case tree task failed: {error}")))?
}

#[tauri::command]
pub async fn list_case_attachments(
    case_id: String,
    state: State<'_, DbState>,
) -> Result<Vec<CaseAttachmentRecord>, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<Vec<CaseAttachmentRecord>, AppError> {
        let connection = db.connection()?;
        cases::list_attachments(&connection, &case_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("attachment list task failed: {error}")))?
}

#[tauri::command]
pub async fn create_case_attachment(
    request: CreateCaseAttachmentRequest,
    state: State<'_, DbState>,
) -> Result<CaseAttachmentRecord, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseAttachmentRecord, AppError> {
        let connection = db.connection()?;
        cases::create_case_attachment(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("attachment create task failed: {error}")))?
}

#[tauri::command]
pub async fn update_case_attachment(
    request: UpdateCaseAttachmentRequest,
    state: State<'_, DbState>,
) -> Result<CaseAttachmentRecord, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseAttachmentRecord, AppError> {
        let connection = db.connection()?;
        cases::update_case_attachment(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("attachment update task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_case_attachment(
    attachment_id: String,
    state: State<'_, DbState>,
) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        cases::delete_case_attachment(&connection, &attachment_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("attachment delete task failed: {error}")))?
}

#[tauri::command]
pub async fn list_case_documents(
    case_id: String,
    state: State<'_, DbState>,
) -> Result<Vec<CaseDocumentRecord>, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<Vec<CaseDocumentRecord>, AppError> {
        let connection = db.connection()?;
        cases::list_case_documents(&connection, &case_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("document list task failed: {error}")))?
}

#[tauri::command]
pub async fn create_case_document(
    request: CreateCaseDocumentRequest,
    state: State<'_, DbState>,
) -> Result<CaseDocumentRecord, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseDocumentRecord, AppError> {
        let connection = db.connection()?;
        cases::create_case_document(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("document create task failed: {error}")))?
}

#[tauri::command]
pub async fn update_case_document(
    request: UpdateCaseDocumentRequest,
    state: State<'_, DbState>,
) -> Result<CaseDocumentRecord, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseDocumentRecord, AppError> {
        let connection = db.connection()?;
        cases::update_case_document(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("document update task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_case_document(
    document_id: String,
    state: State<'_, DbState>,
) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        cases::delete_case_document(&connection, &document_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("document delete task failed: {error}")))?
}

#[tauri::command]
pub async fn list_case_timeline(
    case_id: String,
    state: State<'_, DbState>,
) -> Result<Vec<CaseTimelineEvent>, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<Vec<CaseTimelineEvent>, AppError> {
        let connection = db.connection()?;
        cases::list_timeline(&connection, &case_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("timeline list task failed: {error}")))?
}

#[tauri::command]
pub async fn create_timeline_event(
    request: CreateTimelineEventRequest,
    state: State<'_, DbState>,
) -> Result<CaseTimelineEvent, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseTimelineEvent, AppError> {
        let connection = db.connection()?;
        cases::create_timeline_event(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("timeline create task failed: {error}")))?
}

#[tauri::command]
pub async fn update_timeline_event(
    request: UpdateTimelineEventRequest,
    state: State<'_, DbState>,
) -> Result<CaseTimelineEvent, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<CaseTimelineEvent, AppError> {
        let connection = db.connection()?;
        cases::update_timeline_event(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("timeline update task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_timeline_event(
    event_id: String,
    state: State<'_, DbState>,
) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        cases::delete_timeline_event(&connection, &event_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("timeline delete task failed: {error}")))?
}
