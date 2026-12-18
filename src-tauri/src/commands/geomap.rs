use tauri::State;

use crate::db::DbState;
use crate::error::AppError;
use crate::geomap;
use crate::models::{GeoMapPayload, GeoMapQuery};

#[tauri::command]
pub async fn query_geo_map(
    request: Option<GeoMapQuery>,
    state: State<'_, DbState>,
) -> Result<GeoMapPayload, AppError> {
    let db = state.inner().clone();
    let request = request.unwrap_or_default();
    tokio::task::spawn_blocking(move || -> Result<GeoMapPayload, AppError> {
        let connection = db.connection()?;
        geomap::query_geo_map(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("geo map query task failed: {error}")))?
}
