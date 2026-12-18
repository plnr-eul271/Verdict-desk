PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

-- 1. Entities, Sites, and Repeat Violators (Dossier)
CREATE TABLE IF NOT EXISTS entities (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    inn TEXT,
    ogrn TEXT,
    cadastral_number TEXT,
    address TEXT,
    object_type TEXT NOT NULL DEFAULT 'other', -- 'factory' | 'landfill' | 'water' | 'forest' | 'office' | 'other'
    lat REAL,
    lon REAL,
    total_fines_rub REAL NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_entities_inn ON entities(inn);

-- 2. Cases, Correspondence Threads & Standalone Documents
CREATE TABLE IF NOT EXISTS cases (
    id TEXT PRIMARY KEY,
    parent_case_id TEXT REFERENCES cases(id) ON DELETE SET NULL,
    entity_id TEXT REFERENCES entities(id) ON DELETE SET NULL,
    is_standalone INTEGER NOT NULL DEFAULT 0,   -- 1 = standalone document opened directly in Editor
    external_file_path TEXT,                    -- Original .docx path for standalone files
    title TEXT NOT NULL,
    category TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'in_progress', -- 'in_progress' | 'review' | 'done' | 'sent'
    is_completed INTEGER NOT NULL DEFAULT 0,    -- "Completed" checkbox
    summary TEXT,
    plain_summary TEXT,                         -- "Plain-language summary"
    deadline_date TEXT,
    deadline_basis TEXT,                        -- e.g. "Art. 12 59-FZ" or "Art. 4.5 KoAP RF"
    limitation_warning TEXT,                    -- Statute of limitations alert
    hidden_questions_json TEXT,                 -- "Anti-Form-Letter" hidden questions checklist
    source_md TEXT NOT NULL DEFAULT '',
    initial_draft_md TEXT,                      -- Pre-Judge draft (for Before/After Diff)
    final_letter_md TEXT,
    editor_doc_json TEXT,                       -- Rich TipTap ProseMirror JSON (tables, formatting)
    judge_report_json TEXT,
    prosecutor_report_json TEXT,
    user_rating INTEGER,                        -- 1..5 stars
    supervisor_feedback TEXT,                   -- Feedback after supervisor review
    tokens_used INTEGER NOT NULL DEFAULT 0,
    estimated_cost_usd REAL NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- FTS5 full-text index across cases (Ctrl+K instant search)
CREATE VIRTUAL TABLE IF NOT EXISTS cases_fts USING fts5(
    case_id UNINDEXED,
    title,
    summary,
    final_letter_md
);

-- 3. Game-Style Ring-Buffer Autosave Snapshots (Max 10 FIFO slots per document, auto-cleared on Ctrl+S)
CREATE TABLE IF NOT EXISTS draft_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    case_id TEXT NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    trigger_reason TEXT NOT NULL, -- 'timer' | 'pre_ai_edit' | 'manual_checkpoint'
    content_json TEXT NOT NULL,   -- TipTap JSON / Markdown snapshot
    word_count INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_snapshots_case_time ON draft_snapshots(case_id, id DESC);

-- 4. Case Attachments (scans, inspection acts, EXIF field photos)
CREATE TABLE IF NOT EXISTS case_attachments (
    id TEXT PRIMARY KEY,
    case_id TEXT NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    file_name TEXT NOT NULL,
    file_path TEXT NOT NULL,
    file_type TEXT NOT NULL, -- 'document' | 'photo'
    page_count INTEGER NOT NULL DEFAULT 1,
    extracted_md TEXT,
    exif_lat REAL,
    exif_lon REAL,
    exif_taken_at TEXT,
    exif_camera TEXT
);

-- 5. Local Encrypted PII Shield Vault
CREATE TABLE IF NOT EXISTS pii_vault (
    id TEXT PRIMARY KEY,
    case_id TEXT NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    token TEXT NOT NULL,           -- e.g. "[ФИО_1]", "[ИНН_1]"
    encrypted_value BLOB NOT NULL, -- AES-256-GCM encrypted using OS Keyring master key
    entity_type TEXT NOT NULL,     -- 'PERSON' | 'ORG' | 'INN' | 'ADDRESS' | 'CADASTRAL' | 'PHONE'
    UNIQUE(case_id, token)
);

-- 6. Base #1: Normative Legal Knowledge Base (Laws, Codes, Regulations)
CREATE TABLE IF NOT EXISTS kb_laws_chunks (
    id TEXT PRIMARY KEY,
    doc_name TEXT NOT NULL,
    article_ref TEXT,
    edition_date TEXT,
    source_url TEXT,
    content TEXT NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS laws_fts USING fts5(
    chunk_id UNINDEXED,
    doc_name,
    article_ref,
    content
);

-- sqlite-vec vector table (dimensions configurable at init, default 768 / 384 for local ONNX)
CREATE VIRTUAL TABLE IF NOT EXISTS vec_laws USING vec0(
    chunk_id TEXT PRIMARY KEY,
    embedding FLOAT[384]
);

-- 7. Base #2: Reference Letters & Auto-Generated Templates
CREATE TABLE IF NOT EXISTS kb_templates (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category TEXT NOT NULL,
    trigger_description TEXT NOT NULL,
    mandatory_blocks_json TEXT NOT NULL,
    required_vars_json TEXT NOT NULL,
    example_anonymized_md TEXT NOT NULL,
    is_user_approved INTEGER NOT NULL DEFAULT 0
);

CREATE VIRTUAL TABLE IF NOT EXISTS vec_templates USING vec0(
    template_id TEXT PRIMARY KEY,
    embedding FLOAT[384]
);

-- 8. Supervisor Lessons & Prohibitions (Continuous Learning Loop)
CREATE TABLE IF NOT EXISTS lessons_learned (
    id TEXT PRIMARY KEY,
    category TEXT NOT NULL,
    rule_text TEXT NOT NULL,
    source_case_id TEXT REFERENCES cases(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
);

-- 9. Static Reusable Snippets Shelf
CREATE TABLE IF NOT EXISTS snippets (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    category TEXT NOT NULL,
    content_md TEXT NOT NULL
);

-- 10. Application Configuration (Key-Value JSON; API keys stay in OS Keyring, NEVER here)
CREATE TABLE IF NOT EXISTS app_config (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL
);

-- FTS5 synchronization triggers for cases
CREATE TRIGGER IF NOT EXISTS cases_fts_after_insert
AFTER INSERT ON cases
BEGIN
    INSERT INTO cases_fts(case_id, title, summary, final_letter_md)
    VALUES (new.id, new.title, COALESCE(new.summary, ''), COALESCE(new.final_letter_md, ''));
END;

CREATE TRIGGER IF NOT EXISTS cases_fts_after_update
AFTER UPDATE ON cases
BEGIN
    DELETE FROM cases_fts WHERE case_id = old.id;
    INSERT INTO cases_fts(case_id, title, summary, final_letter_md)
    VALUES (new.id, new.title, COALESCE(new.summary, ''), COALESCE(new.final_letter_md, ''));
END;

CREATE TRIGGER IF NOT EXISTS cases_fts_after_delete
AFTER DELETE ON cases
BEGIN
    DELETE FROM cases_fts WHERE case_id = old.id;
END;

-- FTS5 synchronization triggers for Base #1 laws
CREATE TRIGGER IF NOT EXISTS laws_fts_after_insert
AFTER INSERT ON kb_laws_chunks
BEGIN
    INSERT INTO laws_fts(chunk_id, doc_name, article_ref, content)
    VALUES (new.id, new.doc_name, COALESCE(new.article_ref, ''), new.content);
END;

CREATE TRIGGER IF NOT EXISTS laws_fts_after_update
AFTER UPDATE ON kb_laws_chunks
BEGIN
    DELETE FROM laws_fts WHERE chunk_id = old.id;
    INSERT INTO laws_fts(chunk_id, doc_name, article_ref, content)
    VALUES (new.id, new.doc_name, COALESCE(new.article_ref, ''), new.content);
END;

CREATE TRIGGER IF NOT EXISTS laws_fts_after_delete
AFTER DELETE ON kb_laws_chunks
BEGIN
    DELETE FROM laws_fts WHERE chunk_id = old.id;
END;

-- 11. Incremental knowledge base folder index state (Base #1 and Base #2)
CREATE TABLE IF NOT EXISTS kb_indexed_files (
    id TEXT PRIMARY KEY,
    base TEXT NOT NULL,                 -- 'laws' | 'templates'
    file_path TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    mtime_ms INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    doc_ref TEXT,
    indexed_at TEXT NOT NULL,
    UNIQUE(base, file_path)
);

-- FTS5 full-text index for Base #2 reference letters / auto-templates
CREATE VIRTUAL TABLE IF NOT EXISTS templates_fts USING fts5(
    template_id UNINDEXED,
    name,
    category,
    trigger_description,
    example_anonymized_md
);

CREATE TRIGGER IF NOT EXISTS templates_fts_after_insert
AFTER INSERT ON kb_templates
BEGIN
    INSERT INTO templates_fts(template_id, name, category, trigger_description, example_anonymized_md)
    VALUES (new.id, new.name, new.category, new.trigger_description, new.example_anonymized_md);
END;

CREATE TRIGGER IF NOT EXISTS templates_fts_after_update
AFTER UPDATE ON kb_templates
BEGIN
    DELETE FROM templates_fts WHERE template_id = old.id;
    INSERT INTO templates_fts(template_id, name, category, trigger_description, example_anonymized_md)
    VALUES (new.id, new.name, new.category, new.trigger_description, new.example_anonymized_md);
END;

CREATE TRIGGER IF NOT EXISTS templates_fts_after_delete
AFTER DELETE ON kb_templates
BEGIN
    DELETE FROM templates_fts WHERE template_id = old.id;
END;

-- 12. Cached field-photo thumbnails and automatic geo-links to entity dossiers
CREATE TABLE IF NOT EXISTS photo_thumbnails (
    attachment_id TEXT PRIMARY KEY REFERENCES case_attachments(id) ON DELETE CASCADE,
    thumb_path TEXT NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS photo_geo_links (
    attachment_id TEXT NOT NULL REFERENCES case_attachments(id) ON DELETE CASCADE,
    entity_id TEXT NOT NULL REFERENCES entities(id) ON DELETE CASCADE,
    distance_m REAL NOT NULL,
    linked_at TEXT NOT NULL,
    PRIMARY KEY (attachment_id, entity_id)
);

-- 13. Linked incoming/outgoing correspondence documents for cases
CREATE TABLE IF NOT EXISTS case_documents (
    id TEXT PRIMARY KEY,
    case_id TEXT NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    direction TEXT NOT NULL DEFAULT 'incoming', -- 'incoming' | 'outgoing'
    doc_type TEXT NOT NULL DEFAULT 'letter',    -- 'complaint' | 'request' | 'response' | 'protocol' | 'letter' | 'inspection_act' | 'other'
    title TEXT NOT NULL,
    reg_number TEXT,
    document_date TEXT,
    counterparty TEXT,
    content_md TEXT,
    file_path TEXT,
    attachment_id TEXT REFERENCES case_attachments(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_case_documents_case_date ON case_documents(case_id, document_date, created_at);

-- 14. Chronological case timelines (notes, status changes, documents, attachments, deadlines)
CREATE TABLE IF NOT EXISTS case_timeline (
    id TEXT PRIMARY KEY,
    case_id TEXT NOT NULL REFERENCES cases(id) ON DELETE CASCADE,
    event_type TEXT NOT NULL DEFAULT 'note',
    title TEXT NOT NULL,
    description TEXT,
    occurred_at TEXT NOT NULL,
    source_type TEXT,
    source_id TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_case_timeline_case_time ON case_timeline(case_id, occurred_at, created_at, id);

-- 15. Cross-case entity and relationship graph
CREATE TABLE IF NOT EXISTS graph_nodes (
    id TEXT PRIMARY KEY,
    node_type TEXT NOT NULL, -- 'person' | 'organization' | 'cadastral_object' | 'address' | 'case' | 'document'
    normalized_key TEXT NOT NULL,
    label TEXT NOT NULL,
    sublabel TEXT,
    ref_id TEXT,
    attributes_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(node_type, normalized_key)
);
CREATE INDEX IF NOT EXISTS idx_graph_nodes_type ON graph_nodes(node_type);
CREATE INDEX IF NOT EXISTS idx_graph_nodes_ref ON graph_nodes(ref_id);
CREATE INDEX IF NOT EXISTS idx_graph_nodes_label ON graph_nodes(label);

CREATE TABLE IF NOT EXISTS graph_edges (
    id TEXT PRIMARY KEY,
    source_id TEXT NOT NULL REFERENCES graph_nodes(id) ON DELETE CASCADE,
    target_id TEXT NOT NULL REFERENCES graph_nodes(id) ON DELETE CASCADE,
    relation_type TEXT NOT NULL,
    case_id TEXT REFERENCES cases(id) ON DELETE SET NULL,
    weight REAL NOT NULL DEFAULT 1,
    metadata_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_graph_edges_source ON graph_edges(source_id);
CREATE INDEX IF NOT EXISTS idx_graph_edges_target ON graph_edges(target_id);
CREATE INDEX IF NOT EXISTS idx_graph_edges_case ON graph_edges(case_id);
CREATE INDEX IF NOT EXISTS idx_graph_edges_relation ON graph_edges(relation_type);
CREATE UNIQUE INDEX IF NOT EXISTS idx_graph_edges_unique ON graph_edges(source_id, target_id, relation_type, COALESCE(case_id, ''));
