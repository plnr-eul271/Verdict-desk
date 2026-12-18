use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::chunker::LegalChunkDraft;
use crate::db::DbState;
use crate::error::AppError;
use crate::llm::{LocalEmbeddings, EMBEDDING_DIMENSIONS};
use crate::models::{
    RagChunk, RagCitation, RagSearchRequest, RagSearchResponse, RagStats, TemplateHit,
};

pub const RRF_K: f64 = 60.0;
pub const FTS_CANDIDATES: usize = 15;
pub const VECTOR_CANDIDATES: usize = 15;
pub const APPROVED_TEMPLATE_BOOST: f64 = 1.25;
const QUOTE_MAX_CHARS: usize = 360;

#[derive(Debug, Clone, PartialEq)]
pub struct RrfHit {
    pub id: String,
    pub score: f64,
    pub fts_rank: Option<u32>,
    pub vec_rank: Option<u32>,
}

pub fn reciprocal_rank_fusion(fts_ranked: &[String], vec_ranked: &[String]) -> Vec<RrfHit> {
    let mut entries: HashMap<String, (Option<u32>, Option<u32>)> = HashMap::new();

    for (index, id) in fts_ranked.iter().enumerate() {
        let rank = (index + 1) as u32;
        let entry = entries.entry(id.clone()).or_insert((None, None));
        if entry.0.is_none() {
            entry.0 = Some(rank);
        }
    }
    for (index, id) in vec_ranked.iter().enumerate() {
        let rank = (index + 1) as u32;
        let entry = entries.entry(id.clone()).or_insert((None, None));
        if entry.1.is_none() {
            entry.1 = Some(rank);
        }
    }

    let mut hits: Vec<RrfHit> = entries
        .into_iter()
        .map(|(id, (fts_rank, vec_rank))| {
            let mut score = 0.0;
            if let Some(rank) = fts_rank {
                score += 1.0 / (RRF_K + f64::from(rank));
            }
            if let Some(rank) = vec_rank {
                score += 1.0 / (RRF_K + f64::from(rank));
            }
            RrfHit {
                id,
                score,
                fts_rank,
                vec_rank,
            }
        })
        .collect();

    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.id.cmp(&right.id))
    });
    hits
}

pub fn build_fts_query(query: &str) -> Option<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in query.split(|character: char| !character.is_alphanumeric()) {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let char_count = token.chars().count();
        let keep = char_count >= 2 || token.chars().all(|character| character.is_ascii_digit());
        if !keep {
            continue;
        }
        let escaped = token.replace('"', "\"\"");
        let quoted = format!("\"{escaped}\"");
        if seen.insert(quoted.clone()) {
            tokens.push(quoted);
            if tokens.len() >= 18 {
                break;
            }
        }
    }
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" OR "))
    }
}

pub fn embedding_blob(vector: &[f32]) -> Result<Vec<u8>, AppError> {
    if vector.len() != EMBEDDING_DIMENSIONS {
        return Err(AppError::Indexing(format!(
            "embedding dimension mismatch: expected {EMBEDDING_DIMENSIONS}, got {}",
            vector.len()
        )));
    }
    let norm = vector
        .iter()
        .map(|value| f64::from(*value) * f64::from(*value))
        .sum::<f64>()
        .sqrt();
    let mut bytes = Vec::with_capacity(vector.len() * 4);
    for value in vector {
        let normalized = if norm > 1e-12 {
            (*value as f64 / norm) as f32
        } else {
            *value
        };
        bytes.extend_from_slice(&normalized.to_le_bytes());
    }
    Ok(bytes)
}

fn truncate_quote(content: &str) -> String {
    let compact = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= QUOTE_MAX_CHARS {
        return compact;
    }
    let mut truncated: String = compact.chars().take(QUOTE_MAX_CHARS).collect();
    truncated.push('…');
    truncated
}

fn fts_chunk_ids(connection: &Connection, query: &str) -> Result<Vec<String>, AppError> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut statement = connection.prepare(
        "SELECT chunk_id FROM laws_fts WHERE laws_fts MATCH ?1 ORDER BY bm25(laws_fts) LIMIT ?2",
    )?;
    let rows = statement.query_map(params![fts_query, FTS_CANDIDATES as i64], |row| {
        row.get::<_, String>(0)
    })?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row?);
    }
    Ok(ids)
}

