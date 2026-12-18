use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::models::PiiMatch;

pub const RU_FIRST_NAMES: &[&str] = &[
    "александр", "алексей", "анатолий", "андрей", "антон", "аркадий", "арсений", "артем",
    "артём", "борис", "вадим", "валентин", "валерий", "василий", "виктор", "виталий",
    "владимир", "владислав", "вячеслав", "геннадий", "георгий", "глеб", "григорий", "даниил",
    "данила", "денис", "дмитрий", "евгений", "егор", "иван", "игнат", "игорь", "илья",
    "иннокентий", "кирилл", "константин", "лев", "леонид", "максим", "марк", "матвей",
    "михаил", "никита", "николай", "олег", "павел", "петр", "пётр", "роман", "ростислав",
    "руслан", "семен", "семён", "сергей", "станислав", "степан", "тимофей", "тимур",
    "федор", "фёдор", "филипп", "эдуард", "юрий", "яков", "ярослав",
    "александра", "алина", "алла", "анастасия", "анна", "антонина", "валентина", "валерия",
    "варвара", "василиса", "вера", "вероника", "виктория", "галина", "дарья", "диана",
    "евгения", "екатерина", "елена", "елизавета", "жанна", "зоя", "инна", "ирина",
    "карина", "кристина", "ксения", "лариса", "лидия", "любовь", "людмила", "маргарита",
    "марина", "мария", "надежда", "наталья", "нина", "оксана", "ольга", "полина",
    "светлана", "софья", "софия", "тамара", "татьяна", "ульяна", "юлия", "яна",
];

pub const RU_PATRONYMIC_SUFFIXES: &[&str] = &[
    "ович", "евич", "ич", "овна", "евна", "ична", "инична",
];

pub const LEGAL_ENTITY_PREFIXES: &[&str] = &[
    "ООО", "ОАО", "ЗАО", "ПАО", "АО", "ИП", "МУП", "ГУП", "ФГУП", "ФГБУ", "НКО", "ТСЖ", "СНТ",
];

pub const GOVERNMENT_WHITELIST: &[&str] = &[
    "росприроднадзор",
    "прокуратур",
    "минприрод",
    "министерств",
    "правительств",
    "администрац",
    "федеральная служба",
    "следственн",
    "полици",
    "мвд",
    "фсб",
    "росреестр",
    "налогов",
    "казначейств",
    "департамент",
    "комитет",
    "суд",
    "арбитраж",
    "управление",
    "инспекци",
];

#[derive(Debug, Clone)]
pub struct RawPiiMatch {
    pub start: usize,
    pub end: usize,
    pub entity_type: &'static str,
    pub value: String,
    pub priority: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedEntry {
    pub token: String,
    pub entity_type: String,
    pub original_value: String,
    pub start_offset: usize,
    pub end_offset: usize,
}

#[derive(Debug, Clone)]
pub struct MaskedText {
    pub masked_text: String,
    pub matches: Vec<PiiMatch>,
    pub entries: Vec<MaskedEntry>,
}

struct CompiledDetector {
    email: Regex,
    phone: Regex,
    cadastral: Regex,
    snils: Regex,
    passport: Regex,
    ogrn: Regex,
    inn: Regex,
    bank_account: Regex,
    address_full: Regex,
    address_city: Regex,
    org: Regex,
    person_surname_initials: Regex,
    person_initials_surname: Regex,
    person_full_fio: Regex,
    person_with_prefix: Regex,
    two_words: Regex,
}

fn compile_regex(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(regex) => regex,
        Err(error) => panic!("invalid built-in PII regex: {error}"),
    }
}

