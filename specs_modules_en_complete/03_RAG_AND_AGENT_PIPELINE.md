# MODULE 3: HYBRID RAG, DEADLINE ENGINE & AGENT STATE MACHINE (`03_RAG_AND_AGENT_PIPELINE.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md` and `01_LLM_ROUTER_AND_PROVIDERS.md`.
> **Objective:** Implement the core legal intelligence engine: dual-base Hybrid RAG (RRF), statutory deadline & limitation calculators, hidden-question extraction, and the cyclic "Executor <-> Safe Anti-Slop Stylizer <-> Blind Judge + Prosecutor Stress-Test" pipeline.

---

## 1. Dual-Base Hybrid RAG (`src-tauri/src/db/hybrid_rag.rs`)

Pure vector search frequently confuses adjacent statutory articles (e.g., `Art. 8.2 KoAP` vs `Art. 8.21 KoAP`). Implement **Hybrid RAG with Reciprocal Rank Fusion (RRF)**:

1. **Structure-Aware Legal Chunking (Base #1):**
   * Split statutes and regulations along legal boundaries (`Статья / Article`, `Часть / Part`, `Пункт / Clause`), storing `doc_name`, `article_ref`, `edition_date`, and `source_url` in `kb_laws_chunks`.
   * Populate both `laws_fts` (SQLite FTS5) and `vec_laws` (`sqlite-vec`) atomically in a transaction.
2. **Parallel Hybrid Retrieval:**
   * Query 1 (Lexical): FTS5 BM25 Top-15 matching exact article numbers, law IDs, and legal terms.
   * Query 2 (Semantic): `sqlite-vec` cosine similarity Top-15.
   * Merge via **RRF**: `score = 1.0 / (60.0 + rank_fts) + 1.0 / (60.0 + rank_vec)`. Return **Top-5** chunks with exact `chunk_id`s.
3. **Semi-Automatic Base #1 Updater (`updater/law_checker.rs`):**
   * Triggered by *"Check Law Updates"* button. Checks edition dates of tracked statutes via official sources (`pravo.gov.ru`, `consultant.ru`).
   * **Human-in-the-loop:** Displays a diff/confirmation dialog (*"New edition found for [Law] dated [Date]. Re-index?"*). Never overwrites Base #1 silently.
4. **Base #2 Auto-Template Generator & Style Learning:**
   * Background worker anonymizes uploaded sample letters, clusters similar letter types, and asks the `triage` model to extract structured JSON template cards (`name`, `category`, `trigger_description`, `mandatory_blocks_json`, `required_vars_json`).
   * Final letters marked as completed with high ratings (or checked *"Add to Reference Base #2"*) are anonymized and inserted into `kb_templates` with `is_user_approved = 1` (boosted weight during retrieval).

---

## 2. Deterministic Legal Calculators & Triage (`deadlines.rs`)

### Statutory Deadlines & Statute of Limitations (`src-tauri/src/engine/deadlines.rs`):
* Embed the **Russian Production Calendar** (public holidays and weekend-to-workday shifts).
* Calculate response deadlines:
  * Citizen appeals (`59-FZ`): **30 calendar days** from registration (shifted to next business day if landing on a holiday/weekend).
  * Prosecutor / Court / Parliamentary inquiries: expedited windows (**3–15 days**, triggered by header classification).
  * **Statute of Limitations (`Art. 4.5 KoAP RF`):** **1 year** for environmental offenses from offense/discovery date. If <= 10 days remain or the period has already expired, set `limitation_warning` and inject it as a mandatory directive to both Executor and Judge (e.g., requiring termination of proceedings instead of a fine).

### Triage Agent + "Anti-Form-Letter" Hidden Questions Detector:
Single structured JSON call via role `triage`:
1. Case metadata: `suggestedTitle`, `category`, `summary`, extracted entity identifiers (linking to `entities`), and `deadlineDate`.
2. **Hidden Questions Checklist (`hidden_questions_json`):** Exhaustively extracts EVERY explicit or buried question/claim in the incoming document with its exact `sourceParagraphIndex`.
3. **Two-Step Thesis Plan:** Produces 3–5 editable bullet points (`Legal Stance -> Cited Base #1 Articles -> Conclusion`) displayed to the user for approval before triggering heavy generation.

---

## 3. Cyclic State Machine (`src-tauri/src/engine/state_machine.rs`)

Runs after user approves theses and selects tone (*Explanation / Refusal / Document Request / Jurisdiction Referral*). Maximum **3 iterations** to prevent infinite loops:

### Step 1: Executor Agent (`executor`)
* **Inputs:** Anonymized source Markdown, approved theses, `hidden_questions_json`, Hybrid RAG Base #1 excerpts, matched Base #2 template, prior history for the linked `entity_id`, and matching category rules from **`lessons_learned`** (past supervisor critiques).
* **Output Contract:** Markdown letter embedding clickable citation anchors `[ref:chunk_id]` and source-mapping tags `[src_para:N]`. Must explicitly address every item in `hidden_questions_json`.

### Step 2: Safe "Anti-Slop" Stylizer (`stylizer.rs`, optional via Settings toggle)
Three-layer architecture that humanizes cadence without ever corrupting legal facts:
1. **Layer 1 — Deterministic Rust Filter (0 ms):** Strips common LLM giveaways (excessive em-dashes `—`, filler phrases like *"it is worth noting that" / "стоит отметить, что"*, *"in conclusion" / "резюмируя вышесказанное"*, and unnatural bullet lists where official prose uses cohesive paragraphs).
2. **Layer 2 — Legal Fact Freezing (`[[LOCK_n]]`):** Rust regex wraps every article number, date, monetary sum, protocol ID, verbatim legal quote, and PII token (`[ФИО_1]`) into immutable placeholders `[[LOCK_1]]`, `[[LOCK_2]]`, etc.
3. **Layer 3 — Base #2 Rhythm Transfer:** Role `stylizer` rewrites only the surrounding connective prose to match the sentence-length variance (*burstiness*) of 2 real reference letters from Base #2. Rust then asserts 100% presence and integrity of every `[[LOCK_n]]` token before unwrapping; if any token is missing or altered, it automatically rolls back to the pre-stylizer draft.

### Step 3: Independent Blind Judge (`judge`) + `fact_checker.rs`
1. **Deterministic Rust Fact Checker (`fact_checker.rs`):** Extracts all protocol numbers, dates, cadastral IDs, and monetary amounts from the source document and verifies exact presence in the draft. Any mismatch immediately generates a blocking `criticalError`.
2. **Blind LLM Audit (`judge`):**
   * Invoked in a **clean context** with zero Executor chat history.
   * Receives ONLY: *anonymized source*, *retrieved Base #1 excerpts*, *hidden questions checklist*, *`lessons_learned` rules*, and *current draft*.
   * Invokes **Web Search Grounding** (prioritizing `pravo.gov.ru`, `consultant.ru`, `garant.ru`) to verify whether cited statutes/orders remain in force today.
   * Emits strict `JudgeVerdict` JSON. On `REJECT`, preserves the initial draft in `cases.initial_draft_md` (for Before/After Diff) and routes `criticalErrors` back to Step 1.

### Step 4: "Prosecutor Stress-Test" (`prosecutor`, on-demand UI button)
* Adversarial pass evaluating the finished letter from the perspective of a strict prosecutor or opposing counsel, highlighting appeal vulnerabilities, procedural gaps, or weak wording.
