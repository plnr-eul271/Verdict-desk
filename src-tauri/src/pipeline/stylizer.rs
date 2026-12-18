use std::sync::OnceLock;

use regex::Regex;

use crate::models::TemplateHit;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedToken {
    pub placeholder: String,
    pub original: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedText {
    pub locked: String,
    pub tokens: Vec<LockedToken>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RhythmStats {
    pub sentence_count: usize,
    pub average_words: f64,
    pub burstiness: f64,
    pub shortest_sentence_words: usize,
    pub longest_sentence_words: usize,
}

fn compiled_filler_replacements() -> &'static Vec<(Regex, &'static str)> {
    static REPLACEMENTS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    REPLACEMENTS.get_or_init(|| {
        let patterns: Vec<(&str, &str)> = vec![
            (r"(?i)\bстоит\s+отметить,?\s+что\s+", ""),
            (r"(?i)\bследует\s+отметить,?\s+что\s+", ""),
            (r"(?i)\bнеобходимо\s+отметить,?\s+что\s+", ""),
            (r"(?i)\bважно\s+отметить,?\s+что\s+", ""),
            (r"(?i)\bрезюмируя\s+вышесказанное,?\s*", ""),
            (r"(?i)\bв\s+заключение,?\s*", ""),
            (r"(?i)\bтаким\s+образом,?\s*", ""),
            (r"(?i)\bв\s+современном\s+мире,?\s*", ""),
            (r"(?i)\bбезусловно,?\s*", ""),
            (r"(?i)\bнесомненно,?\s*", ""),
            (r"(?i)\bданный\s+документ\s+свидетельствует\s+о\s+том,?\s+что\s+", ""),
            (r"(?i)\bit\s+is\s+worth\s+noting\s+that\s+", ""),
            (r"(?i)\bit\s+should\s+be\s+noted\s+that\s+", ""),
            (r"(?i)\bin\s+conclusion,?\s*", ""),
            (r"(?i)\bto\s+summarize,?\s*", ""),
            (r"(?i)\bdelve\s+into\s+", "consider "),
            (r"(?i)\btapestry\s+of\s+", "set of "),
        ];
        patterns
            .into_iter()
            .filter_map(|(pattern, replacement)| {
                Regex::new(pattern)
                    .ok()
                    .map(|regex| (regex, replacement))
            })
            .collect()
    })
}

fn limit_em_dashes(text: &str, max_dashes: usize) -> String {
    let collapsed = {
        static MULTI_DASH: OnceLock<Option<Regex>> = OnceLock::new();
        let adjacent = match MULTI_DASH.get_or_init(|| Regex::new(r"[—–-]{2,}").ok()) {
            Some(regex) => regex.replace_all(text, "—").into_owned(),
            None => text.to_string(),
        };
        static REPEATED_DASH: OnceLock<Option<Regex>> = OnceLock::new();
        match REPEATED_DASH.get_or_init(|| Regex::new(r"[—–](?:\s*[—–])+").ok()) {
            Some(regex) => regex.replace_all(&adjacent, "—").into_owned(),
            None => adjacent,
        }
    };
    let mut seen = 0usize;
    let mut output = String::with_capacity(collapsed.len());
    for character in collapsed.chars() {
        if character == '—' || character == '–' {
            seen += 1;
            if seen <= max_dashes {
                output.push(character);
            } else {
                output.push(',');
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn coalesce_bullet_lists(text: &str) -> String {
    let mut output_lines: Vec<String> = Vec::new();
    let mut bullets: Vec<String> = Vec::new();

    let flush = |bullets: &mut Vec<String>, output_lines: &mut Vec<String>| {
        if bullets.is_empty() {
            return;
        }
        if bullets.len() >= 2 {
            let joined = bullets
                .iter()
                .map(|item| item.trim().trim_end_matches(['.', ';']).to_string())
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join("; ");
            if !joined.is_empty() {
                output_lines.push(format!("{joined}."));
            }
        } else if let Some(single) = bullets.first() {
            if !single.trim().is_empty() {
                output_lines.push(single.clone());
            }
        }
        bullets.clear();
    };

    for line in text.lines() {
        let trimmed = line.trim_start();
        let bullet_body = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "));
        if let Some(body) = bullet_body {
            bullets.push(body.trim().to_string());
        } else {
            flush(&mut bullets, &mut output_lines);
            output_lines.push(line.to_string());
        }
    }
    flush(&mut bullets, &mut output_lines);
    output_lines.join("\n")
}

pub fn deterministic_stylize(text: &str) -> String {
    let mut result = text.to_string();
    for (regex, replacement) in compiled_filler_replacements() {
        result = regex.replace_all(&result, *replacement).into_owned();
    }
    result = limit_em_dashes(&result, 3);
    result = coalesce_bullet_lists(&result);
    let mut cleaned_lines: Vec<String> = result
        .lines()
        .map(|line| line.trim_end().to_string())
        .collect();
    while cleaned_lines
        .last()
        .map(|line| line.trim().is_empty())
        .unwrap_or(false)
    {
        cleaned_lines.pop();
    }
    let joined = cleaned_lines.join("\n");
    static EXTRA_SPACE: OnceLock<Option<Regex>> = OnceLock::new();
    let normalized = match EXTRA_SPACE.get_or_init(|| Regex::new(r"[ \t]{2,}").ok()) {
        Some(regex) => regex.replace_all(&joined, " ").into_owned(),
        None => joined,
    };
    normalized.trim().to_string()
}

fn lock_patterns() -> &'static Vec<Regex> {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let raw_patterns = [
            r"\[[A-Z][A-Z0-9_]*_\d+\]",
            r"\b\d{1,2}\.\d{1,2}\.\d{4}\b",
            r"\b\d{4}-\d{2}-\d{2}\b",
            r"(?i)\b\d{1,2}\s+(?:января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря)\s+\d{4}\b",
            r"(?i)(?:стать[яи]|ст\.|article|art\.|§)\s*\d+(?:\.\d+)*(?:\s*(?:[А-ЯЁA-Z][а-яёa-z]+|\d+\s*-\s*(?:ФЗ|FZ)))?",
            r"(?i)\b\d+(?:\.\d+)?\s*-\s*(?:ФЗ|FZ)\b",
            r"(?i)(?:\d{1,3}(?:[ \u00A0]\d{3})+|\d+)(?:[.,]\d{1,2})?\s*(?:руб(?:\.|лей|ля|ль)?|₽|rub)",
            r"(?i)(?:протокол[а-яё]*|дело|акт|постановлени[ея]|предписани[ея]|№)\s*(?:№\s*)?[A-Za-zА-Яа-яЁё0-9][A-Za-zА-Яа-яЁё0-9\-/]*\d[A-Za-zА-Яа-яЁё0-9\-/]*",
            r"«[^»]{8,}»",
            r#""[^"]{8,}""#,
        ];
        raw_patterns
            .iter()
            .filter_map(|pattern| Regex::new(pattern).ok())
            .collect()
    })
}

pub fn lock_legal_facts(text: &str) -> LockedText {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for regex in lock_patterns() {
        for found in regex.find_iter(text) {
            if found.end() > found.start() {
                ranges.push((found.start(), found.end()));
            }
        }
    }
    ranges.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| right.1.cmp(&left.1))
    });
    let mut selected: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        if let Some(last) = selected.last() {
            if start < last.1 {
                if end > last.1 {
                    if let Some(last_mut) = selected.last_mut() {
                        if start == last_mut.0 {
                            *last_mut = (start, end);
                        }
                    }
                }
                continue;
            }
        }
        selected.push((start, end));
    }

    let mut locked = String::with_capacity(text.len());
    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    for (start, end) in selected {
        if start < cursor {
            continue;
        }
        locked.push_str(&text[cursor..start]);
        let placeholder = format!("[[LOCK_{}]]", tokens.len() + 1);
        locked.push_str(&placeholder);
        tokens.push(LockedToken {
            placeholder,
            original: text[start..end].to_string(),
        });
        cursor = end;
    }
    locked.push_str(&text[cursor..]);
    LockedText { locked, tokens }
}