fn compiled() -> &'static CompiledDetector {
    static DETECTOR: OnceLock<CompiledDetector> = OnceLock::new();
    DETECTOR.get_or_init(|| {
        let surname_core = r"[А-ЯЁ][а-яё\-]{1,}(?:ов|ев|ёв|ин|ын|ский|цкий|ской|цкой|ская|цкая|ова|ева|ёва|ина|ына|ову|еву|ину|ыну|ого|его|ому|ему|ым|им|ых|их|ко|ук|юк|ич|ян|дзе|швили)";
        CompiledDetector {
            email: compile_regex(r"(?i)\b[A-Z0-9._%+\-]+@[A-Z0-9.\-]+\.[A-Z]{2,}\b"),
            phone: compile_regex(r"(?:^|[^\d])((?:\+7|8)[\s\-]*(?:\(\d{3}\)|\d{3})[\s\-]*\d{3}[\s\-]*\d{2}[\s\-]*\d{2})\b"),
            cadastral: compile_regex(r"\b\d{1,2}:\d{1,2}:\d{5,7}:\d{1,6}\b"),
            snils: compile_regex(r"\b\d{3}-\d{3}-\d{3}[\s\-]\d{2}\b"),
            passport: compile_regex(r"(?i)(?:паспорт(?:а|у|ом)?\s*(?:гражданина\s+рф\s*)?(?:серия|сер\.)?\s*[:№]?\s*)?(?:\b\d{2}\s+\d{2}\s*(?:№\s*)?\d{6}\b|\b\d{4}\s+\d{6}\b)"),
            ogrn: compile_regex(r"\b(?:[15]\d{12}|3\d{14})\b"),
            inn: compile_regex(r"\b(?:\d{12}|\d{10})\b"),
            bank_account: compile_regex(r"\b\d{20}\b"),
            address_full: compile_regex(r"(?:(?i:г\.|город|обл\.|область|р-н|район|пос\.|посёлок|дер\.|деревня|с\.|село)\s+[А-ЯЁA-Z][а-яёa-z\-]*(?:\s+[А-ЯЁA-Z][а-яёa-z\-]*){0,2}\s*,?\s*)?(?i:ул\.|улица|пр-т|проспект|пер\.|переулок|ш\.|шоссе|бульвар|б-р|наб\.|набережная|пл\.|площадь)\s+[А-ЯЁA-Z][а-яёa-z\-]*(?:\s+[А-ЯЁA-Z][а-яёa-z\-]*){0,3}\s*,?\s*(?:(?i:д\.|дом)\s*)?\d+[А-Яа-яA-Za-z]?(?:\s*,?\s*(?i:кв\.|квартира|оф\.|офис|стр\.|корп\.)\s*\d+[А-Яа-яA-Za-z]?)*"),
            address_city: compile_regex(r"\b(?i:г\.|город)\s*[А-ЯЁA-Z][а-яёa-z\-]*(?:\s+[А-ЯЁA-Z][а-яёa-z\-]*){0,2}"),
            org: compile_regex(r#"(?i)\b(?:ООО|ОАО|ЗАО|ПАО|АО|ИП|МУП|ГУП|ФГУП|ФГБУ|НКО|ТСЖ|СНТ)\s*(?:[«"][^»"\n]{2,100}[»"]|[А-ЯЁA-Z][\w\-&]*(?:\s+[А-ЯЁA-Z][\w\-&]*){0,5})"#),
            person_surname_initials: compile_regex(&format!(r"\b{}\s+[А-ЯЁ]\.\s*[А-ЯЁ]\." , surname_core)),
            person_initials_surname: compile_regex(&format!(r"\b[А-ЯЁ]\.\s*[А-ЯЁ]\.\s*{}", surname_core)),
            person_full_fio: compile_regex(&format!(r"\b{}\s+[А-ЯЁ][а-яё\-]{{2,}}\s+[А-ЯЁ][а-яё\-]+(?:ович|евич|ич|овна|евна|ична|инична|овны|евны|ичны)\b", surname_core)),
            person_with_prefix: compile_regex(&format!(r"\b(?:гр\.|гражданин|гражданка|г-н|г-жа)\s+(?:{}\s+[А-ЯЁ]\.\s*[А-ЯЁ]\.|[А-ЯЁ]\.\s*[А-ЯЁ]\.\s*{}|{}\s+[А-ЯЁ][а-яё\-]{{2,}}\s+[А-ЯЁ][а-яё\-]+(?:ович|евич|ич|овна|евна|ична|инична))", surname_core, surname_core, surname_core)),
            two_words: compile_regex(r"\b[А-ЯЁ][а-яё\-]{1,}\s+[А-ЯЁ][а-яё\-]{1,}\b"),
        }
    })
}

