pub mod cases;
pub mod commands;
pub mod db;
pub mod geomap;
pub mod graph;
pub mod engine;
pub mod error;
pub mod llm;
pub mod models;
pub mod ocr;
pub mod parser;
pub mod pii;
pub mod pipeline;
pub mod rag;

use std::sync::Arc;
use std::time::Duration;

use tauri::Manager;

pub fn run() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| error::AppError::AppDataDir(error.to_string()))?;

            let db_state = db::initialize(&app_data_dir)?;
            let secrets = llm::SecretStore::new();
            let router = Arc::new(llm::LlmRouter::new(secrets));
            commands::settings::bootstrap_router(&db_state, &router)?;
            let ocr_service = ocr::OcrService::new(app_data_dir.join("ocr-models"));
            let idle_watcher = ocr_service.clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(60));
                loop {
                    ticker.tick().await;
                    idle_watcher.enforce_idle_unload();
                }
            });
            let pii_shield = Arc::new(pii::PiiShield::new(
                app_data_dir.join("pii-master.key"),
            ));
            app.manage(db_state);
            app.manage(commands::settings::LlmState { router });
            app.manage(commands::ingestion::IngestionState {
                ocr: ocr_service,
                pii: pii_shield,
                app_data_dir,
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_db_health,
            commands::settings::get_llm_settings,
            commands::settings::save_provider_config,
            commands::settings::delete_provider_config,
            commands::settings::save_api_key,
            commands::settings::delete_api_key,
            commands::settings::save_role_routes,
            commands::settings::set_ai_mode,
            commands::settings::set_single_key_selection,
            commands::settings::set_pii_shield_enabled,
            commands::settings::save_onboarding_state,
            commands::settings::initialize_workspace_folder,
            commands::settings::test_provider_connection,
            commands::ingestion::ingest_document,
            commands::ingestion::ingest_field_photo,
            commands::ingestion::index_knowledge_folder,
            commands::ingestion::run_ocr,
            commands::ingestion::get_ocr_status,
            commands::pii::scan_pii,
            commands::pii::add_manual_pii,
            commands::pii::remove_pii_token,
            commands::pii::unmask_pii,
            commands::pii::get_pii_vault,
            commands::pii::prepare_outbound_text,
            commands::rag::hybrid_rag_search,
            commands::rag::get_rag_stats,
            commands::deadlines::calculate_deadline,
            commands::deadlines::save_case_deadline,
            commands::deadlines::get_case_deadline,
            commands::deadlines::get_deadline_config,
            commands::deadlines::save_deadline_config,
            commands::pipeline::upsert_pipeline_case,
            commands::pipeline::run_pipeline,
            commands::pipeline::search_pipeline_rag,
            commands::cases::list_cases,
            commands::cases::create_case,
            commands::cases::get_case_detail,
            commands::cases::update_case,
            commands::cases::delete_case,
            commands::cases::get_case_tree,
            commands::cases::list_case_attachments,
            commands::cases::create_case_attachment,
            commands::cases::update_case_attachment,
            commands::cases::delete_case_attachment,
            commands::cases::list_case_documents,
            commands::cases::create_case_document,
            commands::cases::update_case_document,
            commands::cases::delete_case_document,
            commands::cases::list_case_timeline,
            commands::cases::create_timeline_event,
            commands::cases::update_timeline_event,
            commands::cases::delete_timeline_event,
            commands::graph::extract_case_graph,
            commands::graph::query_entity_graph,
            commands::graph::upsert_graph_node,
            commands::graph::upsert_graph_edge,
            commands::graph::delete_graph_node,
            commands::graph::delete_graph_edge,
            commands::geomap::query_geo_map
        ])
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("Failed to run Verdict Desk: {error}");
        std::process::exit(1);
    }
}
