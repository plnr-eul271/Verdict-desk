use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::ipc::Channel;
use tauri::State;
use uuid::Uuid;

use crate::db::DbState;
use crate::error::AppError;
use crate::models::{
    FieldPhotoResult, GeoLink, IngestDocumentRequest, IngestDocumentResult, IngestFieldPhotoRequest,
    IngestProgressEvent, IngestStep, IndexFolderRequest, IndexFolderResult, OcrStatus,
    OcrTextResult, RunOcrRequest,
};
use crate::ocr::OcrService;
use crate::parser::exif_geo::{generate_thumbnail, haversine_distance_meters, GEO_LINK_RADIUS_METERS};
use crate::parser::indexer::index_knowledge_folder as run_folder_index;
use crate::parser::{
    parse_document_file, pdf, DetectedKind, ProgressEmitter, OCR_RENDER_SCALE,
};
use crate::pii::vault::ensure_case_exists;
use crate::pii::PiiShield;

pub struct IngestionState {
    pub ocr: OcrService,
    pub pii: Arc<PiiShield>,
    pub app_data_dir: PathBuf,
}

fn emitter_from_channel(job_id: String, file_name: String, channel: Channel<IngestProgressEvent>) -> ProgressEmitter {
    ProgressEmitter::new(job_id, file_name, move |event| {
        let _ = channel.send(event);
    })
}

fn resolve_case(
    connection: &Connection,
    requested_case_id: Option<&str>,
    title: &str,
    category: &str,
    external_path: Option<&str>,
    source_md: Option<&str>,
) -> Result<(String, bool), AppError> {
    let now = Utc::now().to_rfc3339();
    if let Some(case_id) = requested_case_id.map(str::trim).filter(|value| !value.is_empty()) {
        ensure_case_exists(connection, case_id, title)?;
        return Ok((case_id.to_string(), false));
    }
    let case_id = format!("standalone-{}", Uuid::new_v4());
    connection.execute(
        "INSERT INTO cases (id, is_standalone, external_file_path, title, category, status, source_md, created_at, updated_at) VALUES (?1, 1, ?2, ?3, ?4, 'in_progress', ?5, ?6, ?6)",
        params![case_id, external_path, title, category, source_md.unwrap_or(""), now],
    )?;
    Ok((case_id, true))
}

fn upsert_attachment(
    connection: &Connection,
    case_id: &str,
    file_name: &str,
    file_path: &str,
    file_type: &str,
    page_count: u32,
    extracted_md: Option<&str>,
    exif: Option<(&Option<f64>, &Option<f64>, &Option<String>, &Option<String>)>,
) -> Result<String, AppError> {
    let existing_id: Option<String> = connection
        .query_row(
            "SELECT id FROM case_attachments WHERE case_id = ?1 AND file_path = ?2 AND file_type = ?3",
            params![case_id, file_path, file_type],
            |row| row.get(0),
        )
        .optional()?;
    let (lat, lon, taken_at, camera) = match exif {
        Some((lat, lon, taken_at, camera)) => (
            lat.as_ref().copied(),
            lon.as_ref().copied(),
            taken_at.clone(),
            camera.clone(),
        ),
        None => (None, None, None, None),
    };
    match existing_id {
        Some(id) => {
            connection.execute(
                "UPDATE case_attachments SET file_name = ?1, page_count = ?2, extracted_md = ?3, exif_lat = ?4, exif_lon = ?5, exif_taken_at = ?6, exif_camera = ?7 WHERE id = ?8",
                params![file_name, page_count, extracted_md, lat, lon, taken_at, camera, id],
            )?;
            Ok(id)
        }
        None => {
            let id = Uuid::new_v4().to_string();
            connection.execute(
                "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    case_id,
                    file_name,
                    file_path,
                    file_type,
                    page_count,
                    extracted_md,
                    lat,
                    lon,
                    taken_at,
                    camera
                ],
            )?;
            Ok(id)
        }
    }
}

