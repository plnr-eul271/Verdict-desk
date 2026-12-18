use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use chrono::Utc;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::AppError;
use crate::models::{
    ExtractCaseGraphRequest, GraphCluster, GraphEdge, GraphExtractionResult, GraphNode,
    GraphNodeType, GraphPayload, GraphQueryRequest, GraphRelationType, UpsertGraphEdgeRequest,
    UpsertGraphNodeRequest,
};

#[derive(Debug, Default)]
pub struct ExtractedEntities {
    pub persons: Vec<String>,
    pub organizations: Vec<String>,
    pub cadastral_objects: Vec<String>,
    pub addresses: Vec<String>,
    pub inns: Vec<String>,
    pub ogrns: Vec<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SyncStats {
    pub nodes_created: usize,
    pub nodes_updated: usize,
    pub edges_created: usize,
    pub edges_updated: usize,
}

impl SyncStats {
    fn add_node(&mut self, created: bool) {
        if created {
            self.nodes_created += 1;
        } else {
            self.nodes_updated += 1;
        }
    }

    fn add_edge(&mut self, created: bool) {
        if created {
            self.edges_created += 1;
        } else {
            self.edges_updated += 1;
        }
    }
}

pub fn normalize_key(raw: &str) -> String {
    let lowered = raw.to_lowercase();
    let mut output = String::with_capacity(lowered.len());
    let mut last_space = true;
    for character in lowered.chars() {
        let keep = character.is_alphanumeric()
            || matches!(character, ':' | '-' | '.' | '/' | '№');
        if keep {
            output.push(character);
            last_space = false;
        } else if character.is_whitespace() && !last_space {
            output.push(' ');
            last_space = true;
        }
    }
    output.trim().trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':')).to_string()
}

fn validate_attributes(raw: Option<&str>) -> Result<String, AppError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            let parsed: Value = serde_json::from_str(value)
                .map_err(|error| AppError::Settings(format!("invalid graph attributes JSON: {error}")))?;
            if parsed.is_object() {
                Ok(parsed.to_string())
            } else {
                Err(AppError::Settings(
                    "graph attributes JSON must be an object".to_string(),
                ))
            }
        }
        None => Ok("{}".to_string()),
    }
}

fn merge_json_objects(existing: &str, incoming: &str) -> String {
    let mut base = serde_json::from_str::<Value>(existing)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(incoming) {
        for (key, value) in map {
            if !value.is_null() {
                base.insert(key, value);
            }
        }
    }
    Value::Object(base).to_string()
}

