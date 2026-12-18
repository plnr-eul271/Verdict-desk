use std::collections::HashSet;
use std::sync::OnceLock;

use chrono::NaiveDate;
use regex::Regex;

use crate::models::{FactCheckIssue, FactCheckResult};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactExtraction {
    pub dates: HashSet<String>,
    pub numbers: HashSet<String>,
    pub money: HashSet<String>,
    pub case_ids: HashSet<String>,
    pub pii_tokens: HashSet<String>,
    pub citations: HashSet<String>,
}

fn date_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            Regex::new(
                r"(?i)\b(?:\d{1,2}\.\d{1,2}\.\d{4}|\d{4}-\d{2}-\d{2}|\d{1,2}\s+(?:января|февраля|марта|апреля|мая|июня|июля|августа|сентября|октября|ноября|декабря)\s+\d{4})\b",
            )
            .ok()
        })
        .as_ref()
}

fn pii_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"\[[A-Z][A-Z0-9_]*_\d+\]").ok())
        .as_ref()
}

fn money_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            Regex::new(
                r"(?i)(\d{1,3}(?:[ \u00A0]\d{3})+|\d+)(?:[.,](\d{1,2}))?\s*(?:руб(?:\.|лей|ля|ль)?|₽|rub)",
            )
            .ok()
        })
        .as_ref()
}

fn case_id_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            Regex::new(
                r"(?i)(?:протокол[а-яё]*|дело|акт|постановлени[ея]|предписани[ея]|№)\s*(?:№\s*)?([A-Za-zА-Яа-яЁё0-9][A-Za-zА-Яа-яЁё0-9\-/]*\d[A-Za-zА-Яа-яЁё0-9\-/]*)",
            )
            .ok()
        })
        .as_ref()
}

fn law_id_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"(?i)\b\d+(?:\.\d+)?\s*-\s*(?:ФЗ|FZ)\b").ok())
        .as_ref()
}

fn article_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| {
            Regex::new(r"(?i)(?:стать[яи]|ст\.|article|art\.|§)\s*\d+(?:\.\d+)*").ok()
        })
        .as_ref()
}

fn plain_number_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"\b\d{2,}(?:[.,]\d+)?\b").ok())
        .as_ref()
}

fn chunk_anchor_regex() -> Option<&'static Regex> {
    static REGEX: OnceLock<Option<Regex>> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"\[ref:([A-Za-z0-9_\-]+)\]").ok())
        .as_ref()
}

fn month_number(month: &str) -> Option<u32> {
    match month.to_lowercase().as_str() {
        "января" => Some(1),
        "февраля" => Some(2),
        "марта" => Some(3),
        "апреля" => Some(4),
        "мая" => Some(5),
        "июня" => Some(6),
        "июля" => Some(7),
        "августа" => Some(8),
        "сентября" => Some(9),
        "октября" => Some(10),
        "ноября" => Some(11),
        "декабря" => Some(12),
        _ => None,
    }
}

pub fn normalize_date_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%d.%m.%Y") {
        return Some(date.format("%Y-%m-%d").to_string());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(date.format("%Y-%m-%d").to_string());
    }
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() == 3 {
        let day = parts.first()?.parse::<u32>().ok()?;
        let month = month_number(parts.get(1)?)?;
        let year = parts.get(2)?.parse::<i32>().ok()?;
        return NaiveDate::from_ymd_opt(year, month, day)
            .map(|date| date.format("%Y-%m-%d").to_string());
    }
    None
}

fn normalize_money_amount(integer_part: &str, fraction: Option<&str>) -> String {
    let integer: String = integer_part
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect();
    match fraction {
        Some(value) if !value.is_empty() => format!("{integer}.{value}"),
        _ => integer,
    }
}

fn normalize_number_token(raw: &str) -> String {
    raw.replace(',', ".")
}

fn citation_keys_from_match(raw: &str) -> Vec<String> {
    let lowered = raw.to_lowercase().replace('ё', "е");
    if lowered.contains("фз") || lowered.contains("fz") {
        if let Some(regex) = law_id_regex() {
            let mut keys = Vec::new();
            for found in regex.find_iter(raw) {
                let digits: String = found
                    .as_str()
                    .chars()
                    .take_while(|character| character.is_ascii_digit() || *character == '.')
                    .collect();
                if !digits.is_empty() {
                    keys.push(format!("{digits}-фз"));
                }
            }
            if !keys.is_empty() {
                return keys;
            }
        }
    }
    if let Some(regex) = article_regex() {
        if let Some(found) = regex.find(raw) {
            let number = plain_number_regex()
                .and_then(|pattern| {
                    pattern
                        .find(found.as_str())
                        .map(|item| item.as_str().to_string())
                })
                .or_else(|| {
                    Regex::new(r"\d+(?:\.\d+)*")
                        .ok()
                        .and_then(|re| re.find(found.as_str()).map(|m| m.as_str().to_string()))
                });
            if let Some(number) = number {
                return vec![normalize_number_token(&number)];
            }
        }
    }
    Vec::new()
}

