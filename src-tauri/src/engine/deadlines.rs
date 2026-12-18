use std::collections::HashSet;

use chrono::{Datelike, Duration, Months, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde_json;

use crate::db::DbState;
use crate::error::AppError;
use crate::models::{
    DeadlineCalculationRequest, DeadlineCalculationResult, DeadlineConfig, DeadlineCountingMode,
    DeadlineRules, DeadlineStatus, DeadlineWindowConfig, InquiryKind, LimitationResult,
};

pub const DEADLINE_CONFIG_KEY: &str = "deadline.config";
pub const FIXED_HOLIDAYS: [(u32, u32); 14] = [
    (1, 1),
    (1, 2),
    (1, 3),
    (1, 4),
    (1, 5),
    (1, 6),
    (1, 7),
    (1, 8),
    (2, 23),
    (3, 8),
    (5, 1),
    (5, 9),
    (6, 12),
    (11, 4),
];

const DEFAULT_WORKING_WEEKENDS: &[&str] = &[
    "2024-04-27",
    "2024-11-02",
    "2024-12-28",
    "2025-11-01",
];

const DEFAULT_TRANSFER_HOLIDAYS: &[&str] = &[
    "2024-04-29",
    "2024-04-30",
    "2024-05-10",
    "2024-12-30",
    "2024-12-31",
    "2025-05-02",
    "2025-05-08",
    "2025-06-13",
    "2025-11-03",
    "2025-12-31",
    "2026-01-09",
    "2026-03-09",
    "2026-05-11",
    "2026-12-31",
];

pub fn default_deadline_rules() -> DeadlineRules {
    DeadlineRules {
        citizen_appeal: DeadlineWindowConfig {
            days: 30,
            counting: DeadlineCountingMode::Calendar,
            rollover: true,
        },
        prosecutor: DeadlineWindowConfig {
            days: 7,
            counting: DeadlineCountingMode::WorkingDays,
            rollover: true,
        },
        court: DeadlineWindowConfig {
            days: 5,
            counting: DeadlineCountingMode::WorkingDays,
            rollover: true,
        },
        parliamentary: DeadlineWindowConfig {
            days: 15,
            counting: DeadlineCountingMode::Calendar,
            rollover: true,
        },
        warning_threshold_days: 10,
        limitation_years: 1,
    }
}

pub fn default_deadline_config() -> DeadlineConfig {
    DeadlineConfig {
        rules: default_deadline_rules(),
        extra_holidays: DEFAULT_TRANSFER_HOLIDAYS
            .iter()
            .map(|value| (*value).to_string())
            .collect(),
        working_weekends: DEFAULT_WORKING_WEEKENDS
            .iter()
            .map(|value| (*value).to_string())
            .collect(),
    }
}

pub fn parse_flexible_date(raw: &str) -> Result<NaiveDate, AppError> {
    let trimmed = raw.trim();
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Ok(date);
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%d.%m.%Y") {
        return Ok(date);
    }
    Err(AppError::Settings(format!(
        "invalid date '{raw}', expected YYYY-MM-DD or DD.MM.YYYY"
    )))
}

fn validate_window(name: &str, window: &DeadlineWindowConfig) -> Result<(), AppError> {
    if window.days == 0 || window.days > 365 {
        return Err(AppError::Settings(format!(
            "{name} deadline window must be between 1 and 365 days"
        )));
    }
    Ok(())
}

pub fn validate_deadline_config(config: &DeadlineConfig) -> Result<(), AppError> {
    validate_window("citizen_appeal", &config.rules.citizen_appeal)?;
    validate_window("prosecutor", &config.rules.prosecutor)?;
    validate_window("court", &config.rules.court)?;
    validate_window("parliamentary", &config.rules.parliamentary)?;
    if config.rules.warning_threshold_days < 0 || config.rules.warning_threshold_days > 365 {
        return Err(AppError::Settings(
            "warning_threshold_days must be between 0 and 365".to_string(),
        ));
    }
    if config.rules.limitation_years < 1 || config.rules.limitation_years > 30 {
        return Err(AppError::Settings(
            "limitation_years must be between 1 and 30".to_string(),
        ));
    }
    for raw in &config.extra_holidays {
        parse_flexible_date(raw)?;
    }
    for raw in &config.working_weekends {
        parse_flexible_date(raw)?;
    }
    Ok(())
}

