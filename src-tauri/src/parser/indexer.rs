use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::Utc;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use walkdir::WalkDir;

use super::{file_mtime_ms, is_supported_indexable_path, parse_document_file, ProgressEmitter};
use crate::db::DbState;
use crate::error::AppError;
use crate::models::{
    IndexFailure, IndexFolderRequest, IndexFolderResult, IngestStep, KnowledgeBaseKind,
};
use crate::ocr::OcrService;
use crate::pii::PiiShield;

const CHUNK_MAX_CHARS: usize = 1_500;

#[derive(Debug, Clone)]
struct ScannedFile {
    path: PathBuf,
    relative_path: String,
    mtime_ms: u64,
    size_bytes: u64,
    content_hash: String,
}

#[derive(Debug, Clone)]
struct IndexedRecord {
    id: String,
    file_path: String,
    content_hash: String,
    mtime_ms: u64,
    doc_ref: Option<String>,
}

fn base_key(base: &KnowledgeBaseKind) -> &'static str {
    match base {
        KnowledgeBaseKind::Laws => "laws",
        KnowledgeBaseKind::Templates => "templates",
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "document".to_string())
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn collect_files(folder: &Path) -> Result<Vec<ScannedFile>, AppError> {
    if !folder.is_dir() {
        return Err(AppError::Indexing(format!(
            "folder '{}' does not exist or is not a directory",
            folder.display()
        )));
    }
    let mut files = Vec::new();
    for entry in WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0 || !name.starts_with('.')
        })
    {
        let entry = entry.map_err(|error| {
            AppError::Indexing(format!("failed to walk folder '{}': {error}", folder.display()))
        })?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path().to_path_buf();
        if !is_supported_indexable_path(&path) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|error| {
            AppError::Indexing(format!("failed to read '{}': {error}", path.display()))
        })?;
        let relative_path = path
            .strip_prefix(folder)
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        files.push(ScannedFile {
            mtime_ms: file_mtime_ms(&path),
            size_bytes: bytes.len() as u64,
            content_hash: hash_bytes(&bytes),
            relative_path,
            path,
        });
    }
    files.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(files)
}

fn load_indexed_records(
    connection: &Connection,
    base: &str,
) -> Result<HashMap<String, IndexedRecord>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, file_path, content_hash, mtime_ms, doc_ref FROM kb_indexed_files WHERE base = ?1",
    )?;
    let rows = statement.query_map([base], |row| {
        Ok(IndexedRecord {
            id: row.get(0)?,
            file_path: row.get(1)?,
            content_hash: row.get(2)?,
            mtime_ms: row.get::<_, i64>(3)? as u64,
            doc_ref: row.get(4)?,
        })
    })?;
    let mut records = HashMap::new();
    for row in rows {
        let record = row?;
        records.insert(record.file_path.clone(), record);
    }
    Ok(records)
}

fn upsert_indexed_file(
    connection: &Connection,
    base: &str,
    file: &ScannedFile,
    doc_ref: Option<&str>,
) -> Result<(), AppError> {
    let file_path = file.path.to_string_lossy().into_owned();
    let existing_id: Option<String> = connection
        .query_row(
            "SELECT id FROM kb_indexed_files WHERE base = ?1 AND file_path = ?2",
            params![base, file_path],
            |row| row.get(0),
        )
        .optional()?;
    let now = Utc::now().to_rfc3339();
    match existing_id {
        Some(id) => {
            connection.execute(
                "UPDATE kb_indexed_files SET relative_path = ?1, content_hash = ?2, mtime_ms = ?3, size_bytes = ?4, doc_ref = ?5, indexed_at = ?6 WHERE id = ?7",
                params![
                    file.relative_path,
                    file.content_hash,
                    file.mtime_ms as i64,
                    file.size_bytes as i64,
                    doc_ref,
                    now,
                    id
                ],
            )?;
        }
        None => {
            let id = Uuid::new_v4().to_string();
            connection.execute(
                "INSERT INTO kb_indexed_files (id, base, file_path, relative_path, content_hash, mtime_ms, size_bytes, doc_ref, indexed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    id,
                    base,
                    file_path,
                    file.relative_path,
                    file.content_hash,
                    file.mtime_ms as i64,
                    file.size_bytes as i64,
                    doc_ref,
                    now
                ],
            )?;
        }
    }
    Ok(())
}