fn vector_chunk_ids(
    connection: &Connection,
    query_embedding: &[f32],
) -> Result<Vec<(String, f64)>, AppError> {
    let blob = embedding_blob(query_embedding)?;
    let mut statement = connection.prepare(
        "SELECT chunk_id, distance FROM vec_laws WHERE embedding MATCH ?1 AND k = 15",
    )?;
    let rows = statement.query_map(params![blob], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
    })?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row?);
    }
    Ok(ids)
}

fn load_law_chunk(
    connection: &Connection,
    chunk_id: &str,
) -> Result<Option<RagChunk>, AppError> {
    let mut statement = connection.prepare(
        "SELECT c.id, c.doc_name, COALESCE(c.article_ref, ''), c.edition_date, c.source_url, \
                COALESCE(f.relative_path, f.file_path, c.doc_name), c.content \
         FROM kb_laws_chunks c \
         LEFT JOIN kb_indexed_files f ON f.base = 'laws' AND f.doc_ref = c.doc_name \
         WHERE c.id = ?1 LIMIT 1",
    )?;
    let record = statement
        .query_row([chunk_id], |row| {
            Ok(RagChunk {
                chunk_id: row.get(0)?,
                doc_name: row.get(1)?,
                article_ref: row.get(2)?,
                edition_date: row.get(3)?,
                source_url: row.get(4)?,
                source_file: row.get(5)?,
                content: row.get(6)?,
                score: 0.0,
                fts_rank: None,
                vec_rank: None,
                vector_distance: None,
            })
        })
        .optional()?;
    Ok(record)
}

pub fn search_laws_sync(
    connection: &Connection,
    query: &str,
    query_embedding: Option<&[f32]>,
    top_k: usize,
) -> Result<Vec<RagChunk>, AppError> {
    let fts_ids = fts_chunk_ids(connection, query)?;
    let vec_pairs = match query_embedding {
        Some(embedding) => vector_chunk_ids(connection, embedding)?,
        None => Vec::new(),
    };
    let vec_ids: Vec<String> = vec_pairs.iter().map(|(id, _)| id.clone()).collect();
    let distances: HashMap<String, f64> = vec_pairs.into_iter().collect();

    let fused = reciprocal_rank_fusion(&fts_ids, &vec_ids);
    let mut results = Vec::new();
    for hit in fused.into_iter().take(top_k.max(1)) {
        let Some(mut chunk) = load_law_chunk(connection, &hit.id)? else {
            continue;
        };
        chunk.score = hit.score;
        chunk.fts_rank = hit.fts_rank;
        chunk.vec_rank = hit.vec_rank;
        chunk.vector_distance = distances.get(&hit.id).copied();
        results.push(chunk);
    }
    Ok(results)
}

fn fts_template_ids(connection: &Connection, query: &str) -> Result<Vec<String>, AppError> {
    let Some(fts_query) = build_fts_query(query) else {
        return Ok(Vec::new());
    };
    let mut statement = connection.prepare(
        "SELECT template_id FROM templates_fts WHERE templates_fts MATCH ?1 ORDER BY bm25(templates_fts) LIMIT ?2",
    )?;
    let rows = statement.query_map(params![fts_query, FTS_CANDIDATES as i64], |row| {
        row.get::<_, String>(0)
    })?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row?);
    }
    Ok(ids)
}

fn vector_template_ids(
    connection: &Connection,
    query_embedding: &[f32],
) -> Result<Vec<(String, f64)>, AppError> {
    let blob = embedding_blob(query_embedding)?;
    let mut statement = connection.prepare(
        "SELECT template_id, distance FROM vec_templates WHERE embedding MATCH ?1 AND k = 15",
    )?;
    let rows = statement.query_map(params![blob], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
    })?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(row?);
    }
    Ok(ids)
}