pub fn load_deadline_config(db: &DbState) -> Result<DeadlineConfig, AppError> {
    match db.get_config(DEADLINE_CONFIG_KEY)? {
        Some(raw) => {
            let config: DeadlineConfig = serde_json::from_str(&raw).map_err(|error| {
                AppError::Settings(format!("failed to parse persisted deadline config: {error}"))
            })?;
            validate_deadline_config(&config)?;
            Ok(config)
        }
        None => Ok(default_deadline_config()),
    }
}

pub fn save_deadline_config(db: &DbState, config: &DeadlineConfig) -> Result<(), AppError> {
    validate_deadline_config(config)?;
    let raw = serde_json::to_string(config).map_err(|error| {
        AppError::Settings(format!("failed to serialize deadline config: {error}"))
    })?;
    db.set_config(DEADLINE_CONFIG_KEY, &raw)
}

#[derive(Clone, Debug)]
pub struct RussianCalendar {
    extra_holidays: HashSet<NaiveDate>,
    working_weekends: HashSet<NaiveDate>,
}

impl RussianCalendar {
    pub fn from_config(config: &DeadlineConfig) -> Result<Self, AppError> {
        let mut extra_holidays = HashSet::new();
        for raw in &config.extra_holidays {
            extra_holidays.insert(parse_flexible_date(raw)?);
        }
        let mut working_weekends = HashSet::new();
        for raw in &config.working_weekends {
            working_weekends.insert(parse_flexible_date(raw)?);
        }
        Ok(Self {
            extra_holidays,
            working_weekends,
        })
    }

    pub fn is_fixed_holiday(date: NaiveDate) -> bool {
        let month_day = (date.month(), date.day());
        FIXED_HOLIDAYS.contains(&month_day)
    }

    pub fn is_working_day(&self, date: NaiveDate) -> bool {
        if self.working_weekends.contains(&date) {
            return true;
        }
        if date.weekday().number_from_monday() >= 6 {
            return false;
        }
        if Self::is_fixed_holiday(date) || self.extra_holidays.contains(&date) {
            return false;
        }
        true
    }

    pub fn roll_forward(&self, date: NaiveDate) -> NaiveDate {
        let mut current = date;
        for _ in 0..400 {
            if self.is_working_day(current) {
                return current;
            }
            match current.succ_opt() {
                Some(next) => current = next,
                None => return date,
            }
        }
        current
    }

    pub fn add_working_days(&self, start: NaiveDate, days: u32) -> Result<NaiveDate, AppError> {
        if days == 0 {
            return Ok(self.roll_forward(start));
        }
        let mut current = start;
        let mut counted = 0u32;
        while counted < days {
            current = current
                .succ_opt()
                .ok_or_else(|| AppError::Settings("date overflow while adding working days".to_string()))?;
            if self.is_working_day(current) {
                counted += 1;
            }
        }
        Ok(current)
    }
}

pub fn classify_inquiry_kind(header_text: &str) -> InquiryKind {
    let lower = header_text.to_lowercase();
    if lower.contains("прокурат")
        || lower.contains("прокурор")
        || lower.contains("genproc")
        || lower.contains("prosecutor")
    {
        return InquiryKind::Prosecutor;
    }
    if lower.contains("государственн")
        && (lower.contains("дум") || lower.contains("совет"))
        || lower.contains("совет федерации")
        || lower.contains("парламент")
        || lower.contains("депутат")
        || lower.contains("parliament")
    {
        return InquiryKind::Parliamentary;
    }
    if lower.contains("суд")
        || lower.contains("судебн")
        || lower.contains("арбитраж")
        || lower.contains("court")
    {
        return InquiryKind::Court;
    }
    InquiryKind::CitizenAppeal
}

