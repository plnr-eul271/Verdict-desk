use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use rten::Model;
use uuid::Uuid;

use crate::error::AppError;
use crate::models::OcrStatus;

pub const OCR_IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const DETECTION_MODEL_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx";
const RECOGNITION_MODEL_URL: &str =
    "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx";
const DETECTION_MODEL_FILE: &str = "text-detection.onnx";
const RECOGNITION_MODEL_FILE: &str = "text-recognition.onnx";

#[derive(Debug, Clone)]
pub struct OcrOutput {
    pub text: String,
    pub paragraphs: Vec<String>,
    pub engine: String,
}

struct OcrState {
    engine: Option<Arc<OcrEngine>>,
    backend: Option<String>,
    last_used: Option<Instant>,
    last_error: Option<String>,
}

struct OcrInner {
    model_dir: PathBuf,
    state: Mutex<OcrState>,
    load_gate: tokio::sync::Mutex<()>,
    http: reqwest::Client,
    tesseract_available: bool,
}

#[derive(Clone)]
pub struct OcrService {
    inner: Arc<OcrInner>,
}

impl OcrService {
    pub fn new(model_dir: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(600))
            .connect_timeout(Duration::from_secs(20))
            .user_agent("VerdictDesk/0.1")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let tesseract_available = detect_tesseract();
        Self {
            inner: Arc::new(OcrInner {
                model_dir,
                state: Mutex::new(OcrState {
                    engine: None,
                    backend: None,
                    last_used: None,
                    last_error: None,
                }),
                load_gate: tokio::sync::Mutex::new(()),
                http,
                tesseract_available,
            }),
        }
    }

    pub fn model_dir(&self) -> &Path {
        &self.inner.model_dir
    }

    pub fn tesseract_available(&self) -> bool {
        self.inner.tesseract_available
    }

    pub fn models_available(&self) -> bool {
        self.model_paths().iter().all(|path| path.exists())
    }

    fn model_paths(&self) -> [PathBuf; 2] {
        [
            self.inner.model_dir.join(DETECTION_MODEL_FILE),
            self.inner.model_dir.join(RECOGNITION_MODEL_FILE),
        ]
    }

    pub fn status(&self) -> OcrStatus {
        let loaded = self
            .inner
            .state
            .lock()
            .map(|state| state.engine.is_some())
            .unwrap_or(false);
        OcrStatus {
            engine: if loaded {
                "ocrs-onnx".to_string()
            } else if self.inner.tesseract_available {
                "tesseract".to_string()
            } else {
                "unloaded".to_string()
            },
            loaded,
            idle_timeout_secs: OCR_IDLE_TIMEOUT.as_secs(),
            model_dir: self.inner.model_dir.to_string_lossy().into_owned(),
            models_available: self.models_available(),
            tesseract_available: self.inner.tesseract_available,
        }
    }

    pub fn unload_if_idle(&self, timeout: Duration) -> bool {
        let Ok(mut state) = self.inner.state.lock() else {
            return false;
        };
        let should_unload = state
            .engine
            .as_ref()
            .is_some()
            .then(|| state.last_used.map(|instant| instant.elapsed() >= timeout).unwrap_or(true))
            .unwrap_or(false);
        if should_unload {
            state.engine = None;
            state.backend = None;
            state.last_used = None;
            true
        } else {
            false
        }
    }

    pub fn enforce_idle_unload(&self) -> bool {
        self.unload_if_idle(OCR_IDLE_TIMEOUT)
    }

    fn touch_used(&self) {
        if let Ok(mut state) = self.inner.state.lock() {
            state.last_used = Some(Instant::now());
        }
    }

    async fn ensure_loaded(&self) -> Result<(), AppError> {
        let fresh = {
            let Ok(mut state) = self.inner.state.lock() else {
                return Err(AppError::Ocr("OCR state lock was poisoned".to_string()));
            };
            match state.engine.as_ref().map(Arc::clone) {
                Some(engine) => {
                    let stale = state
                        .last_used
                        .map(|instant| instant.elapsed() >= OCR_IDLE_TIMEOUT)
                        .unwrap_or(false);
                    if stale {
                        state.engine = None;
                        state.backend = None;
                        state.last_used = None;
                        None
                    } else {
                        state.last_used = Some(Instant::now());
                        Some(engine)
                    }
                }
                None => None,
            }
        };
        if fresh.is_some() {
            return Ok(());
        }

        let _gate = self.inner.load_gate.lock().await;
        {
            let Ok(mut state) = self.inner.state.lock() else {
                return Err(AppError::Ocr("OCR state lock was poisoned".to_string()));
            };
            if state.engine.is_some() {
                state.last_used = Some(Instant::now());
                return Ok(());
            }
        }

        match self.load_onnx_engine().await {
            Ok(engine) => {
                if let Ok(mut state) = self.inner.state.lock() {
                    state.engine = Some(Arc::new(engine));
                    state.backend = Some("ocrs-onnx".to_string());
                    state.last_used = Some(Instant::now());
                    state.last_error = None;
                }
                Ok(())
            }
            Err(error) => {
                if let Ok(mut state) = self.inner.state.lock() {
                    state.last_error = Some(error.to_string());
                }
                if self.inner.tesseract_available {
                    Ok(())
                } else {
                    Err(AppError::Ocr(format!(
                        "offline OCR engine unavailable (ONNX: {error}; tesseract not found on PATH)"
                    )))
                }
            }
        }
    }

    async fn ensure_models(&self) -> Result<[PathBuf; 2], AppError> {
        std::fs::create_dir_all(&self.inner.model_dir).map_err(|error| {
            AppError::Ocr(format!(
                "failed to create OCR model directory '{}': {error}",
                self.inner.model_dir.display()
            ))
        })?;
        let paths = self.model_paths();
        let urls = [DETECTION_MODEL_URL, RECOGNITION_MODEL_URL];
        for (path, url) in paths.iter().zip(urls.iter()) {
            if path.exists() {
                let valid = std::fs::metadata(path)
                    .map(|metadata| metadata.len() > 1024)
                    .unwrap_or(false);
                if valid {
                    continue;
                }
            }
            self.download_model(url, path).await?;
        }
        Ok(paths)
    }

    async fn download_model(&self, url: &str, destination: &Path) -> Result<(), AppError> {
        let response = self
            .inner
            .http
            .get(url)
            .send()
            .await
            .map_err(|error| AppError::Ocr(format!("failed to download OCR model: {error}")))?;
        if !response.status().is_success() {
            return Err(AppError::Ocr(format!(
                "OCR model download failed with HTTP {}",
                response.status()
            )));
        }
        let temp_path = destination.with_extension("part");
        let mut file = tokio::fs::File::create(&temp_path)
            .await
            .map_err(|error| AppError::Ocr(format!("failed to create model temp file: {error}")))?;
        let mut stream = response.bytes_stream();
        use tokio::io::AsyncWriteExt;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk
                .map_err(|error| AppError::Ocr(format!("OCR model download interrupted: {error}")))?;
            file.write_all(&chunk)
                .await
                .map_err(|error| AppError::Ocr(format!("failed to write OCR model: {error}")))?;
        }
        file.flush()
            .await
            .map_err(|error| AppError::Ocr(format!("failed to flush OCR model: {error}")))?;
        drop(file);
        std::fs::rename(&temp_path, destination)
            .map_err(|error| AppError::Ocr(format!("failed to finalize OCR model: {error}")))?;
        Ok(())
    }

    async fn load_onnx_engine(&self) -> Result<OcrEngine, AppError> {
        let paths = self.ensure_models().await?;
        let detection_path = paths[0].clone();
        let recognition_path = paths[1].clone();
        tokio::task::spawn_blocking(move || -> Result<OcrEngine, AppError> {
            let detection_model = Model::load_file(&detection_path).map_err(|error| {
                AppError::Ocr(format!("failed to load text detection model: {error}"))
            })?;
            let recognition_model = Model::load_file(&recognition_path).map_err(|error| {
                AppError::Ocr(format!("failed to load text recognition model: {error}"))
            })?;
            OcrEngine::new(OcrEngineParams {
                detection_model: Some(detection_model),
                recognition_model: Some(recognition_model),
                ..Default::default()
            })
            .map_err(|error| AppError::Ocr(format!("failed to initialize OCR engine: {error}")))
        })
        .await
        .map_err(|error| AppError::Ocr(format!("OCR engine load task failed: {error}")))?
    }

    pub async fn recognize_bytes(&self, bytes: Vec<u8>) -> Result<OcrOutput, AppError> {
        self.ensure_loaded().await?;
        let engine = self
            .inner
            .state
            .lock()
            .ok()
            .and_then(|state| state.engine.clone());

        if let Some(engine) = engine {
            self.touch_used();
            let output = tokio::task::spawn_blocking(move || -> Result<OcrOutput, AppError> {
                let image = image::load_from_memory(&bytes)
                    .map_err(|error| AppError::Ocr(format!("failed to decode image for OCR: {error}")))?
                    .into_rgb8();
                run_ocrs(&engine, image)
            })
            .await
            .map_err(|error| AppError::Ocr(format!("OCR task failed: {error}")))??;
            self.touch_used();
            return Ok(output);
        }

        if self.inner.tesseract_available {
            self.touch_used();
            return run_tesseract_bytes(&self.inner.model_dir, bytes).await;
        }

        Err(AppError::Ocr("no offline OCR backend is available".to_string()))
    }

    pub async fn recognize_rgb(
        &self,
        width: u32,
        height: u32,
        rgb: Vec<u8>,
    ) -> Result<OcrOutput, AppError> {
        self.ensure_loaded().await?;
        let engine = self
            .inner
            .state
            .lock()
            .ok()
            .and_then(|state| state.engine.clone());

        if let Some(engine) = engine {
            self.touch_used();
            let output = tokio::task::spawn_blocking(move || -> Result<OcrOutput, AppError> {
                if rgb.len() != (width as usize) * (height as usize) * 3 {
                    return Err(AppError::Ocr(
                        "RGB buffer length does not match image dimensions".to_string(),
                    ));
                }
                let buffer = image::RgbImage::from_raw(width, height, rgb).ok_or_else(|| {
                    AppError::Ocr("failed to construct RGB image for OCR".to_string())
                })?;
                run_ocrs(&engine, buffer)
            })
            .await
            .map_err(|error| AppError::Ocr(format!("OCR task failed: {error}")))??;
            self.touch_used();
            return Ok(output);
        }

        if self.inner.tesseract_available {
            self.touch_used();
            let buffer = image::RgbImage::from_raw(width, height, rgb).ok_or_else(|| {
                AppError::Ocr("failed to construct RGB image for OCR".to_string())
            })?;
            let mut png = Vec::new();
            let mut cursor = std::io::Cursor::new(&mut png);
            image::DynamicImage::ImageRgb8(buffer)
                .write_to(&mut cursor, image::ImageFormat::Png)
                .map_err(|error| AppError::Ocr(format!("failed to encode OCR page: {error}")))?;
            return run_tesseract_bytes(&self.inner.model_dir, png).await;
        }

        Err(AppError::Ocr("no offline OCR backend is available".to_string()))
    }

    pub async fn recognize_file(&self, path: &Path) -> Result<OcrOutput, AppError> {
        let path = path.to_path_buf();
        let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path))
            .await
            .map_err(|error| AppError::Ocr(format!("OCR file read task failed: {error}")))?
            .map_err(|error| AppError::Ocr(format!("failed to read image for OCR: {error}")))?;
        self.recognize_bytes(bytes).await
    }
}