fn node_exists(connection: &Connection, node_id: &str) -> Result<bool, AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM graph_nodes WHERE id = ?1)",
        [node_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn fetch_graph_node(connection: &Connection, node_id: &str) -> Result<Option<GraphNode>, AppError> {
    let row = connection
        .query_row(
            "SELECT n.id, n.node_type, n.normalized_key, n.label, n.sublabel, n.ref_id, n.attributes_json, n.created_at, n.updated_at, (SELECT COUNT(*) FROM graph_edges e WHERE e.source_id = n.id OR e.target_id = n.id) FROM graph_nodes n WHERE n.id = ?1",
            [node_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                    row.get::<_, i64>(9)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        node_type_raw,
        normalized_key,
        label,
        sublabel,
        ref_id,
        attributes_json,
        created_at,
        updated_at,
        degree,
    )) = row
    else {
        return Ok(None);
    };
    Ok(Some(GraphNode {
        id,
        node_type: GraphNodeType::parse(&node_type_raw)?,
        normalized_key,
        label,
        sublabel,
        ref_id,
        attributes_json,
        degree: degree.max(0) as usize,
        created_at,
        updated_at,
    }))
}

fn fetch_graph_edge(connection: &Connection, edge_id: &str) -> Result<Option<GraphEdge>, AppError> {
    let row = connection
        .query_row(
            "SELECT id, source_id, target_id, relation_type, case_id, weight, metadata_json, created_at, updated_at FROM graph_edges WHERE id = ?1",
            [edge_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, f64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        source_id,
        target_id,
        relation_raw,
        case_id,
        weight,
        metadata_json,
        created_at,
        updated_at,
    )) = row
    else {
        return Ok(None);
    };
    Ok(Some(GraphEdge {
        id,
        source_id,
        target_id,
        relation_type: GraphRelationType::parse(&relation_raw)?,
        case_id,
        weight,
        metadata_json,
        created_at,
        updated_at,
    }))
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_graph_node(
    connection: &Connection,
    node_type: &GraphNodeType,
    label: &str,
    sublabel: Option<&str>,
    ref_id: Option<&str>,
    attributes_json: Option<&str>,
) -> Result<(GraphNode, bool), AppError> {
    let label = label.trim();
    if label.is_empty() {
        return Err(AppError::Settings(
            "graph node label cannot be empty".to_string(),
        ));
    }
    let normalized_key = normalize_key(label);
    if normalized_key.is_empty() {
        return Err(AppError::Settings(format!(
            "graph node label '{label}' has no usable characters"
        )));
    }
    let incoming_attributes = validate_attributes(attributes_json)?;
    let node_type_raw = node_type.as_str();
    let existing = connection
        .query_row(
            "SELECT id, label, sublabel, ref_id, attributes_json, updated_at FROM graph_nodes WHERE node_type = ?1 AND normalized_key = ?2",
            params![node_type_raw, normalized_key],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?;
    let now = Utc::now().to_rfc3339();
    match existing {
        Some((id, existing_label, existing_sublabel, existing_ref, existing_attrs, existing_updated)) => {
            let merged_attrs = merge_json_objects(&existing_attrs, &incoming_attributes);
            let new_label = label.to_string();
            let new_sublabel = match sublabel.map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => Some(value.to_string()),
                None => existing_sublabel.clone(),
            };
            let new_ref = match ref_id.map(str::trim).filter(|value| !value.is_empty()) {
                Some(value) => Some(value.to_string()),
                None => existing_ref.clone(),
            };
            let changed = new_label != existing_label
                || new_sublabel != existing_sublabel
                || new_ref != existing_ref
                || merged_attrs != existing_attrs;
            if changed {
                let _ = existing_updated;
                connection.execute(
                    "UPDATE graph_nodes SET label = ?1, sublabel = ?2, ref_id = ?3, attributes_json = ?4, updated_at = ?5 WHERE id = ?6",
                    params![new_label, new_sublabel, new_ref, merged_attrs, now, id],
                )?;
            }
            let node = fetch_graph_node(connection, &id)?
                .ok_or_else(|| AppError::Settings("graph node disappeared after update".to_string()))?;
            Ok((node, false))
        }
        None => {
            let id = Uuid::new_v4().to_string();
            let sublabel_value = sublabel.map(str::trim).filter(|value| !value.is_empty());
            let ref_value = ref_id.map(str::trim).filter(|value| !value.is_empty());
            connection.execute(
                "INSERT INTO graph_nodes (id, node_type, normalized_key, label, sublabel, ref_id, attributes_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    id,
                    node_type_raw,
                    normalized_key,
                    label,
                    sublabel_value,
                    ref_value,
                    incoming_attributes,
                    now
                ],
            )?;
            let node = fetch_graph_node(connection, &id)?
                .ok_or_else(|| AppError::Settings("graph node missing after insert".to_string()))?;
            Ok((node, true))
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn upsert_graph_edge(
    connection: &Connection,
    source_id: &str,
    target_id: &str,
    relation_type: &GraphRelationType,
    case_id: Option<&str>,
    weight: Option<f64>,
    metadata_json: Option<&str>,
) -> Result<(GraphEdge, bool), AppError> {
    let source_id = source_id.trim();
    let target_id = target_id.trim();
    if source_id.is_empty() || target_id.is_empty() {
        return Err(AppError::Settings(
            "graph edge requires source and target node ids".to_string(),
        ));
    }
    if source_id == target_id {
        return Err(AppError::Settings(
            "graph edge cannot connect a node to itself".to_string(),
        ));
    }
    if !node_exists(connection, source_id)? {
        return Err(AppError::Settings(format!(
            "graph source node '{source_id}' was not found"
        )));
    }
    if !node_exists(connection, target_id)? {
        return Err(AppError::Settings(format!(
            "graph target node '{target_id}' was not found"
        )));
    }
    let weight_value = weight.unwrap_or(1.0);
    if !weight_value.is_finite() || weight_value < 0.0 {
        return Err(AppError::Settings(
            "graph edge weight must be a non-negative finite number".to_string(),
        ));
    }
    let incoming_metadata = match metadata_json.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => {
            let parsed: Value = serde_json::from_str(value)
                .map_err(|error| AppError::Settings(format!("invalid graph edge metadata JSON: {error}")))?;
            if parsed.is_object() {
                parsed.to_string()
            } else {
                return Err(AppError::Settings(
                    "graph edge metadata JSON must be an object".to_string(),
                ));
            }
        }
        None => "{}".to_string(),
    };
    let case_key = case_id.map(str::trim).filter(|value| !value.is_empty());
    let relation_raw = relation_type.as_str();
    let existing = connection
        .query_row(
            "SELECT id, weight, metadata_json FROM graph_edges WHERE source_id = ?1 AND target_id = ?2 AND relation_type = ?3 AND COALESCE(case_id, '') = ?4",
            params![source_id, target_id, relation_raw, case_key.unwrap_or("")],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let now = Utc::now().to_rfc3339();
    match existing {
        Some((id, existing_weight, existing_metadata)) => {
            let merged_metadata = merge_json_objects(&existing_metadata, &incoming_metadata);
            let next_weight = existing_weight.max(weight_value);
            if next_weight != existing_weight || merged_metadata != existing_metadata {
                connection.execute(
                    "UPDATE graph_edges SET weight = ?1, metadata_json = ?2, updated_at = ?3 WHERE id = ?4",
                    params![next_weight, merged_metadata, now, id],
                )?;
            }
            let edge = fetch_graph_edge(connection, &id)?
                .ok_or_else(|| AppError::Settings("graph edge disappeared after update".to_string()))?;
            Ok((edge, false))
        }
        None => {
            let id = Uuid::new_v4().to_string();
            connection.execute(
                "INSERT INTO graph_edges (id, source_id, target_id, relation_type, case_id, weight, metadata_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![
                    id,
                    source_id,
                    target_id,
                    relation_raw,
                    case_key,
                    weight_value,
                    incoming_metadata,
                    now
                ],
            )?;
            let edge = fetch_graph_edge(connection, &id)?
                .ok_or_else(|| AppError::Settings("graph edge missing after insert".to_string()))?;
            Ok((edge, true))
        }
    }
}

pub fn upsert_node_request(
    connection: &Connection,
    request: &UpsertGraphNodeRequest,
) -> Result<GraphNode, AppError> {
    let (node, _) = upsert_graph_node(
        connection,
        &request.node_type,
        &request.label,
        request.sublabel.as_deref(),
        request.ref_id.as_deref(),
        request.attributes_json.as_deref(),
    )?;
    Ok(node)
}

pub fn upsert_edge_request(
    connection: &Connection,
    request: &UpsertGraphEdgeRequest,
) -> Result<GraphEdge, AppError> {
    let (edge, _) = upsert_graph_edge(
        connection,
        &request.source_id,
        &request.target_id,
        &request.relation_type,
        request.case_id.as_deref(),
        request.weight,
        request.metadata_json.as_deref(),
    )?;
    Ok(edge)
}

fn node_by_type_and_ref(
    connection: &Connection,
    node_type: GraphNodeType,
    ref_id: &str,
) -> Result<Option<String>, AppError> {
    let id = connection
        .query_row(
            "SELECT id FROM graph_nodes WHERE node_type = ?1 AND ref_id = ?2 ORDER BY created_at ASC LIMIT 1",
            params![node_type.as_str(), ref_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(id)
}

pub fn sync_structural_graph(connection: &Connection) -> Result<SyncStats, AppError> {
    let mut stats = SyncStats::default();

    let entities: Vec<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Option<f64>,
        Option<f64>,
        f64,
        Option<String>,
    )> = {
        let mut statement = connection.prepare(
            "SELECT id, name, inn, ogrn, cadastral_number, address, object_type, lat, lon, total_fines_rub, notes FROM entities ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<f64>>(7)?,
                row.get::<_, Option<f64>>(8)?,
                row.get::<_, f64>(9)?,
                row.get::<_, Option<String>>(10)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };

    let mut entity_org_nodes: HashMap<String, String> = HashMap::new();
    for (
        entity_id,
        name,
        inn,
        ogrn,
        cadastral_number,
        address,
        object_type,
        lat,
        lon,
        total_fines_rub,
        notes,
    ) in entities
    {
        let attributes = json!({
            "entityId": entity_id,
            "inn": inn,
            "ogrn": ogrn,
            "cadastralNumber": cadastral_number,
            "address": address,
            "objectType": object_type,
            "lat": lat,
            "lon": lon,
            "totalFinesRub": total_fines_rub,
            "notes": notes,
        })
        .to_string();
        let (org_node, created) = upsert_graph_node(
            connection,
            &GraphNodeType::Organization,
            &name,
            Some(&object_type),
            Some(&entity_id),
            Some(&attributes),
        )?;
        stats.add_node(created);
        entity_org_nodes.insert(entity_id.clone(), org_node.id.clone());

        if let Some(cadastral) = cadastral_number
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let (cadastral_node, created) = upsert_graph_node(
                connection,
                &GraphNodeType::CadastralObject,
                cadastral,
                Some("cadastral object"),
                Some(&entity_id),
                Some(&json!({ "entityId": entity_id }).to_string()),
            )?;
            stats.add_node(created);
            let (_, edge_created) = upsert_graph_edge(
                connection,
                &org_node.id,
                &cadastral_node.id,
                &GraphRelationType::Owns,
                None,
                Some(1.0),
                None,
            )?;
            stats.add_edge(edge_created);
        }
        if let Some(address) = address
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let (address_node, created) = upsert_graph_node(
                connection,
                &GraphNodeType::Address,
                address,
                Some("address"),
                Some(&entity_id),
                Some(&json!({ "entityId": entity_id }).to_string()),
            )?;
            stats.add_node(created);
            let (_, edge_created) = upsert_graph_edge(
                connection,
                &org_node.id,
                &address_node.id,
                &GraphRelationType::LocatedAt,
                None,
                Some(1.0),
                None,
            )?;
            stats.add_edge(edge_created);
        }
    }

    let cases: Vec<(
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<String>,
        Option<String>,
    )> = {
        let mut statement = connection.prepare(
            "SELECT id, title, entity_id, parent_case_id, status, category, summary, deadline_date FROM cases ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };

    let mut case_nodes: HashMap<String, String> = HashMap::new();
    for (case_id, title, entity_id, parent_case_id, status, category, summary, deadline_date) in &cases {
        let attributes = json!({
            "caseId": case_id,
            "status": status,
            "category": category,
            "summary": summary,
            "deadlineDate": deadline_date,
            "entityId": entity_id,
            "parentCaseId": parent_case_id,
        })
        .to_string();
        let (case_node, created) = upsert_graph_node(
            connection,
            &GraphNodeType::Case,
            title,
            Some(status),
            Some(case_id),
            Some(&attributes),
        )?;
        stats.add_node(created);
        case_nodes.insert(case_id.clone(), case_node.id);
    }
    for (case_id, _title, entity_id, parent_case_id, _status, _category, _summary, _deadline_date) in &cases {
        let Some(case_node_id) = case_nodes.get(case_id) else {
            continue;
        };
        if let Some(entity_id) = entity_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let org_node_id = match entity_org_nodes.get(entity_id) {
                Some(value) => Some(value.clone()),
                None => node_by_type_and_ref(connection, GraphNodeType::Organization, entity_id)?,
            };
            if let Some(org_id) = org_node_id {
                let (_, created) = upsert_graph_edge(
                    connection,
                    &org_id,
                    case_node_id,
                    &GraphRelationType::InvolvedIn,
                    Some(case_id),
                    Some(1.0),
                    None,
                )?;
                stats.add_edge(created);
            }
        }
        if let Some(parent_id) = parent_case_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if let Some(parent_node_id) = case_nodes.get(parent_id) {
                let (_, created) = upsert_graph_edge(
                    connection,
                    parent_node_id,
                    case_node_id,
                    &GraphRelationType::LinkedTo,
                    Some(case_id),
                    Some(1.0),
                    Some(&json!({ "kind": "parent_child" }).to_string()),
                )?;
                stats.add_edge(created);
            }
        }
    }

    let documents: Vec<(
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = {
        let mut statement = connection.prepare(
            "SELECT id, case_id, direction, doc_type, title, reg_number, document_date, counterparty, attachment_id FROM case_documents ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };
    for (doc_id, case_id, direction, doc_type, title, reg_number, document_date, counterparty, attachment_id) in documents {
        let attributes = json!({
            "documentId": doc_id,
            "caseId": case_id,
            "direction": direction,
            "docType": doc_type,
            "regNumber": reg_number,
            "documentDate": document_date,
            "counterparty": counterparty,
            "attachmentId": attachment_id,
        })
        .to_string();
        let (doc_node, created) = upsert_graph_node(
            connection,
            &GraphNodeType::Document,
            &title,
            Some(&direction),
            Some(&doc_id),
            Some(&attributes),
        )?;
        stats.add_node(created);
        if let Some(case_node_id) = case_nodes.get(&case_id) {
            let (_, edge_created) = upsert_graph_edge(
                connection,
                case_node_id,
                &doc_node.id,
                &GraphRelationType::HasDocument,
                Some(&case_id),
                Some(1.0),
                Some(&json!({ "direction": direction, "docType": doc_type }).to_string()),
            )?;
            stats.add_edge(edge_created);
        }
    }

    let attachment_documents: Vec<(String, String, String, i64)> = {
        let mut statement = connection.prepare(
            "SELECT a.id, a.case_id, a.file_name, a.page_count FROM case_attachments a WHERE a.file_type = 'document' AND NOT EXISTS (SELECT 1 FROM case_documents d WHERE d.attachment_id = a.id) ORDER BY a.rowid ASC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };
    for (attachment_id, case_id, file_name, page_count) in attachment_documents {
        let attributes = json!({
            "attachmentId": attachment_id,
            "caseId": case_id,
            "pageCount": page_count,
        })
        .to_string();
        let (doc_node, created) = upsert_graph_node(
            connection,
            &GraphNodeType::Document,
            &file_name,
            Some("attachment"),
            Some(&attachment_id),
            Some(&attributes),
        )?;
        stats.add_node(created);
        if let Some(case_node_id) = case_nodes.get(&case_id) {
            let (_, edge_created) = upsert_graph_edge(
                connection,
                case_node_id,
                &doc_node.id,
                &GraphRelationType::HasDocument,
                Some(&case_id),
                Some(1.0),
                Some(&json!({ "kind": "attachment" }).to_string()),
            )?;
            stats.add_edge(edge_created);
        }
    }

    Ok(stats)
}

fn compiled_regex<'a>(cell: &'a OnceLock<Result<Regex, String>>, pattern: &str) -> Option<&'a Regex> {
    match cell.get_or_init(|| Regex::new(pattern).map_err(|error| error.to_string())) {
        Ok(regex) => Some(regex),
        Err(_) => None,
    }
}

fn person_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(
        &RE,
        r"(?u)\b([А-ЯЁ][а-яё]{2,}(?:-[А-ЯЁ][а-яё]{2,})?)[ \t]+([А-ЯЁ][а-яё]{2,})[ \t]+([А-ЯЁ][а-яё]{2,}(?:вич|вна|ична|ич|на))\b",
    )
}

fn person_initial_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(
        &RE,
        r"(?u)\b([А-ЯЁ][а-яё]{2,})[ \t]+([А-ЯЁ])\.\s?([А-ЯЁ])\.",
    )
}

fn organization_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(
        &RE,
        r#"(?u)(?:ООО|АО|ПАО|ЗАО|ОАО|ИП|ГБУ|ГКУ|МУП|МБУ|ФГУП|ФГБУ|НКО|ТСЖ|СНТ|Администрация|Прокуратура|Росприроднадзор)[ \t]+[«"']?[А-ЯЁA-Zа-яёa-z0-9][А-ЯЁA-Zа-яёa-z0-9 \t\-]{1,60}"#,
    )
}

fn cadastral_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(&RE, r"(?u)\b\d{2}:\d{2}:\d{6,7}(?::\d{1,6})?\b")
}

fn address_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(
        &RE,
        r"(?u)(?:г\.|город|обл\.|область|край|респ\.|ул\.|улица|пр-т|проспект|шоссе|пер\.|переулок|бульвар|б-р|наб\.|набережная|мкр\.|микрорайон)[^\n;]{2,120}",
    )
}

fn inn_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(&RE, r"(?u)(?:ИНН|INN)[\s:№]*(\d{10,12})\b")
}