fn is_standalone_case(connection: &Connection, case_id: &str) -> Result<bool, AppError> {
    let standalone: Option<i64> = connection
        .query_row(
            "SELECT is_standalone FROM cases WHERE id = ?1",
            [case_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(standalone.unwrap_or(0) != 0)
}

#[tauri::command]
pub async fn ingest_document(
    request: IngestDocumentRequest,
    on_event: Channel<IngestProgressEvent>,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
    llm: State<'_, crate::commands::settings::LlmState>,
) -> Result<IngestDocumentResult, AppError> {
    let file_path = PathBuf::from(request.file_path.trim());
    if !file_path.is_file() {
        return Err(AppError::Parser(format!(
            "document '{}' does not exist",
            file_path.display()
        )));
    }
    let file_name = file_path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("document")
        .to_string();
    let job_id = Uuid::new_v4().to_string();
    let emitter = emitter_from_channel(job_id, file_name.clone(), on_event);

    let shield_locked = llm.router.is_pii_shield_locked();
    let shield_enabled = llm.router.pii_shield_enabled();
    let should_mask = request.mask_pii || shield_enabled || shield_locked;

    let (markdown, metadata) = parse_document_file(&file_path, &ingestion.ocr, Some(&emitter)).await?;
    if let Some(path_parent) = file_path.parent() {
        let _ = path_parent;
    }

    let db = state.inner().clone();
    let pii = Arc::clone(&ingestion.pii);
    let file_path_string = file_path.to_string_lossy().into_owned();
    let request_case_id = request.case_id.clone();
    let title = metadata
        .title
        .clone()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            Path::new(&file_name)
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("document")
                .to_string()
        });

    let result = tokio::task::spawn_blocking(move || -> Result<IngestDocumentResult, AppError> {
        let connection = db.connection()?;
        let (case_id, _standalone) = resolve_case(
            &connection,
            request_case_id.as_deref(),
            &title,
            "ingestion",
            Some(&file_path_string),
            None,
        )?;

        let (final_markdown, pii_matches, pii_entries, redacted_count) = if should_mask {
            let scan = pii.scan_text(
                Some(&connection),
                Some(&case_id),
                &markdown,
                true,
                shield_enabled || shield_locked,
                shield_locked,
            )?;
            (
                scan.masked_text,
                scan.matches,
                scan.entries,
                scan.redacted_count,
            )
        } else {
            (markdown.clone(), Vec::new(), Vec::new(), 0)
        };

        let attachment_id = upsert_attachment(
            &connection,
            &case_id,
            &file_name,
            &file_path_string,
            "document",
            metadata.page_count,
            Some(&final_markdown),
            None,
        )?;

        if is_standalone_case(&connection, &case_id)? {
            let now = Utc::now().to_rfc3339();
            connection.execute(
                "UPDATE cases SET source_md = ?1, external_file_path = ?2, updated_at = ?3 WHERE id = ?4",
                params![final_markdown, file_path_string, now, case_id],
            )?;
        }

        Ok(IngestDocumentResult {
            attachment_id,
            case_id,
            file_name,
            file_path: file_path_string,
            markdown: final_markdown,
            metadata,
            pii_matches,
            pii_entries,
            redacted_count,
            shield_enforced: should_mask,
            shield_locked,
            saved_to_case: true,
        })
    })
    .await
    .map_err(|error| AppError::Task(format!("document persistence task failed: {error}")))??;

    emitter.emit(IngestStep::Done, 1, 1, "Document ingestion complete".to_string());
    Ok(result)
}

