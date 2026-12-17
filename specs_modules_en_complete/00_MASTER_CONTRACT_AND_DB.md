# MODULE 0: MASTER CONTRACT, DB SCHEMA & BUILD RULES (`00_MASTER_CONTRACT_AND_DB.md`)

> **INSTRUCTIONS FOR AI CODING AGENT (CURSOR / CLAUDE / WINDSURF):**
> Always attach this file TOGETHER with any target feature module (`01`–`06`) when generating code.
> **ANTI-LAZY RULE (STRICT):** Never write `// TODO: implement later`, never simplify SQL queries, never replace real logic with mocks/stubs, and never use `.unwrap()` on fallible operations in production Rust code. Every struct, IPC command, database query, and UI component must be implemented completely and adhere strictly to the contracts below.

---

## 1. Architectural Foundation & Tech Stack

A cross-platform desktop and web workbench combining a full-featured everyday document editor with an optional toggleable AI legal/regulatory correspondence engine (designed initially for environmental oversight agencies like Rosprirodnadzor, yet fully universal via two pluggable local knowledge bases).

* **App Shell:** **Tauri v2** (compiles to native `.AppImage`/`.rpm`/`.deb` for Linux, `.msi`/`.exe` for Windows, `.dmg` for macOS + thin HTTP/WASM adapter layer for the Web version).
* **Backend (Core Engine):** **Rust** (`tokio` async runtime, `reqwest` with HTTP/SOCKS5 proxy support, `serde`, `serde_json`, `regex`, `keyring` for OS-native secret storage).
* **Database & Search:** **SQLite** directly via Rust `rusqlite` (`bundled` feature — do not rely on a limited JS SQL plugin for RAG) + built-in **FTS5** (exact lexical search for article numbers and case IDs) + **`sqlite-vec`** extension (semantic vector search). All local data lives in a single `app_data.db` file.
* **Frontend (UI):** **React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand + Fluent UI System Icons (`@fluentui/react-icons`, MIT — modern MS Word aesthetic) + Lucide Icons + TipTap (ProseMirror) + MapLibre GL + react-force-graph**.

### Non-Negotiable System Invariants:
1. **Zero-Lag & Low-RAM Architecture (Strict Performance Budget):**
   * Zero synchronous heavy work on the main/UI thread. Parsing, OCR, EXIF, SQLite RAG, spellchecking, ring-buffer snapshots, and LLM streaming run inside `tokio::spawn` / `spawn_blocking` and stream progress via `tauri::ipc::Channel`.
   * **Frontend Code-Splitting (`React.lazy`):** Heavy modules (`MapLibre GL`, `react-force-graph`, `AmbientCanvas`, advanced PDF viewers) MUST be lazy-loaded on route activation and cleanly unmounted on exit so editing a letter consumes minimal RAM and 0% idle GPU.
   * **Lazy Idle-Unload for Local ML Models:** Local ONNX models (`ocrs` OCR and `multilingual-e5-small` embeddings) MUST NOT load at app startup; load on first invocation and automatically unload from RAM after **5 minutes of inactivity**.
   * **No Heavy C++ Office Runtimes:** NEVER embed LibreOfficeKit (~500 MB bloat). Instead, reuse LibreOffice's lightweight open-source linguistic assets (**Hunspell `ru_RU`/`en_US` dictionaries** and **`acor_ru-RU` AutoCorrect abbreviation tables**) inside our fast Rust + ProseMirror/TipTap stack.