fn looks_like_surname(word: &str) -> bool {
    let lower = word.to_lowercase();
    if lower.chars().count() < 4 {
        return false;
    }
    [
        "ов", "ев", "ёв", "ин", "ын", "ский", "цкий", "ской", "цкой", "ская", "цкая", "ова",
        "ева", "ёва", "ина", "ына", "ову", "еву", "ину", "ыну", "ого", "его", "ому", "ему",
        "ым", "им", "ых", "их", "ко", "ук", "юк", "ич", "ян", "дзе", "швили",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

fn is_first_name(word: &str) -> bool {
    let lower = word.to_lowercase();
    RU_FIRST_NAMES.contains(&lower.as_str())
}

fn is_government_entity(value: &str) -> bool {
    let lower = value.to_lowercase();
    GOVERNMENT_WHITELIST
        .iter()
        .any(|keyword| lower.contains(keyword))
}

fn push_regex_matches(
    regex: &Regex,
    text: &str,
    entity_type: &'static str,
    priority: u8,
    matches: &mut Vec<RawPiiMatch>,
) {
    for found in regex.find_iter(text) {
        let value = found.as_str().trim();
        if value.is_empty() {
            continue;
        }
        let leading = found.as_str().len() - found.as_str().trim_start().len();
        let start = found.start() + leading;
        let end = start + value.len();
        if entity_type == "ORG" && is_government_entity(value) {
            continue;
        }
        matches.push(RawPiiMatch {
            start,
            end,
            entity_type,
            value: value.to_string(),
            priority,
        });
    }
}

pub fn detect_pii(text: &str) -> Vec<RawPiiMatch> {
    let detector = compiled();
    let mut candidates = Vec::new();

    push_regex_matches(&detector.email, text, "EMAIL", 1, &mut candidates);
    for captures in detector.phone.captures_iter(text) {
        if let Some(found) = captures.get(1) {
            candidates.push(RawPiiMatch {
                start: found.start(),
                end: found.end(),
                entity_type: "PHONE",
                value: found.as_str().to_string(),
                priority: 2,
            });
        }
    }
    push_regex_matches(&detector.cadastral, text, "CADASTRAL", 3, &mut candidates);
    push_regex_matches(&detector.snils, text, "SNILS", 4, &mut candidates);
    push_regex_matches(&detector.passport, text, "PASSPORT", 5, &mut candidates);
    push_regex_matches(&detector.ogrn, text, "OGRN", 5, &mut candidates);
    push_regex_matches(&detector.inn, text, "INN", 6, &mut candidates);
    push_regex_matches(&detector.bank_account, text, "BANK_ACCOUNT", 6, &mut candidates);
    push_regex_matches(&detector.address_full, text, "ADDRESS", 7, &mut candidates);
    push_regex_matches(&detector.address_city, text, "ADDRESS", 7, &mut candidates);
    push_regex_matches(&detector.org, text, "ORG", 8, &mut candidates);
    push_regex_matches(&detector.person_with_prefix, text, "PERSON", 9, &mut candidates);
    push_regex_matches(&detector.person_surname_initials, text, "PERSON", 9, &mut candidates);
    push_regex_matches(&detector.person_initials_surname, text, "PERSON", 9, &mut candidates);
    push_regex_matches(&detector.person_full_fio, text, "PERSON", 9, &mut candidates);

    for found in detector.two_words.find_iter(text) {
        let raw = found.as_str();
        let mut parts = raw.split_whitespace();
        let Some(first) = parts.next() else {
            continue;
        };
        let Some(second) = parts.next() else {
            continue;
        };
        let matches_person = (is_first_name(first) && looks_like_surname(second))
            || (looks_like_surname(first) && is_first_name(second));
        if !matches_person {
            continue;
        }
        candidates.push(RawPiiMatch {
            start: found.start(),
            end: found.end(),
            entity_type: "PERSON",
            value: raw.to_string(),
            priority: 10,
        });
    }

    candidates.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| left.priority.cmp(&right.priority))
            .then_with(|| right.end.saturating_sub(right.start).cmp(&left.end.saturating_sub(left.start)))
    });

    let mut selected: Vec<RawPiiMatch> = Vec::new();
    let mut last_end = 0usize;
    for candidate in candidates {
        if candidate.start < last_end {
            continue;
        }
        if candidate.start >= candidate.end || candidate.end > text.len() {
            continue;
        }
        last_end = candidate.end;
        selected.push(candidate);
    }
    selected
}

pub fn token_prefix(entity_type: &str) -> &'static str {
    match entity_type.to_uppercase().as_str() {
        "PERSON" | "FIO" => "PERSON",
        "ORG" => "ORG",
        "INN" => "INN",
        "OGRN" | "OGRNIP" => "OGRN",
        "SNILS" => "SNILS",
        "PASSPORT" | "ID" => "PASSPORT",
        "CADASTRAL" => "CADASTRAL",
        "ADDRESS" => "ADDRESS",
        "PHONE" => "PHONE",
        "EMAIL" => "EMAIL",
        "BANK_ACCOUNT" => "BANK_ACCOUNT",
        _ => "PII",
    }
}

pub fn mask_text(text: &str) -> MaskedText {
    mask_text_with_existing(text, &HashMap::new(), &[])
}