fn window_for_kind(rules: &DeadlineRules, kind: &InquiryKind) -> (DeadlineWindowConfig, String) {
    match kind {
        InquiryKind::CitizenAppeal => (
            rules.citizen_appeal.clone(),
            "ч. 1 ст. 12 59-ФЗ (обращение гражданина)".to_string(),
        ),
        InquiryKind::Prosecutor => (
            rules.prosecutor.clone(),
            "ст. 10 59-ФЗ (прокурорский запрос)".to_string(),
        ),
        InquiryKind::Court => (
            rules.court.clone(),
            "ст. 10 59-ФЗ (судебный запрос)".to_string(),
        ),
        InquiryKind::Parliamentary => (
            rules.parliamentary.clone(),
            "ст. 10 59-ФЗ (парламентский запрос)".to_string(),
        ),
    }
}

pub fn calculate_response_deadline(
    registration_date: NaiveDate,
    header_text: &str,
    rules: &DeadlineRules,
    calendar: &RussianCalendar,
) -> Result<(InquiryKind, String, NaiveDate, u32, DeadlineCountingMode, Option<NaiveDate>, i64), AppError> {
    let kind = classify_inquiry_kind(header_text);
    let (window, basis) = window_for_kind(rules, &kind);
    let raw_date = match window.counting {
        DeadlineCountingMode::Calendar => registration_date
            .checked_add_signed(Duration::days(i64::from(window.days)))
            .ok_or_else(|| {
                AppError::Settings("date overflow while adding calendar days".to_string())
            })?,
        DeadlineCountingMode::WorkingDays => calendar.add_working_days(registration_date, window.days)?,
    };
    let final_date = if window.rollover {
        calendar.roll_forward(raw_date)
    } else {
        raw_date
    };
    let shift_days = (final_date - raw_date).num_days();
    let shifted_from = if shift_days > 0 {
        Some(raw_date)
    } else {
        None
    };
    Ok((
        kind,
        basis,
        final_date,
        window.days,
        window.counting,
        shifted_from,
        shift_days,
    ))
}

pub fn add_limitation_years(offense_date: NaiveDate, years: i64) -> Result<NaiveDate, AppError> {
    let months = u32::try_from(years.saturating_mul(12))
        .map_err(|_| AppError::Settings("invalid limitation years".to_string()))?;
    offense_date
        .checked_add_months(Months::new(months))
        .ok_or_else(|| AppError::Settings("date overflow computing limitation period".to_string()))
}

pub fn calculate_limitation_status(
    offense_date: NaiveDate,
    today: NaiveDate,
    rules: &DeadlineRules,
) -> Result<LimitationResult, AppError> {
    let limitation_date = add_limitation_years(offense_date, rules.limitation_years)?;
    let days_remaining = (limitation_date - today).num_days();
    let expired = today > limitation_date;
    let warning_threshold_days = rules.warning_threshold_days;
    let limitation_warning = if expired {
        Some(format!(
            "Срок давности по ст. 4.5 КоАП РФ истёк {} (просрочено на {} дн.). Производство подлежит прекращению, назначение административного наказания недопустимо.",
            limitation_date.format("%d.%m.%Y"),
            days_remaining.abs()
        ))
    } else if days_remaining <= warning_threshold_days {
        Some(format!(
            "До истечения срока давности по ст. 4.5 КоАП РФ осталось {} дн. (до {}). Требуется рассмотреть вопрос о прекращении производства.",
            days_remaining,
            limitation_date.format("%d.%m.%Y")
        ))
    } else {
        None
    };
    Ok(LimitationResult {
        offense_date: offense_date.format("%Y-%m-%d").to_string(),
        limitation_date: limitation_date.format("%Y-%m-%d").to_string(),
        today: today.format("%Y-%m-%d").to_string(),
        days_remaining,
        expired,
        warning_threshold_days,
        inject_directive: limitation_warning.is_some(),
        limitation_warning,
    })
}

