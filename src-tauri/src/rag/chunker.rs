#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegalChunkDraft {
    pub article_ref: Option<String>,
    pub content: String,
}

fn is_heading(paragraph: &str) -> bool {
    let trimmed = paragraph.trim_start();
    trimmed.starts_with("Статья ")
        || trimmed.starts_with("Статья\t")
        || trimmed.starts_with("Article ")
        || trimmed.starts_with("Глава ")
        || trimmed.starts_with("Раздел ")
        || trimmed.starts_with("§")
        || trimmed.starts_with("Часть ")
        || trimmed.starts_with("Пункт ")
        || trimmed.starts_with("Clause ")
        || trimmed.starts_with("Part ")
        || trimmed.starts_with("Chapter ")
}

fn is_top_level_heading(paragraph: &str) -> bool {
    let trimmed = paragraph.trim_start();
    trimmed.starts_with("Статья ")
        || trimmed.starts_with("Статья\t")
        || trimmed.starts_with("Article ")
        || trimmed.starts_with("Глава ")
        || trimmed.starts_with("Раздел ")
        || trimmed.starts_with("§")
        || trimmed.starts_with("Chapter ")
}

fn extract_ref(paragraph: &str) -> Option<String> {
    let trimmed = paragraph.trim();
    if !is_heading(trimmed) {
        return None;
    }
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    let ref_text: String = first_line.chars().take(160).collect();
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

pub fn chunk_legal_text(markdown: &str, max_chars: usize) -> Vec<LegalChunkDraft> {
    let max_chars = max_chars.max(120);
    let mut chunks: Vec<LegalChunkDraft> = Vec::new();
    let mut current_ref: Option<String> = None;
    let mut buffer = String::new();

    let flush = |buffer: &mut String,
                 current_ref: &Option<String>,
                 chunks: &mut Vec<LegalChunkDraft>| {
        let trimmed = buffer.trim();
        if !trimmed.is_empty() {
            for piece in split_long_paragraph(trimmed, max_chars) {
                chunks.push(LegalChunkDraft {
                    article_ref: current_ref.clone(),
                    content: piece,
                });
            }
        }
        buffer.clear();
    };

    for paragraph in markdown.split("\n\n") {
        let trimmed = paragraph.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_heading(trimmed) {
            flush(&mut buffer, &current_ref, &mut chunks);
            if is_top_level_heading(trimmed) {
                current_ref = extract_ref(trimmed);
            } else if current_ref.is_none() {
                current_ref = extract_ref(trimmed);
            } else if let Some(ref base) = current_ref {
                if let Some(sub_ref) = extract_ref(trimmed) {
                    let short_sub: String = sub_ref.chars().take(60).collect();
                    current_ref = Some(format!("{base} / {short_sub}"));
                }
            } else {
                current_ref = extract_ref(trimmed);
            }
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
            chunks.push(LegalChunkDraft {
                article_ref: None,
                content: piece,
            });
        }
    }

    chunks
}

pub fn template_embedding_text(
    name: &str,
    category: &str,
    trigger_description: &str,
    example_md: &str,
) -> String {
    let example: String = example_md.chars().take(2_400).collect();
    format!(
        "{name}\n{category}\n{trigger_description}\n{example}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_legal_boundaries_and_tracks_parts() {
        let markdown = "# Закон\n\nСтатья 8.2. Требования\n\nЧасть 1. Общие положения\n\nТекст части один.\n\nСтатья 8.21. Ответственность\n\nТекст статьи два.";
        let chunks = chunk_legal_text(markdown, 500);
        assert!(chunks.len() >= 3);
        assert!(chunks
            .iter()
            .any(|chunk| chunk.article_ref.as_deref() == Some("Статья 8.2. Требования")));
        assert!(chunks
            .iter()
            .any(|chunk| chunk.article_ref.as_deref() == Some("Статья 8.21. Ответственность")));
        assert!(chunks
            .iter()
            .any(|chunk| chunk.content.contains("Часть 1")));
    }

    #[test]
    fn splits_long_paragraph_under_limit() {
        let long = "слово ".repeat(400);
        let chunks = chunk_legal_text(&long, 200);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|chunk| chunk.content.chars().count() <= 200));
    }
}