fn ogrn_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Result<Regex, String>> = OnceLock::new();
    compiled_regex(&RE, r"(?u)(?:ОГРН|OGRN)[\s:№]*(\d{13,15})\b")
}

fn clean_capture(raw: &str) -> String {
    raw.trim()
        .trim_matches(|character: char| {
            matches!(character, '"' | '\'' | '«' | '»' | ',' | ';' | ':' | '.' | ')' | '(')
        })
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_unique(target: &mut Vec<String>, value: String) {
    let cleaned = clean_capture(&value);
    if cleaned.chars().count() < 2 {
        return;
    }
    if !target.iter().any(|existing| normalize_key(existing) == normalize_key(&cleaned)) {
        target.push(cleaned);
    }
}

pub fn extract_entities_from_text(text: &str) -> ExtractedEntities {
    let mut extracted = ExtractedEntities::default();

    if let Some(regex) = person_regex() {
        for capture in regex.captures_iter(text) {
            if let (Some(last), Some(first), Some(patronymic)) = (capture.get(1), capture.get(2), capture.get(3)) {
                push_unique(
                    &mut extracted.persons,
                    format!("{} {} {}", last.as_str(), first.as_str(), patronymic.as_str()),
                );
            }
        }
    }
    if let Some(regex) = person_initial_regex() {
        for capture in regex.captures_iter(text) {
            if let (Some(last), Some(first), Some(patronymic)) = (capture.get(1), capture.get(2), capture.get(3)) {
                push_unique(
                    &mut extracted.persons,
                    format!("{} {}.{}.", last.as_str(), first.as_str(), patronymic.as_str()),
                );
            }
        }
    }
    if let Some(regex) = organization_regex() {
        for matched in regex.find_iter(text) {
            let value = matched.as_str().trim();
            if value.chars().count() >= 3 {
                push_unique(&mut extracted.organizations, value.to_string());
            }
        }
    }
    if let Some(regex) = cadastral_regex() {
        for matched in regex.find_iter(text) {
            push_unique(&mut extracted.cadastral_objects, matched.as_str().to_string());
        }
    }
    if let Some(regex) = address_regex() {
        for matched in regex.find_iter(text) {
            let value = matched.as_str().trim();
            if value.chars().count() >= 6 {
                push_unique(&mut extracted.addresses, value.to_string());
            }
        }
    }
    if let Some(regex) = inn_regex() {
        for capture in regex.captures_iter(text) {
            if let Some(value) = capture.get(1) {
                push_unique(&mut extracted.inns, value.as_str().to_string());
            }
        }
    }
    if let Some(regex) = ogrn_regex() {
        for capture in regex.captures_iter(text) {
            if let Some(value) = capture.get(1) {
                push_unique(&mut extracted.ogrns, value.as_str().to_string());
            }
        }
    }
    extracted
}

fn find_case_node(connection: &Connection, case_id: &str) -> Result<Option<String>, AppError> {
    node_by_type_and_ref(connection, GraphNodeType::Case, case_id)
}

fn find_document_node(connection: &Connection, document_id: &str) -> Result<Option<String>, AppError> {
    node_by_type_and_ref(connection, GraphNodeType::Document, document_id)
}

fn find_entity_org_node(connection: &Connection, entity_id: &str) -> Result<Option<String>, AppError> {
    node_by_type_and_ref(connection, GraphNodeType::Organization, entity_id)
}

pub fn extract_case_graph(
    connection: &Connection,
    request: &ExtractCaseGraphRequest,
) -> Result<GraphExtractionResult, AppError> {
    let case_id = request.case_id.trim();
    if case_id.is_empty() {
        return Err(AppError::Settings("caseId is required".to_string()));
    }
    let case_row = connection
        .query_row(
            "SELECT title, COALESCE(summary, ''), COALESCE(plain_summary, ''), COALESCE(source_md, ''), COALESCE(final_letter_md, '') FROM cases WHERE id = ?1",
            [case_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((title, summary, plain_summary, source_md, final_letter_md)) = case_row else {
        return Err(AppError::Settings(format!("case '{case_id}' was not found")));
    };

    let mut stats = sync_structural_graph(connection)?;
    let case_node_id = match find_case_node(connection, case_id)? {
        Some(id) => id,
        None => {
            let (node, created) = upsert_graph_node(
                connection,
                &GraphNodeType::Case,
                &title,
                None,
                Some(case_id),
                None,
            )?;
            stats.add_node(created);
            node.id
        }
    };

    let mut combined_text = format!(
        "{}\n{}\n{}\n{}\n{}",
        title, summary, plain_summary, source_md, final_letter_md
    );
    let documents: Vec<(String, String, Option<String>, Option<String>)> = {
        let mut statement = connection.prepare(
            "SELECT id, title, counterparty, content_md FROM case_documents WHERE case_id = ?1 ORDER BY created_at ASC, id ASC",
        )?;
        let rows = statement.query_map([case_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };
    for (_, doc_title, counterparty, content_md) in &documents {
        combined_text.push('\n');
        combined_text.push_str(doc_title);
        if let Some(counterparty) = counterparty {
            combined_text.push('\n');
            combined_text.push_str(counterparty);
        }
        if let Some(content) = content_md {
            combined_text.push('\n');
            combined_text.push_str(content);
        }
    }
    let attachment_texts: Vec<String> = {
        let mut statement = connection.prepare(
            "SELECT extracted_md FROM case_attachments WHERE case_id = ?1 AND extracted_md IS NOT NULL ORDER BY rowid ASC",
        )?;
        let rows = statement.query_map([case_id], |row| row.get::<_, String>(0))?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        items
    };
    for text in attachment_texts {
        combined_text.push('\n');
        combined_text.push_str(&text);
    }
    if combined_text.len() > 500_000 {
        combined_text.truncate(500_000);
    }

    let extracted = extract_entities_from_text(&combined_text);
    let mut touched_nodes: HashSet<String> = HashSet::new();
    touched_nodes.insert(case_node_id.clone());

    let link_entity = |connection: &Connection,
                           stats: &mut SyncStats,
                           node_type: GraphNodeType,
                           label: &str,
                           sublabel: Option<&str>,
                           attributes: Option<&str>,
                           metadata: Option<&str>|
     -> Result<String, AppError> {
        let (node, created) = upsert_graph_node(
            connection,
            &node_type,
            label,
            sublabel,
            None,
            attributes,
        )?;
        stats.add_node(created);
        let (_, edge_created) = upsert_graph_edge(
            connection,
            &node.id,
            &case_node_id,
            &GraphRelationType::MentionedIn,
            Some(case_id),
            Some(1.0),
            metadata,
        )?;
        stats.add_edge(edge_created);
        Ok(node.id)
    };

    for person in &extracted.persons {
        let id = link_entity(
            connection,
            &mut stats,
            GraphNodeType::Person,
            person,
            Some("person"),
            Some(&json!({ "extractedFrom": "case_text" }).to_string()),
            Some(&json!({ "extraction": "person" }).to_string()),
        )?;
        touched_nodes.insert(id);
    }
    for organization in &extracted.organizations {
        let id = link_entity(
            connection,
            &mut stats,
            GraphNodeType::Organization,
            organization,
            Some("organization"),
            Some(&json!({ "extractedFrom": "case_text" }).to_string()),
            Some(&json!({ "extraction": "organization" }).to_string()),
        )?;
        touched_nodes.insert(id);
    }
    for cadastral in &extracted.cadastral_objects {
        let id = link_entity(
            connection,
            &mut stats,
            GraphNodeType::CadastralObject,
            cadastral,
            Some("cadastral object"),
            Some(&json!({ "extractedFrom": "case_text" }).to_string()),
            Some(&json!({ "extraction": "cadastral" }).to_string()),
        )?;
        touched_nodes.insert(id);
    }
    for address in &extracted.addresses {
        let id = link_entity(
            connection,
            &mut stats,
            GraphNodeType::Address,
            address,
            Some("address"),
            Some(&json!({ "extractedFrom": "case_text" }).to_string()),
            Some(&json!({ "extraction": "address" }).to_string()),
        )?;
        touched_nodes.insert(id);
    }
    for inn in &extracted.inns {
        let entity_id: Option<String> = connection
            .query_row(
                "SELECT id FROM entities WHERE inn = ?1 LIMIT 1",
                [inn],
                |row| row.get(0),
            )
            .optional()?;
        let node_id = match entity_id.as_deref() {
            Some(entity_id) => match find_entity_org_node(connection, entity_id)? {
                Some(id) => {
                    let (_, edge_created) = upsert_graph_edge(
                        connection,
                        &id,
                        &case_node_id,
                        &GraphRelationType::MentionedIn,
                        Some(case_id),
                        Some(1.0),
                        Some(&json!({ "extraction": "inn", "inn": inn }).to_string()),
                    )?;
                    stats.add_edge(edge_created);
                    id
                }
                None => link_entity(
                    connection,
                    &mut stats,
                    GraphNodeType::Organization,
                    &format!("ИНН {inn}"),
                    Some("organization"),
                    Some(&json!({ "inn": inn, "extractedFrom": "case_text" }).to_string()),
                    Some(&json!({ "extraction": "inn" }).to_string()),
                )?,
            },
            None => link_entity(
                connection,
                &mut stats,
                GraphNodeType::Organization,
                &format!("ИНН {inn}"),
                Some("organization"),
                Some(&json!({ "inn": inn, "extractedFrom": "case_text" }).to_string()),
                Some(&json!({ "extraction": "inn" }).to_string()),
            )?,
        };
        touched_nodes.insert(node_id);
    }
    for ogrn in &extracted.ogrns {
        let entity_id: Option<String> = connection
            .query_row(
                "SELECT id FROM entities WHERE ogrn = ?1 LIMIT 1",
                [ogrn],
                |row| row.get(0),
            )
            .optional()?;
        let node_id = match entity_id.as_deref() {
            Some(entity_id) => match find_entity_org_node(connection, entity_id)? {
                Some(id) => {
                    let (_, edge_created) = upsert_graph_edge(
                        connection,
                        &id,
                        &case_node_id,
                        &GraphRelationType::MentionedIn,
                        Some(case_id),
                        Some(1.0),
                        Some(&json!({ "extraction": "ogrn", "ogrn": ogrn }).to_string()),
                    )?;
                    stats.add_edge(edge_created);
                    id
                }
                None => link_entity(
                    connection,
                    &mut stats,
                    GraphNodeType::Organization,
                    &format!("ОГРН {ogrn}"),
                    Some("organization"),
                    Some(&json!({ "ogrn": ogrn, "extractedFrom": "case_text" }).to_string()),
                    Some(&json!({ "extraction": "ogrn" }).to_string()),
                )?,
            },
            None => link_entity(
                connection,
                &mut stats,
                GraphNodeType::Organization,
                &format!("ОГРН {ogrn}"),
                Some("organization"),
                Some(&json!({ "ogrn": ogrn, "extractedFrom": "case_text" }).to_string()),
                Some(&json!({ "extraction": "ogrn" }).to_string()),
            )?,
        };
        touched_nodes.insert(node_id);
    }

    for (document_id, doc_title, counterparty, content_md) in &documents {
        if let Some(doc_node_id) = find_document_node(connection, document_id)? {
            touched_nodes.insert(doc_node_id.clone());
            let mut doc_text = doc_title.clone();
            if let Some(counterparty) = counterparty {
                doc_text.push('\n');
                doc_text.push_str(counterparty);
            }
            if let Some(content) = content_md {
                doc_text.push('\n');
                doc_text.push_str(content);
            }
            let doc_entities = extract_entities_from_text(&doc_text);
            for person in doc_entities.persons {
                let (node, created) = upsert_graph_node(
                    connection,
                    &GraphNodeType::Person,
                    &person,
                    Some("person"),
                    None,
                    None,
                )?;
                stats.add_node(created);
                let (_, edge_created) = upsert_graph_edge(
                    connection,
                    &node.id,
                    &doc_node_id,
                    &GraphRelationType::MentionedIn,
                    Some(case_id),
                    Some(1.0),
                    Some(&json!({ "extraction": "document_person", "documentId": document_id }).to_string()),
                )?;
                stats.add_edge(edge_created);
                touched_nodes.insert(node.id);
            }
            for organization in doc_entities.organizations {
                let (node, created) = upsert_graph_node(
                    connection,
                    &GraphNodeType::Organization,
                    &organization,
                    Some("organization"),
                    None,
                    None,
                )?;
                stats.add_node(created);
                let (_, edge_created) = upsert_graph_edge(
                    connection,
                    &node.id,
                    &doc_node_id,
                    &GraphRelationType::MentionedIn,
                    Some(case_id),
                    Some(1.0),
                    Some(&json!({ "extraction": "document_organization", "documentId": document_id }).to_string()),
                )?;
                stats.add_edge(edge_created);
                touched_nodes.insert(node.id);
            }
        }
    }

    let total_nodes: i64 = connection.query_row("SELECT COUNT(*) FROM graph_nodes", [], |row| row.get(0))?;
    let total_edges: i64 = connection.query_row("SELECT COUNT(*) FROM graph_edges", [], |row| row.get(0))?;
    let mut node_ids: Vec<String> = touched_nodes.into_iter().collect();
    node_ids.sort();

    Ok(GraphExtractionResult {
        case_id: case_id.to_string(),
        nodes_created: stats.nodes_created,
        nodes_updated: stats.nodes_updated,
        edges_created: stats.edges_created,
        edges_updated: stats.edges_updated,
        total_nodes: total_nodes.max(0) as usize,
        total_edges: total_edges.max(0) as usize,
        node_ids,
    })
}

fn list_all_nodes(connection: &Connection) -> Result<Vec<GraphNode>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, node_type, normalized_key, label, sublabel, ref_id, attributes_json, created_at, updated_at FROM graph_nodes ORDER BY created_at ASC, id ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
        ))
    })?;
    let mut nodes = Vec::new();
    for row in rows {
        let (
            id,
            node_type_raw,
            normalized_key,
            label,
            sublabel,
            ref_id,
            attributes_json,
            created_at,
            updated_at,
        ) = row?;
        nodes.push(GraphNode {
            id,
            node_type: GraphNodeType::parse(&node_type_raw)?,
            normalized_key,
            label,
            sublabel,
            ref_id,
            attributes_json,
            degree: 0,
            created_at,
            updated_at,
        });
    }
    Ok(nodes)
}

