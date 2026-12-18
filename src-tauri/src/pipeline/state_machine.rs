use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::fact_checker::check_draft_facts;
use super::prompts::{EXECUTOR_SYSTEM_PROMPT, JUDGE_SYSTEM_PROMPT, STYLIZER_SYSTEM_PROMPT};
use super::stylizer::{
    deterministic_stylize, lock_legal_facts, reference_rhythm_summary, unlock_locked_text,
};
use crate::db::DbState;
use crate::engine::deadlines::{
    evaluate_deadline, load_deadline_config, persist_deadline_to_case,
};
use crate::error::AppError;
use crate::llm::{
    extract_json_block, ChatMessage, LlmProvider, LlmRequest, UsageAccumulator,
};
use crate::models::{
    AgentRole, DeadlineCalculationRequest, DeadlineCalculationResult, FactCheckIssue,
    FactCheckResult, HiddenQuestion, JudgeIssue, JudgeStatus, JudgeVerdict, PipelineProgressEvent,
    PipelineResult, PipelineRunOptions, PipelineStep, RagSearchRequest, WebCheck,
};
use crate::pii::PiiShield;
use crate::rag::HybridRag;

pub const MAX_PIPELINE_ITERATIONS: u32 = 3;

pub type ProgressCallback = dyn Fn(PipelineProgressEvent) + Send + Sync;

struct CaseContext {
    title: String,
    category: String,
    source_md: String,
    created_at: String,
    hidden_questions: Vec<HiddenQuestion>,
    lessons: Vec<String>,
    entity_context: String,
}