fn load_template(
    connection: &Connection,
    template_id: &str,
) -> Result<Option<TemplateHit>, AppError> {
    let mut statement = connection.prepare(
        "SELECT t.id, t.name, t.category, t.trigger_description, t.example_anonymized_md, \
                COALESCE(f.relative_path, f.file_path), t.is_user_approved \
         FROM kb_templates t \
         LEFT JOIN kb_indexed_files f ON f.base = 'templates' AND f.doc_ref = t.id \
         WHERE t.id = ?1 LIMIT 1",
    )?;
    let record = statement
        .query_row([template_id], |row| {
            Ok(TemplateHit {
                template_id: row.get(0)?,
                name: row.get(1)?,
                category: row.get(2)?,
                trigger_description: row.get(3)?,
                example_md: row.get(4)?,
                source_file: row.get(5)?,
                is_user_approved: row.get::<_, i64>(6)? != 0,
                score: 0.0,
            })
        })
        .optional()?;
    Ok(record)
}

pub fn search_templates_sync(
    connection: &Connection,
    query: &str,
    query_embedding: Option<&[f32]>,
    top_k: usize,
    category: Option<&str>,
) -> Result<Vec<TemplateHit>, AppError> {
    let fts_ids = fts_template_ids(connection, query)?;
    let vec_pairs = match query_embedding {
        Some(embedding) => vector_template_ids(connection, embedding)?,
        None => Vec::new(),
    };
    let vec_ids: Vec<String> = vec_pairs.iter().map(|(id, _)| id.clone()).collect();
    let distances: HashMap<String, f64> = vec_pairs.into_iter().collect();
    let category_filter = category
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);

    let fused = reciprocal_rank_fusion(&fts_ids, &vec_ids);
    let mut hits: Vec<TemplateHit> = Vec::new();
    for hit in fused {
        let Some(mut template) = load_template(connection, &hit.id)? else {
            continue;
        };
        if let Some(filter) = category_filter.as_deref() {
            let template_category = template.category.to_lowercase();
            if !template_category.contains(filter) && !filter.contains(&template_category) {
                continue;
            }
        }
        let mut score = hit.score;
        if template.is_user_approved {
            score *= APPROVED_TEMPLATE_BOOST;
        }
        if distances.contains_key(&hit.id) {
            score += 0.0;
        }
        template.score = score;
        hits.push(template);
    }
    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.template_id.cmp(&right.template_id))
    });
    hits.truncate(top_k.max(1));
    Ok(hits)
}

pub struct HybridRag {
    embeddings: Arc<LocalEmbeddings>,
}

impl HybridRag {
    pub fn new(embeddings: Arc<LocalEmbeddings>) -> Self {
        Self { embeddings }
    }

    pub fn embeddings(&self) -> &Arc<LocalEmbeddings> {
        &self.embeddings
    }

    pub async fn embed_query(&self, query: &str) -> Result<Vec<f32>, AppError> {
        let mut vectors = self
            .embeddings
            .embed(&[query.to_string()])
            .await
            .map_err(AppError::from)?;
        vectors
            .pop()
            .ok_or_else(|| AppError::Indexing("embedding backend returned no query vector".to_string()))
    }