fn list_all_edges(connection: &Connection) -> Result<Vec<GraphEdge>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, source_id, target_id, relation_type, case_id, weight, metadata_json, created_at, updated_at FROM graph_edges ORDER BY created_at ASC, id ASC",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, f64>(5)?,
            row.get::<_, String>(6)?,
            row.get::<_, String>(7)?,
            row.get::<_, String>(8)?,
        ))
    })?;
    let mut edges = Vec::new();
    for row in rows {
        let (
            id,
            source_id,
            target_id,
            relation_raw,
            case_id,
            weight,
            metadata_json,
            created_at,
            updated_at,
        ) = row?;
        edges.push(GraphEdge {
            id,
            source_id,
            target_id,
            relation_type: GraphRelationType::parse(&relation_raw)?,
            case_id,
            weight,
            metadata_json,
            created_at,
            updated_at,
        });
    }
    Ok(edges)
}

fn collect_seed_nodes(
    connection: &Connection,
    request: &GraphQueryRequest,
) -> Result<(Vec<String>, bool), AppError> {
    let mut seeds: HashSet<String> = HashSet::new();
    let mut filtered = false;

    if let Some(node_id) = request.node_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        filtered = true;
        if fetch_graph_node(connection, node_id)?.is_none() {
            return Err(AppError::Settings(format!(
                "graph node '{node_id}' was not found"
            )));
        }
        seeds.insert(node_id.to_string());
    }
    if let Some(entity_id) = request.entity_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        filtered = true;
        let mut statement = connection.prepare(
            "SELECT id FROM graph_nodes WHERE ref_id = ?1 AND node_type IN ('organization', 'cadastral_object', 'address')",
        )?;
        let rows = statement.query_map([entity_id], |row| row.get::<_, String>(0))?;
        for row in rows {
            seeds.insert(row?);
        }
        let entity_name: Option<String> = connection
            .query_row("SELECT name FROM entities WHERE id = ?1", [entity_id], |row| row.get(0))
            .optional()?;
        if let Some(name) = entity_name {
            let key = normalize_key(&name);
            let id: Option<String> = connection
                .query_row(
                    "SELECT id FROM graph_nodes WHERE node_type = 'organization' AND normalized_key = ?1",
                    [key],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(id) = id {
                seeds.insert(id);
            }
        }
    }
    if let Some(cadastral) = request
        .cadastral_number
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        filtered = true;
        let key = normalize_key(cadastral);
        if !key.is_empty() {
            let mut statement = connection.prepare(
                "SELECT id, normalized_key FROM graph_nodes WHERE node_type = 'cadastral_object'",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, node_key) = row?;
                if node_key == key || node_key.contains(&key) {
                    seeds.insert(id);
                }
            }
        }
    }
    if let Some(organization) = request
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        filtered = true;
        let key = normalize_key(organization);
        if !key.is_empty() {
            let mut statement = connection.prepare(
                "SELECT id, normalized_key, label FROM graph_nodes WHERE node_type = 'organization'",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, node_key, label) = row?;
                if node_key == key || node_key.contains(&key) || normalize_key(&label).contains(&key) {
                    seeds.insert(id);
                }
            }
        }
    }
    if let Some(case_id) = request.case_id.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        filtered = true;
        if let Some(id) = find_case_node(connection, case_id)? {
            seeds.insert(id);
        }
    }
    if let Some(search) = request.search.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        filtered = true;
        let key = normalize_key(search);
        if !key.is_empty() {
            let mut statement = connection.prepare(
                "SELECT id, normalized_key, label, sublabel FROM graph_nodes",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, node_key, label, sublabel) = row?;
                let matches = node_key.contains(&key)
                    || normalize_key(&label).contains(&key)
                    || sublabel
                        .as_deref()
                        .map(|value| normalize_key(value).contains(&key))
                        .unwrap_or(false);
                if matches {
                    seeds.insert(id);
                }
            }
        }
    }

    Ok((seeds.into_iter().collect(), filtered))
}

