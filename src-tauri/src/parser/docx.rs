use std::collections::HashMap;
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use zip::ZipArchive;

use crate::error::AppError;

#[derive(Debug, Clone, Default)]
pub struct DocxExtraction {
    pub markdown: String,
    pub page_count: u32,
    pub title: Option<String>,
    pub author: Option<String>,
    pub created_at: Option<String>,
    pub modified_at: Option<String>,
}

fn read_zip_entry(bytes: &[u8], name: &str) -> Result<Option<Vec<u8>>, AppError> {
    let cursor = Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|error| AppError::Parser(format!("failed to open DOCX archive: {error}")))?;
    let result = match archive.by_name(name) {
        Ok(mut file) => {
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer)
                .map_err(|error| AppError::Parser(format!("failed to read '{name}': {error}")))?;
            Ok(Some(buffer))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(error) => Err(AppError::Parser(format!(
            "failed to locate '{name}' in DOCX archive: {error}"
        ))),
    };
    result
}

fn read_zip_text(bytes: &[u8], name: &str) -> Result<Option<String>, AppError> {
    Ok(read_zip_entry(bytes, name)?
        .map(|raw| String::from_utf8_lossy(&raw).into_owned()))
}

fn local_name(name: &str) -> String {
    match name.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => name.to_string(),
    }
}

fn attr_value(element: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for attribute in element.attributes().flatten() {
        let attribute_name = attribute.key.as_ref().to_string();
        let local = attribute_name.rsplit_once(':').map(|(_, value)| value).unwrap_or(&attribute_name);
        if local == key {
            let raw = attribute.value.as_ref().to_string();
            let unescaped = quick_xml::escape::unescape(&raw)
                .map(|value| value.into_owned())
                .unwrap_or_else(|_| raw.to_string());
            return Some(unescaped);
        }
    }
    None
}

