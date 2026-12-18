pub mod fact_checker;
pub mod prompts;
pub mod state_machine;
pub mod stylizer;

pub use fact_checker::{
    check_draft_facts, extract_facts, normalize_date_token, FactExtraction,
};
pub use prompts::{
    judge_json_schema, EXECUTOR_SYSTEM_PROMPT, JUDGE_SYSTEM_PROMPT, STYLIZER_SYSTEM_PROMPT,
};
pub use state_machine::{run_pipeline, ProgressCallback, MAX_PIPELINE_ITERATIONS};
pub use stylizer::{
    analyze_rhythm, deterministic_stylize, lock_legal_facts, reference_rhythm_summary,
    unlock_locked_text, LockedText, LockedToken, RhythmStats,
};
