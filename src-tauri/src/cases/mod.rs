use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use uuid::Uuid;

use crate::engine::deadlines::{evaluate_deadline, parse_flexible_date, read_case_deadline};
use crate::error::AppError;
use crate::models::{
    CaseAttachmentRecord, CaseDeadlineInfo, CaseDetail, CaseDocumentRecord, CaseFilter,
    CaseListItem, CaseRecord, CaseTimelineEvent, CaseTreeNode, CaseTreeRequest,
    CreateCaseAttachmentRequest, CreateCaseDocumentRequest, CreateCaseRequest,
    CreateTimelineEventRequest, DeadlineCalculationRequest, DeadlineConfig, DeadlineStatus,
    DeadlineUrgency, EntityDossier, UpdateCaseAttachmentRequest, UpdateCaseDocumentRequest,
    UpdateCaseRequest, UpdateTimelineEventRequest,
};
use crate::parser::exif_geo::{haversine_distance_meters, GEO_LINK_RADIUS_METERS};

const CASE_COLUMNS: &str = "id, parent_case_id, entity_id, is_standalone, external_file_path, title, category, status, is_completed, summary, plain_summary, deadline_date, deadline_basis, limitation_warning, hidden_questions_json, source_md, initial_draft_md, final_letter_md, editor_doc_json, judge_report_json, prosecutor_report_json, user_rating, supervisor_feedback, tokens_used, estimated_cost_usd, created_at, updated_at";

const ATTACHMENT_COLUMNS: &str = "a.id, a.case_id, a.file_name, a.file_path, a.file_type, a.page_count, a.extracted_md, a.exif_lat, a.exif_lon, a.exif_taken_at, a.exif_camera, t.thumb_path";

const DOCUMENT_COLUMNS: &str = "id, case_id, direction, doc_type, title, reg_number, document_date, counterparty, content_md, file_path, attachment_id, created_at, updated_at";

const TIMELINE_COLUMNS: &str =
    "id, case_id, event_type, title, description, occurred_at, source_type, source_id, metadata_json, created_at, updated_at";

const VALID_CASE_STATUSES: [&str; 4] = ["in_progress", "review", "done", "sent"];

fn validate_case_status(status: &str) -> Result<String, AppError> {
    let trimmed = status.trim();
    if !VALID_CASE_STATUSES.contains(&trimmed) {
        return Err(AppError::Settings(format!(
            "invalid case status '{trimmed}', expected one of: {}",
            VALID_CASE_STATUSES.join(", ")
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_direction(direction: &str) -> Result<String, AppError> {
    let normalized = direction.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "incoming" | "outgoing" => Ok(normalized),
        other => Err(AppError::Settings(format!(
            "invalid document direction '{other}', expected incoming or outgoing"
        ))),
    }
}

fn validate_file_type(file_type: &str) -> Result<String, AppError> {
    let normalized = file_type.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "document" | "photo" => Ok(normalized),
        other => Err(AppError::Settings(format!(
            "invalid attachment file type '{other}', expected document or photo"
        ))),
    }
}

fn validate_rating(rating: Option<i64>) -> Result<Option<i64>, AppError> {
    match rating {
        Some(value) if !(1..=5).contains(&value) => Err(AppError::Settings(
            "user rating must be between 1 and 5".to_string(),
        )),
        other => Ok(other),
    }
}

pub fn normalize_timestamp(raw: Option<&str>) -> Result<String, AppError> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(Utc::now().to_rfc3339());
    };
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(parsed.with_timezone(&Utc).to_rfc3339());
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S") {
        return Ok(parsed.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S") {
        return Ok(parsed.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M") {
        return Ok(parsed.format("%Y-%m-%dT%H:%M:%SZ").to_string());
    }
    if let Ok(parsed) = NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        return Ok(parsed.format("%Y-%m-%dT00:00:00Z").to_string());
    }
    if let Ok(parsed) = NaiveDate::parse_from_str(value, "%d.%m.%Y") {
        return Ok(parsed.format("%Y-%m-%dT00:00:00Z").to_string());
    }
    Err(AppError::Settings(format!(
        "invalid timestamp '{value}', expected ISO-8601 or DD.MM.YYYY"
    )))
}

fn normalize_date_opt(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(value) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if let Ok(date) = parse_flexible_date(value) {
        return Ok(Some(date.format("%Y-%m-%d").to_string()));
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        return Ok(Some(parsed.format("%Y-%m-%d").to_string()));
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S") {
        return Ok(Some(parsed.format("%Y-%m-%d").to_string()));
    }
    if let Ok(parsed) = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S") {
        return Ok(Some(parsed.format("%Y-%m-%d").to_string()));
    }
    Err(AppError::Settings(format!(
        "invalid date '{value}', expected YYYY-MM-DD or DD.MM.YYYY"
    )))
}

fn parse_today(raw: Option<&str>) -> Result<NaiveDate, AppError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => parse_flexible_date(value),
        None => Ok(Utc::now().date_naive()),
    }
}

fn merge_optional_string(existing: Option<String>, incoming: Option<String>) -> Option<String> {
    match incoming {
        Some(value) if value.trim().is_empty() => None,
        Some(value) => Some(value),
        None => existing,
    }
}

fn compute_urgency(
    status: &DeadlineStatus,
    days_remaining: i64,
    limitation_warning: Option<&str>,
) -> DeadlineUrgency {
    if matches!(status, DeadlineStatus::Expired) {
        return DeadlineUrgency::Expired;
    }
    if limitation_warning.is_some() || days_remaining < 0 || days_remaining <= 2 {
        return DeadlineUrgency::Red;
    }
    if days_remaining <= 7 {
        return DeadlineUrgency::Amber;
    }
    DeadlineUrgency::Green
}

pub fn deadline_info_for_case(
    connection: &Connection,
    case_id: &str,
    today: NaiveDate,
) -> Result<Option<CaseDeadlineInfo>, AppError> {
    let Some(result) = read_case_deadline(connection, case_id, Some(today))? else {
        return Ok(None);
    };
    let mut status = result.deadline_status.clone();
    if let Some(warning) = result.limitation_warning.as_deref() {
        let lower = warning.to_lowercase();
        if lower.contains("истёк") || lower.contains("истек") {
            status = DeadlineStatus::Expired;
        }
    }
    let urgency = compute_urgency(&status, result.days_remaining, result.limitation_warning.as_deref());
    Ok(Some(CaseDeadlineInfo {
        status,
        urgency,
        days_remaining: result.days_remaining,
        deadline_date: result.deadline_date,
        deadline_basis: result.deadline_basis,
        today: result.today,
        limitation_warning: result.limitation_warning,
    }))
}

fn row_to_case_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<CaseRecord> {
    Ok(CaseRecord {
        id: row.get(0)?,
        parent_case_id: row.get(1)?,
        entity_id: row.get(2)?,
        is_standalone: row.get::<_, i64>(3)? != 0,
        external_file_path: row.get(4)?,
        title: row.get(5)?,
        category: row.get(6)?,
        status: row.get(7)?,
        is_completed: row.get::<_, i64>(8)? != 0,
        summary: row.get(9)?,
        plain_summary: row.get(10)?,
        deadline_date: row.get(11)?,
        deadline_basis: row.get(12)?,
        limitation_warning: row.get(13)?,
        hidden_questions_json: row.get(14)?,
        source_md: row.get(15)?,
        initial_draft_md: row.get(16)?,
        final_letter_md: row.get(17)?,
        editor_doc_json: row.get(18)?,
        judge_report_json: row.get(19)?,
        prosecutor_report_json: row.get(20)?,
        user_rating: row.get(21)?,
        supervisor_feedback: row.get(22)?,
        tokens_used: row.get(23)?,
        estimated_cost_usd: row.get(24)?,
        created_at: row.get(25)?,
        updated_at: row.get(26)?,
    })
}

