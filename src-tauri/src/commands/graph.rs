use tauri::State;

use crate::db::DbState;
use crate::error::AppError;
use crate::graph;
use crate::models::{
    ExtractCaseGraphRequest, GraphEdge, GraphExtractionResult, GraphNode, GraphPayload,
    GraphQueryRequest, UpsertGraphEdgeRequest, UpsertGraphNodeRequest,
};

#[tauri::command]
pub async fn extract_case_graph(
    request: ExtractCaseGraphRequest,
    state: State<'_, DbState>,
) -> Result<GraphExtractionResult, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<GraphExtractionResult, AppError> {
        let connection = db.connection()?;
        graph::extract_case_graph(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph extraction task failed: {error}")))?
}

#[tauri::command]
pub async fn query_entity_graph(
    request: Option<GraphQueryRequest>,
    state: State<'_, DbState>,
) -> Result<GraphPayload, AppError> {
    let db = state.inner().clone();
    let request = request.unwrap_or_default();
    tokio::task::spawn_blocking(move || -> Result<GraphPayload, AppError> {
        let connection = db.connection()?;
        graph::query_entity_graph(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph query task failed: {error}")))?
}

#[tauri::command]
pub async fn upsert_graph_node(
    request: UpsertGraphNodeRequest,
    state: State<'_, DbState>,
) -> Result<GraphNode, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<GraphNode, AppError> {
        let connection = db.connection()?;
        graph::upsert_node_request(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph node upsert task failed: {error}")))?
}

#[tauri::command]
pub async fn upsert_graph_edge(
    request: UpsertGraphEdgeRequest,
    state: State<'_, DbState>,
) -> Result<GraphEdge, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<GraphEdge, AppError> {
        let connection = db.connection()?;
        graph::upsert_edge_request(&connection, &request)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph edge upsert task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_graph_node(
    node_id: String,
    state: State<'_, DbState>,
) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        graph::delete_graph_node(&connection, &node_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph node delete task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_graph_edge(
    edge_id: String,
    state: State<'_, DbState>,
) -> Result<bool, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<bool, AppError> {
        let connection = db.connection()?;
        graph::delete_graph_edge(&connection, &edge_id)
    })
    .await
    .map_err(|error| AppError::Task(format!("graph edge delete task failed: {error}")))?
}
