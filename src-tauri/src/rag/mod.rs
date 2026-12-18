pub mod chunker;
pub mod hybrid;

pub use chunker::{chunk_legal_text, template_embedding_text, LegalChunkDraft};
pub use hybrid::{
    build_fts_query, delete_law_document, delete_template_with_vectors, embedding_blob,
    rag_stats, reciprocal_rank_fusion, replace_law_document, replace_template_with_embedding,
    search_laws_sync, search_templates_sync, HybridRag, RrfHit, APPROVED_TEMPLATE_BOOST,
    FTS_CANDIDATES, RRF_K, VECTOR_CANDIDATES,
};