fn count_occurrences(haystack: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    haystack.matches(needle).count()
}

pub fn unlock_locked_text(
    styled: &str,
    original_locked: &str,
    tokens: &[LockedToken],
) -> Option<String> {
    let mut placeholder_set: Vec<&str> = tokens.iter().map(|token| token.placeholder.as_str()).collect();
    placeholder_set.sort_unstable();
    placeholder_set.dedup();

    for token in tokens {
        let expected = count_occurrences(original_locked, &token.placeholder);
        let actual = count_occurrences(styled, &token.placeholder);
        if expected == 0 || actual != expected {
            return None;
        }
    }

    static LOCK_MARKER: OnceLock<Option<Regex>> = OnceLock::new();
    if let Some(regex) = LOCK_MARKER.get_or_init(|| Regex::new(r"\[\[LOCK_\d+\]\]").ok()) {
        for found in regex.find_iter(styled) {
            if !placeholder_set.contains(&found.as_str()) {
                return None;
            }
        }
    }

    let mut restored = styled.to_string();
    for token in tokens {
        restored = restored.replace(&token.placeholder, &token.original);
    }
    Some(restored)
}

pub fn analyze_rhythm(text: &str) -> RhythmStats {
    let mut lengths: Vec<usize> = Vec::new();
    let mut current_words = 0usize;
    for raw_token in text.split_whitespace() {
        let clean = raw_token.trim_matches(|character: char| {
            character.is_ascii_punctuation() || matches!(character, '—' | '–' | '«' | '»')
        });
        if !clean.is_empty() {
            current_words += 1;
        }
        let ends_sentence = raw_token.ends_with('.')
            || raw_token.ends_with('!')
            || raw_token.ends_with('?')
            || raw_token.ends_with('…');
        if ends_sentence && current_words > 0 {
            lengths.push(current_words);
            current_words = 0;
        }
    }
    if current_words > 0 {
        lengths.push(current_words);
    }
    if lengths.is_empty() {
        return RhythmStats {
            sentence_count: 0,
            average_words: 0.0,
            burstiness: 0.0,
            shortest_sentence_words: 0,
            longest_sentence_words: 0,
        };
    }
    let count = lengths.len();
    let sum: usize = lengths.iter().sum();
    let average = sum as f64 / count as f64;
    let variance = lengths
        .iter()
        .map(|length| {
            let diff = *length as f64 - average;
            diff * diff
        })
        .sum::<f64>()
        / count as f64;
    let std_dev = variance.sqrt();
    let burstiness = if average > 0.0 { std_dev / average } else { 0.0 };
    let shortest = lengths.iter().copied().min().unwrap_or(0);
    let longest = lengths.iter().copied().max().unwrap_or(0);
    RhythmStats {
        sentence_count: count,
        average_words: average,
        burstiness,
        shortest_sentence_words: shortest,
        longest_sentence_words: longest,
    }
}