    pub async fn search(
        &self,
        db: &DbState,
        request: &RagSearchRequest,
    ) -> Result<RagSearchResponse, AppError> {
        let started = Instant::now();
        let query = request.query.trim().to_string();
        if query.is_empty() {
            return Err(AppError::Indexing(
                "RAG search query cannot be empty".to_string(),
            ));
        }
        let query_embedding = self.embed_query(&query).await?;
        let top_k = request.top_k.unwrap_or(5).clamp(1, 20);
        let include_laws = request.include_laws.unwrap_or(true);
        let include_templates = request.include_templates.unwrap_or(true);
        let category = request.category.clone();

        let db_clone = db.clone();
        let query_clone = query.clone();
        let (laws, templates) = tokio::task::spawn_blocking(
            move || -> Result<(Vec<RagChunk>, Vec<TemplateHit>), AppError> {
                let connection = db_clone.connection()?;
                let laws = if include_laws {
                    search_laws_sync(
                        &connection,
                        &query_clone,
                        Some(query_embedding.as_slice()),
                        top_k,
                    )?
                } else {
                    Vec::new()
                };
                let templates = if include_templates {
                    search_templates_sync(
                        &connection,
                        &query_clone,
                        Some(query_embedding.as_slice()),
                        3,
                        category.as_deref(),
                    )?
                } else {
                    Vec::new()
                };
                Ok((laws, templates))
            },
        )
        .await
        .map_err(|error| AppError::Task(format!("hybrid RAG task failed: {error}")))??;

        let citations = laws
            .iter()
            .map(|chunk| RagCitation {
                chunk_id: chunk.chunk_id.clone(),
                doc_name: chunk.doc_name.clone(),
                article_ref: chunk.article_ref.clone(),
                source_file: chunk.source_file.clone(),
                edition_date: chunk.edition_date.clone(),
                source_url: chunk.source_url.clone(),
                quote: truncate_quote(&chunk.content),
            })
            .collect();

        Ok(RagSearchResponse {
            query,
            laws,
            citations,
            templates,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }
}

fn delete_law_vectors_for_names(
    connection: &Connection,
    names: &[String],
) -> Result<(), AppError> {
    for name in names {
        let mut statement =
            connection.prepare("SELECT id FROM kb_laws_chunks WHERE doc_name = ?1")?;
        let rows = statement.query_map([name], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        drop(statement);
        for id in ids {
            connection.execute("DELETE FROM vec_laws WHERE chunk_id = ?1", [id])?;
        }
        connection.execute("DELETE FROM kb_laws_chunks WHERE doc_name = ?1", [name])?;
    }
    Ok(())
}

pub fn replace_law_document(
    connection: &mut Connection,
    previous_doc_name: Option<&str>,
    doc_name: &str,
    edition_date: &str,
    source_url: Option<&str>,
    chunks: &[LegalChunkDraft],
    embeddings: &[Vec<f32>],
) -> Result<u32, AppError> {
    if chunks.len() != embeddings.len() {
        return Err(AppError::Indexing(format!(
            "chunk/embedding count mismatch: {} chunks vs {} embeddings",
            chunks.len(),
            embeddings.len()
        )));
    }
    let mut names = vec![doc_name.to_string()];
    if let Some(previous) = previous_doc_name {
        if previous != doc_name {
            names.push(previous.to_string());
        }
    }
    let transaction = connection.transaction()?;
    delete_law_vectors_for_names(&transaction, &names)?;
    let mut written = 0u32;
    for (chunk, embedding) in chunks.iter().zip(embeddings.iter()) {
        let id = Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO kb_laws_chunks (id, doc_name, article_ref, edition_date, source_url, content) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                doc_name,
                chunk.article_ref,
                edition_date,
                source_url,
                chunk.content
            ],
        )?;
        let blob = embedding_blob(embedding)?;
        transaction.execute(
            "INSERT INTO vec_laws (chunk_id, embedding) VALUES (?1, ?2)",
            params![id, blob],
        )?;
        written += 1;
    }
    transaction.commit()?;
    Ok(written)
}

pub fn delete_law_document(
    connection: &mut Connection,
    doc_name: &str,
) -> Result<(), AppError> {
    let transaction = connection.transaction()?;
    delete_law_vectors_for_names(&transaction, &[doc_name.to_string()])?;
    transaction.commit()?;
    Ok(())
}

pub fn replace_template_with_embedding(
    connection: &mut Connection,
    previous_template_id: Option<&str>,
    name: &str,
    category: &str,
    trigger: &str,
    mandatory_json: &str,
    required_vars_json: &str,
    example_md: &str,
    is_user_approved: bool,
    embedding: &[f32],
) -> Result<String, AppError> {
    let blob = embedding_blob(embedding)?;
    let transaction = connection.transaction()?;
    let mut target_id: Option<String> = None;
    if let Some(existing_id) = previous_template_id {
        transaction.execute(
            "UPDATE kb_templates SET name = ?1, category = ?2, trigger_description = ?3, mandatory_blocks_json = ?4, required_vars_json = ?5, example_anonymized_md = ?6 WHERE id = ?7",
            params![
                name,
                category,
                trigger,
                mandatory_json,
                required_vars_json,
                example_md,
                existing_id
            ],
        )?;
        target_id = Some(existing_id.to_string());
    }
    let id = match target_id {
        Some(existing_id) => existing_id,
        None => {
            let new_id = Uuid::new_v4().to_string();
            transaction.execute(
                "INSERT INTO kb_templates (id, name, category, trigger_description, mandatory_blocks_json, required_vars_json, example_anonymized_md, is_user_approved) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    new_id,
                    name,
                    category,
                    trigger,
                    mandatory_json,
                    required_vars_json,
                    example_md,
                    if is_user_approved { 1i64 } else { 0i64 }
                ],
            )?;
            new_id
        }
    };
    transaction.execute(
        "DELETE FROM vec_templates WHERE template_id = ?1",
        [&id],
    )?;
    transaction.execute(
        "INSERT INTO vec_templates (template_id, embedding) VALUES (?1, ?2)",
        params![id, blob],
    )?;
    transaction.commit()?;
    Ok(id)
}