fn row_to_attachment(row: &rusqlite::Row<'_>) -> rusqlite::Result<CaseAttachmentRecord> {
    Ok(CaseAttachmentRecord {
        id: row.get(0)?,
        case_id: row.get(1)?,
        file_name: row.get(2)?,
        file_path: row.get(3)?,
        file_type: row.get(4)?,
        page_count: row.get(5)?,
        extracted_md: row.get(6)?,
        exif_lat: row.get(7)?,
        exif_lon: row.get(8)?,
        exif_taken_at: row.get(9)?,
        exif_camera: row.get(10)?,
        thumbnail_path: row.get(11)?,
    })
}

fn row_to_document(row: &rusqlite::Row<'_>) -> rusqlite::Result<CaseDocumentRecord> {
    Ok(CaseDocumentRecord {
        id: row.get(0)?,
        case_id: row.get(1)?,
        direction: row.get(2)?,
        doc_type: row.get(3)?,
        title: row.get(4)?,
        reg_number: row.get(5)?,
        document_date: row.get(6)?,
        counterparty: row.get(7)?,
        content_md: row.get(8)?,
        file_path: row.get(9)?,
        attachment_id: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn row_to_timeline(row: &rusqlite::Row<'_>) -> rusqlite::Result<CaseTimelineEvent> {
    Ok(CaseTimelineEvent {
        id: row.get(0)?,
        case_id: row.get(1)?,
        event_type: row.get(2)?,
        title: row.get(3)?,
        description: row.get(4)?,
        occurred_at: row.get(5)?,
        source_type: row.get(6)?,
        source_id: row.get(7)?,
        metadata_json: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn case_exists(connection: &Connection, case_id: &str) -> Result<bool, AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM cases WHERE id = ?1)",
        [case_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn require_case(connection: &Connection, case_id: &str) -> Result<(), AppError> {
    if case_exists(connection, case_id)? {
        Ok(())
    } else {
        Err(AppError::Settings(format!(
            "case '{}' was not found",
            case_id.trim()
        )))
    }
}

fn require_entity(connection: &Connection, entity_id: &str) -> Result<(), AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM entities WHERE id = ?1)",
        [entity_id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(AppError::Settings(format!(
            "entity '{entity_id}' was not found"
        )))
    }
}

fn require_attachment(connection: &Connection, attachment_id: &str) -> Result<(), AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM case_attachments WHERE id = ?1)",
        [attachment_id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(AppError::Settings(format!(
            "attachment '{attachment_id}' was not found"
        )))
    }
}

fn validate_metadata_json(raw: Option<&str>) -> Result<String, AppError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            serde_json::from_str::<serde_json::Value>(value).map_err(|error| {
                AppError::Settings(format!("invalid metadata JSON: {error}"))
            })?;
            Ok(value.to_string())
        }
        None => Ok("{}".to_string()),
    }
}

pub fn fetch_case_record(connection: &Connection, case_id: &str) -> Result<CaseRecord, AppError> {
    let sql = format!("SELECT {CASE_COLUMNS} FROM cases WHERE id = ?1");
    connection
        .query_row(&sql, [case_id], row_to_case_record)
        .optional()?
        .ok_or_else(|| AppError::Settings(format!("case '{}' was not found", case_id.trim())))
}

fn fetch_entity_dossier(connection: &Connection, entity_id: &str) -> Result<Option<EntityDossier>, AppError> {
    Ok(connection
        .query_row(
            "SELECT id, name, inn, ogrn, cadastral_number, address, object_type, lat, lon, total_fines_rub, notes, created_at FROM entities WHERE id = ?1",
            [entity_id],
            |row| {
                Ok(EntityDossier {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    inn: row.get(2)?,
                    ogrn: row.get(3)?,
                    cadastral_number: row.get(4)?,
                    address: row.get(5)?,
                    object_type: row.get(6)?,
                    lat: row.get(7)?,
                    lon: row.get(8)?,
                    total_fines_rub: row.get(9)?,
                    notes: row.get(10)?,
                    created_at: row.get(11)?,
                })
            },
        )
        .optional()?)
}