pub fn reference_rhythm_summary(templates: &[TemplateHit]) -> String {
    let selected: Vec<&TemplateHit> = templates.iter().take(2).collect();
    if selected.is_empty() {
        return "No Base #2 reference letters were retrieved. Use measured official Russian prose with varied sentence length.".to_string();
    }
    let mut lines = Vec::new();
    for template in selected {
        let stats = analyze_rhythm(&template.example_md);
        lines.push(format!(
            "- \"{}\" ({}, {}): avg {:.1} words/sentence, burstiness {:.2}, range {}-{} words",
            template.name,
            template.category,
            template.template_id,
            stats.average_words,
            stats.burstiness,
            stats.shortest_sentence_words,
            stats.longest_sentence_words
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_filter_strips_cliches_and_merges_bullets() {
        let input = "Стоит отметить, что заявитель нарушил правила — — — требования. Резюмируя вышесказанное, просим принять меры.\n\n- Первый пункт.\n- Второй пункт.";
        let output = deterministic_stylize(input);
        assert!(!output.to_lowercase().contains("стоит отметить"));
        assert!(!output.to_lowercase().contains("резюмируя"));
        assert!(!output.contains("— —"));
        assert!(output.contains("Первый пункт; Второй пункт."));
    }

    #[test]
    fn legal_facts_roundtrip_through_locks() {
        let source = "Протокол № 12-34/2025 от 12.05.2025. Штраф 50 000 руб., ст. 8.2 КоАП ППП, [INN_1].";
        let locked = lock_legal_facts(source);
        assert!(!locked.locked.contains("12.05.2025"));
        assert!(locked.locked.contains("[[LOCK_1]]"));
        assert!(locked.tokens.len() >= 5);
        let restored = unlock_locked_text(&locked.locked, &locked.locked, &locked.tokens)
            .expect("locked text should restore");
        assert_eq!(restored, source);

        let corrupted = locked.locked.replace("[[LOCK_1]]", "[LOCK_1]");
        assert!(unlock_locked_text(&corrupted, &locked.locked, &locked.tokens).is_none());
    }

    #[test]
    fn rhythm_analysis_measures_burstiness() {
        let stats = analyze_rhythm("Коротко. Это предложение содержит значительно больше слов для проверки.");
        assert_eq!(stats.sentence_count, 2);
        assert!(stats.burstiness > 0.0);
        assert_eq!(stats.shortest_sentence_words, 1);
        assert!(stats.longest_sentence_words >= 8);
    }
}