pub fn delete_template_with_vectors(
    connection: &mut Connection,
    template_id: &str,
) -> Result<(), AppError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "DELETE FROM vec_templates WHERE template_id = ?1",
        [template_id],
    )?;
    transaction.execute("DELETE FROM kb_templates WHERE id = ?1", [template_id])?;
    transaction.commit()?;
    Ok(())
}

pub fn rag_stats(connection: &Connection) -> Result<RagStats, AppError> {
    let laws_chunks: i64 =
        connection.query_row("SELECT COUNT(*) FROM kb_laws_chunks", [], |row| row.get(0))?;
    let laws_vectors: i64 =
        connection.query_row("SELECT COUNT(*) FROM vec_laws", [], |row| row.get(0))?;
    let templates: i64 =
        connection.query_row("SELECT COUNT(*) FROM kb_templates", [], |row| row.get(0))?;
    let template_vectors: i64 =
        connection.query_row("SELECT COUNT(*) FROM vec_templates", [], |row| row.get(0))?;
    Ok(RagStats {
        laws_chunks: laws_chunks.max(0) as u64,
        laws_vectors: laws_vectors.max(0) as u64,
        templates: templates.max(0) as u64,
        template_vectors: template_vectors.max(0) as u64,
        embedding_dimensions: EMBEDDING_DIMENSIONS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrf_fuses_rankings_and_prefers_items_present_in_both() {
        let fts = vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
        ];
        let vec = vec![
            "c".to_string(),
            "d".to_string(),
            "a".to_string(),
        ];
        let fused = reciprocal_rank_fusion(&fts, &vec);
        assert_eq!(fused.first().map(|hit| hit.id.as_str()), Some("a"));
        let a = fused
            .iter()
            .find(|hit| hit.id == "a")
            .expect("missing fused item a");
        assert_eq!(a.fts_rank, Some(1));
        assert_eq!(a.vec_rank, Some(3));
        let expected = 1.0 / (60.0 + 1.0) + 1.0 / (60.0 + 3.0);
        assert!((a.score - expected).abs() < 1e-12);

        let c = fused
            .iter()
            .find(|hit| hit.id == "c")
            .expect("missing fused item c");
        assert_eq!(c.fts_rank, Some(3));
        assert_eq!(c.vec_rank, Some(1));
        let expected_c = 1.0 / (60.0 + 3.0) + 1.0 / (60.0 + 1.0);
        assert!((c.score - expected_c).abs() < 1e-12);

        let b = fused
            .iter()
            .find(|hit| hit.id == "b")
            .expect("missing fused item b");
        assert_eq!(b.vec_rank, None);
        assert!((b.score - 1.0 / (60.0 + 2.0)).abs() < 1e-12);
        assert!(a.score > b.score);
    }

    #[test]
    fn fts_query_sanitizes_tokens_and_keeps_numbers() {
        let query = build_fts_query("Статья 8.2 КоАП \"цитата\"").unwrap_or_default();
        assert!(query.contains("\"Статья\""));
        assert!(query.contains("\"8\""));
        assert!(query.contains("\"цитата\""));
        assert!(query.contains(" OR "));
        assert!(build_fts_query("   ").is_none());
    }
}