pub fn list_attachments(connection: &Connection, case_id: &str) -> Result<Vec<CaseAttachmentRecord>, AppError> {
    let sql = format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM case_attachments a LEFT JOIN photo_thumbnails t ON t.attachment_id = a.id WHERE a.case_id = ?1 ORDER BY a.rowid ASC"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([case_id], row_to_attachment)?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

fn fetch_attachment(connection: &Connection, attachment_id: &str) -> Result<CaseAttachmentRecord, AppError> {
    let sql = format!(
        "SELECT {ATTACHMENT_COLUMNS} FROM case_attachments a LEFT JOIN photo_thumbnails t ON t.attachment_id = a.id WHERE a.id = ?1"
    );
    connection
        .query_row(&sql, [attachment_id], row_to_attachment)
        .optional()?
        .ok_or_else(|| {
            AppError::Settings(format!(
                "attachment '{}' was not found",
                attachment_id.trim()
            ))
        })
}

pub fn list_case_documents(connection: &Connection, case_id: &str) -> Result<Vec<CaseDocumentRecord>, AppError> {
    let sql = format!(
        "SELECT {DOCUMENT_COLUMNS} FROM case_documents WHERE case_id = ?1 ORDER BY COALESCE(document_date, '') ASC, created_at ASC, id ASC"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([case_id], row_to_document)?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

fn fetch_document(connection: &Connection, document_id: &str) -> Result<CaseDocumentRecord, AppError> {
    let sql = format!("SELECT {DOCUMENT_COLUMNS} FROM case_documents WHERE id = ?1");
    connection
        .query_row(&sql, [document_id], row_to_document)
        .optional()?
        .ok_or_else(|| {
            AppError::Settings(format!(
                "document '{}' was not found",
                document_id.trim()
            ))
        })
}

pub fn list_timeline(connection: &Connection, case_id: &str) -> Result<Vec<CaseTimelineEvent>, AppError> {
    let sql = format!(
        "SELECT {TIMELINE_COLUMNS} FROM case_timeline WHERE case_id = ?1 ORDER BY occurred_at ASC, created_at ASC, id ASC"
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map([case_id], row_to_timeline)?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

fn fetch_timeline_event(connection: &Connection, event_id: &str) -> Result<CaseTimelineEvent, AppError> {
    let sql = format!("SELECT {TIMELINE_COLUMNS} FROM case_timeline WHERE id = ?1");
    connection
        .query_row(&sql, [event_id], row_to_timeline)
        .optional()?
        .ok_or_else(|| {
            AppError::Settings(format!(
                "timeline event '{}' was not found",
                event_id.trim()
            ))
        })
}

#[allow(clippy::too_many_arguments)]
fn insert_timeline_event(
    connection: &Connection,
    case_id: &str,
    event_type: &str,
    title: &str,
    description: Option<&str>,
    occurred_at: &str,
    source_type: Option<&str>,
    source_id: Option<&str>,
    metadata_json: &str,
) -> Result<CaseTimelineEvent, AppError> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO case_timeline (id, case_id, event_type, title, description, occurred_at, source_type, source_id, metadata_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
        params![
            id,
            case_id,
            event_type,
            title,
            description,
            occurred_at,
            source_type,
            source_id,
            metadata_json,
            now
        ],
    )?;
    fetch_timeline_event(connection, &id)
}

pub fn create_case(
    connection: &Connection,
    config: &DeadlineConfig,
    request: &CreateCaseRequest,
) -> Result<CaseDetail, AppError> {
    let title = request.title.trim();
    if title.is_empty() {
        return Err(AppError::Settings("case title cannot be empty".to_string()));
    }
    let category = request
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("general")
        .to_string();
    let status = match request.status.as_deref() {
        Some(value) if !value.trim().is_empty() => validate_case_status(value)?,
        _ => "in_progress".to_string(),
    };
    let user_rating = validate_rating(request.user_rating)?;
    let case_id = request
        .id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("case-{}", Uuid::new_v4()));

    if case_exists(connection, &case_id)? {
        return Err(AppError::Settings(format!(
            "case '{case_id}' already exists"
        )));
    }
    if let Some(parent_id) = request.parent_case_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        require_case(connection, parent_id)?;
    }
    if let Some(entity_id) = request.entity_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        require_entity(connection, entity_id)?;
    }

    let now = Utc::now().to_rfc3339();
    let source_md = request.source_md.clone().unwrap_or_default();
    let mut deadline_date = normalize_date_opt(request.deadline_date.as_deref())?;
    let mut deadline_basis = request
        .deadline_basis
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let mut limitation_warning = request
        .limitation_warning
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    if deadline_date.is_none() && request.auto_calculate_deadline && !source_md.trim().is_empty() {
        let header: String = format!("{}\n{}", title, source_md.chars().take(900).collect::<String>());
        let registration_date = match request
            .registration_date
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(value) => Some(value.to_string()),
            None => now.get(0..10).map(str::to_string),
        };
        let deadline_request = DeadlineCalculationRequest {
            case_id: Some(case_id.clone()),
            registration_date,
            header_text: Some(header),
            offense_date: request.offense_date.clone(),
            today: request.today.clone(),
            config: Some(config.clone()),
        };
        let evaluation = evaluate_deadline(&deadline_request)?;
        deadline_date = Some(evaluation.deadline_date.clone());
        deadline_basis = Some(evaluation.deadline_basis.clone());
        limitation_warning = evaluation.limitation_warning.clone();
    }

    let parent_id = request
        .parent_case_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let entity_id = request
        .entity_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    connection.execute(
        "INSERT INTO cases (id, parent_case_id, entity_id, is_standalone, external_file_path, title, category, status, is_completed, summary, plain_summary, deadline_date, deadline_basis, limitation_warning, hidden_questions_json, source_md, initial_draft_md, final_letter_md, editor_doc_json, judge_report_json, prosecutor_report_json, user_rating, supervisor_feedback, tokens_used, estimated_cost_usd, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, 0, 0, ?24, ?24)",
        params![
            case_id,
            parent_id,
            entity_id,
            i64::from(request.is_standalone),
            request.external_file_path,
            title,
            category,
            status,
            i64::from(request.is_completed),
            request.summary,
            request.plain_summary,
            deadline_date,
            deadline_basis,
            limitation_warning,
            request.hidden_questions_json,
            source_md,
            request.initial_draft_md,
            request.final_letter_md,
            request.editor_doc_json,
            request.judge_report_json,
            request.prosecutor_report_json,
            user_rating,
            request.supervisor_feedback,
            now
        ],
    )?;

    let _ = insert_timeline_event(
        connection,
        &case_id,
        "created",
        "Case created",
        Some(title),
        &now,
        Some("case"),
        Some(&case_id),
        "{}",
    )?;
    if let Some(date) = deadline_date.as_deref() {
        let occurred = normalize_timestamp(Some(date))?;
        let _ = insert_timeline_event(
            connection,
            &case_id,
            "deadline",
            "Statutory deadline set",
            deadline_basis.as_deref(),
            &occurred,
            Some("deadline"),
            Some(&case_id),
            "{}",
        )?;
    }

    get_case_detail(connection, &case_id, request.today.as_deref())
}

pub fn update_case(
    connection: &Connection,
    request: &UpdateCaseRequest,
) -> Result<CaseDetail, AppError> {
    let case_id = request.id.trim();
    if case_id.is_empty() {
        return Err(AppError::Settings("case id is required".to_string()));
    }
    let existing = fetch_case_record(connection, case_id)?;
    let user_rating = validate_rating(request.user_rating.or(existing.user_rating))?;

    let title = match request.title.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings("case title cannot be empty".to_string()));
        }
        Some(value) => value.trim().to_string(),
        None => existing.title.clone(),
    };
    let category = match request.category.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings("case category cannot be empty".to_string()));
        }
        Some(value) => value.trim().to_string(),
        None => existing.category.clone(),
    };
    let status = match request.status.as_deref() {
        Some(value) if !value.trim().is_empty() => validate_case_status(value)?,
        _ => existing.status.clone(),
    };

    let parent_case_id = match &request.parent_case_id {
        Some(value) if value.trim().is_empty() => None,
        Some(value) => Some(value.trim().to_string()),
        None => existing.parent_case_id.clone(),
    };
    if let Some(parent_id) = parent_case_id.as_deref() {
        if parent_id == case_id {
            return Err(AppError::Settings(
                "a case cannot be its own parent".to_string(),
            ));
        }
        require_case(connection, parent_id)?;
    }

    let entity_id = match &request.entity_id {
        Some(value) if value.trim().is_empty() => None,
        Some(value) => Some(value.trim().to_string()),
        None => existing.entity_id.clone(),
    };
    if let Some(entity_id) = entity_id.as_deref() {
        require_entity(connection, entity_id)?;
    }

    let deadline_date = match &request.deadline_date {
        Some(value) => normalize_date_opt(Some(value.as_str()))?,
        None => existing.deadline_date.clone(),
    };
    let deadline_basis = merge_optional_string(existing.deadline_basis.clone(), request.deadline_basis.clone());
    let limitation_warning =
        merge_optional_string(existing.limitation_warning.clone(), request.limitation_warning.clone());

    let source_md = request
        .source_md
        .clone()
        .unwrap_or_else(|| existing.source_md.clone());
    let now = Utc::now().to_rfc3339();

    connection.execute(
        "UPDATE cases SET parent_case_id = ?1, entity_id = ?2, is_standalone = ?3, external_file_path = ?4, title = ?5, category = ?6, status = ?7, is_completed = ?8, summary = ?9, plain_summary = ?10, deadline_date = ?11, deadline_basis = ?12, limitation_warning = ?13, hidden_questions_json = ?14, source_md = ?15, initial_draft_md = ?16, final_letter_md = ?17, editor_doc_json = ?18, judge_report_json = ?19, prosecutor_report_json = ?20, user_rating = ?21, supervisor_feedback = ?22, tokens_used = ?23, estimated_cost_usd = ?24, updated_at = ?25 WHERE id = ?26",
        params![
            parent_case_id,
            entity_id,
            i64::from(request.is_standalone.unwrap_or(existing.is_standalone)),
            merge_optional_string(existing.external_file_path.clone(), request.external_file_path.clone()),
            title,
            category,
            status,
            i64::from(request.is_completed.unwrap_or(existing.is_completed)),
            merge_optional_string(existing.summary.clone(), request.summary.clone()),
            merge_optional_string(existing.plain_summary.clone(), request.plain_summary.clone()),
            deadline_date,
            deadline_basis,
            limitation_warning,
            merge_optional_string(existing.hidden_questions_json.clone(), request.hidden_questions_json.clone()),
            source_md,
            merge_optional_string(existing.initial_draft_md.clone(), request.initial_draft_md.clone()),
            merge_optional_string(existing.final_letter_md.clone(), request.final_letter_md.clone()),
            merge_optional_string(existing.editor_doc_json.clone(), request.editor_doc_json.clone()),
            merge_optional_string(existing.judge_report_json.clone(), request.judge_report_json.clone()),
            merge_optional_string(existing.prosecutor_report_json.clone(), request.prosecutor_report_json.clone()),
            user_rating,
            merge_optional_string(existing.supervisor_feedback.clone(), request.supervisor_feedback.clone()),
            request.tokens_used.unwrap_or(existing.tokens_used),
            request.estimated_cost_usd.unwrap_or(existing.estimated_cost_usd),
            now,
            case_id
        ],
    )?;

    if existing.status != status {
        let _ = insert_timeline_event(
            connection,
            case_id,
            "status_change",
            &format!("Status changed to {status}"),
            Some(&format!("{} -> {status}", existing.status)),
            &now,
            Some("case"),
            Some(case_id),
            &json!({ "from": existing.status, "to": status }).to_string(),
        )?;
    }
    if existing.deadline_date != deadline_date {
        if let Some(date) = deadline_date.as_deref() {
            let occurred = normalize_timestamp(Some(date))?;
            let _ = insert_timeline_event(
                connection,
                case_id,
                "deadline",
                "Statutory deadline updated",
                deadline_basis.as_deref(),
                &occurred,
                Some("deadline"),
                Some(case_id),
                "{}",
            )?;
        }
    }

    get_case_detail(connection, case_id, request.today.as_deref())
}