#[tauri::command]
pub async fn ingest_field_photo(
    request: IngestFieldPhotoRequest,
    on_event: Channel<IngestProgressEvent>,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
) -> Result<FieldPhotoResult, AppError> {
    let file_path = PathBuf::from(request.file_path.trim());
    if !file_path.is_file() {
        return Err(AppError::Exif(format!(
            "photo '{}' does not exist",
            file_path.display()
        )));
    }
    if DetectedKind::from_path(&file_path) != DetectedKind::Image {
        return Err(AppError::Exif(
            "field photo must be an image file (JPEG/PNG/WebP/HEIC/TIFF)".to_string(),
        ));
    }
    let file_name = file_path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("photo")
        .to_string();
    let job_id = Uuid::new_v4().to_string();
    let emitter = emitter_from_channel(job_id, file_name.clone(), on_event);
    emitter.emit(IngestStep::Exif, 0, 1, "Extracting EXIF metadata and thumbnail".to_string());

    let read_path = file_path.clone();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(&read_path))
        .await
        .map_err(|error| AppError::Task(format!("photo read task failed: {error}")))?
        .map_err(|error| AppError::Exif(format!("failed to read photo: {error}")))?;

    let (exif, thumbnail) = tokio::task::spawn_blocking(move || -> Result<_, AppError> {
        let exif = crate::parser::exif_geo::extract_exif(&bytes);
        let thumbnail = generate_thumbnail(&bytes)?;
        Ok((exif, thumbnail))
    })
    .await
    .map_err(|error| AppError::Task(format!("EXIF task failed: {error}")))??;

    let thumb_dir = ingestion.app_data_dir.join("thumbnails");
    std::fs::create_dir_all(&thumb_dir).map_err(|error| {
        AppError::Exif(format!(
            "failed to create thumbnail directory '{}': {error}",
            thumb_dir.display()
        ))
    })?;
    let thumbnail_path = thumb_dir.join(format!("{}.jpg", Uuid::new_v4()));
    std::fs::write(&thumbnail_path, &thumbnail.bytes)
        .map_err(|error| AppError::Exif(format!("failed to cache photo thumbnail: {error}")))?;
    let thumbnail_data_url = format!(
        "data:image/jpeg;base64,{}",
        STANDARD.encode(&thumbnail.bytes)
    );
    let thumbnail_path_string = thumbnail_path.to_string_lossy().into_owned();

    let db = state.inner().clone();
    let file_path_string = file_path.to_string_lossy().into_owned();
    let requested_case_id = request.case_id.clone();
    let requested_entity_id = request.entity_id.clone();
    let title = Path::new(&file_name)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("photo")
        .to_string();

    let result = tokio::task::spawn_blocking(move || -> Result<FieldPhotoResult, AppError> {
        let connection = db.connection()?;
        let (case_id, _) = resolve_case(
            &connection,
            requested_case_id.as_deref(),
            &title,
            "photo",
            Some(&file_path_string),
            None,
        )?;

        let attachment_id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        connection.execute(
            "INSERT INTO case_attachments (id, case_id, file_name, file_path, file_type, page_count, extracted_md, exif_lat, exif_lon, exif_taken_at, exif_camera) VALUES (?1, ?2, ?3, ?4, 'photo', 1, NULL, ?5, ?6, ?7, ?8)",
            params![
                attachment_id,
                case_id,
                file_name,
                file_path_string,
                exif.lat,
                exif.lon,
                exif.taken_at,
                exif.camera
            ],
        )?;
        connection.execute(
            "INSERT OR REPLACE INTO photo_thumbnails (attachment_id, thumb_path, width, height, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                attachment_id,
                thumbnail_path_string,
                thumbnail.width as i64,
                thumbnail.height as i64,
                now
            ],
        )?;

        let mut linked: Vec<GeoLink> = Vec::new();
        if let (Some(lat), Some(lon)) = (exif.lat, exif.lon) {
            let mut statement = connection.prepare(
                "SELECT id, name, lat, lon FROM entities WHERE lat IS NOT NULL AND lon IS NOT NULL",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, f64>(2)?,
                    row.get::<_, f64>(3)?,
                ))
            })?;
            for row in rows {
                let (entity_id, entity_name, entity_lat, entity_lon) = row?;
                let distance = haversine_distance_meters(lat, lon, entity_lat, entity_lon);
                if distance <= GEO_LINK_RADIUS_METERS {
                    linked.push(GeoLink {
                        entity_id,
                        entity_name,
                        distance_meters: distance,
                    });
                }
            }
        }
        if let Some(entity_id) = requested_entity_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let entity: Option<(String, Option<f64>, Option<f64>)> = connection
                .query_row(
                    "SELECT name, lat, lon FROM entities WHERE id = ?1",
                    [entity_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            if let Some((entity_name, entity_lat, entity_lon)) = entity {
                if !linked.iter().any(|link| link.entity_id == entity_id) {
                    let distance = match (exif.lat, exif.lon, entity_lat, entity_lon) {
                        (Some(lat), Some(lon), Some(entity_lat), Some(entity_lon)) => {
                            haversine_distance_meters(lat, lon, entity_lat, entity_lon)
                        }
                        _ => 0.0,
                    };
                    linked.push(GeoLink {
                        entity_id: entity_id.to_string(),
                        entity_name,
                        distance_meters: distance,
                    });
                }
                if entity_lat.is_none() || entity_lon.is_none() {
                    if let (Some(lat), Some(lon)) = (exif.lat, exif.lon) {
                        connection.execute(
                            "UPDATE entities SET lat = ?1, lon = ?2 WHERE id = ?3",
                            params![lat, lon, entity_id],
                        )?;
                    }
                }
            }
        }
        linked.sort_by(|left, right| {
            left.distance_meters
                .partial_cmp(&right.distance_meters)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for link in &linked {
            connection.execute(
                "INSERT OR REPLACE INTO photo_geo_links (attachment_id, entity_id, distance_m, linked_at) VALUES (?1, ?2, ?3, ?4)",
                params![attachment_id, link.entity_id, link.distance_meters, now],
            )?;
        }

        Ok(FieldPhotoResult {
            attachment_id,
            case_id,
            file_name,
            file_path: file_path_string,
            exif,
            thumbnail_path: thumbnail_path_string,
            thumbnail_data_url,
            linked_entities: linked,
            saved_to_case: true,
        })
    })
    .await
    .map_err(|error| AppError::Task(format!("photo persistence task failed: {error}")))??;

    emitter.emit(IngestStep::Done, 1, 1, "Field photo ingested".to_string());
    Ok(result)
}

