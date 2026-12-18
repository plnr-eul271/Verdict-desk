use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

use crate::error::AppError;

pub const MIN_CHARS_PER_PAGE: f64 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PdfScanAnalysis {
    pub page_count: u32,
    pub average_chars_per_page: f64,
    pub scanned: bool,
    pub ocr_pages: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct RenderedPdfPage {
    pub page_index: usize,
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub fn analyze_pdf_pages(pages: &[String]) -> PdfScanAnalysis {
    let page_count = pages.len() as u32;
    let total_chars: usize = pages
        .iter()
        .map(|page| page.chars().filter(|character| !character.is_whitespace()).count())
        .sum();
    let average_chars_per_page = if page_count == 0 {
        0.0
    } else {
        total_chars as f64 / f64::from(page_count)
    };
    let scanned = page_count > 0 && average_chars_per_page < MIN_CHARS_PER_PAGE;
    let ocr_pages = pages
        .iter()
        .enumerate()
        .filter_map(|(index, page)| {
            let chars = page
                .chars()
                .filter(|character| !character.is_whitespace())
                .count();
            if scanned || (chars as f64) < MIN_CHARS_PER_PAGE {
                Some(index)
            } else {
                None
            }
        })
        .collect();
    PdfScanAnalysis {
        page_count,
        average_chars_per_page,
        scanned,
        ocr_pages,
    }
}

pub fn extract_pdf_text_pages(bytes: &[u8]) -> Result<Vec<String>, AppError> {
    match pdf_extract::extract_text_from_mem_by_pages(bytes) {
        Ok(pages) => {
            if pages.is_empty() {
                Ok(vec![String::new()])
            } else {
                Ok(pages)
            }
        }
        Err(error) => {
            let page_count = Pdf::new(bytes.to_vec())
                .map(|pdf| pdf.pages().len())
                .unwrap_or(0);
            if page_count > 0 {
                Ok(vec![String::new(); page_count])
            } else {
                Err(AppError::Parser(format!(
                    "failed to extract text from PDF: {error}"
                )))
            }
        }
    }
}

pub fn render_pdf_pages_rgb(
    bytes: &[u8],
    page_indices: &[usize],
    scale: f32,
) -> Result<Vec<RenderedPdfPage>, AppError> {
    if page_indices.is_empty() {
        return Ok(Vec::new());
    }
    let pdf = Pdf::new(bytes.to_vec())
        .map_err(|error| AppError::Parser(format!("failed to open PDF for OCR rendering: {error}")))?;
    let cache = RenderCache::new();
    let interpreter_settings = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };

    let mut rendered = Vec::with_capacity(page_indices.len());
    let pages = pdf.pages();
    for &page_index in page_indices {
        let Some(page) = pages.get(page_index) else {
            return Err(AppError::Parser(format!(
                "PDF page index {page_index} is out of range"
            )));
        };
        let pixmap = render(
            page,
            &cache,
            &interpreter_settings,
            &render_settings,
            &pixmap_settings,
        );
        let width = u32::from(pixmap.width());
        let height = u32::from(pixmap.height());
        let rgba = pixmap.take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::Alpha);
        let image = image::RgbaImage::from_raw(width, height, rgba).ok_or_else(|| {
            AppError::Parser("failed to convert rendered PDF page to image".to_string())
        })?;
        let rgb = image::DynamicImage::ImageRgba8(image).to_rgb8();
        rendered.push(RenderedPdfPage {
            page_index,
            width,
            height,
            rgb: rgb.into_raw(),
        });
    }
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Document, Object, Stream};

    fn build_text_pdf(text: &str) -> Result<Vec<u8>, AppError> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let content = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! {
                "Font" => dictionary! { "F1" => font_id },
            },
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        let mut buffer = Vec::new();
        doc.save_to(&mut buffer)
            .map_err(|error| AppError::Parser(error.to_string()))?;
        Ok(buffer)
    }

    #[test]
    fn detects_scanned_pdf_below_threshold() {
        let analysis = analyze_pdf_pages(&[String::new(), "abc".to_string()]);
        assert!(analysis.scanned);
        assert_eq!(analysis.page_count, 2);
        assert!(analysis.average_chars_per_page < 30.0);
        assert_eq!(analysis.ocr_pages, vec![0, 1]);
    }

    #[test]
    fn keeps_text_pdf_out_of_ocr() {
        let page = "Это достаточно длинный текстовый слой страницы документа для проверки детектора сканов.".to_string();
        let analysis = analyze_pdf_pages(&[page.clone(), page]);
        assert!(!analysis.scanned);
        assert!(analysis.ocr_pages.is_empty());
    }

    #[test]
    fn extracts_text_from_real_pdf() -> Result<(), AppError> {
        let bytes = build_text_pdf("Hello Verdict Desk, this page contains a complete text layer.")?;
        let pages = extract_pdf_text_pages(&bytes)?;
        assert_eq!(pages.len(), 1);
        assert!(pages[0].contains("Hello Verdict Desk"));
        let analysis = analyze_pdf_pages(&pages);
        assert!(!analysis.scanned);
        Ok(())
    }

    #[test]
    fn renders_pdf_page_to_rgb() -> Result<(), AppError> {
        let bytes = build_text_pdf("OCR page")?;
        let pages = render_pdf_pages_rgb(&bytes, &[0], 0.5)?;
        assert_eq!(pages.len(), 1);
        assert!(pages[0].width > 0);
        assert!(pages[0].height > 0);
        assert_eq!(
            pages[0].rgb.len(),
            (pages[0].width as usize) * (pages[0].height as usize) * 3
        );
        Ok(())
    }
}