2. **Unified Editor with Master AI Toggle:** There are NOT two separate editors. A single semi-autonomous document editor handles both standalone `.docx` files and full Case projects, with a top-bar **AI Assistant (`ON / OFF`)** switch that instantly mutes all AI popups and token spend when toggled off.
3. **Local-First & Privacy (152-FZ Compliance):** All databases, case histories, templates, and PII lookup tables remain strictly local. Real personal names, Tax IDs (INN/OGRN), SNILS, cadastral numbers, phone numbers, and street addresses MUST NEVER leave the device to external LLM APIs; all outbound text passes through `pii_shield.rs`.
4. **Determinism Over Magic:** LLMs operate exclusively in compact **Markdown (`.md`)** for analysis, drafting, and auditing. PII de-masking, numerical/date fact-checking, attachment page counting, ring-buffer snapshots, and official `.docx` letterhead rendering execute in pure deterministic Rust.
5. **Blind Adversarial Auditing:** The Judge Agent runs in a completely fresh context window with zero visibility into the Executor Agent's reasoning or chat history to prevent sycophancy.

---

## 2. Complete Repository Structure

```text
project-root/
├── specs_modules_en/              # Modular specifications (00..06)
├── src-tauri/                     # Rust Core Engine
│   ├── Cargo.toml
│   ├── resources/
│   │   └── dicts/                 # Open-source LibreOffice Hunspell ru_RU/en_US + acor_ru-RU rules
│   └── src/
│       ├── main.rs                # Tauri bootstrap, plugins, SQLite init, deadline scheduler
│       ├── models.rs              # Shared Rust structs (exact mirror of src/types/index.ts)
│       ├── commands/              # Tauri IPC commands
│       │   ├── mod.rs
│       │   ├── cases.rs           # Case CRUD, tree view, register, FTS5 Ctrl+K, analogy, feedback
│       │   ├── documents.rs       # Standalone document open/save, 10-slot ring-buffer snapshots
│       │   ├── entities.rs        # Entity dossiers, force-graph links, geo-map, EXIF photos
│       │   ├── pipeline.rs        # Triage, theses, State Machine, Blind Judge, Prosecutor mode
│       │   ├── inline_edit.rs     # Google-Docs inline edits & Co-Author Live RAG
│       │   ├── knowledge.rs       # Base #1 (laws + updater), Base #2 (auto-templates), snippets
│       │   └── settings.rs        # Providers, free rotator, proxies, cookie session, .vault backup
│       ├── db/
│       │   ├── mod.rs             # SQLite connection pool, sqlite-vec loading, migrations
│       │   ├── migrations.sql     # Complete schema, indexes, and FTS5 sync triggers
│       │   └── hybrid_rag.rs      # Hybrid search (FTS5 BM25 + sqlite-vec + RRF)
│       ├── llm/
│       │   ├── mod.rs             # Trait LlmProvider, chunk streaming, token/cost accounting
│       │   ├── gemini.rs          # Native Google Gemini API + Google Search Grounding
│       │   ├── anthropic.rs       # Native Anthropic Claude Messages API
│       │   ├── openai_compat.rs   # OpenAI / OpenRouter / DeepSeek / GLM / Ollama / LM Studio
│       │   └── router.rs          # Smart free-model rotator + 429/timeout circuit breaker
│       └── engine/
│           ├── mod.rs
│           ├── parser.rs          # DOCX/PDF/TXT -> compact Markdown + page counter
│           ├── ocr.rs             # Lazy-loaded local offline OCR for image-only scans (ocrs/tesseract)
│           ├── exif_geo.rs        # GPS/timestamp/camera extraction from field inspection photos
│           ├── pii_shield.rs      # PII detection, AES-256-GCM pii_vault, deterministic restore
│           ├── spellcheck.rs      # Offline Hunspell spellcheck + LibreOffice acor_ru-RU whitelist
│           ├── snapshots.rs       # 10-slot FIFO ring-buffer autosave & auto-cleanup on Ctrl+S
│           ├── deadlines.rs       # Russian production calendar + KoAP statute of limitations
│           ├── state_machine.rs   # Cyclic graph: Executor <-> Anti-Slop Stylizer <-> Blind Judge
│           ├── fact_checker.rs    # Deterministic Rust verification of numbers, dates, protocol IDs
│           ├── stylizer.rs        # Anti-slop engine (Rust filter + [[LOCK_n]] + Base #2 rhythm)
│           ├── prompts.rs         # System prompts and strict JSON schemas for all agent roles
│           └── exporter.rs        # DOCX letterhead rendering, EXIF photo tables, PDF packet merge
└── src/                           # Frontend (React 19 + TypeScript + Tailwind v4)
    ├── types/index.ts             # Shared TS interfaces (exact mirror of models.rs)
    ├── api/bridge.ts              # Unified IPC bridge (Tauri invoke/Channel vs Web REST/SSE)
    ├── store/                     # Zustand stores (cases, workspace, settings, ui)
    └── components/
        ├── layout/                # Gemini-style Sidebar, Topbar, TelemetryFooter, AmbientCanvas
        ├── onboarding/            # First-run modal: workspace folder, API mode, session cookies
        ├── dashboard/             # My Cases (List / Tree / Table) + Ctrl+K + Year Wrapped
        ├── entities/              # Lazy-loaded Entities: Geo-Map (MapLibre) / Web / List
        ├── workspace/             # Unified Editor (AI ON/OFF), Ribbon, A4 Pagination, Snapshots, X-Ray
        ├── knowledge/             # Base #1 (Laws + Updater) & Base #2 (Templates + Letterheads)
        └── settings/              # 4-tab Settings modal, Role Matrix, API Key Guide
```