pub fn delete_case(connection: &Connection, case_id: &str) -> Result<bool, AppError> {
    let case_id = case_id.trim();
    if !case_exists(connection, case_id)? {
        return Ok(false);
    }
    let mut document_ids: Vec<String> = Vec::new();
    {
        let mut statement = connection.prepare("SELECT id FROM case_documents WHERE case_id = ?1")?;
        let rows = statement.query_map([case_id], |row| row.get::<_, String>(0))?;
        for row in rows {
            document_ids.push(row?);
        }
    }
    connection.execute(
        "DELETE FROM graph_nodes WHERE node_type = 'case' AND ref_id = ?1",
        [case_id],
    )?;
    for document_id in document_ids {
        connection.execute(
            "DELETE FROM graph_nodes WHERE node_type = 'document' AND ref_id = ?1",
            [document_id],
        )?;
    }
    let removed = connection.execute("DELETE FROM cases WHERE id = ?1", [case_id])?;
    Ok(removed > 0)
}

fn fts_case_ids(connection: &Connection, keyword: &str) -> Result<HashSet<String>, AppError> {
    let tokens: Vec<String> = keyword
        .split_whitespace()
        .map(|token| {
            token
                .chars()
                .filter(|character| character.is_alphanumeric() || *character == '_')
                .collect::<String>()
        })
        .filter(|token| !token.is_empty())
        .collect();
    let mut ids = HashSet::new();
    if tokens.is_empty() {
        return Ok(ids);
    }
    let match_query = tokens
        .iter()
        .map(|token| format!("\"{}\"", token.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut statement = connection.prepare("SELECT case_id FROM cases_fts WHERE cases_fts MATCH ?1")?;
    let rows = statement.query_map([match_query], |row| row.get::<_, String>(0));
    if let Ok(rows) = rows {
        for row in rows {
            ids.insert(row?);
        }
    }
    Ok(ids)
}

pub fn list_cases(
    connection: &Connection,
    filter: &CaseFilter,
) -> Result<Vec<CaseListItem>, AppError> {
    let today = parse_today(filter.today.as_deref())?;
    let mut sql = String::from(
        "SELECT c.id, c.title, c.category, c.status, c.is_completed, c.is_standalone, c.parent_case_id, c.entity_id, e.name, c.summary, c.plain_summary, c.deadline_date, c.deadline_basis, c.limitation_warning, c.user_rating, c.created_at, c.updated_at, (SELECT COUNT(*) FROM case_attachments a WHERE a.case_id = c.id), (SELECT COUNT(*) FROM case_documents d WHERE d.case_id = c.id), (SELECT COUNT(*) FROM cases ch WHERE ch.parent_case_id = c.id), e.inn, e.ogrn, e.cadastral_number, e.address FROM cases c LEFT JOIN entities e ON e.id = c.entity_id WHERE 1 = 1",
    );
    let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(status) = filter.status.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        sql.push_str(" AND c.status = ?");
        params_vec.push(status.to_string().into());
    }
    if let Some(category) = filter.category.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        sql.push_str(" AND c.category = ?");
        params_vec.push(category.to_string().into());
    }
    if let Some(completed) = filter.is_completed {
        sql.push_str(" AND c.is_completed = ?");
        params_vec.push(i64::from(completed).into());
    }
    if let Some(parent_id) = filter.parent_case_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        sql.push_str(" AND c.parent_case_id = ?");
        params_vec.push(parent_id.to_string().into());
    }
    if let Some(standalone) = filter.standalone {
        sql.push_str(" AND c.is_standalone = ?");
        params_vec.push(i64::from(standalone).into());
    }
    if let Some(entity_id) = filter.entity_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        sql.push_str(" AND c.entity_id = ?");
        params_vec.push(entity_id.to_string().into());
    }
    sql.push_str(" ORDER BY c.updated_at DESC, c.created_at DESC, c.id DESC");

    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(rusqlite::params_from_iter(params_vec.iter()), |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)? != 0,
            row.get::<_, i64>(5)? != 0,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<String>>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, Option<String>>(10)?,
            row.get::<_, Option<String>>(11)?,
            row.get::<_, Option<String>>(12)?,
            row.get::<_, Option<String>>(13)?,
            row.get::<_, Option<i64>>(14)?,
            row.get::<_, String>(15)?,
            row.get::<_, String>(16)?,
            row.get::<_, i64>(17)?,
            row.get::<_, i64>(18)?,
            row.get::<_, i64>(19)?,
            row.get::<_, Option<String>>(20)?,
            row.get::<_, Option<String>>(21)?,
            row.get::<_, Option<String>>(22)?,
            row.get::<_, Option<String>>(23)?,
        ))
    })?;
    let mut raw_rows = Vec::new();
    for row in rows {
        raw_rows.push(row?);
    }
    drop(statement);

    let fts_ids = match filter
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(keyword) => Some((keyword.to_lowercase(), fts_case_ids(connection, keyword)?)),
        None => None,
    };

    let mut items = Vec::new();
    for (
        id,
        title,
        category,
        status,
        is_completed,
        is_standalone,
        parent_case_id,
        entity_id,
        entity_name,
        summary,
        plain_summary,
        deadline_date,
        deadline_basis,
        limitation_warning,
        user_rating,
        created_at,
        updated_at,
        attachment_count,
        document_count,
        child_count,
        entity_inn,
        entity_ogrn,
        entity_cadastral,
        entity_address,
    ) in raw_rows
    {
        if let Some(entity_query) = filter
            .entity_query
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let query = entity_query.to_lowercase();
            let fields = [
                entity_name.as_deref().unwrap_or(""),
                entity_inn.as_deref().unwrap_or(""),
                entity_ogrn.as_deref().unwrap_or(""),
                entity_cadastral.as_deref().unwrap_or(""),
                entity_address.as_deref().unwrap_or(""),
            ];
            if !fields.iter().any(|field| field.to_lowercase().contains(&query)) {
                continue;
            }
        }
        let deadline = deadline_info_for_case(connection, &id, today)?;
        if let Some(urgency) = filter.urgency.as_ref() {
            if deadline.as_ref().map(|info| &info.urgency) != Some(urgency) {
                continue;
            }
        }
        if let Some(deadline_status) = filter.deadline_status.as_ref() {
            if deadline.as_ref().map(|info| &info.status) != Some(deadline_status) {
                continue;
            }
        }
        if let Some((lower_keyword, fts_ids)) = fts_ids.as_ref() {
            let haystack = format!(
                "{} {} {} {} {}",
                id,
                title,
                summary.as_deref().unwrap_or(""),
                plain_summary.as_deref().unwrap_or(""),
                entity_name.as_deref().unwrap_or("")
            )
            .to_lowercase();
            if !fts_ids.contains(&id) && !haystack.contains(lower_keyword) {
                continue;
            }
        }
        items.push(CaseListItem {
            id,
            title,
            category,
            status,
            is_completed,
            is_standalone,
            parent_case_id,
            entity_id,
            entity_name,
            summary,
            plain_summary,
            deadline_date,
            deadline_basis,
            limitation_warning,
            deadline,
            user_rating,
            created_at,
            updated_at,
            attachment_count,
            document_count,
            child_count,
        });
    }

    let offset = filter.offset.unwrap_or(0);
    let limit = filter.limit.unwrap_or(usize::MAX);
    Ok(items.into_iter().skip(offset).take(limit).collect())
}