fn overlaps(span: (usize, usize), exclusions: &[(usize, usize)]) -> bool {
    exclusions
        .iter()
        .any(|excluded| span.0 < excluded.1 && span.1 > excluded.0)
}

pub fn extract_facts(text: &str) -> FactExtraction {
    let mut facts = FactExtraction::default();
    let mut exclusions: Vec<(usize, usize)> = Vec::new();

    if let Some(regex) = date_regex() {
        for found in regex.find_iter(text) {
            if let Some(normalized) = normalize_date_token(found.as_str()) {
                facts.dates.insert(normalized);
            }
            exclusions.push((found.start(), found.end()));
        }
    }

    if let Some(regex) = pii_regex() {
        for found in regex.find_iter(text) {
            facts.pii_tokens.insert(found.as_str().to_string());
            exclusions.push((found.start(), found.end()));
        }
    }

    if let Some(regex) = money_regex() {
        for captures in regex.captures_iter(text) {
            let Some(whole) = captures.get(0) else {
                continue;
            };
            let Some(integer) = captures.get(1) else {
                continue;
            };
            let fraction = captures.get(2).map(|item| item.as_str());
            let normalized = normalize_money_amount(integer.as_str(), fraction);
            facts.money.insert(normalized.clone());
            facts.numbers.insert(normalized);
            exclusions.push((whole.start(), whole.end()));
        }
    }

    if let Some(regex) = case_id_regex() {
        for captures in regex.captures_iter(text) {
            let Some(whole) = captures.get(0) else {
                continue;
            };
            if let Some(identifier) = captures.get(1) {
                facts
                    .case_ids
                    .insert(identifier.as_str().trim().to_lowercase());
            }
            exclusions.push((whole.start(), whole.end()));
        }
    }

    if let Some(regex) = law_id_regex() {
        for found in regex.find_iter(text) {
            for key in citation_keys_from_match(found.as_str()) {
                facts.citations.insert(key);
            }
            exclusions.push((found.start(), found.end()));
        }
    }

    if let Some(regex) = article_regex() {
        for found in regex.find_iter(text) {
            for key in citation_keys_from_match(found.as_str()) {
                facts.citations.insert(key);
            }
            exclusions.push((found.start(), found.end()));
        }
    }

    if let Some(regex) = plain_number_regex() {
        for found in regex.find_iter(text) {
            let span = (found.start(), found.end());
            if overlaps(span, &exclusions) {
                continue;
            }
            facts
                .numbers
                .insert(normalize_number_token(found.as_str()));
        }
    }

    facts
}

fn issue(
    issues: &mut Vec<FactCheckIssue>,
    code: &str,
    severity: &str,
    message: String,
    detail: String,
) {
    issues.push(FactCheckIssue {
        code: code.to_string(),
        severity: severity.to_string(),
        message,
        detail,
    });
}