fn parse_numbering(xml: &str) -> HashMap<String, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut abstract_formats: HashMap<String, Vec<String>> = HashMap::new();
    let mut current_abstract: Option<String> = None;
    let mut current_ilvl: usize = 0;
    let mut current_num: Option<String> = None;
    let mut num_to_abstract: HashMap<String, String> = HashMap::new();

    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => {
                match local_name(element.name().as_ref()).as_str() {
                    "abstractNum" => {
                        current_abstract = attr_value(&element, "abstractNumId");
                        if let Some(id) = &current_abstract {
                            abstract_formats.entry(id.clone()).or_default();
                        }
                        current_ilvl = 0;
                    }
                    "lvl" => {
                        current_ilvl = attr_value(&element, "ilvl")
                            .and_then(|value| value.parse::<usize>().ok())
                            .unwrap_or(0);
                    }
                    "numFmt" => {
                        if let (Some(abstract_id), Some(format)) =
                            (current_abstract.clone(), attr_value(&element, "val"))
                        {
                            let levels = abstract_formats.entry(abstract_id).or_default();
                            if levels.len() <= current_ilvl {
                                levels.resize(current_ilvl + 1, "bullet".to_string());
                            }
                            if let Some(slot) = levels.get_mut(current_ilvl) {
                                *slot = format;
                            }
                        }
                    }
                    "num" => {
                        current_num = attr_value(&element, "numId");
                    }
                    "abstractNumId" => {
                        if let (Some(num_id), Some(abstract_id)) =
                            (current_num.clone(), attr_value(&element, "val"))
                        {
                            num_to_abstract.insert(num_id, abstract_id);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(element)) => {
                if local_name(element.name().as_ref()) == "numFmt" {
                    if let (Some(abstract_id), Some(format)) =
                        (current_abstract.clone(), attr_value(&element, "val"))
                    {
                        let levels = abstract_formats.entry(abstract_id).or_default();
                        if levels.len() <= current_ilvl {
                            levels.resize(current_ilvl + 1, "bullet".to_string());
                        }
                        if let Some(slot) = levels.get_mut(current_ilvl) {
                            *slot = format;
                        }
                    }
                }
            }
            Ok(Event::End(element)) => match local_name(element.name().as_ref()).as_str() {
                "abstractNum" => current_abstract = None,
                "num" => current_num = None,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buffer.clear();
    }

    let mut result = HashMap::new();
    for (num_id, abstract_id) in num_to_abstract {
        if let Some(levels) = abstract_formats.get(&abstract_id) {
            if let Some(format) = levels.first() {
                result.insert(num_id, format.clone());
            }
        }
    }
    result
}

fn heading_level(style: &str) -> Option<usize> {
    let normalized = style.to_ascii_lowercase().replace([' ', '-', '_'], "");
    if normalized == "title" {
        return Some(1);
    }
    if normalized == "subtitle" {
        return Some(2);
    }
    if let Some(rest) = normalized.strip_prefix("heading") {
        if let Ok(level) = rest.trim_matches(|character: char| !character.is_ascii_digit()).parse::<usize>() {
            return Some(level.clamp(1, 6));
        }
    }
    None
}

fn list_marker(num_id: &str, numbering: &HashMap<String, String>) -> String {
    let format = numbering
        .get(num_id)
        .map(String::as_str)
        .unwrap_or("bullet");
    match format {
        "bullet" | "none" => "- ".to_string(),
        _ => "1. ".to_string(),
    }
}

fn render_table(rows: &[Vec<String>]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let column_count = rows
        .iter()
        .map(Vec::len)
        .max()
        .unwrap_or(0)
        .max(1);
    let escape = |cell: &str| -> String {
        cell.replace('|', "\\|")
            .replace('\n', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut lines = Vec::new();
    let header = rows.first()?;
    let header_cells: Vec<String> = (0..column_count)
        .map(|index| escape(header.get(index).map(String::as_str).unwrap_or("")))
        .collect();
    lines.push(format!("| {} |", header_cells.join(" | ")));
    lines.push(format!(
        "| {} |",
        (0..column_count)
            .map(|_| "---")
            .collect::<Vec<_>>()
            .join(" | ")
    ));
    for row in rows.iter().skip(1) {
        let cells: Vec<String> = (0..column_count)
            .map(|index| escape(row.get(index).map(String::as_str).unwrap_or("")))
            .collect();
        lines.push(format!("| {} |", cells.join(" | ")));
    }
    Some(lines.join("\n"))
}

fn extract_metadata(xml: &str, tag: &str) -> Option<String> {
    let pattern = format!(r"(?s)<{tag}[^>]*>(.*?)</{tag}>");
    let regex = Regex::new(&pattern).ok()?;
    let captures = regex.captures(xml)?;
    let raw = captures.get(1)?.as_str().trim();
    if raw.is_empty() {
        return None;
    }
    let unescaped = quick_xml::escape::unescape(raw)
        .map(|value| value.into_owned())
        .unwrap_or_else(|_| raw.to_string());
    Some(unescaped)
}

fn normalize_timestamp(raw: &str) -> String {
    raw.trim().to_string()
}

pub fn extract_docx(bytes: &[u8]) -> Result<DocxExtraction, AppError> {
    let document_xml = read_zip_text(bytes, "word/document.xml")?
        .ok_or_else(|| AppError::Parser("DOCX archive is missing word/document.xml".to_string()))?;
    let numbering = read_zip_text(bytes, "word/numbering.xml")?
        .map(|xml| parse_numbering(&xml))
        .unwrap_or_default();

    let mut reader = Reader::from_str(&document_xml);
    reader.config_mut().trim_text(false);

    let mut blocks: Vec<String> = Vec::new();
    let mut table_rows: Vec<Vec<String>> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_cell = String::new();
    let mut paragraph_text = String::new();
    let mut paragraph_style: Option<String> = None;
    let mut paragraph_num_id: Option<String> = None;
    let mut in_text = false;
    let mut in_table = false;
    let mut in_cell = false;
    let mut page_breaks: u32 = 0;
    let mut ignored_depth = 0usize;

    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => {
                let tag = local_name(element.name().as_ref());
                match tag.as_str() {
                    "instrText" | "delText" | "fldSimple" | "pict" | "drawing" => {
                        ignored_depth += 1;
                    }
                    "tbl" if ignored_depth == 0 => {
                        in_table = true;
                        table_rows.clear();
                    }
                    "tr" if ignored_depth == 0 && in_table => {
                        current_row.clear();
                    }
                    "tc" if ignored_depth == 0 && in_table => {
                        in_cell = true;
                        current_cell.clear();
                    }
                    "p" if ignored_depth == 0 => {
                        paragraph_text.clear();
                        paragraph_style = None;
                        paragraph_num_id = None;
                    }
                    "pStyle" if ignored_depth == 0 => {
                        paragraph_style = attr_value(&element, "val");
                    }
                    "numId" if ignored_depth == 0 => {
                        paragraph_num_id = attr_value(&element, "val");
                    }
                    "t" if ignored_depth == 0 => {
                        in_text = true;
                    }
                    "tab" if ignored_depth == 0 => {
                        if in_cell {
                            current_cell.push('\t');
                        } else {
                            paragraph_text.push('\t');
                        }
                    }
                    "br" if ignored_depth == 0 => {
                        let kind = attr_value(&element, "type").unwrap_or_default();
                        if kind == "page" {
                            page_breaks = page_breaks.saturating_add(1);
                            blocks.push("<!-- page break -->".to_string());
                        } else {
                            paragraph_text.push('\n');
                        }
                    }
                    "cr" if ignored_depth == 0 => {
                        paragraph_text.push('\n');
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(element)) => {
                let tag = local_name(element.name().as_ref());
                if ignored_depth > 0 {
                    continue;
                }
                match tag.as_str() {
                    "pStyle" => paragraph_style = attr_value(&element, "val"),
                    "numId" => paragraph_num_id = attr_value(&element, "val"),
                    "tab" => {
                        if in_cell {
                            current_cell.push('\t');
                        } else {
                            paragraph_text.push('\t');
                        }
                    }
                    "br" => {
                        let kind = attr_value(&element, "type").unwrap_or_default();
                        if kind == "page" {
                            page_breaks = page_breaks.saturating_add(1);
                            blocks.push("<!-- page break -->".to_string());
                        } else {
                            paragraph_text.push('\n');
                        }
                    }
                    "cr" => paragraph_text.push('\n'),
                    "t" => {}
                    _ => {}
                }
            }
            Ok(Event::Text(text)) => {
                if in_text && ignored_depth == 0 {
                    let raw = text.as_ref().to_string();
                    let unescaped = quick_xml::escape::unescape(&raw)
                        .map(|value| value.into_owned())
                        .unwrap_or_else(|_| raw.to_string());
                    if in_cell {
                        current_cell.push_str(&unescaped);
                    } else {
                        paragraph_text.push_str(&unescaped);
                    }
                }
            }
            Ok(Event::CData(data)) => {
                if in_text && ignored_depth == 0 {
                    let raw = data.as_ref().to_string();
                    if in_cell {
                        current_cell.push_str(&raw);
                    } else {
                        paragraph_text.push_str(&raw);
                    }
                }
            }
            Ok(Event::End(element)) => {
                let tag = local_name(element.name().as_ref());
                match tag.as_str() {
                    "instrText" | "delText" | "fldSimple" | "pict" | "drawing" => {
                        ignored_depth = ignored_depth.saturating_sub(1);
                    }
                    "t" => in_text = false,
                    "p" if ignored_depth == 0 => {
                        let text = paragraph_text.trim().to_string();
                        if in_cell {
                            if !text.is_empty() {
                                if !current_cell.trim().is_empty() {
                                    current_cell.push('\n');
                                }
                                current_cell.push_str(&text);
                            }
                        } else if !text.is_empty() {
                            let formatted = if let Some(style) = paragraph_style.as_deref() {
                                if let Some(level) = heading_level(style) {
                                    format!("{} {}", "#".repeat(level), text)
                                } else if style.to_ascii_lowercase().contains("quote") {
                                    format!("> {text}")
                                } else if let Some(num_id) = paragraph_num_id.as_deref() {
                                    format!("{}{}", list_marker(num_id, &numbering), text)
                                } else {
                                    text
                                }
                            } else if let Some(num_id) = paragraph_num_id.as_deref() {
                                format!("{}{}", list_marker(num_id, &numbering), text)
                            } else {
                                text
                            };
                            if let Some(previous) = blocks.last_mut() {
                                let is_list = formatted.starts_with("- ") || formatted.starts_with("1. ");
                                let previous_is_list = previous.starts_with("- ") || previous.starts_with("1. ");
                                if is_list && previous_is_list {
                                    previous.push('\n');
                                    previous.push_str(&formatted);
                                    paragraph_text.clear();
                                    continue;
                                }
                            }
                            blocks.push(formatted);
                        }
                        paragraph_text.clear();
                        paragraph_style = None;
                        paragraph_num_id = None;
                    }
                    "tc" if ignored_depth == 0 && in_cell => {
                        current_row.push(current_cell.trim().to_string());
                        current_cell.clear();
                        in_cell = false;
                    }
                    "tr" if ignored_depth == 0 && in_table => {
                        if !current_row.is_empty() {
                            table_rows.push(std::mem::take(&mut current_row));
                        }
                    }
                    "tbl" if ignored_depth == 0 && in_table => {
                        if let Some(table) = render_table(&table_rows) {
                            blocks.push(table);
                        }
                        table_rows.clear();
                        in_table = false;
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(AppError::Parser(format!(
                    "failed to parse word/document.xml: {error}"
                )));
            }
            _ => {}
        }
        buffer.clear();
    }

    let app_xml = read_zip_text(bytes, "docProps/app.xml")?.unwrap_or_default();
    let pages_from_props = extract_metadata(&app_xml, "Pages")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    let computed_pages = if pages_from_props > 0 {
        pages_from_props
    } else {
        page_breaks.saturating_add(1).max(1)
    };

    let core_xml = read_zip_text(bytes, "docProps/core.xml")?.unwrap_or_default();
    let title = extract_metadata(&core_xml, "dc:title");
    let author = extract_metadata(&core_xml, "dc:creator");
    let created_at = extract_metadata(&core_xml, "dcterms:created").map(|value| normalize_timestamp(&value));
    let modified_at = extract_metadata(&core_xml, "dcterms:modified").map(|value| normalize_timestamp(&value));

    let markdown = blocks
        .iter()
        .filter(|block| !block.trim().is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("\n\n");

    Ok(DocxExtraction {
        markdown: markdown.trim().to_string(),
        page_count: computed_pages,
        title,
        author,
        created_at,
        modified_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn build_docx(document_xml: &str, app_xml: &str) -> Result<Vec<u8>, AppError> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options = SimpleFileOptions::default();
            writer
                .start_file("word/document.xml", options)
                .map_err(|error| AppError::Parser(error.to_string()))?;
            writer
                .write_all(document_xml.as_bytes())
                .map_err(|error| AppError::Parser(error.to_string()))?;
            writer
                .start_file("docProps/app.xml", options)
                .map_err(|error| AppError::Parser(error.to_string()))?;
            writer
                .write_all(app_xml.as_bytes())
                .map_err(|error| AppError::Parser(error.to_string()))?;
            writer
                .finish()
                .map_err(|error| AppError::Parser(error.to_string()))?;
        }
        Ok(cursor.into_inner())
    }

    #[test]
    fn extracts_headings_lists_tables_and_pages() -> Result<(), AppError> {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Акт проверки</w:t></w:r></w:p>
    <w:p><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Пункт первый</w:t></w:r></w:p>
    <w:tbl>
      <w:tr><w:tc><w:p><w:r><w:t>Показатель</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Значение</w:t></w:r></w:p></w:tc></w:tr>
      <w:tr><w:tc><w:p><w:r><w:t>Выброс</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>12 мг</w:t></w:r></w:p></w:tc></w:tr>
    </w:tbl>
    <w:p><w:r><w:t>Строка</w:t></w:r><w:br w:type="page"/></w:p>
  </w:body>
</w:document>"#;
        let app = r#"<Properties><Pages>3</Pages></Properties>"#;
        let bytes = build_docx(xml, app)?;
        let extraction = extract_docx(&bytes)?;
        assert!(extraction.markdown.contains("# Акт проверки"));
        assert!(extraction.markdown.contains("- Пункт первый"));
        assert!(extraction.markdown.contains("| Показатель | Значение |"));
        assert!(extraction.markdown.contains("| Выброс | 12 мг |"));
        assert_eq!(extraction.page_count, 3);
        Ok(())
    }

    #[test]
    fn counts_explicit_page_breaks_without_app_props() -> Result<(), AppError> {
        let xml = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
            <w:p><w:r><w:t>One</w:t></w:r></w:p>
            <w:p><w:r><w:br w:type="page"/></w:r></w:p>
            <w:p><w:r><w:t>Two</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let bytes = build_docx(xml, "")?;
        let extraction = extract_docx(&bytes)?;
        assert_eq!(extraction.page_count, 2);
        Ok(())
    }
}