fn remove_indexed_record(
    connection: &Connection,
    base: &str,
    record: &IndexedRecord,
) -> Result<(), AppError> {
    match base {
        "laws" => {
            if let Some(doc_name) = record.doc_ref.as_deref() {
                connection.execute(
                    "DELETE FROM kb_laws_chunks WHERE doc_name = ?1",
                    [doc_name],
                )?;
            }
        }
        "templates" => {
            if let Some(template_id) = record.doc_ref.as_deref() {
                connection.execute("DELETE FROM kb_templates WHERE id = ?1", [template_id])?;
            }
        }
        _ => {}
    }
    connection.execute(
        "DELETE FROM kb_indexed_files WHERE id = ?1",
        [&record.id],
    )?;
    Ok(())
}

fn first_heading_ref(paragraph: &str) -> bool {
    let trimmed = paragraph.trim_start();
    trimmed.starts_with("Статья ")
        || trimmed.starts_with("Статья\t")
        || trimmed.starts_with("Article ")
        || trimmed.starts_with("Глава ")
        || trimmed.starts_with("Раздел ")
        || trimmed.starts_with("§")
}

fn extract_article_ref(paragraph: &str) -> Option<String> {
    let trimmed = paragraph.trim();
    if !first_heading_ref(trimmed) {
        return None;
    }
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    let ref_text: String = first_line.chars().take(120).collect();
    if ref_text.is_empty() {
        None
    } else {
        Some(ref_text)
    }
}

fn split_long_paragraph(paragraph: &str, max_chars: usize) -> Vec<String> {
    let char_count = paragraph.chars().count();
    if char_count <= max_chars {
        return vec![paragraph.to_string()];
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for word in paragraph.split_whitespace() {
        let word_len = word.chars().count();
        if current_len > 0 && current_len + word_len + 1 > max_chars {
            chunks.push(std::mem::take(&mut current));
            current_len = 0;
        }
        if !current.is_empty() {
            current.push(' ');
            current_len += 1;
        }
        current.push_str(word);
        current_len += word_len;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

pub fn chunk_legal_text(markdown: &str, max_chars: usize) -> Vec<(Option<String>, String)> {
    let mut chunks: Vec<(Option<String>, String)> = Vec::new();
    let mut current_ref: Option<String> = None;
    let mut buffer = String::new();

    let flush = |buffer: &mut String,
                 current_ref: &Option<String>,
                 chunks: &mut Vec<(Option<String>, String)>| {
        let trimmed = buffer.trim();
        if !trimmed.is_empty() {
            for piece in split_long_paragraph(trimmed, max_chars) {
                chunks.push((current_ref.clone(), piece));
            }
        }
        buffer.clear();
    };

    for paragraph in markdown.split("\n\n") {
        let trimmed = paragraph.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(article_ref) = extract_article_ref(trimmed) {
            flush(&mut buffer, &current_ref, &mut chunks);
            current_ref = Some(article_ref);
            buffer.push_str(trimmed);
        } else {
            if !buffer.is_empty() {
                buffer.push_str("\n\n");
            }
            buffer.push_str(trimmed);
        }
        if buffer.chars().count() >= max_chars {
            flush(&mut buffer, &current_ref, &mut chunks);
        }
    }
    flush(&mut buffer, &current_ref, &mut chunks);
    if chunks.is_empty() && !markdown.trim().is_empty() {
        for piece in split_long_paragraph(markdown.trim(), max_chars) {
            chunks.push((None, piece));
        }
    }
    chunks
}

fn write_law_chunks(
    connection: &Connection,
    previous_doc_name: Option<&str>,
    doc_name: &str,
    edition_date: &str,
    chunks: &[(Option<String>, String)],
) -> Result<u32, AppError> {
    if let Some(previous) = previous_doc_name {
        connection.execute(
            "DELETE FROM kb_laws_chunks WHERE doc_name = ?1",
            [previous],
        )?;
    }
    connection.execute(
        "DELETE FROM kb_laws_chunks WHERE doc_name = ?1",
        [doc_name],
    )?;
    let mut written = 0u32;
    for (article_ref, content) in chunks {
        let id = Uuid::new_v4().to_string();
        connection.execute(
            "INSERT INTO kb_laws_chunks (id, doc_name, article_ref, edition_date, source_url, content) VALUES (?1, ?2, ?3, ?4, NULL, ?5)",
            params![id, doc_name, article_ref, edition_date, content],
        )?;
        written += 1;
    }
    Ok(written)
}

fn extract_headings(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                let heading = trimmed.trim_start_matches('#').trim();
                if heading.is_empty() {
                    None
                } else {
                    Some(heading.to_string())
                }
            } else {
                None
            }
        })
        .take(32)
        .collect()
}