fn run_ocrs(engine: &OcrEngine, image: image::RgbImage) -> Result<OcrOutput, AppError> {
    let source = ImageSource::from_bytes(image.as_raw(), image.dimensions())
        .map_err(|error| AppError::Ocr(format!("failed to prepare OCR input: {error}")))?;
    let input = engine
        .prepare_input(source)
        .map_err(|error| AppError::Ocr(format!("failed to preprocess OCR input: {error}")))?;
    let words = engine
        .detect_words(&input)
        .map_err(|error| AppError::Ocr(format!("OCR text detection failed: {error}")))?;
    let lines = engine.find_text_lines(&input, &words);
    let recognized = engine
        .recognize_text(&input, &lines)
        .map_err(|error| AppError::Ocr(format!("OCR text recognition failed: {error}")))?;
    let line_texts: Vec<String> = recognized
        .into_iter()
        .flatten()
        .map(|line| line.to_string().trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let paragraphs = group_lines_into_paragraphs(&line_texts);
    let text = paragraphs.join("\n\n");
    Ok(OcrOutput {
        text,
        paragraphs,
        engine: "ocrs-onnx".to_string(),
    })
}

fn group_lines_into_paragraphs(lines: &[String]) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut current = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
            continue;
        }
        let starts_new = trimmed.starts_with('№')
            || trimmed.starts_with("Статья")
            || trimmed.starts_with("Пункт")
            || trimmed
                .chars()
                .next()
                .map(|character| character.is_ascii_digit() && trimmed.contains('.'))
                .unwrap_or(false);
        if starts_new && !current.is_empty() {
            paragraphs.push(current.join(" "));
            current.clear();
        }
        current.push(trimmed.to_string());
        if current.len() >= 8 {
            paragraphs.push(current.join(" "));
            current.clear();
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    if paragraphs.is_empty() && !lines.is_empty() {
        paragraphs.push(lines.join(" "));
    }
    paragraphs
}