#[tauri::command]
pub async fn index_knowledge_folder(
    request: IndexFolderRequest,
    on_event: Channel<IngestProgressEvent>,
    state: State<'_, DbState>,
    ingestion: State<'_, IngestionState>,
    llm: State<'_, crate::commands::settings::LlmState>,
) -> Result<IndexFolderResult, AppError> {
    let job_id = Uuid::new_v4().to_string();
    let emitter = emitter_from_channel(job_id, request.folder_path.clone(), on_event);
    let db = state.inner().clone();
    let ocr = ingestion.ocr.clone();
    let pii = Arc::clone(&ingestion.pii);
    let embeddings = Arc::clone(llm.router.local_embeddings());
    match run_folder_index(&db, &ocr, &pii, &embeddings, &request, Some(&emitter)).await {
        Ok(result) => Ok(result),
        Err(error) => {
            emitter.emit(IngestStep::Error, 0, 1, error.to_string());
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn run_ocr(
    request: RunOcrRequest,
    ingestion: State<'_, IngestionState>,
) -> Result<OcrTextResult, AppError> {
    let path = PathBuf::from(request.file_path.trim());
    if !path.is_file() {
        return Err(AppError::Ocr(format!(
            "file '{}' does not exist",
            path.display()
        )));
    }
    let started = Instant::now();
    let kind = DetectedKind::from_path(&path);
    let output = match kind {
        DetectedKind::Pdf => {
            let read_path = path.clone();
            let bytes = tokio::task::spawn_blocking(move || std::fs::read(&read_path))
                .await
                .map_err(|error| AppError::Task(format!("PDF read task failed: {error}")))?
                .map_err(|error| AppError::Ocr(format!("failed to read PDF: {error}")))?;
            let pages = tokio::task::spawn_blocking(move || pdf::extract_pdf_text_pages(&bytes))
                .await
                .map_err(|error| AppError::Task(format!("PDF parse task failed: {error}")))??;
            let analysis = pdf::analyze_pdf_pages(&pages);
            let mut final_pages = pages;
            let mut engine = String::from("ocrs-onnx");
            if !analysis.ocr_pages.is_empty() {
                let read_path = path.clone();
                let bytes = tokio::task::spawn_blocking(move || std::fs::read(&read_path))
                    .await
                    .map_err(|error| AppError::Task(format!("PDF reload task failed: {error}")))?
                    .map_err(|error| AppError::Ocr(format!("failed to reload PDF: {error}")))?;
                let indices = analysis.ocr_pages.clone();
                let rendered = tokio::task::spawn_blocking(move || {
                    pdf::render_pdf_pages_rgb(&bytes, &indices, OCR_RENDER_SCALE)
                })
                .await
                .map_err(|error| AppError::Task(format!("PDF render task failed: {error}")))??;
                for page in rendered {
                    let recognized = ingestion
                        .ocr
                        .recognize_rgb(page.width, page.height, page.rgb)
                        .await?;
                    engine = recognized.engine;
                    if let Some(slot) = final_pages.get_mut(page.page_index) {
                        *slot = recognized.text;
                    }
                }
            }
            let text = final_pages
                .iter()
                .map(|page| page.trim())
                .filter(|page| !page.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            return Ok(OcrTextResult {
                text,
                page_count: analysis.page_count.max(1),
                engine,
                elapsed_ms: started.elapsed().as_millis() as u64,
            });
        }
        DetectedKind::Image => ingestion.ocr.recognize_file(&path).await?,
        _ => {
            return Err(AppError::Ocr(
                "run_ocr supports PDF and image files only".to_string(),
            ));
        }
    };
    Ok(OcrTextResult {
        text: output.text,
        page_count: 1,
        engine: output.engine,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[tauri::command]
pub fn get_ocr_status(ingestion: State<'_, IngestionState>) -> OcrStatus {
    ingestion.ocr.status()
}

#[allow(dead_code)]
fn _ensure_paths_used(_path: &Path) {}