pub fn get_case_detail(
    connection: &Connection,
    case_id: &str,
    today_raw: Option<&str>,
) -> Result<CaseDetail, AppError> {
    let case_id = case_id.trim();
    let case = fetch_case_record(connection, case_id)?;
    let today = parse_today(today_raw)?;
    let entity = match case.entity_id.as_deref() {
        Some(entity_id) => fetch_entity_dossier(connection, entity_id)?,
        None => None,
    };
    let attachments = list_attachments(connection, case_id)?;
    let documents = list_case_documents(connection, case_id)?;
    let timeline = list_timeline(connection, case_id)?;
    let deadline = deadline_info_for_case(connection, case_id, today)?;
    let children = list_cases(
        connection,
        &CaseFilter {
            parent_case_id: Some(case_id.to_string()),
            today: Some(today.format("%Y-%m-%d").to_string()),
            ..CaseFilter::default()
        },
    )?;
    Ok(CaseDetail {
        case,
        entity,
        attachments,
        documents,
        timeline,
        deadline,
        children,
    })
}

pub fn get_case_tree(
    connection: &Connection,
    request: &CaseTreeRequest,
) -> Result<Vec<CaseTreeNode>, AppError> {
    let today = parse_today(request.today.as_deref())?;
    let include_standalone = request.include_standalone.unwrap_or(true);
    let all_items = list_cases(
        connection,
        &CaseFilter {
            today: Some(today.format("%Y-%m-%d").to_string()),
            ..CaseFilter::default()
        },
    )?;
    let mut items: Vec<CaseListItem> = all_items
        .into_iter()
        .filter(|item| include_standalone || !item.is_standalone)
        .collect();
    if let Some(root_id) = request.root_case_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        let mut keep = HashSet::new();
        keep.insert(root_id.to_string());
        let mut changed = true;
        while changed {
            changed = false;
            for item in &items {
                if let Some(parent) = item.parent_case_id.as_deref() {
                    if keep.contains(parent) && keep.insert(item.id.clone()) {
                        changed = true;
                    }
                }
            }
        }
        items.retain(|item| keep.contains(&item.id));
    }

    let ids: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
    let mut by_parent: HashMap<String, Vec<CaseListItem>> = HashMap::new();
    let mut roots: Vec<CaseListItem> = Vec::new();
    for item in items {
        match item.parent_case_id.as_ref() {
            Some(parent_id) if ids.contains(parent_id) && parent_id != &item.id => {
                by_parent.entry(parent_id.clone()).or_default().push(item);
            }
            _ => roots.push(item),
        }
    }

    fn build(
        item: CaseListItem,
        by_parent: &HashMap<String, Vec<CaseListItem>>,
        visited: &mut HashSet<String>,
    ) -> CaseTreeNode {
        if !visited.insert(item.id.clone()) {
            return CaseTreeNode {
                case: item,
                children: Vec::new(),
            };
        }
        let mut children = Vec::new();
        if let Some(list) = by_parent.get(&item.id) {
            for child in list {
                if !visited.contains(&child.id) {
                    children.push(build(child.clone(), by_parent, visited));
                }
            }
        }
        CaseTreeNode {
            case: item,
            children,
        }
    }

    let mut visited = HashSet::new();
    let mut tree = Vec::new();
    for root in roots {
        if !visited.contains(&root.id) {
            tree.push(build(root, &by_parent, &mut visited));
        }
    }
    Ok(tree)
}

pub fn create_case_document(
    connection: &Connection,
    request: &CreateCaseDocumentRequest,
) -> Result<CaseDocumentRecord, AppError> {
    let case_id = request.case_id.trim();
    require_case(connection, case_id)?;
    let title = request.title.trim();
    if title.is_empty() {
        return Err(AppError::Settings(
            "document title cannot be empty".to_string(),
        ));
    }
    let direction = validate_direction(&request.direction)?;
    let doc_type = request
        .doc_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("letter")
        .to_string();
    let document_date = normalize_date_opt(request.document_date.as_deref())?;
    if let Some(attachment_id) = request.attachment_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        require_attachment(connection, attachment_id)?;
    }
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let attachment_id = request
        .attachment_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    connection.execute(
        "INSERT INTO case_documents (id, case_id, direction, doc_type, title, reg_number, document_date, counterparty, content_md, file_path, attachment_id, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
        params![
            id,
            case_id,
            direction,
            doc_type,
            title,
            request.reg_number,
            document_date,
            request.counterparty,
            request.content_md,
            request.file_path,
            attachment_id,
            now
        ],
    )?;
    let occurred_at = match document_date.as_deref() {
        Some(date) => normalize_timestamp(Some(date))?,
        None => now.clone(),
    };
    let label = if direction == "incoming" {
        "Incoming document"
    } else {
        "Outgoing document"
    };
    let metadata = json!({
        "direction": direction,
        "docType": doc_type,
        "regNumber": request.reg_number,
    })
    .to_string();
    let _ = insert_timeline_event(
        connection,
        case_id,
        "document",
        &format!("{label}: {title}"),
        request.counterparty.as_deref(),
        &occurred_at,
        Some("document"),
        Some(&id),
        &metadata,
    )?;
    fetch_document(connection, &id)
}