---

## 3. Complete SQLite Schema (`migrations.sql`)

```sql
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
    embedding FLOAT[768]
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
    embedding FLOAT[768]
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
```

---

## 4. Shared Data Contracts (Rust `models.rs` <-> TypeScript `types/index.ts`)

All Rust structs MUST derive `#[derive(Serialize, Deserialize, Clone, Debug)]` with `#[serde(rename_all = "camelCase")]` for 1:1 parity with TypeScript:

* **`AgentRole`:** `"triage" | "embeddings" | "executor" | "judge" | "stylizer" | "inline_edit" | "prosecutor"`
* **`ProviderType`:** `"free_rotator" | "gemini" | "anthropic" | "openai_compat" | "ollama"`
* **`RoleRouteConfig`:** `{ role: AgentRole, providerId: string, modelName: string, temperature: number }`
* **`AutosaveConfig`:** `{ enabled: boolean, intervalMinutes: number, maxSlots: number, clearOnManualSave: boolean, keepLastSlotAfterSave: boolean }`
* **`TypographyConfig`:** `{ defaultFont: string, defaultFontSizePt: number, autoCapitalize: boolean, smartQuotesMode: "tab_confirm" | "auto" | "off", autoNonBreakingSpaces: boolean, offlineSpellcheck: boolean }`
* **`DraftSnapshotMeta`:** `{ id: number, caseId: string, triggerReason: "timer" | "pre_ai_edit" | "manual_checkpoint", wordCount: number, createdAt: string }`
* **`PiiMatch`:** `{ token: string, maskedPreview: string, entityType: string, startOffset: number, endOffset: number }`
* **`HiddenQuestion`:** `{ id: string, questionText: string, sourceParagraphIndex: number, isAnswered: boolean, matchedDraftParagraphIndex?: number }`
* **`CitationRef`:** `{ chunkId: string, docName: string, articleRef: string, quote: string }`
* **`JudgeVerdict`:**
  ```typescript
  export interface JudgeVerdict {
    status: "APPROVE" | "REJECT";
    criticalErrors: string[];
    styleWarnings: string[];
    deterministicChecksPassed: boolean;
    webChecks: Array<{
      citation: string;
      isActive: boolean;
      editionDate: string;
      sourceUrl: string;
    }>;
  }
  ```
* **`PipelineProgressEvent` (streamed over Tauri Channel / Web SSE):**
  ```typescript
  export interface PipelineProgressEvent {
    caseId: string;
    step: "parsing" | "ocr" | "pii_scan" | "triage" | "executor" | "stylizer" | "judge" | "export" | "done" | "error";
    iteration: number;
    elapsedMs: number;
    message: string;
    streamChunk?: string; // Incremental text chunk for live editor streaming
  }
  ```