fn detect_tesseract() -> bool {
    Command::new("tesseract")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

async fn run_tesseract_bytes(model_dir: &Path, bytes: Vec<u8>) -> Result<OcrOutput, AppError> {
    let temp_dir = model_dir.join("tmp");
    std::fs::create_dir_all(&temp_dir)
        .map_err(|error| AppError::Ocr(format!("failed to create OCR temp directory: {error}")))?;
    let extension = sniff_image_extension(&bytes);
    let temp_path = temp_dir.join(format!("ocr-{}.{}", Uuid::new_v4(), extension));
    std::fs::write(&temp_path, &bytes)
        .map_err(|error| AppError::Ocr(format!("failed to write OCR temp image: {error}")))?;

    let path_for_task = temp_path.clone();
    let result = tokio::task::spawn_blocking(move || {
        Command::new("tesseract")
            .arg(&path_for_task)
            .arg("stdout")
            .arg("-l")
            .arg("rus+eng")
            .arg("--psm")
            .arg("6")
            .output()
    })
    .await
    .map_err(|error| AppError::Ocr(format!("tesseract task failed: {error}")))?;

    let _ = std::fs::remove_file(&temp_path);
    let output = result.map_err(|error| AppError::Ocr(format!("failed to run tesseract: {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Ocr(format!(
            "tesseract exited with status {}: {}",
            output.status,
            stderr.trim()
        )));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let paragraphs: Vec<String> = raw
        .split("\n\n")
        .map(|paragraph| paragraph.trim().replace('\n', " "))
        .filter(|paragraph| !paragraph.is_empty())
        .collect();
    let text = paragraphs.join("\n\n");
    Ok(OcrOutput {
        text,
        paragraphs,
        engine: "tesseract".to_string(),
    })
}

fn sniff_image_extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "png"
    }
}