fn compute_clusters(nodes: &[GraphNode], edges: &[GraphEdge]) -> Vec<GraphCluster> {
    let node_ids: HashSet<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in edges {
        if node_ids.contains(edge.source_id.as_str()) && node_ids.contains(edge.target_id.as_str()) {
            adjacency
                .entry(edge.source_id.as_str())
                .or_default()
                .push(edge.target_id.as_str());
            adjacency
                .entry(edge.target_id.as_str())
                .or_default()
                .push(edge.source_id.as_str());
        }
    }
    let node_map: HashMap<&str, &GraphNode> = nodes.iter().map(|node| (node.id.as_str(), node)).collect();
    let mut visited: HashSet<&str> = HashSet::new();
    let mut clusters = Vec::new();
    for node in nodes {
        if visited.contains(node.id.as_str()) {
            continue;
        }
        let mut queue = VecDeque::new();
        queue.push_back(node.id.as_str());
        visited.insert(node.id.as_str());
        let mut component: Vec<&GraphNode> = Vec::new();
        while let Some(current) = queue.pop_front() {
            if let Some(current_node) = node_map.get(current) {
                component.push(*current_node);
            }
            if let Some(neighbors) = adjacency.get(current) {
                for neighbor in neighbors {
                    if visited.insert(*neighbor) {
                        queue.push_back(*neighbor);
                    }
                }
            }
        }
        let mut ids: Vec<String> = component.iter().map(|item| item.id.clone()).collect();
        ids.sort();
        let mut types: Vec<GraphNodeType> = Vec::new();
        for item in &component {
            if !types.contains(&item.node_type) {
                types.push(item.node_type.clone());
            }
        }
        let best = component
            .iter()
            .max_by(|left, right| {
                left.degree
                    .cmp(&right.degree)
                    .then_with(|| right.label.cmp(&left.label))
            })
            .copied();
        let label = best
            .map(|item| item.label.clone())
            .unwrap_or_else(|| "Component".to_string());
        let first_id = ids.first().cloned().unwrap_or_else(|| node.id.clone());
        clusters.push(GraphCluster {
            id: format!("cluster:{first_id}"),
            label,
            node_types: types,
            size: ids.len(),
            node_ids: ids,
        });
    }
    clusters.sort_by(|left, right| {
        right
            .size
            .cmp(&left.size)
            .then_with(|| left.id.cmp(&right.id))
    });
    clusters
}