fn status_for_deadline(days_remaining: i64, warning_threshold: i64) -> DeadlineStatus {
    if days_remaining < 0 {
        DeadlineStatus::Overdue
    } else if days_remaining <= warning_threshold {
        DeadlineStatus::Warning
    } else {
        DeadlineStatus::OnTrack
    }
}

pub fn evaluate_deadline(
    request: &DeadlineCalculationRequest,
) -> Result<DeadlineCalculationResult, AppError> {
    let config = match request.config.clone() {
        Some(config) => {
            validate_deadline_config(&config)?;
            config
        }
        None => default_deadline_config(),
    };
    let calendar = RussianCalendar::from_config(&config)?;
    let today = match request.today.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(raw) => parse_flexible_date(raw)?,
        None => Utc::now().date_naive(),
    };
    let registration_date = match request
        .registration_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => parse_flexible_date(raw)?,
        None => today,
    };
    let header_text = request.header_text.as_deref().unwrap_or("");
    let (kind, basis, deadline_date, window_days, counting_mode, shifted_from, shift_days) =
        calculate_response_deadline(registration_date, header_text, &config.rules, &calendar)?;

    let limitation = match request
        .offense_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => {
            let offense_date = parse_flexible_date(raw)?;
            Some(calculate_limitation_status(
                offense_date,
                today,
                &config.rules,
            )?)
        }
        None => None,
    };

    let days_remaining = (deadline_date - today).num_days();
    let mut deadline_status =
        status_for_deadline(days_remaining, config.rules.warning_threshold_days);
    if limitation.as_ref().map(|item| item.expired).unwrap_or(false) {
        deadline_status = DeadlineStatus::Expired;
    }
    let limitation_warning = limitation
        .as_ref()
        .and_then(|item| item.limitation_warning.clone());

    Ok(DeadlineCalculationResult {
        case_id: request
            .case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        inquiry_kind: kind,
        deadline_basis: basis,
        registration_date: registration_date.format("%Y-%m-%d").to_string(),
        deadline_date: deadline_date.format("%Y-%m-%d").to_string(),
        window_days,
        counting_mode,
        rollover_applied: shift_days > 0,
        shifted_from: shifted_from.map(|date| date.format("%Y-%m-%d").to_string()),
        shift_days,
        today: today.format("%Y-%m-%d").to_string(),
        days_remaining,
        deadline_status,
        limitation,
        limitation_warning,
        persisted: false,
    })
}

pub fn persist_deadline_to_case(
    connection: &Connection,
    result: &mut DeadlineCalculationResult,
) -> Result<bool, AppError> {
    let Some(case_id) = result.case_id.clone() else {
        result.persisted = false;
        return Ok(false);
    };
    let updated = connection.execute(
        "UPDATE cases SET deadline_date = ?1, deadline_basis = ?2, limitation_warning = ?3, updated_at = ?4 WHERE id = ?5",
        params![
            result.deadline_date,
            result.deadline_basis,
            result.limitation_warning,
            Utc::now().to_rfc3339(),
            case_id
        ],
    )?;
    result.persisted = updated > 0;
    Ok(updated > 0)
}