pub fn update_case_document(
    connection: &Connection,
    request: &UpdateCaseDocumentRequest,
) -> Result<CaseDocumentRecord, AppError> {
    let document_id = request.id.trim();
    if document_id.is_empty() {
        return Err(AppError::Settings("document id is required".to_string()));
    }
    let existing = fetch_document(connection, document_id)?;
    let direction = match request.direction.as_deref() {
        Some(value) => validate_direction(value)?,
        None => existing.direction.clone(),
    };
    let doc_type = match request.doc_type.as_deref() {
        Some(value) if value.trim().is_empty() => existing.doc_type.clone(),
        Some(value) => value.trim().to_string(),
        None => existing.doc_type.clone(),
    };
    let title = match request.title.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings(
                "document title cannot be empty".to_string(),
            ));
        }
        Some(value) => value.trim().to_string(),
        None => existing.title.clone(),
    };
    let document_date = match &request.document_date {
        Some(value) => normalize_date_opt(Some(value.as_str()))?,
        None => existing.document_date.clone(),
    };
    let attachment_id = match &request.attachment_id {
        Some(value) if value.trim().is_empty() => None,
        Some(value) => {
            require_attachment(connection, value.trim())?;
            Some(value.trim().to_string())
        }
        None => existing.attachment_id.clone(),
    };
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "UPDATE case_documents SET direction = ?1, doc_type = ?2, title = ?3, reg_number = ?4, document_date = ?5, counterparty = ?6, content_md = ?7, file_path = ?8, attachment_id = ?9, updated_at = ?10 WHERE id = ?11",
        params![
            direction,
            doc_type,
            title,
            merge_optional_string(existing.reg_number.clone(), request.reg_number.clone()),
            document_date,
            merge_optional_string(existing.counterparty.clone(), request.counterparty.clone()),
            merge_optional_string(existing.content_md.clone(), request.content_md.clone()),
            merge_optional_string(existing.file_path.clone(), request.file_path.clone()),
            attachment_id,
            now,
            document_id
        ],
    )?;
    fetch_document(connection, document_id)
}

pub fn delete_case_document(connection: &Connection, document_id: &str) -> Result<bool, AppError> {
    let document_id = document_id.trim();
    connection.execute(
        "DELETE FROM graph_nodes WHERE node_type = 'document' AND ref_id = ?1",
        [document_id],
    )?;
    let removed = connection.execute("DELETE FROM case_documents WHERE id = ?1", [document_id])?;
    Ok(removed > 0)
}

fn link_photo_entities(
    connection: &Connection,
    attachment_id: &str,
    lat: f64,
    lon: f64,
) -> Result<(), AppError> {
    let mut statement = connection.prepare(
        "SELECT id, lat, lon FROM entities WHERE lat IS NOT NULL AND lon IS NOT NULL",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, f64>(1)?,
            row.get::<_, f64>(2)?,
        ))
    })?;
    let mut matches = Vec::new();
    for row in rows {
        let (entity_id, entity_lat, entity_lon) = row?;
        let distance = haversine_distance_meters(lat, lon, entity_lat, entity_lon);
        if distance <= GEO_LINK_RADIUS_METERS {
            matches.push((entity_id, distance));
        }
    }
    drop(statement);
    let now = Utc::now().to_rfc3339();
    for (entity_id, distance) in matches {
        connection.execute(
            "INSERT OR REPLACE INTO photo_geo_links (attachment_id, entity_id, distance_m, linked_at) VALUES (?1, ?2, ?3, ?4)",
            params![attachment_id, entity_id, distance, now],
        )?;
    }
    Ok(())
}

pub fn create_case_attachment(
    connection: &Connection,
    request: &CreateCaseAttachmentRequest,
) -> Result<CaseAttachmentRecord, AppError> {
    let case_id = request.case_id.trim();
    require_case(connection, case_id)?;
    let file_name = request.file_name.trim();
    let file_path = request.file_path.trim();
    if file_name.is_empty() || file_path.is_empty() {
        return Err(AppError::Settings(
            "attachment file name and path are required".to_string(),
        ));
    }
    let file_type = validate_file_type(&request.file_type)?;
    let page_count = request.page_count.unwrap_or(1).max(1);
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            case_id,
            file_name,
            file_path,
            file_type,
            page_count,
            request.extracted_md,
            request.exif_lat,
            request.exif_lon,
            request.exif_taken_at,
            request.exif_camera
        ],
    )?;
    if file_type == "photo" {
        if let (Some(lat), Some(lon)) = (request.exif_lat, request.exif_lon) {
            link_photo_entities(connection, &id, lat, lon)?;
        }
    }
    let _ = insert_timeline_event(
        connection,
        case_id,
        "attachment",
        &format!("Attachment added: {file_name}"),
        Some(file_path),
        &now,
        Some("attachment"),
        Some(&id),
        &json!({ "fileType": file_type, "pageCount": page_count }).to_string(),
    )?;
    fetch_attachment(connection, &id)
}

pub fn update_case_attachment(
    connection: &Connection,
    request: &UpdateCaseAttachmentRequest,
) -> Result<CaseAttachmentRecord, AppError> {
    let attachment_id = request.id.trim();
    if attachment_id.is_empty() {
        return Err(AppError::Settings("attachment id is required".to_string()));
    }
    let existing = fetch_attachment(connection, attachment_id)?;
    let file_name = match request.file_name.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings(
                "attachment file name cannot be empty".to_string(),
            ));
        }
        Some(value) => value.trim().to_string(),
        None => existing.file_name.clone(),
    };
    let file_path = match request.file_path.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings(
                "attachment file path cannot be empty".to_string(),
            ));
        }
        Some(value) => value.trim().to_string(),
        None => existing.file_path.clone(),
    };
    let file_type = match request.file_type.as_deref() {
        Some(value) => validate_file_type(value)?,
        None => existing.file_type.clone(),
    };
    let page_count = request.page_count.unwrap_or(existing.page_count).max(1);
    let exif_lat = request.exif_lat.or(existing.exif_lat);
    let exif_lon = request.exif_lon.or(existing.exif_lon);
    connection.execute(
        "UPDATE case_attachments SET file_name = ?1, file_path = ?2, file_type = ?3, page_count = ?4, extracted_md = ?5, exif_lat = ?6, exif_lon = ?7, exif_taken_at = ?8, exif_camera = ?9 WHERE id = ?10",
        params![
            file_name,
            file_path,
            file_type,
            page_count,
            merge_optional_string(existing.extracted_md.clone(), request.extracted_md.clone()),
            exif_lat,
            exif_lon,
            merge_optional_string(existing.exif_taken_at.clone(), request.exif_taken_at.clone()),
            merge_optional_string(existing.exif_camera.clone(), request.exif_camera.clone()),
            attachment_id
        ],
    )?;
    if file_type == "photo" {
        if let (Some(lat), Some(lon)) = (exif_lat, exif_lon) {
            connection.execute(
                "DELETE FROM photo_geo_links WHERE attachment_id = ?1",
                [attachment_id],
            )?;
            link_photo_entities(connection, attachment_id, lat, lon)?;
        }
    }
    fetch_attachment(connection, attachment_id)
}

pub fn delete_case_attachment(connection: &Connection, attachment_id: &str) -> Result<bool, AppError> {
    let attachment_id = attachment_id.trim();
    let removed = connection.execute(
        "DELETE FROM case_attachments WHERE id = ?1",
        [attachment_id],
    )?;
    Ok(removed > 0)
}