pub fn query_entity_graph(
    connection: &Connection,
    request: &GraphQueryRequest,
) -> Result<GraphPayload, AppError> {
    sync_structural_graph(connection)?;

    let all_nodes = list_all_nodes(connection)?;
    let all_edges = list_all_edges(connection)?;
    let total_nodes = all_nodes.len();
    let total_edges = all_edges.len();
    let node_map: HashMap<String, GraphNode> = all_nodes
        .iter()
        .cloned()
        .map(|node| (node.id.clone(), node))
        .collect();
    let mut adjacency: HashMap<String, Vec<String>> = HashMap::new();
    for edge in &all_edges {
        adjacency
            .entry(edge.source_id.clone())
            .or_default()
            .push(edge.target_id.clone());
        adjacency
            .entry(edge.target_id.clone())
            .or_default()
            .push(edge.source_id.clone());
    }

    let (seed_ids, filtered) = collect_seed_nodes(connection, request)?;
    let mut selected_nodes: HashSet<String> = HashSet::new();
    let mut selected_edges: HashSet<String> = HashSet::new();

    if filtered {
        let depth = request.depth.unwrap_or(2).min(6);
        let mut visited: HashSet<String> = HashSet::new();
        let mut queue: VecDeque<(String, u32)> = VecDeque::new();
        for seed in &seed_ids {
            if visited.insert(seed.clone()) {
                queue.push_back((seed.clone(), 0));
            }
        }
        while let Some((current, current_depth)) = queue.pop_front() {
            selected_nodes.insert(current.clone());
            for edge in &all_edges {
                let neighbor = if edge.source_id == current {
                    Some(&edge.target_id)
                } else if edge.target_id == current {
                    Some(&edge.source_id)
                } else {
                    None
                };
                if let Some(neighbor) = neighbor {
                    selected_edges.insert(edge.id.clone());
                    if current_depth < depth && visited.insert(neighbor.clone()) {
                        queue.push_back((neighbor.clone(), current_depth + 1));
                    }
                }
            }
        }
    } else {
        for node in &all_nodes {
            selected_nodes.insert(node.id.clone());
        }
        for edge in &all_edges {
            selected_edges.insert(edge.id.clone());
        }
    }

    if let Some(node_type) = request.entity_type.as_ref() {
        selected_nodes.retain(|node_id| {
            node_map
                .get(node_id)
                .map(|node| &node.node_type == node_type)
                .unwrap_or(false)
        });
    }

    selected_edges.retain(|edge_id| {
        all_edges
            .iter()
            .find(|edge| &edge.id == edge_id)
            .map(|edge| selected_nodes.contains(&edge.source_id) && selected_nodes.contains(&edge.target_id))
            .unwrap_or(false)
    });

    let mut degrees: HashMap<String, usize> = HashMap::new();
    for edge_id in &selected_edges {
        if let Some(edge) = all_edges.iter().find(|edge| &edge.id == edge_id) {
            *degrees.entry(edge.source_id.clone()).or_insert(0) += 1;
            *degrees.entry(edge.target_id.clone()).or_insert(0) += 1;
        }
    }
    if request.include_isolated == Some(false) {
        selected_nodes.retain(|node_id| degrees.get(node_id).copied().unwrap_or(0) > 0);
        selected_edges.retain(|edge_id| {
            all_edges
                .iter()
                .find(|edge| &edge.id == edge_id)
                .map(|edge| selected_nodes.contains(&edge.source_id) && selected_nodes.contains(&edge.target_id))
                .unwrap_or(false)
        });
    }

    if let Some(max_nodes) = request.max_nodes {
        if max_nodes > 0 && selected_nodes.len() > max_nodes {
            let mut ordered: Vec<String> = selected_nodes.iter().cloned().collect();
            ordered.sort_by(|left, right| {
                let left_degree = degrees.get(left).copied().unwrap_or(0);
                let right_degree = degrees.get(right).copied().unwrap_or(0);
                right_degree
                    .cmp(&left_degree)
                    .then_with(|| left.cmp(right))
            });
            ordered.truncate(max_nodes);
            selected_nodes = ordered.into_iter().collect();
            selected_edges.retain(|edge_id| {
                all_edges
                    .iter()
                    .find(|edge| &edge.id == edge_id)
                    .map(|edge| selected_nodes.contains(&edge.source_id) && selected_nodes.contains(&edge.target_id))
                    .unwrap_or(false)
            });
            degrees.clear();
            for edge_id in &selected_edges {
                if let Some(edge) = all_edges.iter().find(|edge| &edge.id == edge_id) {
                    *degrees.entry(edge.source_id.clone()).or_insert(0) += 1;
                    *degrees.entry(edge.target_id.clone()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut nodes: Vec<GraphNode> = selected_nodes
        .iter()
        .filter_map(|node_id| node_map.get(node_id).cloned())
        .map(|mut node| {
            node.degree = degrees.get(&node.id).copied().unwrap_or(0);
            node
        })
        .collect();
    nodes.sort_by(|left, right| {
        right
            .degree
            .cmp(&left.degree)
            .then_with(|| left.label.to_lowercase().cmp(&right.label.to_lowercase()))
            .then_with(|| left.id.cmp(&right.id))
    });

    let mut edges: Vec<GraphEdge> = all_edges
        .iter()
        .filter(|edge| selected_edges.contains(&edge.id))
        .cloned()
        .collect();
    edges.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.id.cmp(&right.id))
    });

    let clusters = if request.cluster.unwrap_or(true) {
        compute_clusters(&nodes, &edges)
    } else {
        Vec::new()
    };

    Ok(GraphPayload {
        nodes,
        edges,
        clusters,
        seed_node_ids: seed_ids,
        total_nodes,
        total_edges,
    })
}

pub fn delete_graph_node(connection: &Connection, node_id: &str) -> Result<bool, AppError> {
    let removed = connection.execute("DELETE FROM graph_nodes WHERE id = ?1", [node_id.trim()])?;
    Ok(removed > 0)
}

pub fn delete_graph_edge(connection: &Connection, edge_id: &str) -> Result<bool, AppError> {
    let removed = connection.execute("DELETE FROM graph_edges WHERE id = ?1", [edge_id.trim()])?;
    Ok(removed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::models::{GraphNodeType, GraphRelationType};
    use std::path::PathBuf;

    fn temp_db() -> Result<(db::DbState, PathBuf), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-graph-{}-{nonce}",
            std::process::id()
        ));
        let state = db::initialize(&dir)?;
        Ok((state, dir))
    }

    fn cleanup(state: db::DbState, dir: PathBuf) {
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn node_and_edge_deduplication_and_traversal() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let (node_a, created_a) = upsert_graph_node(
            &connection,
            &GraphNodeType::Person,
            "Иванов Иван Иванович",
            Some("person"),
            None,
            Some(&json!({ "source": "manual" }).to_string()),
        )?;
        assert!(created_a);
        let (node_a_dup, created_dup) = upsert_graph_node(
            &connection,
            &GraphNodeType::Person,
            "  иванов   иван иванович ",
            Some("person"),
            None,
            Some(&json!({ "extra": true }).to_string()),
        )?;
        assert!(!created_dup);
        assert_eq!(node_a.id, node_a_dup.id);
        let merged: Value = serde_json::from_str(&node_a_dup.attributes_json)
            .map_err(|error| AppError::Settings(error.to_string()))?;
        assert_eq!(merged.get("source").and_then(|value| value.as_str()), Some("manual"));
        assert_eq!(merged.get("extra").and_then(|value| value.as_bool()), Some(true));

        let (node_b, _) = upsert_graph_node(
            &connection,
            &GraphNodeType::Organization,
            "ООО Ромашка",
            Some("factory"),
            None,
            None,
        )?;
        let (edge, edge_created) = upsert_graph_edge(
            &connection,
            &node_a.id,
            &node_b.id,
            &GraphRelationType::MentionedIn,
            None,
            Some(1.0),
            None,
        )?;
        assert!(edge_created);
        let (edge_dup, edge_dup_created) = upsert_graph_edge(
            &connection,
            &node_a.id,
            &node_b.id,
            &GraphRelationType::MentionedIn,
            None,
            Some(2.0),
            Some(&json!({ "note": "repeat" }).to_string()),
        )?;
        assert!(!edge_dup_created);
        assert_eq!(edge.id, edge_dup.id);
        assert!((edge_dup.weight - 2.0).abs() < f64::EPSILON);
        let edge_count: i64 = connection.query_row("SELECT COUNT(*) FROM graph_edges", [], |row| row.get(0))?;
        assert_eq!(edge_count, 1);

        let payload = query_entity_graph(
            &connection,
            &GraphQueryRequest {
                node_id: Some(node_a.id.clone()),
                depth: Some(1),
                ..GraphQueryRequest::default()
            },
        )?;
        assert_eq!(payload.nodes.len(), 2);
        assert_eq!(payload.edges.len(), 1);
        assert_eq!(payload.seed_node_ids, vec![node_a.id.clone()]);

        assert!(delete_graph_edge(&connection, &edge.id)?);
        assert!(delete_graph_node(&connection, &node_b.id)?);
        drop(connection);
        cleanup(state, dir);
        Ok(())
    }

    #[test]
    fn extraction_sync_dedup_and_filtered_queries() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        connection.execute(
            "INSERT INTO entities (id, name, inn, ogrn, cadastral_number, address, object_type, lat, lon, total_fines_rub, created_at) VALUES ('entity-1', 'ООО Ромашка', '7701234567', '1027700132195', '77:01:0001001:123', 'г. Москва, ул. Ленина, д. 1', 'factory', 55.75, 37.62, 1000, '2025-01-01T00:00:00Z')",
            [],
        )?;
        connection.execute(
            "INSERT INTO cases (id, entity_id, title, category, status, source_md, summary, created_at, updated_at) VALUES ('case-1', 'entity-1', 'Полигон Ромашка', 'complaints', 'in_progress', 'Обращение Иванов Иван Иванович на ООО Ромашка по адресу г. Москва, ул. Ленина, д. 1, кадастровый номер 77:01:0001001:123, ИНН 7701234567', 'Жалоба на полигон', '2025-01-02T00:00:00Z', '2025-01-02T00:00:00Z')",
            [],
        )?;
        connection.execute(
            "INSERT INTO case_documents (id, case_id, direction, doc_type, title, document_date, counterparty, created_at, updated_at) VALUES ('doc-1', 'case-1', 'incoming', 'complaint', 'Жалоба гражданина', '2025-01-02', 'Иванов Иван Иванович', '2025-01-02T00:00:00Z', '2025-01-02T00:00:00Z')",
            [],
        )?;

        let first = extract_case_graph(
            &connection,
            &ExtractCaseGraphRequest {
                case_id: "case-1".to_string(),
            },
        )?;
        assert!(first.nodes_created > 0);
        assert!(first.edges_created > 0);
        assert!(first.node_ids.len() >= 2);
        let nodes_after_first: i64 = connection.query_row("SELECT COUNT(*) FROM graph_nodes", [], |row| row.get(0))?;
        let edges_after_first: i64 = connection.query_row("SELECT COUNT(*) FROM graph_edges", [], |row| row.get(0))?;

        let second = extract_case_graph(
            &connection,
            &ExtractCaseGraphRequest {
                case_id: "case-1".to_string(),
            },
        )?;
        assert_eq!(second.nodes_created, 0);
        assert_eq!(second.edges_created, 0);
        assert_eq!(second.total_nodes, nodes_after_first as usize);
        assert_eq!(second.total_edges, edges_after_first as usize);

        let by_entity = query_entity_graph(
            &connection,
            &GraphQueryRequest {
                entity_id: Some("entity-1".to_string()),
                depth: Some(2),
                ..GraphQueryRequest::default()
            },
        )?;
        assert!(by_entity.nodes.iter().any(|node| node.node_type == GraphNodeType::Case && node.label == "Полигон Ромашка"));
        assert!(by_entity.nodes.iter().any(|node| node.node_type == GraphNodeType::Document && node.label == "Жалоба гражданина"));
        assert!(by_entity.nodes.iter().any(|node| node.node_type == GraphNodeType::Person));
        assert!(by_entity.nodes.iter().any(|node| node.node_type == GraphNodeType::CadastralObject));
        assert!(!by_entity.clusters.is_empty());

        let by_cadastral = query_entity_graph(
            &connection,
            &GraphQueryRequest {
                cadastral_number: Some("77:01:0001001:123".to_string()),
                depth: Some(2),
                ..GraphQueryRequest::default()
            },
        )?;
        assert!(by_cadastral.nodes.iter().any(|node| node.node_type == GraphNodeType::Case));
        assert!(by_cadastral.nodes.iter().any(|node| node.node_type == GraphNodeType::Document));

        let by_org = query_entity_graph(
            &connection,
            &GraphQueryRequest {
                organization: Some("Ромашка".to_string()),
                depth: Some(2),
                ..GraphQueryRequest::default()
            },
        )?;
        assert!(by_org.nodes.iter().any(|node| node.node_type == GraphNodeType::Case));

        let typed = query_entity_graph(
            &connection,
            &GraphQueryRequest {
                entity_type: Some(GraphNodeType::Case),
                cluster: Some(false),
                ..GraphQueryRequest::default()
            },
        )?;
        assert!(typed.nodes.iter().all(|node| node.node_type == GraphNodeType::Case));
        assert!(!typed.nodes.is_empty());
        assert!(typed.clusters.is_empty());

        drop(connection);
        cleanup(state, dir);
        Ok(())
    }

    #[test]
    fn extractor_finds_entities_and_addresses() {
        let text = "Гражданин Иванов Иван Иванович направил жалобу на ООО «Ромашка» (ИНН 7701234567) по адресу г. Москва, ул. Ленина, д. 1, кадастровый номер 77:01:0001001:123.";
        let extracted = extract_entities_from_text(text);
        assert!(extracted.persons.iter().any(|person| person.contains("Иванов")));
        assert!(extracted.organizations.iter().any(|org| org.contains("Ромашка")));
        assert!(extracted.cadastral_objects.iter().any(|value| value == "77:01:0001001:123"));
        assert!(extracted.addresses.iter().any(|value| value.contains("Москва")));
        assert!(extracted.inns.iter().any(|value| value == "7701234567"));
    }
}
