pub mod cases;
pub mod deadlines;
pub mod geomap;
pub mod graph;
pub mod ingestion;
pub mod pii;
pub mod pipeline;
pub mod rag;
pub mod settings;

use tauri::State;

use crate::db::DbState;
use crate::error::AppError;
use crate::models::DbHealth;

#[tauri::command]
pub async fn get_db_health(state: State<'_, DbState>) -> Result<DbHealth, AppError> {
    let db_state = state.inner().clone();

    tokio::task::spawn_blocking(move || db_state.health())
        .await
        .map_err(|error| AppError::Task(format!("database health task failed: {error}")))?
}
