pub mod docx;
pub mod exif_geo;
pub mod indexer;
pub mod pdf;
pub mod text;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use chrono::{DateTime, Utc};

use crate::error::AppError;
use crate::models::{
    DocumentFormat, DocumentMetadata, IngestProgressEvent, IngestStep,
};
use crate::ocr::OcrService;

pub const OCR_RENDER_SCALE: f32 = 2.0;

pub struct ProgressEmitter {
    job_id: String,
    file_name: Mutex<String>,
    callback: Arc<dyn Fn(IngestProgressEvent) + Send + Sync>,
}

impl ProgressEmitter {
    pub fn new(
        job_id: impl Into<String>,
        file_name: impl Into<String>,
        callback: impl Fn(IngestProgressEvent) + Send + Sync + 'static,
    ) -> Self {
        Self {
            job_id: job_id.into(),
            file_name: Mutex::new(file_name.into()),
            callback: Arc::new(callback),
        }
    }

    pub fn set_file_name(&self, file_name: impl Into<String>) {
        if let Ok(mut guard) = self.file_name.lock() {
            *guard = file_name.into();
        }
    }

    pub fn emit(
        &self,
        step: IngestStep,
        current: u32,
        total: u32,
        message: impl Into<String>,
    ) {
        let percent = if total == 0 {
            0.0
        } else {
            ((f64::from(current) / f64::from(total)) * 100.0).clamp(0.0, 100.0)
        };
        let file_name = self
            .file_name
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        (self.callback)(IngestProgressEvent {
            job_id: self.job_id.clone(),
            file_name,
            step,
            current,
            total,
            percent,
            message: message.into(),
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedKind {
    Docx,
    Pdf,
    Rtf,
    Txt,
    Markdown,
    Image,
    Unsupported,
}

impl DetectedKind {
    pub fn from_path(path: &Path) -> Self {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        match extension.as_str() {
            "docx" => DetectedKind::Docx,
            "pdf" => DetectedKind::Pdf,
            "rtf" => DetectedKind::Rtf,
            "txt" => DetectedKind::Txt,
            "md" | "markdown" => DetectedKind::Markdown,
            "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "bmp" | "gif" | "tif"
            | "tiff" => DetectedKind::Image,
            _ => DetectedKind::Unsupported,
        }
    }

    pub fn format(self) -> DocumentFormat {
        match self {
            DetectedKind::Docx => DocumentFormat::Docx,
            DetectedKind::Pdf => DocumentFormat::Pdf,
            DetectedKind::Rtf => DocumentFormat::Rtf,
            DetectedKind::Txt => DocumentFormat::Txt,
            DetectedKind::Markdown => DocumentFormat::Markdown,
            DetectedKind::Image => DocumentFormat::Image,
            DetectedKind::Unsupported => DocumentFormat::Txt,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DetectedKind::Docx => "docx",
            DetectedKind::Pdf => "pdf",
            DetectedKind::Rtf => "rtf",
            DetectedKind::Txt => "txt",
            DetectedKind::Markdown => "markdown",
            DetectedKind::Image => "image",
            DetectedKind::Unsupported => "unsupported",
        }
    }
}

pub fn is_supported_document_path(path: &Path) -> bool {
    let kind = DetectedKind::from_path(path);
    !matches!(kind, DetectedKind::Unsupported | DetectedKind::Image)
}

pub fn is_supported_indexable_path(path: &Path) -> bool {
    !matches!(DetectedKind::from_path(path), DetectedKind::Unsupported)
}

fn system_time_to_iso(time: std::time::SystemTime) -> Option<String> {
    let datetime: DateTime<Utc> = time.into();
    Some(datetime.to_rfc3339())
}

fn file_modified_iso(path: &Path) -> Option<String> {
    std::fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(system_time_to_iso)
}

fn file_created_iso(path: &Path) -> Option<String> {
    std::fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.created().ok())
        .and_then(system_time_to_iso)
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .map(str::to_string)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "document".to_string())
}

fn count_chars(markdown: &str, page_count: u32) -> f64 {
    if page_count == 0 {
        return 0.0;
    }
    let chars = markdown.chars().filter(|character| !character.is_whitespace()).count();
    chars as f64 / f64::from(page_count)
}

pub async fn parse_document_file(
    path: &Path,
    ocr: &OcrService,
    progress: Option<&ProgressEmitter>,
) -> Result<(String, DocumentMetadata), AppError> {
    let kind = DetectedKind::from_path(path);
    if matches!(kind, DetectedKind::Unsupported) {
        return Err(AppError::Parser(format!(
            "unsupported document format: '{}'",
            path.display()
        )));
    }
    let path_buf = path.to_path_buf();
    let file_size_bytes = tokio::task::spawn_blocking(move || std::fs::metadata(&path_buf))
        .await
        .map_err(|error| AppError::Task(format!("file metadata task failed: {error}")))?
        .map_err(|error| AppError::Parser(format!("failed to read file metadata: {error}")))?
        .len();

    if let Some(emitter) = progress {
        emitter.emit(IngestStep::Parsing, 0, 1, format!("Parsing {} file", kind.as_str()));
    }

    let bytes_path = path.to_path_buf();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(&bytes_path))
        .await
        .map_err(|error| AppError::Task(format!("file read task failed: {error}")))?
        .map_err(|error| AppError::Parser(format!("failed to read document: {error}")))?;

    let fallback_modified = file_modified_iso(path);
    let fallback_created = file_created_iso(path);

    let (markdown, mut metadata) = match kind {
        DetectedKind::Docx => {
            let extraction = tokio::task::spawn_blocking(move || docx::extract_docx(&bytes))
                .await
                .map_err(|error| AppError::Task(format!("DOCX parsing task failed: {error}")))??;
            let average_chars_per_page = count_chars(&extraction.markdown, extraction.page_count);
            (
                extraction.markdown,
                DocumentMetadata {
                    format: DocumentFormat::Docx,
                    page_count: extraction.page_count.max(1),
                    title: extraction.title,
                    author: extraction.author,
                    created_at: extraction.created_at.or_else(|| fallback_created.clone()),
                    modified_at: extraction.modified_at.or_else(|| fallback_modified.clone()),
                    file_size_bytes,
                    encoding: Some("UTF-8".to_string()),
                    ocr_used: false,
                    scanned_pdf: false,
                    average_chars_per_page,
                },
            )
        }
        DetectedKind::Pdf => {
            let pages = tokio::task::spawn_blocking(move || pdf::extract_pdf_text_pages(&bytes))
                .await
                .map_err(|error| AppError::Task(format!("PDF parsing task failed: {error}")))??;
            let analysis = pdf::analyze_pdf_pages(&pages);
            let mut final_pages = pages;
            let mut ocr_engine: Option<String> = None;
            let mut ocr_used = false;

            if !analysis.ocr_pages.is_empty() {
                if let Some(emitter) = progress {
                    emitter.emit(
                        IngestStep::Ocr,
                        0,
                        analysis.ocr_pages.len() as u32,
                        format!(
                            "Scanned PDF detected ({:.1} chars/page); running offline OCR",
                            analysis.average_chars_per_page
                        ),
                    );
                }
                let bytes_for_render = {
                    let path_buf = path.to_path_buf();
                    tokio::task::spawn_blocking(move || std::fs::read(&path_buf))
                        .await
                        .map_err(|error| AppError::Task(format!("PDF reload task failed: {error}")))?
                        .map_err(|error| AppError::Parser(format!("failed to reload PDF: {error}")))?
                };
                let indices = analysis.ocr_pages.clone();
                let rendered = tokio::task::spawn_blocking(move || {
                    pdf::render_pdf_pages_rgb(&bytes_for_render, &indices, OCR_RENDER_SCALE)
                })
                .await
                .map_err(|error| AppError::Task(format!("PDF render task failed: {error}")))??;

                for (position, page) in rendered.into_iter().enumerate() {
                    let ocr_output = ocr
                        .recognize_rgb(page.width, page.height, page.rgb)
                        .await?;
                    ocr_used = true;
                    ocr_engine = Some(ocr_output.engine.clone());
                    if let Some(slot) = final_pages.get_mut(page.page_index) {
                        *slot = ocr_output.text;
                    }
                    if let Some(emitter) = progress {
                        emitter.emit(
                            IngestStep::Ocr,
                            (position + 1) as u32,
                            analysis.ocr_pages.len() as u32,
                            format!("OCR recognized page {}", page.page_index + 1),
                        );
                    }
                }
            }

            let markdown = text::normalize_markdown(
                &final_pages
                    .iter()
                    .map(|page| page.trim())
                    .filter(|page| !page.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            );
            (
                markdown,
                DocumentMetadata {
                    format: DocumentFormat::Pdf,
                    page_count: analysis.page_count.max(1),
                    title: Some(file_stem(path)),
                    author: None,
                    created_at: fallback_created.clone(),
                    modified_at: fallback_modified.clone(),
                    file_size_bytes,
                    encoding: ocr_engine.or(Some("UTF-8".to_string())),
                    ocr_used,
                    scanned_pdf: analysis.scanned,
                    average_chars_per_page: analysis.average_chars_per_page,
                },
            )
        }
        DetectedKind::Rtf => {
            let extracted = tokio::task::spawn_blocking(move || text::extract_rtf(&bytes))
                .await
                .map_err(|error| AppError::Task(format!("RTF parsing task failed: {error}")))??;
            let page_count = (extracted.matches("<!-- page break -->").count() as u32 + 1).max(1);
            let avg = count_chars(&extracted, page_count);
            (
                extracted,
                DocumentMetadata {
                    format: DocumentFormat::Rtf,
                    page_count,
                    title: Some(file_stem(path)),
                    author: None,
                    created_at: fallback_created.clone(),
                    modified_at: fallback_modified.clone(),
                    file_size_bytes,
                    encoding: Some("rtf".to_string()),
                    ocr_used: false,
                    scanned_pdf: false,
                    average_chars_per_page: avg,
                },
            )
        }
        DetectedKind::Txt | DetectedKind::Markdown => {
            let (text_content, encoding) =
                tokio::task::spawn_blocking(move || text::extract_plain_text(&bytes))
                    .await
                    .map_err(|error| AppError::Task(format!("text parsing task failed: {error}")))??;
            let page_count = 1u32;
            let avg = count_chars(&text_content, page_count);
            (
                text_content,
                DocumentMetadata {
                    format: kind.format(),
                    page_count,
                    title: Some(file_stem(path)),
                    author: None,
                    created_at: fallback_created.clone(),
                    modified_at: fallback_modified.clone(),
                    file_size_bytes,
                    encoding: Some(encoding),
                    ocr_used: false,
                    scanned_pdf: false,
                    average_chars_per_page: avg,
                },
            )
        }
        DetectedKind::Image => {
            if let Some(emitter) = progress {
                emitter.emit(IngestStep::Ocr, 0, 1, "Running offline OCR on image".to_string());
            }
            let output = ocr.recognize_file(path).await?;
            let markdown = text::normalize_markdown(&output.text);
            let avg = count_chars(&markdown, 1);
            (
                markdown,
                DocumentMetadata {
                    format: DocumentFormat::Image,
                    page_count: 1,
                    title: Some(file_stem(path)),
                    author: None,
                    created_at: fallback_created.clone(),
                    modified_at: fallback_modified.clone(),
                    file_size_bytes,
                    encoding: Some(output.engine),
                    ocr_used: true,
                    scanned_pdf: false,
                    average_chars_per_page: avg,
                },
            )
        }
        DetectedKind::Unsupported => unreachable!(),
    };

    if metadata.title.as_deref().map(str::trim).unwrap_or("").is_empty() {
        metadata.title = Some(file_stem(path));
    }
    if metadata.modified_at.is_none() {
        metadata.modified_at = fallback_modified;
    }
    if metadata.created_at.is_none() {
        metadata.created_at = fallback_created;
    }

    if let Some(emitter) = progress {
        emitter.emit(IngestStep::Parsing, 1, 1, "Document parsed".to_string());
    }
    Ok((markdown, metadata))
}

pub fn read_file_exif(path: &Path) -> Result<crate::models::ExifInfo, AppError> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::Exif(format!("failed to read photo: {error}")))?;
    Ok(exif_geo::extract_exif(&bytes))
}

pub fn file_size_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(0)
}

pub fn file_mtime_ms(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub fn path_to_string(path: &PathBuf) -> String {
    path.to_string_lossy().into_owned()
}