pub fn check_draft_facts(
    source: &str,
    draft: &str,
    reference_texts: &[String],
    extra_allowed_text: Option<&str>,
    retrieved_citation_ids: &[String],
) -> FactCheckResult {
    let source_facts = extract_facts(source);
    let draft_facts = extract_facts(draft);
    let mut reference_facts = FactExtraction::default();
    for reference in reference_texts {
        let extracted = extract_facts(reference);
        reference_facts.dates.extend(extracted.dates);
        reference_facts.numbers.extend(extracted.numbers);
        reference_facts.money.extend(extracted.money);
        reference_facts.case_ids.extend(extracted.case_ids);
        reference_facts.pii_tokens.extend(extracted.pii_tokens);
        reference_facts.citations.extend(extracted.citations);
    }
    if let Some(extra) = extra_allowed_text {
        let extracted = extract_facts(extra);
        reference_facts.dates.extend(extracted.dates);
        reference_facts.numbers.extend(extracted.numbers);
        reference_facts.money.extend(extracted.money);
        reference_facts.case_ids.extend(extracted.case_ids);
        reference_facts.pii_tokens.extend(extracted.pii_tokens);
        reference_facts.citations.extend(extracted.citations);
    }

    let mut issues: Vec<FactCheckIssue> = Vec::new();
    let draft_lower = draft.to_lowercase();

    for date in &source_facts.dates {
        if !draft_facts.dates.contains(date) {
            issue(
                &mut issues,
                "missing_source_date",
                "critical",
                format!("Draft is missing a source date: {date}"),
                date.clone(),
            );
        }
    }
    for case_id in &source_facts.case_ids {
        if !draft_lower.contains(case_id) {
            issue(
                &mut issues,
                "missing_case_id",
                "critical",
                format!("Draft is missing a source case/protocol identifier: {case_id}"),
                case_id.clone(),
            );
        }
    }
    for token in &source_facts.pii_tokens {
        if !draft.contains(token) {
            issue(
                &mut issues,
                "missing_pii_token",
                "critical",
                format!("Draft is missing a PII placeholder from the source: {token}"),
                token.clone(),
            );
        }
    }
    for amount in &source_facts.money {
        if !draft_facts.numbers.contains(amount) {
            issue(
                &mut issues,
                "missing_source_amount",
                "critical",
                format!("Draft is missing a source monetary amount: {amount}"),
                amount.clone(),
            );
        }
    }

    for date in &draft_facts.dates {
        if !source_facts.dates.contains(date) && !reference_facts.dates.contains(date) {
            issue(
                &mut issues,
                "fabricated_date",
                "critical",
                format!("Draft contains a date not present in the source or retrieved laws: {date}"),
                date.clone(),
            );
        }
    }
    for number in &draft_facts.numbers {
        if !source_facts.numbers.contains(number)
            && !reference_facts.numbers.contains(number)
            && !source_facts.money.contains(number)
            && !reference_facts.money.contains(number)
        {
            issue(
                &mut issues,
                "fabricated_number",
                "critical",
                format!("Draft contains a number/amount not present in the source or retrieved laws: {number}"),
                number.clone(),
            );
        }
    }
    for citation in &draft_facts.citations {
        if !source_facts.citations.contains(citation)
            && !reference_facts.citations.contains(citation)
        {
            issue(
                &mut issues,
                "fabricated_citation",
                "critical",
                format!("Draft cites a statute/article not present in the source or retrieved Base #1: {citation}"),
                citation.clone(),
            );
        }
    }
    for token in &draft_facts.pii_tokens {
        if !source_facts.pii_tokens.contains(token) && !reference_facts.pii_tokens.contains(token) {
            issue(
                &mut issues,
                "unknown_pii_token",
                "critical",
                format!("Draft contains an unknown PII placeholder: {token}"),
                token.clone(),
            );
        }
    }

    if let Some(regex) = chunk_anchor_regex() {
        let allowed: HashSet<&str> = retrieved_citation_ids.iter().map(String::as_str).collect();
        for captures in regex.captures_iter(draft) {
            let Some(anchor) = captures.get(1) else {
                continue;
            };
            let id = anchor.as_str();
            if !allowed.contains(id) {
                issue(
                    &mut issues,
                    "unknown_chunk_citation",
                    "critical",
                    format!("Draft references an unknown RAG chunk citation: [ref:{id}]"),
                    id.to_string(),
                );
            }
        }
    }

    let checked_facts = source_facts.dates.len()
        + source_facts.case_ids.len()
        + source_facts.money.len()
        + source_facts.pii_tokens.len()
        + draft_facts.dates.len()
        + draft_facts.numbers.len()
        + draft_facts.citations.len();

    let critical_errors: Vec<String> = issues
        .iter()
        .filter(|item| item.severity == "critical")
        .map(|item| item.message.clone())
        .collect();

    FactCheckResult {
        passed: critical_errors.is_empty(),
        checked_facts,
        critical_errors,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "Протокол № 12-34/2025 от 12.05.2025. Назначен штраф 50 000 руб. по ст. 8.2 КоАП РФ в отношении [ORG_1], ИНН [INN_1].";

    #[test]
    fn passes_when_draft_preserves_all_source_facts() {
        let draft = "По протоколу № 12-34/2025 от 12.05.2025 и ст. 8.2 КоАП РФ штраф 50 000 руб. для [ORG_1] (ИНН [INN_1]) обоснован [ref:chunk-1].";
        let references = vec!["Статья 8.2 КоАП РФ. Несоблюдение требований.".to_string()];
        let result = check_draft_facts(SOURCE, draft, &references, None, &["chunk-1".to_string()]);
        assert!(result.passed, "unexpected errors: {:?}", result.critical_errors);
        assert!(result.checked_facts > 0);
    }

    #[test]
    fn catches_fabricated_date_number_and_article() {
        let draft = "Протокол № 12-34/2025 от 13.05.2025. Штраф 500 000 руб. по ст. 8.21 КоАП РФ для [ORG_1], ИНН [INN_1].";
        let references = vec!["Статья 8.2 КоАП РФ. Несоблюдение требований.".to_string()];
        let result = check_draft_facts(SOURCE, draft, &references, None, &[]);
        assert!(!result.passed);
        let codes: HashSet<&str> = result
            .issues
            .iter()
            .map(|item| item.code.as_str())
            .collect();
        assert!(codes.contains("fabricated_date"), "codes: {codes:?}");
        assert!(codes.contains("fabricated_number"), "codes: {codes:?}");
        assert!(codes.contains("fabricated_citation"), "codes: {codes:?}");
        assert!(codes.contains("missing_source_date") || !codes.contains("fabricated_date"));
    }

    #[test]
    fn catches_missing_protocol_and_pii_placeholder() {
        let draft = "Штраф 50 000 руб. по ст. 8.2 КоАП РФ.";
        let result = check_draft_facts(SOURCE, draft, &[], None, &[]);
        assert!(!result.passed);
        let codes: HashSet<&str> = result.issues.iter().map(|item| item.code.as_str()).collect();
        assert!(codes.contains("missing_case_id"));
        assert!(codes.contains("missing_pii_token"));
        assert!(codes.contains("missing_source_date"));
    }

    #[test]
    fn normalizes_russian_textual_dates() {
        assert_eq!(
            normalize_date_token("12 мая 2025").as_deref(),
            Some("2025-05-12")
        );
        assert_eq!(
            normalize_date_token("01.02.2025").as_deref(),
            Some("2025-02-01")
        );
    }
}