fn extract_placeholders(markdown: &str) -> Vec<String> {
    let Ok(regex) = Regex::new(r"\[[A-Z][A-Z0-9_]*_\d+\]") else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut placeholders = Vec::new();
    for found in regex.find_iter(markdown) {
        let token = found.as_str().to_string();
        if seen.insert(token.clone()) {
            placeholders.push(token);
        }
    }
    placeholders
}

fn trigger_description(markdown: &str, file_name: &str) -> String {
    let first_paragraph = markdown
        .split("\n\n")
        .map(str::trim)
        .find(|paragraph| !paragraph.is_empty() && !paragraph.starts_with('#'))
        .unwrap_or(file_name);
    let compact: String = first_paragraph
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if compact.is_empty() {
        format!("Reference letter indexed from {file_name}")
    } else {
        compact.chars().take(400).collect()
    }
}

fn write_template(
    connection: &Connection,
    previous_template_id: Option<&str>,
    name: &str,
    category: &str,
    markdown: &str,
    triggers: &str,
) -> Result<String, AppError> {
    let headings = extract_headings(markdown);
    let placeholders = extract_placeholders(markdown);
    let mandatory_json = json!(headings).to_string();
    let required_vars_json = json!(placeholders).to_string();
    if let Some(existing_id) = previous_template_id {
        let updated = connection.execute(
            "UPDATE kb_templates SET name = ?1, category = ?2, trigger_description = ?3, mandatory_blocks_json = ?4, required_vars_json = ?5, example_anonymized_md = ?6 WHERE id = ?7",
            params![
                name,
                category,
                triggers,
                mandatory_json,
                required_vars_json,
                markdown,
                existing_id
            ],
        )?;
        if updated > 0 {
            return Ok(existing_id.to_string());
        }
    }
    let id = Uuid::new_v4().to_string();
    connection.execute(
        "INSERT INTO kb_templates (id, name, category, trigger_description, mandatory_blocks_json, required_vars_json, example_anonymized_md, is_user_approved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
        params![
            id,
            name,
            category,
            triggers,
            mandatory_json,
            required_vars_json,
            markdown
        ],
    )?;
    Ok(id)
}