pub fn read_case_deadline(
    connection: &Connection,
    case_id: &str,
    today: Option<NaiveDate>,
) -> Result<Option<DeadlineCalculationResult>, AppError> {
    let row = connection
        .query_row(
            "SELECT deadline_date, deadline_basis, limitation_warning FROM cases WHERE id = ?1",
            [case_id],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((deadline_date_raw, basis, limitation_warning)) = row else {
        return Ok(None);
    };
    let Some(deadline_date_raw) = deadline_date_raw else {
        return Ok(None);
    };
    let deadline_date = parse_flexible_date(&deadline_date_raw)?;
    let today_date = today.unwrap_or_else(|| Utc::now().date_naive());
    let days_remaining = (deadline_date - today_date).num_days();
    let config = default_deadline_config();
    let deadline_status = status_for_deadline(days_remaining, config.rules.warning_threshold_days);

    Ok(Some(DeadlineCalculationResult {
        case_id: Some(case_id.to_string()),
        inquiry_kind: InquiryKind::CitizenAppeal,
        deadline_basis: basis.unwrap_or_default(),
        registration_date: String::new(),
        deadline_date: deadline_date.format("%Y-%m-%d").to_string(),
        window_days: 0,
        counting_mode: DeadlineCountingMode::Calendar,
        rollover_applied: false,
        shifted_from: None,
        shift_days: 0,
        today: today_date.format("%Y-%m-%d").to_string(),
        days_remaining,
        deadline_status,
        limitation: None,
        limitation_warning,
        persisted: true,
    }))
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DeadlineConfig;

    fn date(raw: &str) -> NaiveDate {
        match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
            Ok(value) => value,
            Err(error) => panic!("invalid test date {raw}: {error}"),
        }
    }

    #[test]
    fn citizen_appeal_shifts_weekend_to_monday() {
        let config = default_deadline_config();
        let calendar = RussianCalendar::from_config(&config).expect("calendar should build");
        let (kind, _basis, deadline, days, mode, shifted_from, shift) =
            calculate_response_deadline(
                date("2025-05-01"),
                "Обращение гражданина",
                &config.rules,
                &calendar,
            )
            .expect("deadline calculation");
        assert_eq!(kind, InquiryKind::CitizenAppeal);
        assert_eq!(days, 30);
        assert_eq!(mode, DeadlineCountingMode::Calendar);
        // 2025-05-01 + 30 calendar days = 2025-05-31 (Saturday) -> Monday 2025-06-02.
        assert_eq!(deadline, date("2025-06-02"));
        assert_eq!(shifted_from, Some(date("2025-05-31")));
        assert_eq!(shift, 2);
    }

    #[test]
    fn citizen_appeal_shifts_new_year_holiday_block() {
        let config = default_deadline_config();
        let calendar = RussianCalendar::from_config(&config).expect("calendar should build");
        let (_, _, deadline, _, _, shifted_from, _) = calculate_response_deadline(
            date("2024-12-02"),
            "Обращение",
            &config.rules,
            &calendar,
        )
        .expect("deadline calculation");
        // 2024-12-02 + 30 = 2025-01-01 (holiday), next working day is 2025-01-09 (Thu).
        assert_eq!(deadline, date("2025-01-09"));
        assert_eq!(shifted_from, Some(date("2025-01-01")));
    }

    #[test]
    fn court_window_counts_working_days_across_weekends_and_holidays() {
        let config = default_deadline_config();
        let calendar = RussianCalendar::from_config(&config).expect("calendar should build");
        let (kind, basis, deadline, days, mode, _, _) = calculate_response_deadline(
            date("2025-04-29"),
            "Арбитражный суд",
            &config.rules,
            &calendar,
        )
        .expect("deadline calculation");
        assert_eq!(kind, InquiryKind::Court);
        assert!(basis.contains("судебный"));
        assert_eq!(days, 5);
        assert_eq!(mode, DeadlineCountingMode::WorkingDays);
        // 30 Apr (1), 2 May (holiday transfer), 5 May (2), 6 (3), 7 (4), 8 (holiday), 9 (holiday), 12 (5).
        assert_eq!(deadline, date("2025-05-12"));
    }

    #[test]
    fn working_weekend_override_is_respected() {
        let mut config = default_deadline_config();
        config.working_weekends.push("2025-05-03".to_string());
        let calendar = RussianCalendar::from_config(&config).expect("calendar should build");
        assert!(calendar.is_working_day(date("2025-05-03")));
        assert!(!calendar.is_working_day(date("2025-05-04")));
    }

    #[test]
    fn prosecutor_and_parliamentary_classification_and_windows() {
        assert_eq!(
            classify_inquiry_kind("Прокуратура района требует сведения"),
            InquiryKind::Prosecutor
        );
        assert_eq!(
            classify_inquiry_kind("Государственная Дума запрос депутата"),
            InquiryKind::Parliamentary
        );
        assert_eq!(
            classify_inquiry_kind("Гражданин Иванов И.И."),
            InquiryKind::CitizenAppeal
        );
    }

    #[test]
    fn limitation_warns_within_ten_days_and_marks_expired() {
        let config = default_deadline_config();
        let warning = calculate_limitation_status(date("2025-01-01"), date("2025-12-25"), &config.rules)
            .expect("limitation calculation");
        assert_eq!(warning.limitation_date, "2026-01-01");
        assert_eq!(warning.days_remaining, 7);
        assert!(!warning.expired);
        assert!(warning.inject_directive);
        assert!(warning
            .limitation_warning
            .as_deref()
            .unwrap_or("")
            .contains("осталось 7"));

        let expired = calculate_limitation_status(date("2024-01-01"), date("2026-01-15"), &config.rules)
            .expect("limitation calculation");
        assert!(expired.expired);
        assert!(expired.inject_directive);
        assert!(expired
            .limitation_warning
            .as_deref()
            .unwrap_or("")
            .contains("истёк"));

        let safe = calculate_limitation_status(date("2025-01-01"), date("2025-06-01"), &config.rules)
            .expect("limitation calculation");
        assert!(safe.limitation_warning.is_none());
        assert!(!safe.inject_directive);
    }

    #[test]
    fn evaluation_sets_overdue_status_and_persists_to_case() -> Result<(), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-deadline-{}-{nonce}",
            std::process::id()
        ));
        let state = crate::db::initialize(&dir)?;
        let connection = state.connection()?;
        crate::pii::vault::ensure_case_exists(&connection, "deadline-case", "Deadline case")?;
        let request = DeadlineCalculationRequest {
            case_id: Some("deadline-case".to_string()),
            registration_date: Some("2025-05-01".to_string()),
            header_text: Some("Обращение гражданина".to_string()),
            offense_date: Some("2024-01-10".to_string()),
            today: Some("2026-02-01".to_string()),
            config: None,
        };
        let mut evaluation = evaluate_deadline(&request)?;
        assert_eq!(evaluation.deadline_date, "2025-06-02");
        assert_eq!(evaluation.deadline_status, DeadlineStatus::Expired);
        assert!(evaluation.limitation.as_ref().map(|item| item.expired).unwrap_or(false));
        let overdue_request = DeadlineCalculationRequest {
            offense_date: None,
            ..request.clone()
        };
        let overdue = evaluate_deadline(&overdue_request)?;
        assert_eq!(overdue.deadline_status, DeadlineStatus::Overdue);
        assert!(persist_deadline_to_case(&connection, &mut evaluation)?);
        assert!(evaluation.persisted);

        let stored = read_case_deadline(&connection, "deadline-case", Some(date("2025-06-01")))?;
        let stored = stored.ok_or_else(|| AppError::Settings("missing stored deadline".to_string()))?;
        assert_eq!(stored.deadline_date, "2025-06-02");
        assert_eq!(stored.deadline_status, DeadlineStatus::Warning);
        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn config_validation_rejects_bad_windows_and_dates() {
        let mut config = default_deadline_config();
        config.rules.citizen_appeal.days = 0;
        assert!(validate_deadline_config(&config).is_err());

        let mut config: DeadlineConfig = default_deadline_config();
        config.extra_holidays.push("not-a-date".to_string());
        assert!(validate_deadline_config(&config).is_err());
    }
}