pub fn create_timeline_event(
    connection: &Connection,
    request: &CreateTimelineEventRequest,
) -> Result<CaseTimelineEvent, AppError> {
    let case_id = request.case_id.trim();
    require_case(connection, case_id)?;
    let title = request.title.trim();
    if title.is_empty() {
        return Err(AppError::Settings(
            "timeline event title cannot be empty".to_string(),
        ));
    }
    let event_type = request
        .event_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("note");
    let occurred_at = normalize_timestamp(request.occurred_at.as_deref())?;
    let metadata_json = validate_metadata_json(request.metadata_json.as_deref())?;
    insert_timeline_event(
        connection,
        case_id,
        event_type,
        title,
        request.description.as_deref(),
        &occurred_at,
        request.source_type.as_deref(),
        request.source_id.as_deref(),
        &metadata_json,
    )
}

pub fn update_timeline_event(
    connection: &Connection,
    request: &UpdateTimelineEventRequest,
) -> Result<CaseTimelineEvent, AppError> {
    let event_id = request.id.trim();
    if event_id.is_empty() {
        return Err(AppError::Settings("timeline event id is required".to_string()));
    }
    let existing = fetch_timeline_event(connection, event_id)?;
    let title = match request.title.as_deref() {
        Some(value) if value.trim().is_empty() => {
            return Err(AppError::Settings(
                "timeline event title cannot be empty".to_string(),
            ));
        }
        Some(value) => value.trim().to_string(),
        None => existing.title.clone(),
    };
    let event_type = match request.event_type.as_deref() {
        Some(value) if value.trim().is_empty() => existing.event_type.clone(),
        Some(value) => value.trim().to_string(),
        None => existing.event_type.clone(),
    };
    let occurred_at = match request.occurred_at.as_deref() {
        Some(value) => normalize_timestamp(Some(value))?,
        None => existing.occurred_at.clone(),
    };
    let metadata_json = match request.metadata_json.as_deref() {
        Some(value) => validate_metadata_json(Some(value))?,
        None => existing.metadata_json.clone(),
    };
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "UPDATE case_timeline SET event_type = ?1, title = ?2, description = ?3, occurred_at = ?4, source_type = ?5, source_id = ?6, metadata_json = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            event_type,
            title,
            merge_optional_string(existing.description.clone(), request.description.clone()),
            occurred_at,
            merge_optional_string(existing.source_type.clone(), request.source_type.clone()),
            merge_optional_string(existing.source_id.clone(), request.source_id.clone()),
            metadata_json,
            now,
            event_id
        ],
    )?;
    fetch_timeline_event(connection, event_id)
}