fn load_case_context(db: &DbState, case_id: &str) -> Result<CaseContext, AppError> {
    let connection = db.connection()?;
    let row = connection
        .query_row(
            "SELECT title, category, source_md, created_at, entity_id, hidden_questions_json FROM cases WHERE id = ?1",
            [case_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((title, category, mut source_md, created_at, entity_id, hidden_json)) = row else {
        return Err(AppError::Settings(format!("case '{case_id}' was not found")));
    };

    if source_md.trim().is_empty() {
        let mut statement = connection.prepare(
            "SELECT extracted_md FROM case_attachments WHERE case_id = ?1 AND extracted_md IS NOT NULL ORDER BY rowid",
        )?;
        let rows = statement.query_map([case_id], |row| row.get::<_, String>(0))?;
        let mut parts = Vec::new();
        for row in rows {
            let text = row?;
            if !text.trim().is_empty() {
                parts.push(text);
            }
        }
        source_md = parts.join("\n\n");
    }
    if source_md.trim().is_empty() {
        return Err(AppError::Settings(format!(
            "case '{case_id}' has no source document text to process"
        )));
    }

    let hidden_questions: Vec<HiddenQuestion> = hidden_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Vec<HiddenQuestion>>(raw).ok())
        .unwrap_or_default();

    let mut lessons = Vec::new();
    {
        let mut statement = connection.prepare(
            "SELECT rule_text FROM lessons_learned WHERE lower(category) = lower(?1) OR category = '' ORDER BY created_at DESC LIMIT 12",
        )?;
        let rows = statement.query_map([&category], |row| row.get::<_, String>(0))?;
        for row in rows {
            lessons.push(row?);
        }
    }

    let mut entity_context = String::new();
    if let Some(entity_id) = entity_id.as_deref() {
        let entity = connection
            .query_row(
                "SELECT name, COALESCE(address, ''), COALESCE(notes, '') FROM entities WHERE id = ?1",
                [entity_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        if let Some((name, address, notes)) = entity {
            entity_context = format!("Entity dossier: {name}; address: {address}; notes: {notes}");
        }
    }

    Ok(CaseContext {
        title,
        category,
        source_md,
        created_at,
        hidden_questions,
        lessons,
        entity_context,
    })
}

fn date_prefix(created_at: &str) -> Option<String> {
    let candidate = created_at.get(0..10)?;
    if chrono::NaiveDate::parse_from_str(candidate, "%Y-%m-%d").is_ok() {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn compute_deadline(
    db: &DbState,
    case_id: &str,
    context: &CaseContext,
    options: &PipelineRunOptions,
) -> Result<Option<DeadlineCalculationResult>, AppError> {
    let config = load_deadline_config(db)?;
    let registration_date = options
        .registration_date
        .clone()
        .or_else(|| date_prefix(&context.created_at));
    let header_source: String = context.source_md.chars().take(900).collect();
    let request = DeadlineCalculationRequest {
        case_id: Some(case_id.to_string()),
        registration_date,
        header_text: Some(header_source),
        offense_date: options.offense_date.clone(),
        today: options.today.clone(),
        config: Some(config),
    };
    let mut evaluation = evaluate_deadline(&request)?;
    {
        let connection = db.connection()?;
        persist_deadline_to_case(&connection, &mut evaluation)?;
    }
    Ok(Some(evaluation))
}

fn deadline_directive_text(deadline: Option<&DeadlineCalculationResult>) -> String {
    let Some(deadline) = deadline else {
        return "Statutory deadline was not calculated.".to_string();
    };
    let mut lines = vec![format!(
        "Response deadline: {} (basis: {}). Registration date: {}. Status: {:?}. Days remaining as of {}: {}.",
        deadline.deadline_date,
        deadline.deadline_basis,
        deadline.registration_date,
        deadline.deadline_status,
        deadline.today,
        deadline.days_remaining
    )];
    if deadline.rollover_applied {
        if let Some(shifted_from) = deadline.shifted_from.as_deref() {
            lines.push(format!(
                "Deadline rolled forward from {shifted_from} to the next working day ({} day(s)).",
                deadline.shift_days
            ));
        }
    }
    if let Some(limitation) = &deadline.limitation {
        lines.push(format!(
            "Statute of limitations (Art. 4.5 KoAP RF): expires {} (days remaining: {}, expired: {}).",
            limitation.limitation_date, limitation.days_remaining, limitation.expired
        ));
    }
    if let Some(warning) = &deadline.limitation_warning {
        lines.push(format!("MANDATORY DIRECTIVE: {warning}"));
    }
    lines.join("\n")
}

fn emit_progress(
    callback: Option<&Arc<ProgressCallback>>,
    case_id: &str,
    step: PipelineStep,
    iteration: u32,
    started: Instant,
    tokens_used: u32,
    cost_usd: f64,
    message: impl Into<String>,
    stream_chunk: Option<String>,
) {
    if let Some(sink) = callback {
        let sink_ref: &ProgressCallback = sink.as_ref();
        sink_ref(PipelineProgressEvent {
            case_id: case_id.to_string(),
            step,
            iteration,
            elapsed_ms: started.elapsed().as_millis() as u64,
            message: message.into(),
            stream_chunk,
            tokens_used: Some(tokens_used),
            estimated_cost_usd: Some(cost_usd),
        });
    }
}

fn sanitize_request(
    pii: &PiiShield,
    connection: &Connection,
    case_id: &str,
    shield_locked: bool,
    mut request: LlmRequest,
) -> Result<(LlmRequest, u32), AppError> {
    let mut redacted = 0u32;
    for message in &mut request.messages {
        let masked = pii.enforce_outbound(
            connection,
            case_id,
            &message.content,
            true,
            shield_locked,
        )?;
        redacted = redacted.saturating_add(masked.redacted_count as u32);
        message.content = masked.text;
    }
    Ok((request, redacted))
}

fn hidden_questions_text(questions: &[HiddenQuestion]) -> String {
    if questions.is_empty() {
        return "No structured checklist was provided. Address every explicit and implicit question in the incoming document.".to_string();
    }
    let mut lines = Vec::new();
    for question in questions {
        lines.push(format!(
            "- [{}] (source paragraph {}): {}",
            question.id, question.source_paragraph_index, question.question_text
        ));
    }
    lines.join("\n")
}

fn build_executor_user_message(
    context: &CaseContext,
    masked_source: &str,
    options: &PipelineRunOptions,
    hidden_questions: &[HiddenQuestion],
    rag_context: &str,
    template_context: &str,
    deadline_directive: &str,
    revision_notes: &[String],
) -> String {
    let theses = if options.theses.is_empty() {
        "No theses supplied; derive a compact legal stance from the source and Base #1 excerpts.".to_string()
    } else {
        options
            .theses
            .iter()
            .enumerate()
            .map(|(index, thesis)| format!("{}. {}", index + 1, thesis))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let lessons = if context.lessons.is_empty() {
        "No supervisor prohibitions recorded.".to_string()
    } else {
        context
            .lessons
            .iter()
            .map(|rule| format!("- {rule}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let tone = options
        .tone
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("Explanation");
    let source_excerpt: String = masked_source.chars().take(12_000).collect();
    let revisions = if revision_notes.is_empty() {
        "No prior rejection notes.".to_string()
    } else {
        revision_notes
            .iter()
            .map(|note| format!("- {note}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "## Case\nTitle: {}\nCategory: {}\nSelected tone: {}\n{}\n\n## Approved theses\n{}\n\n## Hidden questions checklist\n{}\n\n## Anonymized incoming document\n{}\n\n## Retrieved Base #1 legal excerpts\n{}\n\n## Base #2 reference style examples\n{}\n\n## Supervisor lessons_learned\n{}\n\n## Statutory deadline directive\n{}\n\n## REVISION DIRECTIVES (previous Blind Judge rejection)\n{}",
        context.title,
        context.category,
        tone,
        context.entity_context,
        theses,
        hidden_questions_text(hidden_questions),
        source_excerpt,
        rag_context,
        template_context,
        lessons,
        deadline_directive,
        revisions
    )
}

fn build_judge_user_message(
    masked_source: &str,
    rag_context: &str,
    hidden_questions: &[HiddenQuestion],
    lessons: &[String],
    draft: &str,
    fact_check: &FactCheckResult,
    deadline_directive: &str,
) -> String {
    let lessons_text = if lessons.is_empty() {
        "No supervisor prohibitions recorded.".to_string()
    } else {
        lessons
            .iter()
            .map(|rule| format!("- {rule}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let fact_json = serde_json::to_string_pretty(fact_check)
        .unwrap_or_else(|_| "{\"passed\":false}".to_string());
    let source_excerpt: String = masked_source.chars().take(12_000).collect();
    format!(
        "## Blind audit packet\n\n### Anonymized source document\n{}\n\n### Retrieved Base #1 excerpts\n{}\n\n### Hidden questions checklist\n{}\n\n### lessons_learned rules\n{}\n\n### Statutory deadline directive\n{}\n\n### Deterministic Rust fact-check report\n{}\n\n### Current draft under audit\n{}",
        source_excerpt,
        rag_context,
        hidden_questions_text(hidden_questions),
        lessons_text,
        deadline_directive,
        fact_json,
        draft
    )
}

fn build_rag_context(citations: &[crate::models::RagChunk]) -> String {
    if citations.is_empty() {
        return "No Base #1 excerpts were retrieved.".to_string();
    }
    citations
        .iter()
        .map(|chunk| {
            format!(
                "### [ref:{}] {} — {}\nSource file: {}\nEdition: {}\n{}",
                chunk.chunk_id,
                chunk.doc_name,
                chunk.article_ref,
                chunk.source_file,
                chunk.edition_date.as_deref().unwrap_or("unknown"),
                chunk.content
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn build_template_context(templates: &[crate::models::TemplateHit]) -> String {
    if templates.is_empty() {
        return "No Base #2 reference letters were retrieved.".to_string();
    }
    templates
        .iter()
        .take(2)
        .map(|template| {
            let excerpt: String = template.example_md.chars().take(1_800).collect();
            format!(
                "### Base #2 reference: {} [{}] (approved: {})\nTrigger: {}\n{}",
                template.name,
                template.category,
                template.is_user_approved,
                template.trigger_description,
                excerpt
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn string_array(value: &Value, camel: &str, snake: &str) -> Vec<String> {
    value
        .get(camel)
        .or_else(|| value.get(snake))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_web_checks(value: Option<&Value>) -> Vec<WebCheck> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| WebCheck {
            citation: item
                .get("citation")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            is_active: item
                .get("isActive")
                .or_else(|| item.get("is_active"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            edition_date: item
                .get("editionDate")
                .or_else(|| item.get("edition_date"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            source_url: item
                .get("sourceUrl")
                .or_else(|| item.get("source_url"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
        .collect()
}

fn parse_issues(value: Option<&Value>) -> Vec<JudgeIssue> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let message = item.get("message").and_then(Value::as_str)?;
            let severity = item
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("warning");
            Some(JudgeIssue {
                severity: severity.to_string(),
                message: message.to_string(),
                citation: item
                    .get("citation")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            })
        })
        .collect()
}

fn verdict_from_value(value: &Value, deterministic: &FactCheckResult) -> JudgeVerdict {
    let status_raw = value
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("REJECT")
        .to_ascii_uppercase();
    let mut critical_errors = string_array(value, "criticalErrors", "critical_errors");
    let style_warnings = string_array(value, "styleWarnings", "style_warnings");
    let web_checks = parse_web_checks(
        value
            .get("webChecks")
            .or_else(|| value.get("web_checks")),
    );
    let mut issues = parse_issues(value.get("issues"));

    for error in &deterministic.critical_errors {
        if !critical_errors.iter().any(|existing| existing == error) {
            critical_errors.push(error.clone());
        }
    }
    for issue in &deterministic.issues {
        if issue.severity == "critical"
            && !issues.iter().any(|existing| existing.message == issue.message)
        {
            issues.push(JudgeIssue {
                severity: "critical".to_string(),
                message: issue.message.clone(),
                citation: Some(issue.code.clone()),
            });
        }
    }
    if issues.is_empty() {
        for error in &critical_errors {
            issues.push(JudgeIssue {
                severity: "critical".to_string(),
                message: error.clone(),
                citation: None,
            });
        }
    }

    let mut status = if status_raw == "APPROVE" {
        JudgeStatus::Approve
    } else {
        JudgeStatus::Reject
    };
    if !critical_errors.is_empty() || !deterministic.passed {
        status = JudgeStatus::Reject;
    }

    JudgeVerdict {
        status,
        critical_errors,
        style_warnings,
        deterministic_checks_passed: deterministic.passed,
        web_checks,
        issues,
    }
}

fn parse_judge_verdict(response_text: &str, deterministic: &FactCheckResult) -> JudgeVerdict {
    match extract_json_block(response_text) {
        Ok(value) => verdict_from_value(&value, deterministic),
        Err(error) => {
            let message = format!("Blind Judge returned invalid audit JSON: {error}");
            let mut critical_errors = deterministic.critical_errors.clone();
            if !critical_errors.contains(&message) {
                critical_errors.push(message.clone());
            }
            let mut issues = deterministic
                .issues
                .iter()
                .map(|issue| JudgeIssue {
                    severity: issue.severity.clone(),
                    message: issue.message.clone(),
                    citation: Some(issue.code.clone()),
                })
                .collect::<Vec<_>>();
            issues.push(JudgeIssue {
                severity: "critical".to_string(),
                message,
                citation: None,
            });
            JudgeVerdict {
                status: JudgeStatus::Reject,
                critical_errors,
                style_warnings: Vec::new(),
                deterministic_checks_passed: deterministic.passed,
                web_checks: Vec::new(),
                issues,
            }
        }
    }
}

fn deterministic_issue_to_prompt(issue: &FactCheckIssue) -> String {
    format!("[{}] {}", issue.code, issue.message)
}

pub async fn run_pipeline(
    db: &DbState,
    pii: &PiiShield,
    rag: &HybridRag,
    provider: &dyn LlmProvider,
    case_id: &str,
    options: &PipelineRunOptions,
    shield_locked: bool,
    progress: Option<Arc<ProgressCallback>>,
) -> Result<PipelineResult, AppError> {
    let started = Instant::now();
    let context = load_case_context(db, case_id)?;
    let deadline = compute_deadline(db, case_id, &context, options)?;
    let deadline_directive = deadline_directive_text(deadline.as_ref());

    let hidden_questions = if options.hidden_questions.is_empty() {
        context.hidden_questions.clone()
    } else {
        options.hidden_questions.clone()
    };

    let mut accumulator = UsageAccumulator::default();
    let mut pii_redacted_count = 0u32;

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::PiiScan,
        0,
        started,
        0,
        0.0,
        "PII Shield: masking source and case context before any outbound LLM call",
        None,
    );

    let (masked_source, source_redacted) = {
        let connection = db.connection()?;
        let scan = pii.scan_text(
            Some(&connection),
            Some(case_id),
            &context.source_md,
            true,
            true,
            shield_locked,
        )?;
        (scan.masked_text, scan.redacted_count as u32)
    };
    pii_redacted_count = pii_redacted_count.saturating_add(source_redacted);

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::PiiScan,
        0,
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        format!("PII Shield active: {source_redacted} value(s) masked"),
        None,
    );

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::HybridRag,
        0,
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        "Hybrid RAG: querying Base #1 (FTS5 + sqlite-vec + RRF) and Base #2 reference style examples",
        None,
    );

    let mut query_parts = vec![context.title.clone()];
    if let Some(tone) = options.tone.as_deref() {
        if !tone.trim().is_empty() {
            query_parts.push(tone.to_string());
        }
    }
    query_parts.extend(options.theses.clone());
    query_parts.push(masked_source.chars().take(2_400).collect());
    let rag_query = query_parts.join("\n");
    let rag_request = RagSearchRequest {
        query: rag_query,
        top_k: Some(5),
        include_laws: Some(true),
        include_templates: Some(true),
        category: None,
    };
    let rag_response = rag.search(db, &rag_request).await?;
    let rag_elapsed_ms = rag_response.elapsed_ms;
    let citations = rag_response.citations.clone();
    let templates = rag_response.templates.clone();
    let laws = rag_response.laws;
    let rag_context = build_rag_context(&laws);
    let template_context = build_template_context(&templates);
    let reference_texts: Vec<String> = laws
        .iter()
        .map(|chunk| format!("{}\n{}\n{}", chunk.doc_name, chunk.article_ref, chunk.content))
        .collect();
    let retrieved_ids: Vec<String> = citations.iter().map(|item| item.chunk_id.clone()).collect();

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::HybridRag,
        0,
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        format!(
            "Hybrid RAG retrieved {} law chunk(s) and {} reference template(s) in {} ms",
            citations.len(),
            templates.len(),
            rag_elapsed_ms
        ),
        None,
    );

    let max_iterations = options
        .max_iterations
        .unwrap_or(MAX_PIPELINE_ITERATIONS)
        .clamp(1, MAX_PIPELINE_ITERATIONS);
    let mut iteration = 1u32;
    let mut iterations_run = 0u32;
    let mut revision_notes: Vec<String> = Vec::new();
    let mut initial_draft_masked: Option<String> = None;
    let mut final_draft_masked = String::new();
    let mut final_fact_check = FactCheckResult {
        passed: false,
        checked_facts: 0,
        critical_errors: vec!["Pipeline did not execute fact checking".to_string()],
        issues: Vec::new(),
    };
    let mut final_verdict = JudgeVerdict {
        status: JudgeStatus::Reject,
        critical_errors: vec!["Pipeline did not execute the Blind Judge".to_string()],
        style_warnings: Vec::new(),
        deterministic_checks_passed: false,
        web_checks: Vec::new(),
        issues: Vec::new(),
    };

    while iteration <= max_iterations {
        iterations_run = iteration;

        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::Executor,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            format!("Executor: drafting letter (iteration {iteration}/{max_iterations})"),
            None,
        );

        let executor_user = build_executor_user_message(
            &context,
            &masked_source,
            options,
            &hidden_questions,
            &rag_context,
            &template_context,
            &deadline_directive,
            &revision_notes,
        );
        let executor_request = LlmRequest::new(
            AgentRole::Executor,
            vec![
                ChatMessage::system(EXECUTOR_SYSTEM_PROMPT),
                ChatMessage::user(executor_user),
            ],
        );
        let (executor_request, executor_redacted) = {
            let connection = db.connection()?;
            sanitize_request(pii, &connection, case_id, shield_locked, executor_request)?
        };
        pii_redacted_count = pii_redacted_count.saturating_add(executor_redacted);

        let tokens_snapshot = accumulator.usage.total_tokens;
        let cost_snapshot = accumulator.estimated_cost_usd;
        let progress_for_chunks = progress.as_ref().map(Arc::clone);
        let case_for_chunks = case_id.to_string();
        let on_chunk = Box::new(move |chunk: String| {
            emit_progress(
                progress_for_chunks.as_ref(),
                &case_for_chunks,
                PipelineStep::Executor,
                iteration,
                started,
                tokens_snapshot,
                cost_snapshot,
                format!("Streaming draft (iteration {iteration})"),
                Some(chunk),
            );
        });
        let executor_response = provider
            .stream_text(executor_request, on_chunk)
            .await
            .map_err(AppError::from)?;
        accumulator.record(&executor_response);
        let raw_draft = executor_response.text.trim().to_string();
        if raw_draft.is_empty() {
            return Err(AppError::Llm(
                "Executor returned an empty draft".to_string(),
            ));
        }
        if initial_draft_masked.is_none() {
            initial_draft_masked = Some(raw_draft.clone());
        }
        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::Executor,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            format!("Executor finished iteration {iteration}"),
            None,
        );

        let mut draft_md = raw_draft;

        if options.enable_stylizer {
            emit_progress(
                progress.as_ref(),
                case_id,
                PipelineStep::Stylizer,
                iteration,
                started,
                accumulator.usage.total_tokens,
                accumulator.estimated_cost_usd,
                "Anti-Slop Stylizer: deterministic filter + [[LOCK_n]] legal fact freezing + Base #2 rhythm pass",
                None,
            );
            let pre_stylizer = draft_md.clone();
            let deterministic = deterministic_stylize(&draft_md);
            let locked = lock_legal_facts(&deterministic);
            let rhythm = reference_rhythm_summary(&templates);
            let stylizer_system = format!(
                "{STYLIZER_SYSTEM_PROMPT}\n\nBase #2 reference letter rhythm statistics:\n{rhythm}"
            );
            let stylizer_request = LlmRequest::new(
                AgentRole::Stylizer,
                vec![
                    ChatMessage::system(stylizer_system),
                    ChatMessage::user(locked.locked.clone()),
                ],
            );
            let (stylizer_request, stylizer_redacted) = {
                let connection = db.connection()?;
                sanitize_request(pii, &connection, case_id, shield_locked, stylizer_request)?
            };
            pii_redacted_count = pii_redacted_count.saturating_add(stylizer_redacted);
            let stylizer_response = provider
                .generate_text(stylizer_request)
                .await
                .map_err(AppError::from)?;
            accumulator.record(&stylizer_response);
            let styled_locked = stylizer_response.text.trim().to_string();
            match unlock_locked_text(&styled_locked, &locked.locked, &locked.tokens) {
                Some(restored) => {
                    draft_md = restored;
                    emit_progress(
                        progress.as_ref(),
                        case_id,
                        PipelineStep::Stylizer,
                        iteration,
                        started,
                        accumulator.usage.total_tokens,
                        accumulator.estimated_cost_usd,
                        format!(
                            "Anti-Slop Stylizer completed with all {} lock token(s) intact",
                            locked.tokens.len()
                        ),
                        None,
                    );
                }
                None => {
                    draft_md = pre_stylizer;
                    emit_progress(
                        progress.as_ref(),
                        case_id,
                        PipelineStep::Stylizer,
                        iteration,
                        started,
                        accumulator.usage.total_tokens,
                        accumulator.estimated_cost_usd,
                        "Stylizer altered or dropped [[LOCK_n]] tokens — rolled back to pre-stylizer draft",
                        None,
                    );
                }
            }
        } else {
            emit_progress(
                progress.as_ref(),
                case_id,
                PipelineStep::Stylizer,
                iteration,
                started,
                accumulator.usage.total_tokens,
                accumulator.estimated_cost_usd,
                "Anti-Slop Stylizer disabled by options",
                None,
            );
        }

        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::FactCheck,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            "Rust Fact-Checker: verifying dates, numbers, case IDs, PII placeholders, chunk anchors and statutory citations",
            None,
        );
        let fact_check = check_draft_facts(
            &masked_source,
            &draft_md,
            &reference_texts,
            Some(&deadline_directive),
            &retrieved_ids,
        );
        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::FactCheck,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            if fact_check.passed {
                format!(
                    "Rust Fact-Checker passed ({} fact(s) verified)",
                    fact_check.checked_facts
                )
            } else {
                format!(
                    "Rust Fact-Checker failed: {} critical error(s)",
                    fact_check.critical_errors.len()
                )
            },
            None,
        );

        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::Judge,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            "Blind Judge: independent clean-context audit",
            None,
        );
        let judge_user = build_judge_user_message(
            &masked_source,
            &rag_context,
            &hidden_questions,
            &context.lessons,
            &draft_md,
            &fact_check,
            &deadline_directive,
        );
        let judge_request = LlmRequest::new(
            AgentRole::Judge,
            vec![
                ChatMessage::system(JUDGE_SYSTEM_PROMPT),
                ChatMessage::user(judge_user),
            ],
        )
        .with_web_search(options.use_web_search)
        .with_temperature(0.0);
        let (judge_request, judge_redacted) = {
            let connection = db.connection()?;
            sanitize_request(pii, &connection, case_id, shield_locked, judge_request)?
        };
        pii_redacted_count = pii_redacted_count.saturating_add(judge_redacted);
        let judge_response = provider
            .generate_text(judge_request)
            .await
            .map_err(AppError::from)?;
        accumulator.record(&judge_response);
        let verdict = parse_judge_verdict(&judge_response.text, &fact_check);

        final_draft_masked = draft_md.clone();
        final_fact_check = fact_check.clone();
        final_verdict = verdict.clone();

        let verdict_label = match verdict.status {
            JudgeStatus::Approve => "APPROVE",
            JudgeStatus::Reject => "REJECT",
        };
        emit_progress(
            progress.as_ref(),
            case_id,
            PipelineStep::Judge,
            iteration,
            started,
            accumulator.usage.total_tokens,
            accumulator.estimated_cost_usd,
            format!(
                "Blind Judge verdict: {} (critical errors: {}, issues: {})",
                verdict_label,
                verdict.critical_errors.len(),
                verdict.issues.len()
            ),
            None,
        );

        if verdict.status == JudgeStatus::Approve && fact_check.passed {
            break;
        }

        if iteration < max_iterations {
            let mut notes: Vec<String> = Vec::new();
            for error in &verdict.critical_errors {
                if !notes.iter().any(|existing| existing == error) {
                    notes.push(error.clone());
                }
            }
            for issue in &fact_check.issues {
                if issue.severity == "critical" {
                    let rendered = deterministic_issue_to_prompt(issue);
                    if !notes.iter().any(|existing| existing == &rendered) {
                        notes.push(rendered);
                    }
                }
            }
            if notes.is_empty() {
                notes.push(
                    "Blind Judge requested revision; strengthen legal reasoning and citations."
                        .to_string(),
                );
            }
            revision_notes = notes;
            emit_progress(
                progress.as_ref(),
                case_id,
                PipelineStep::Judge,
                iteration,
                started,
                accumulator.usage.total_tokens,
                accumulator.estimated_cost_usd,
                format!(
                    "Routing {} critical error(s) back to Executor for iteration {}",
                    revision_notes.len(),
                    iteration + 1
                ),
                None,
            );
        } else {
            emit_progress(
                progress.as_ref(),
                case_id,
                PipelineStep::Judge,
                iteration,
                started,
                accumulator.usage.total_tokens,
                accumulator.estimated_cost_usd,
                "Blind Judge rejected final draft and maximum iteration bound was reached",
                None,
            );
        }

        iteration += 1;
    }

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::Unmask,
        iterations_run.max(1),
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        "Deterministic PII unmasking of final letter",
        None,
    );
    let (unmasked_final, initial_draft_unmasked, unresolved_tokens) = {
        let connection = db.connection()?;
        let final_result = pii.unmask(&connection, case_id, &final_draft_masked)?;
        let initial_unmasked = match initial_draft_masked.as_deref() {
            Some(md) => Some(pii.unmask(&connection, case_id, md)?.restored_text),
            None => None,
        };
        (
            final_result.restored_text,
            initial_unmasked,
            final_result.unresolved_tokens,
        )
    };

    let tokens_used = accumulator.usage.total_tokens;
    let estimated_cost_usd = accumulator.estimated_cost_usd;
    let judge_report_json = serde_json::to_string(&final_verdict).map_err(|error| {
        AppError::Task(format!("failed to serialize judge verdict: {error}"))
    })?;
    {
        let connection = db.connection()?;
        connection.execute(
            "UPDATE cases SET final_letter_md = ?1, initial_draft_md = ?2, judge_report_json = ?3, tokens_used = tokens_used + ?4, estimated_cost_usd = estimated_cost_usd + ?5, updated_at = ?6 WHERE id = ?7",
            params![
                unmasked_final,
                initial_draft_unmasked,
                judge_report_json,
                i64::from(tokens_used),
                estimated_cost_usd,
                Utc::now().to_rfc3339(),
                case_id
            ],
        )?;
    }

    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::Unmask,
        iterations_run.max(1),
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        format!(
            "PII unmasking complete: {} unresolved token(s)",
            unresolved_tokens.len()
        ),
        None,
    );
    emit_progress(
        progress.as_ref(),
        case_id,
        PipelineStep::Done,
        iterations_run.max(1),
        started,
        accumulator.usage.total_tokens,
        accumulator.estimated_cost_usd,
        "Pipeline complete",
        None,
    );

    Ok(PipelineResult {
        case_id: case_id.to_string(),
        iterations: iterations_run.max(1),
        masked_source_md: masked_source,
        initial_draft_md: initial_draft_unmasked,
        final_letter_masked_md: final_draft_masked,
        final_letter_md: unmasked_final,
        citations,
        templates,
        deadline,
        fact_check: final_fact_check,
        judge_verdict: final_verdict,
        pii_redacted_count,
        unresolved_tokens,
        tokens_used,
        estimated_cost_usd,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use serde_json::{json, Value};

    use crate::llm::embeddings::{HashEmbeddingBackend, LocalEmbeddingBackend};
    use crate::llm::{
        build_response, HealthStatus, LlmError, LlmRequest, LlmResponse, TokenUsage,
    };
    use crate::models::{
        KnowledgeBaseKind, PipelineStep, UpsertPipelineCaseRequest,
    };
    use crate::parser::indexer::index_knowledge_folder;
    use crate::pii::crypto::PiiCrypto;
    use crate::ocr::OcrService;

    struct MockPipelineProvider {
        executor_calls: Mutex<u32>,
        judge_calls: Mutex<u32>,
        stylizer_calls: Mutex<u32>,
        recorded_requests: Mutex<Vec<LlmRequest>>,
    }

    impl MockPipelineProvider {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                executor_calls: Mutex::new(0),
                judge_calls: Mutex::new(0),
                stylizer_calls: Mutex::new(0),
                recorded_requests: Mutex::new(Vec::new()),
            })
        }

        fn record(&self, request: &LlmRequest) {
            if let Ok(mut guard) = self.recorded_requests.lock() {
                guard.push(request.clone());
            }
        }

        fn executor_draft(&self, source_masked: &str) -> String {
            let mut calls = match self.executor_calls.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            *calls += 1;
            let call = *calls;
            let has_tokens = source_masked.contains("[INN_1]");
            let token_line = if has_tokens {
                "Заявитель [PERSON_1] (ИНН [INN_1])"
            } else {
                "Заявитель"
            };
            if call == 1 {
                format!(
                    "Уважаемый руководитель!\n\nПо протоколу № 12-34/2025 от 12.05.2025 и ст. 8.2 КоАП РФ {token_line} обязан устранить нарушение. Назначен штраф 999 999 руб."
                )
            } else {
                format!(
                    "Уважаемый руководитель!\n\nПо протоколу № 12-34/2025 от 12.05.2025 и ст. 8.2 КоАП РФ {token_line} обязан устранить нарушение в установленный срок."
                )
            }
        }
    }

    #[async_trait]
    impl LlmProvider for MockPipelineProvider {
        async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
            self.record(&req);
            match req.role {
                AgentRole::Executor => {
                    let source = req
                        .messages
                        .iter()
                        .find(|message| message.role == crate::llm::ChatRole::User)
                        .map(|message| message.content.clone())
                        .unwrap_or_default();
                    let draft = self.executor_draft(&source);
                    Ok(build_response(
                        "mock",
                        "mock-model",
                        draft,
                        TokenUsage::new(100, 50),
                        Some("stop".to_string()),
                        Vec::new(),
                    ))
                }
                AgentRole::Stylizer => {
                    let mut calls = match self.stylizer_calls.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    *calls += 1;
                    let locked_text = req
                        .messages
                        .iter()
                        .find(|message| message.role == crate::llm::ChatRole::User)
                        .map(|message| message.content.clone())
                        .unwrap_or_default();
                    Ok(build_response(
                        "mock",
                        "mock-model",
                        locked_text,
                        TokenUsage::new(40, 20),
                        Some("stop".to_string()),
                        Vec::new(),
                    ))
                }
                AgentRole::Judge => {
                    let mut calls = match self.judge_calls.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    *calls += 1;
                    let verdict = if *calls == 1 {
                        json!({
                            "status": "REJECT",
                            "criticalErrors": ["Remove unsupported penalty amount 999999"],
                            "styleWarnings": ["Tighten paragraph cadence"],
                            "deterministicChecksPassed": false,
                            "webChecks": [],
                            "issues": [{
                                "severity": "critical",
                                "message": "Remove unsupported penalty amount 999999"
                            }]
                        })
                    } else {
                        json!({
                            "status": "APPROVE",
                            "criticalErrors": [],
                            "styleWarnings": [],
                            "deterministicChecksPassed": true,
                            "webChecks": [{
                                "citation": "ст. 8.2 КоАП РФ",
                                "isActive": true,
                                "editionDate": "2025-01-01",
                                "sourceUrl": "https://pravo.gov.ru"
                            }],
                            "issues": []
                        })
                    };
                    let response = build_response(
                        "mock",
                        "mock-model",
                        verdict.to_string(),
                        TokenUsage::new(80, 40),
                        Some("stop".to_string()),
                        Vec::new(),
                    );
                    Ok(response)
                }
                _ => Ok(build_response(
                    "mock",
                    "mock-model",
                    String::new(),
                    TokenUsage::new(1, 1),
                    Some("stop".to_string()),
                    Vec::new(),
                )),
            }
        }

        async fn generate_json(
            &self,
            req: LlmRequest,
            _json_schema: Value,
        ) -> Result<Value, LlmError> {
            let response = self.generate_text(req).await?;
            extract_json_block(&response.text)
        }

        async fn stream_text(
            &self,
            req: LlmRequest,
            on_chunk: Box<dyn Fn(String) + Send>,
        ) -> Result<LlmResponse, LlmError> {
            self.record(&req);
            let source = req
                .messages
                .iter()
                .find(|message| message.role == crate::llm::ChatRole::User)
                .map(|message| message.content.clone())
                .unwrap_or_default();
            let draft = self.executor_draft(&source);
            on_chunk(draft.clone());
            Ok(build_response(
                "mock",
                "mock-model",
                draft,
                TokenUsage::new(100, 50),
                Some("stop".to_string()),
                Vec::new(),
            ))
        }

        async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
            HashEmbeddingBackend::new().embed_sync(&texts)
        }

        async fn health_check(&self) -> Result<HealthStatus, LlmError> {
            Ok(HealthStatus {
                ok: true,
                latency_ms: 1,
                models: vec!["mock-model".to_string()],
                message: "ok".to_string(),
                provider_id: Some("mock".to_string()),
                model: Some("mock-model".to_string()),
            })
        }
    }

    fn temp_root(label: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "verdict-desk-pipeline-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    async fn seed_case_and_laws(
        root: &std::path::Path,
    ) -> Result<(DbState, PiiShield, HybridRag), AppError> {
        let laws_dir = root.join("laws");
        let model_dir = root.join("models");
        std::fs::create_dir_all(&laws_dir)?;
        std::fs::create_dir_all(&model_dir)?;
        std::fs::write(
            laws_dir.join("koap.txt"),
            "КоАП РФ\n\nСтатья 8.2. Несоблюдение требований\n\nНесоблюдение экологических требований влечёт административную ответственность и штраф для юридических лиц.",
        )?;
        let templates_dir = root.join("templates");
        std::fs::create_dir_all(&templates_dir)?;
        std::fs::write(
            templates_dir.join("response.txt"),
            "# Ответ на обращение\n\nУважаемый заявитель! Рассмотрев Ваше обращение, сообщаем следующее. Изложенные доводы проверены в установленном порядке. По результатам проверки приняты меры реагирования.",
        )?;
        let state = crate::db::initialize(&root.join("db"))?;
        let ocr = OcrService::new(model_dir);
        let pii = PiiShield::from_crypto(PiiCrypto::with_key([42u8; 32]));
        let embeddings = Arc::new(crate::llm::LocalEmbeddings::new());
        let laws_request = crate::models::IndexFolderRequest {
            base: KnowledgeBaseKind::Laws,
            folder_path: laws_dir.to_string_lossy().into_owned(),
            mask_pii: true,
        };
        index_knowledge_folder(&state, &ocr, &pii, &embeddings, &laws_request, None).await?;
        let templates_request = crate::models::IndexFolderRequest {
            base: KnowledgeBaseKind::Templates,
            folder_path: templates_dir.to_string_lossy().into_owned(),
            mask_pii: true,
        };
        index_knowledge_folder(
            &state,
            &ocr,
            &pii,
            &embeddings,
            &templates_request,
            None,
        )
        .await?;
        Ok((state, pii, HybridRag::new(embeddings)))
    }

    #[tokio::test]
    async fn end_to_end_pipeline_masks_unmasks_and_revises_after_blind_judge() -> Result<(), AppError> {
        let root = temp_root("e2e");
        let (state, pii, rag) = seed_case_and_laws(&root).await?;
        let source = "В Росприроднадзор поступило обращение. Заявитель Иванов И.И., ИНН 7707083893, просит проверить нарушение по протоколу № 12-34/2025 от 12.05.2025 по ст. 8.2 КоАП РФ.";
        {
            let connection = state.connection()?;
            crate::pii::vault::ensure_case_exists(&connection, "pipeline-case", "Pipeline case")?;
            connection.execute(
                "UPDATE cases SET title = ?1, category = ?2, source_md = ?3, created_at = ?4, updated_at = ?4 WHERE id = ?5",
                params![
                    "Проверка обращения",
                    "environment",
                    source,
                    "2025-05-01T09:00:00Z",
                    "pipeline-case"
                ],
            )?;
        }

        let provider = MockPipelineProvider::new();
        let events = Arc::new(Mutex::new(Vec::<PipelineProgressEvent>::new()));
        let sink_events = Arc::clone(&events);
        let callback: Arc<ProgressCallback> = Arc::new(move |event: PipelineProgressEvent| {
            if let Ok(mut guard) = sink_events.lock() {
                guard.push(event);
            }
        });
        let options = PipelineRunOptions {
            enable_stylizer: true,
            use_web_search: true,
            max_iterations: Some(3),
            tone: Some("Explanation".to_string()),
            theses: vec!["Привлечь к ответственности по ст. 8.2 КоАП РФ".to_string()],
            hidden_questions: Vec::new(),
            registration_date: Some("2025-05-01".to_string()),
            offense_date: Some("2025-01-01".to_string()),
            today: Some("2025-06-10".to_string()),
        };

        let result = run_pipeline(
            &state,
            &pii,
            &rag,
            provider.as_ref(),
            "pipeline-case",
            &options,
            true,
            Some(callback),
        )
        .await?;

        assert_eq!(result.iterations, 2, "judge rejection should trigger one revision");
        assert_eq!(result.judge_verdict.status, JudgeStatus::Approve);
        assert!(result.fact_check.passed);
        assert_eq!(result.pii_redacted_count > 0, true);
        assert!(result.masked_source_md.contains("[PERSON_1]"));
        assert!(result.masked_source_md.contains("[INN_1]"));
        assert!(!result.masked_source_md.contains("Иванов"));
        assert!(!result.masked_source_md.contains("7707083893"));
        assert!(result.final_letter_md.contains("Иванов"));
        assert!(result.final_letter_md.contains("7707083893"));
        assert!(!result.final_letter_masked_md.contains("Иванов"));
        assert!(!result.final_letter_md.contains("999 999"));
        assert!(result.final_letter_md.contains("12.05.2025"));
        assert!(result.final_letter_md.contains("8.2"));
        assert!(!result.citations.is_empty(), "Base #1 citations should be retrieved");
        assert!(!result.templates.is_empty(), "Base #2 reference template should be retrieved");
        assert!(result.deadline.is_some());

        let recorded = provider
            .recorded_requests
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        assert!(!recorded.is_empty());
        for request in &recorded {
            for message in &request.messages {
                assert!(
                    !message.content.contains("Иванов И.И."),
                    "raw PII leaked to outbound LLM request"
                );
                assert!(
                    !message.content.contains("7707083893"),
                    "raw INN leaked to outbound LLM request"
                );
            }
        }
        let judge_requests: Vec<&LlmRequest> = recorded
            .iter()
            .filter(|request| request.role == AgentRole::Judge)
            .collect();
        assert_eq!(judge_requests.len(), 2);
        for request in &judge_requests {
            assert!(request.use_web_search);
            let joined: String = request
                .messages
                .iter()
                .map(|message| message.content.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!joined.contains("REVISION DIRECTIVES"));
            assert!(!joined.contains("EXECUTOR_SYSTEM"));
            assert!(!joined.contains("черновик исполнителя"));
        }

        let event_snapshot = events
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let steps: HashSet<PipelineStep> =
            event_snapshot.iter().map(|event| event.step.clone()).collect();
        assert!(steps.contains(&PipelineStep::PiiScan));
        assert!(steps.contains(&PipelineStep::HybridRag));
        assert!(steps.contains(&PipelineStep::Executor));
        assert!(steps.contains(&PipelineStep::Stylizer));
        assert!(steps.contains(&PipelineStep::FactCheck));
        assert!(steps.contains(&PipelineStep::Judge));
        assert!(steps.contains(&PipelineStep::Unmask));
        assert!(steps.contains(&PipelineStep::Done));
        assert!(event_snapshot
            .iter()
            .any(|event| event.stream_chunk.is_some()));
        assert!(event_snapshot
            .iter()
            .any(|event| event.step == PipelineStep::Done && event.tokens_used.unwrap_or(0) > 0));

        let stored_final: String = state.connection()?.query_row(
            "SELECT COALESCE(final_letter_md, '') FROM cases WHERE id = 'pipeline-case'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(stored_final, result.final_letter_md);
        let stored_deadline: Option<String> = state.connection()?.query_row(
            "SELECT deadline_date FROM cases WHERE id = 'pipeline-case'",
            [],
            |row| row.get(0),
        )?;
        assert!(stored_deadline.is_some());

        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn judge_verdict_override_rejects_when_deterministic_check_fails() {
        let fact = FactCheckResult {
            passed: false,
            checked_facts: 1,
            critical_errors: vec!["fabricated number 999".to_string()],
            issues: vec![FactCheckIssue {
                code: "fabricated_number".to_string(),
                severity: "critical".to_string(),
                message: "fabricated number 999".to_string(),
                detail: "999".to_string(),
            }],
        };
        let verdict = parse_judge_verdict(
            r#"{"status":"APPROVE","criticalErrors":[],"styleWarnings":[],"deterministicChecksPassed":true,"webChecks":[]}"#,
            &fact,
        );
        assert_eq!(verdict.status, JudgeStatus::Reject);
        assert!(!verdict.deterministic_checks_passed);
        assert!(verdict
            .critical_errors
            .iter()
            .any(|error| error.contains("fabricated number")));
        assert!(verdict.issues.iter().any(|issue| issue.severity == "critical"));
    }

    #[test]
    fn upsert_request_shape_is_serializable() {
        let request = UpsertPipelineCaseRequest {
            case_id: None,
            title: "Test".to_string(),
            source_md: "Text".to_string(),
            category: None,
            tone: None,
            registration_date: None,
            offense_date: None,
        };
        let raw = serde_json::to_string(&request).unwrap_or_default();
        assert!(raw.contains("\"sourceMd\""));
    }
}