pub fn mask_text_with_existing(
    text: &str,
    existing_value_tokens: &HashMap<(String, String), String>,
    existing_tokens: &[String],
) -> MaskedText {
    let raw_matches = detect_pii(text);
    let mut used_tokens: Vec<String> = existing_tokens.to_vec();
    let mut value_tokens = existing_value_tokens.clone();
    let mut entries: Vec<MaskedEntry> = Vec::new();
    let mut entry_seen: HashMap<(String, String), bool> = HashMap::new();
    let mut matches: Vec<PiiMatch> = Vec::new();
    let mut masked = String::with_capacity(text.len());
    let mut cursor = 0usize;

    for raw in raw_matches {
        let prefix = token_prefix(raw.entity_type);
        let key = (prefix.to_string(), normalize_value(&raw.value));
        let lookup_key = (session_key(prefix, &raw.value), raw.value.clone());
        let token = if let Some(existing) = value_tokens.get(&lookup_key) {
            existing.clone()
        } else if let Some(existing) = value_tokens.get(&key) {
            existing.clone()
        } else {
            let mut token = next_token(prefix, &used_tokens);
            while used_tokens.iter().any(|item| item == &token) {
                used_tokens.push(token.clone());
                token = next_token(prefix, &used_tokens);
            }
            used_tokens.push(token.clone());
            value_tokens.insert(lookup_key.clone(), token.clone());
            token
        };
        if !entry_seen.contains_key(&lookup_key) {
            entry_seen.insert(lookup_key, true);
            entries.push(MaskedEntry {
                token: token.clone(),
                entity_type: prefix.to_string(),
                original_value: raw.value.clone(),
                start_offset: raw.start,
                end_offset: raw.end,
            });
        }
        masked.push_str(&text[cursor..raw.start]);
        masked.push_str(&token);
        cursor = raw.end;
        matches.push(PiiMatch {
            token: token.clone(),
            masked_preview: preview_token(&token),
            entity_type: prefix.to_string(),
            start_offset: raw.start,
            end_offset: raw.end,
        });
    }
    masked.push_str(&text[cursor..]);

    MaskedText {
        masked_text: masked,
        matches,
        entries,
    }
}

fn session_key(prefix: &str, value: &str) -> String {
    format!("{prefix}:{}", normalize_value(value))
}

pub fn normalize_value(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn preview_token(_token: &str) -> String {
    "•••".to_string()
}

pub fn next_token(entity_type: &str, existing_tokens: &[String]) -> String {
    let prefix = token_prefix(entity_type);
    let mut max = 0usize;
    let marker = format!("[{prefix}_");
    for token in existing_tokens {
        if let Some(rest) = token.strip_prefix(&marker) {
            if let Some(number) = rest.strip_suffix(']') {
                if let Ok(parsed) = number.parse::<usize>() {
                    max = max.max(parsed);
                }
            }
        }
    }
    format!("[{prefix}_{}]", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_contacts_names_orgs_and_identifiers() {
        let text = "Гр. Иванов И.И. (ИНН 7707083893, ОГРН 1027700132195, СНИЛС 123-456-789 00, паспорт 45 09 № 123456) \
проживает по адресу: г. Москва, ул. Ленина, д. 5, кв. 12. \
Кадастровый номер 25:28:010015:123. Телефон +7 (999) 123-45-67, email ivanov@example.ru. \
ООО «Ромашка» загрязняет участок. Росприроднадзор выявил нарушение.";
        let result = mask_text(text);
        let types: Vec<&str> = result.entries.iter().map(|entry| entry.entity_type.as_str()).collect();
        assert!(types.contains(&"PERSON"), "types: {types:?}");
        assert!(types.contains(&"INN"));
        assert!(types.contains(&"OGRN"));
        assert!(types.contains(&"SNILS"));
        assert!(types.contains(&"PASSPORT"));
        assert!(types.contains(&"ADDRESS"));
        assert!(types.contains(&"CADASTRAL"));
        assert!(types.contains(&"PHONE"));
        assert!(types.contains(&"EMAIL"));
        assert!(types.contains(&"ORG"));
        assert!(result.masked_text.contains("[PERSON_1]"));
        assert!(result.masked_text.contains("[INN_1]"));
        assert!(result.masked_text.contains("[CADASTRAL_1]"));
        assert!(result.masked_text.contains("[PASSPORT_1]"));
        assert!(!result.masked_text.contains("7707083893"));
        assert!(!result.masked_text.contains("Иванов И.И."));
        assert!(!result.masked_text.contains("Ромашка"));
        assert!(result.masked_text.contains("Росприроднадзор"));
    }

    #[test]
    fn reuses_same_token_for_repeated_value() {
        let result = mask_text("ИНН 7707083893 и снова 7707083893");
        assert_eq!(result.entries.len(), 1);
        assert_eq!(result.masks_count(), 2);
        assert_eq!(result.masked_text.matches("[INN_1]").count(), 2);
    }

    impl MaskedText {
        fn masks_count(&self) -> usize {
            self.matches.len()
        }
    }
}