pub fn delete_timeline_event(connection: &Connection, event_id: &str) -> Result<bool, AppError> {
    let removed = connection.execute(
        "DELETE FROM case_timeline WHERE id = ?1",
        [event_id.trim()],
    )?;
    Ok(removed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::engine::deadlines::default_deadline_config;
    use crate::models::{
        CreateCaseAttachmentRequest, CreateCaseDocumentRequest, CreateCaseRequest,
        CreateTimelineEventRequest, UpdateCaseRequest, UpdateTimelineEventRequest,
    };
    use std::path::PathBuf;

    fn temp_db() -> Result<(db::DbState, PathBuf), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-cases-{}-{nonce}",
            std::process::id()
        ));
        let state = db::initialize(&dir)?;
        Ok((state, dir))
    }

    fn cleanup(state: db::DbState, dir: PathBuf) {
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn case_crud_filtering_and_timeline_ordering() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let config = default_deadline_config();
        let now = "2025-01-10T10:00:00Z";
        connection.execute(
            "INSERT INTO entities (id, name, inn, cadastral_number, address, object_type, lat, lon, total_fines_rub, created_at) VALUES ('entity-1', 'ООО Ромашка', '7701234567', '77:01:0001001:123', 'г. Москва, ул. Ленина, д. 1', 'factory', 55.75, 37.62, 150000, ?1)",
            [now],
        )?;

        let detail = create_case(
            &connection,
            &config,
            &CreateCaseRequest {
                id: Some("case-1".to_string()),
                parent_case_id: None,
                entity_id: Some("entity-1".to_string()),
                is_standalone: false,
                external_file_path: None,
                title: "Landfill complaint Alpha".to_string(),
                category: Some("complaints".to_string()),
                status: Some("in_progress".to_string()),
                is_completed: false,
                summary: Some("Residents complain about landfill near river".to_string()),
                plain_summary: None,
                deadline_date: Some("2025-06-05".to_string()),
                deadline_basis: Some("ч. 1 ст. 12 59-ФЗ".to_string()),
                limitation_warning: None,
                hidden_questions_json: None,
                source_md: Some("Обращение граждан по вопросу полигона".to_string()),
                initial_draft_md: None,
                final_letter_md: None,
                editor_doc_json: None,
                judge_report_json: None,
                prosecutor_report_json: None,
                user_rating: None,
                supervisor_feedback: None,
                registration_date: Some("2025-05-01".to_string()),
                offense_date: None,
                today: Some("2025-06-03".to_string()),
                auto_calculate_deadline: false,
            },
        )?;
        assert_eq!(detail.case.id, "case-1");
        assert_eq!(detail.entity.as_ref().map(|entity| entity.name.as_str()), Some("ООО Ромашка"));
        assert_eq!(detail.deadline.as_ref().map(|deadline| &deadline.urgency), Some(&DeadlineUrgency::Red));
        assert!(!detail.timeline.is_empty());

        create_case(
            &connection,
            &config,
            &CreateCaseRequest {
                id: Some("case-2".to_string()),
                parent_case_id: Some("case-1".to_string()),
                entity_id: Some("entity-1".to_string()),
                is_standalone: false,
                external_file_path: None,
                title: "Follow-up request".to_string(),
                category: Some("requests".to_string()),
                status: Some("review".to_string()),
                is_completed: false,
                summary: None,
                plain_summary: None,
                deadline_date: Some("2025-06-30".to_string()),
                deadline_basis: None,
                limitation_warning: None,
                hidden_questions_json: None,
                source_md: None,
                initial_draft_md: None,
                final_letter_md: None,
                editor_doc_json: None,
                judge_report_json: None,
                prosecutor_report_json: None,
                user_rating: None,
                supervisor_feedback: None,
                registration_date: None,
                offense_date: None,
                today: Some("2025-06-03".to_string()),
                auto_calculate_deadline: false,
            },
        )?;

        let by_status = list_cases(
            &connection,
            &CaseFilter {
                status: Some("review".to_string()),
                today: Some("2025-06-03".to_string()),
                ..CaseFilter::default()
            },
        )?;
        assert_eq!(by_status.len(), 1);
        assert_eq!(by_status[0].id, "case-2");

        let by_urgency = list_cases(
            &connection,
            &CaseFilter {
                urgency: Some(DeadlineUrgency::Red),
                today: Some("2025-06-03".to_string()),
                ..CaseFilter::default()
            },
        )?;
        assert_eq!(by_urgency.len(), 1);
        assert_eq!(by_urgency[0].id, "case-1");

        let by_entity = list_cases(
            &connection,
            &CaseFilter {
                entity_id: Some("entity-1".to_string()),
                today: Some("2025-06-03".to_string()),
                ..CaseFilter::default()
            },
        )?;
        assert_eq!(by_entity.len(), 2);

        let by_keyword = list_cases(
            &connection,
            &CaseFilter {
                keyword: Some("Alpha".to_string()),
                today: Some("2025-06-03".to_string()),
                ..CaseFilter::default()
            },
        )?;
        assert_eq!(by_keyword.len(), 1);
        assert_eq!(by_keyword[0].id, "case-1");

        let by_entity_query = list_cases(
            &connection,
            &CaseFilter {
                entity_query: Some("7701234567".to_string()),
                today: Some("2025-06-03".to_string()),
                ..CaseFilter::default()
            },
        )?;
        assert_eq!(by_entity_query.len(), 2);

        let updated = update_case(
            &connection,
            &UpdateCaseRequest {
                id: "case-1".to_string(),
                title: Some("Updated landfill complaint".to_string()),
                status: Some("done".to_string()),
                is_completed: Some(true),
                user_rating: Some(5),
                today: Some("2025-06-03".to_string()),
                ..UpdateCaseRequest::default()
            },
        )?;
        assert_eq!(updated.case.title, "Updated landfill complaint");
        assert_eq!(updated.case.status, "done");
        assert!(updated.case.is_completed);
        assert_eq!(updated.case.user_rating, Some(5));
        assert!(updated.timeline.iter().any(|event| event.event_type == "status_change"));

        let first = create_timeline_event(
            &connection,
            &CreateTimelineEventRequest {
                case_id: "case-1".to_string(),
                event_type: Some("note".to_string()),
                title: "First note".to_string(),
                description: None,
                occurred_at: Some("2030-01-01T09:00:00Z".to_string()),
                source_type: None,
                source_id: None,
                metadata_json: None,
            },
        )?;
        let second = create_timeline_event(
            &connection,
            &CreateTimelineEventRequest {
                case_id: "case-1".to_string(),
                event_type: Some("note".to_string()),
                title: "Second note".to_string(),
                description: None,
                occurred_at: Some("2030-01-02".to_string()),
                source_type: None,
                source_id: None,
                metadata_json: None,
            },
        )?;
        let third = create_timeline_event(
            &connection,
            &CreateTimelineEventRequest {
                case_id: "case-1".to_string(),
                event_type: Some("note".to_string()),
                title: "Third note".to_string(),
                description: None,
                occurred_at: Some("2030-01-03T09:00:00Z".to_string()),
                source_type: None,
                source_id: None,
                metadata_json: None,
            },
        )?;
        let timeline = list_timeline(&connection, "case-1")?;
        let position = |id: &str| timeline.iter().position(|event| event.id == id);
        let first_pos = position(&first.id).unwrap_or(usize::MAX);
        let second_pos = position(&second.id).unwrap_or(usize::MAX);
        let third_pos = position(&third.id).unwrap_or(usize::MAX);
        assert!(first_pos < second_pos && second_pos < third_pos);

        let updated_event = update_timeline_event(
            &connection,
            &UpdateTimelineEventRequest {
                id: second.id.clone(),
                title: Some("Second note edited".to_string()),
                ..UpdateTimelineEventRequest::default()
            },
        )?;
        assert_eq!(updated_event.title, "Second note edited");
        assert!(delete_timeline_event(&connection, &third.id)?);

        let document = create_case_document(
            &connection,
            &CreateCaseDocumentRequest {
                case_id: "case-1".to_string(),
                direction: "incoming".to_string(),
                doc_type: Some("complaint".to_string()),
                title: "Citizen appeal".to_string(),
                reg_number: Some("A-001".to_string()),
                document_date: Some("2025-05-01".to_string()),
                counterparty: Some("Иванов И.И.".to_string()),
                content_md: Some("Text".to_string()),
                file_path: None,
                attachment_id: None,
            },
        )?;
        let reply = create_case_document(
            &connection,
            &CreateCaseDocumentRequest {
                case_id: "case-1".to_string(),
                direction: "outgoing".to_string(),
                doc_type: Some("response".to_string()),
                title: "Official response".to_string(),
                reg_number: Some("B-002".to_string()),
                document_date: Some("2025-05-20".to_string()),
                counterparty: Some("Иванов И.И.".to_string()),
                content_md: Some("Reply".to_string()),
                file_path: None,
                attachment_id: None,
            },
        )?;
        let updated_document = update_case_document(
            &connection,
            &UpdateCaseDocumentRequest {
                id: reply.id.clone(),
                title: Some("Official response upd".to_string()),
                ..UpdateCaseDocumentRequest::default()
            },
        )?;
        assert_eq!(updated_document.title, "Official response upd");
        let documents = list_case_documents(&connection, "case-1")?;
        assert_eq!(documents.len(), 2);
        assert_eq!(documents[0].id, document.id);
        assert!(delete_case_document(&connection, &reply.id)?);

        let attachment = create_case_attachment(
            &connection,
            &CreateCaseAttachmentRequest {
                case_id: "case-1".to_string(),
                file_name: "act.pdf".to_string(),
                file_path: "/tmp/act.pdf".to_string(),
                file_type: "document".to_string(),
                page_count: Some(3),
                extracted_md: Some("Act content".to_string()),
                exif_lat: None,
                exif_lon: None,
                exif_taken_at: None,
                exif_camera: None,
            },
        )?;
        let updated_attachment = update_case_attachment(
            &connection,
            &UpdateCaseAttachmentRequest {
                id: attachment.id.clone(),
                page_count: Some(5),
                ..UpdateCaseAttachmentRequest::default()
            },
        )?;
        assert_eq!(updated_attachment.page_count, 5);
        assert_eq!(list_attachments(&connection, "case-1")?.len(), 1);
        assert!(delete_case_attachment(&connection, &attachment.id)?);

        let tree = get_case_tree(
            &connection,
            &CaseTreeRequest {
                root_case_id: Some("case-1".to_string()),
                include_standalone: Some(true),
                today: Some("2025-06-03".to_string()),
            },
        )?;
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 1);

        assert!(delete_case(&connection, "case-1")?);
        assert!(fetch_case_record(&connection, "case-1").is_err());
        assert!(!delete_case(&connection, "case-1")?);
        drop(connection);
        cleanup(state, dir);
        Ok(())
    }

    #[test]
    fn create_case_auto_calculates_deadline_from_step4_engine() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let config = default_deadline_config();
        let detail = create_case(
            &connection,
            &config,
            &CreateCaseRequest {
                id: Some("case-auto".to_string()),
                parent_case_id: None,
                entity_id: None,
                is_standalone: false,
                external_file_path: None,
                title: "Обращение гражданина".to_string(),
                category: Some("complaints".to_string()),
                status: None,
                is_completed: false,
                summary: None,
                plain_summary: None,
                deadline_date: None,
                deadline_basis: None,
                limitation_warning: None,
                hidden_questions_json: None,
                source_md: Some("Обращение гражданина по вопросу свалки".to_string()),
                initial_draft_md: None,
                final_letter_md: None,
                editor_doc_json: None,
                judge_report_json: None,
                prosecutor_report_json: None,
                user_rating: None,
                supervisor_feedback: None,
                registration_date: Some("2025-05-01".to_string()),
                offense_date: None,
                today: Some("2025-05-10".to_string()),
                auto_calculate_deadline: true,
            },
        )?;
        assert_eq!(detail.case.deadline_date.as_deref(), Some("2025-06-02"));
        assert!(detail
            .case
            .deadline_basis
            .as_deref()
            .unwrap_or("")
            .contains("59-ФЗ"));
        assert_eq!(detail.deadline.as_ref().map(|info| info.days_remaining), Some(23));
        drop(connection);
        cleanup(state, dir);
        Ok(())
    }
}