pub async fn index_knowledge_folder(
    db: &DbState,
    ocr: &OcrService,
    pii: &PiiShield,
    request: &IndexFolderRequest,
    progress: Option<&ProgressEmitter>,
) -> Result<IndexFolderResult, AppError> {
    let started = Instant::now();
    let folder = PathBuf::from(request.folder_path.trim());
    let folder = if folder.is_relative() {
        std::env::current_dir()
            .map_err(|error| AppError::Indexing(format!("failed to resolve current dir: {error}")))?
            .join(folder)
    } else {
        folder
    };
    if let Some(emitter) = progress {
        emitter.emit(
            IngestStep::Indexing,
            0,
            1,
            format!("Scanning folder '{}'", folder.display()),
        );
    }
    let scan_folder = folder.clone();
    let files = tokio::task::spawn_blocking(move || collect_files(&scan_folder))
        .await
        .map_err(|error| AppError::Task(format!("folder scan task failed: {error}")))??;
    let base_name = base_key(&request.base);

    let existing_records = {
        let connection = db.connection()?;
        load_indexed_records(&connection, base_name)?
    };
    let current_paths: HashSet<String> = files
        .iter()
        .map(|file| file.path.to_string_lossy().into_owned())
        .collect();

    let mut removed_files = 0u32;
    for (file_path, record) in &existing_records {
        if current_paths.contains(file_path) {
            continue;
        }
        let connection = db.connection()?;
        remove_indexed_record(&connection, base_name, record)?;
        removed_files += 1;
    }

    let total_files = files.len() as u32;
    let total_progress = total_files.max(1);
    let mut indexed_files = 0u32;
    let mut skipped_files = 0u32;
    let mut chunks_written = 0u32;
    let mut templates_written = 0u32;
    let mut failed_files = Vec::new();

    for (index, file) in files.iter().enumerate() {
        let file_path_string = file.path.to_string_lossy().into_owned();
        if let Some(record) = existing_records.get(&file_path_string) {
            if record.content_hash == file.content_hash && record.mtime_ms == file.mtime_ms {
                skipped_files += 1;
                if let Some(emitter) = progress {
                    emitter.set_file_name(file.relative_path.clone());
                    emitter.emit(
                        IngestStep::Indexing,
                        (index + 1) as u32,
                        total_progress,
                        format!("Unchanged, skipped: {}", file.relative_path),
                    );
                }
                continue;
            }
        }

        if let Some(emitter) = progress {
            emitter.set_file_name(file.relative_path.clone());
            emitter.emit(
                IngestStep::Parsing,
                index as u32,
                total_progress,
                format!("Parsing {}", file.relative_path),
            );
        }

        let parsed = parse_document_file(&file.path, ocr, progress).await;
        let (markdown, metadata) = match parsed {
            Ok(result) => result,
            Err(error) => {
                failed_files.push(IndexFailure {
                    file_path: file_path_string,
                    message: error.to_string(),
                });
                if let Some(emitter) = progress {
                    emitter.emit(
                        IngestStep::Indexing,
                        (index + 1) as u32,
                        total_progress,
                        format!("Failed: {}", file.relative_path),
                    );
                }
                continue;
            }
        };

        let stored_markdown = if request.mask_pii {
            match pii.scan_in_memory(&markdown) {
                Ok(masked) => masked.masked_text,
                Err(error) => {
                    failed_files.push(IndexFailure {
                        file_path: file_path_string.clone(),
                        message: error.to_string(),
                    });
                    continue;
                }
            }
        } else {
            markdown
        };

        let write_result = (|| -> Result<(u32, u32), AppError> {
            let connection = db.connection()?;
            let previous = existing_records.get(&file_path_string);
            match request.base {
                KnowledgeBaseKind::Laws => {
                    let doc_name = metadata
                        .title
                        .clone()
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or_else(|| file_stem(&file.path));
                    let edition_date = metadata
                        .modified_at
                        .clone()
                        .or_else(|| metadata.created_at.clone())
                        .unwrap_or_else(|| Utc::now().to_rfc3339());
                    let chunks = chunk_legal_text(&stored_markdown, CHUNK_MAX_CHARS);
                    let previous_doc_ref = previous.and_then(|record| record.doc_ref.as_deref());
                    let written = write_law_chunks(
                        &connection,
                        previous_doc_ref,
                        &doc_name,
                        &edition_date,
                        &chunks,
                    )?;
                    upsert_indexed_file(&connection, base_name, file, Some(&doc_name))?;
                    Ok((written, 0))
                }
                KnowledgeBaseKind::Templates => {
                    let name = metadata
                        .title
                        .clone()
                        .filter(|value| !value.trim().is_empty())
                        .unwrap_or_else(|| file_stem(&file.path));
                    let category = Path::new(&file.relative_path)
                        .parent()
                        .and_then(|parent| parent.file_name())
                        .and_then(|value| value.to_str())
                        .filter(|value| !value.is_empty())
                        .unwrap_or("reference")
                        .to_string();
                    let trigger = trigger_description(&stored_markdown, &file.relative_path);
                    let previous_template_id = previous.and_then(|record| record.doc_ref.as_deref());
                    let template_id = write_template(
                        &connection,
                        previous_template_id,
                        &name,
                        &category,
                        &stored_markdown,
                        &trigger,
                    )?;
                    upsert_indexed_file(&connection, base_name, file, Some(&template_id))?;
                    Ok((0, 1))
                }
            }
        })();

        match write_result {
            Ok((chunks, templates)) => {
                chunks_written += chunks;
                templates_written += templates;
                indexed_files += 1;
                if let Some(emitter) = progress {
                    emitter.emit(
                        IngestStep::Indexing,
                        (index + 1) as u32,
                        total_progress,
                        format!("Indexed {}", file.relative_path),
                    );
                }
            }
            Err(error) => {
                failed_files.push(IndexFailure {
                    file_path: file_path_string,
                    message: error.to_string(),
                });
            }
        }
    }

    if let Some(emitter) = progress {
        emitter.emit(
            IngestStep::Done,
            total_progress,
            total_progress,
            format!(
                "Indexing complete: {indexed_files} updated, {skipped_files} skipped, {removed_files} removed"
            ),
        );
    }

    Ok(IndexFolderResult {
        base: request.base.clone(),
        folder_path: folder.to_string_lossy().into_owned(),
        total_files,
        indexed_files,
        skipped_files,
        removed_files,
        failed_files,
        chunks_written,
        templates_written,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_legal_text_and_tracks_article_refs() {
        let markdown = "# Закон\n\nСтатья 1. Общие положения\n\nТекст статьи один.\n\nСтатья 2. Требования\n\nТекст статьи два.";
        let chunks = chunk_legal_text(markdown, 500);
        assert!(chunks.len() >= 2);
        assert!(chunks
            .iter()
            .any(|(article_ref, _)| article_ref.as_deref() == Some("Статья 1. Общие положения")));
        assert!(chunks
            .iter()
            .any(|(article_ref, _)| article_ref.as_deref() == Some("Статья 2. Требования")));
    }

    #[test]
    fn splits_long_paragraph_under_limit() {
        let long = "слово ".repeat(500);
        let chunks = split_long_paragraph(long.trim(), 200);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 200));
    }

    #[tokio::test]
    async fn indexes_laws_incrementally_and_updates_fts() -> Result<(), AppError> {
        use crate::pii::crypto::PiiCrypto;

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "verdict-desk-index-{}-{nonce}",
            std::process::id()
        ));
        let laws_dir = root.join("laws");
        let model_dir = root.join("models");
        std::fs::create_dir_all(&laws_dir)?;
        std::fs::create_dir_all(&model_dir)?;
        std::fs::write(
            laws_dir.join("ecology.txt"),
            "Закон об охране природы\n\nСтатья 1. Общие положения\n\nЭкология требует бережного отношения к водным объектам и лесам.\n\nСтатья 2. Ответственность\n\nНарушители несут административную ответственность.",
        )?;
        std::fs::write(
            laws_dir.join("water.md"),
            "# Водный кодекс\n\nСтатья 3. Охрана вод\n\nВодные объекты охраняются государством.",
        )?;

        let state = crate::db::initialize(&root.join("db"))?;
        let ocr = OcrService::new(model_dir);
        let pii = PiiShield::from_crypto(PiiCrypto::with_key([21u8; 32]));
        let request = IndexFolderRequest {
            base: KnowledgeBaseKind::Laws,
            folder_path: laws_dir.to_string_lossy().into_owned(),
            mask_pii: true,
        };

        let first = index_knowledge_folder(&state, &ocr, &pii, &request, None).await?;
        assert_eq!(first.total_files, 2);
        assert_eq!(first.indexed_files, 2);
        assert_eq!(first.skipped_files, 0);
        assert!(first.chunks_written >= 2);
        assert!(first.failed_files.is_empty());

        {
            let connection = state.connection()?;
            let fts_count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM laws_fts WHERE laws_fts MATCH 'Экология'",
                [],
                |row| row.get(0),
            )?;
            assert!(fts_count >= 1);
        }

        let second = index_knowledge_folder(&state, &ocr, &pii, &request, None).await?;
        assert_eq!(second.indexed_files, 0);
        assert_eq!(second.skipped_files, 2);

        std::fs::write(
            laws_dir.join("ecology.txt"),
            "Закон об охране природы\n\nСтатья 1. Общие положения\n\nОбновлённый текст про экологический контроль атмосферного воздуха.",
        )?;
        let third = index_knowledge_folder(&state, &ocr, &pii, &request, None).await?;
        assert_eq!(third.indexed_files, 1);
        assert_eq!(third.skipped_files, 1);

        std::fs::remove_file(laws_dir.join("water.md"))?;
        let fourth = index_knowledge_folder(&state, &ocr, &pii, &request, None).await?;
        assert_eq!(fourth.removed_files, 1);
        {
            let connection = state.connection()?;
            let remaining_water: i64 = connection.query_row(
                "SELECT COUNT(*) FROM kb_laws_chunks WHERE doc_name = 'water'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(remaining_water, 0);
        }

        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
