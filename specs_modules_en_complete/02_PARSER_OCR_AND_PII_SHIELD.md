# MODULE 2: DOCUMENT PARSER, OFFLINE OCR, EXIF GEO-TAGGING & PII SHIELD (`02_PARSER_OCR_AND_PII_SHIELD.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md`.
> **Objective:** Safely convert heterogeneous input files (DOCX, text PDFs, image-only scans, field inspection photos) into compact anonymized Markdown with extracted metadata and strict 152-FZ PII protection.

---

## 1. Universal Document Parser (`src-tauri/src/engine/parser.rs`)

### Supported Formats & Extraction Rules:
1. **`.docx` (MS Word / R7-Office / LibreOffice):**
   * Unzips archive (`zip` crate) and streams `word/document.xml` via `quick-xml`.
   * Maps heading styles to `# / ## / ###`, numbered/bulleted lists to Markdown lists, and XML tables (`<w:tbl>`) to clean Markdown tables (`| col1 | col2 |`) so tabular protocol/lab data remains intact for LLMs.
   * Extracts accurate page count from `docProps/app.xml` (`<Pages>`) or explicit `<w:br w:type="page"/>` breaks.
2. **`.pdf` (Text & Scanned):**
   * Extracts per-page text and page count via `lopdf` / `pdf-extract`.
   * **Blind-Scan Detector:** If average extracted text density is **< 30 characters per page**, automatically routes the PDF pages to the local offline OCR module (`ocr.rs`).
3. **`.txt` / `.md` / `.rtf`:** Reads UTF-8 with automatic `Windows-1251` legacy encoding detection via `encoding_rs`.
4. **Images (`.jpg`, `.jpeg`, `.png`, `.webp`, `.heic`):**
   * Uploaded as **Document** (photo of a complaint/act) -> routed to `ocr.rs`.
   * Uploaded as **Field Inspection Photo** -> routed to `exif_geo.rs`.

---

## 2. Local Offline OCR (`src-tauri/src/engine/ocr.rs`)

* **Rationale:** Sending raw scanned complaints containing unmasked personal data to cloud vision APIs violates 152-FZ. All OCR MUST execute locally before PII masking.
* **Rust Implementation:**
  * Primary engine: pure-Rust ONNX OCR (`ocrs` crate — models downloaded once to local app data on first use, zero OS package dependencies).
  * Optional fallback: system `tesseract` (`rus+eng`) if detected on PATH.
  * Executes inside `tokio::task::spawn_blocking` to keep UI at 60 FPS and outputs structured text preserving paragraph indices (`0..N`) for the Evidence Map feature.

---

## 3. Field Photo EXIF & Auto Geo-Linking (`src-tauri/src/engine/exif_geo.rs`)

* **Crate:** `kamadak-exif`.
* **Processing Steps:**
  1. Extracts `GPSLatitude`/`Ref`, `GPSLongitude`/`Ref` (converted from DMS to signed decimal `f64`), `DateTimeOriginal` (normalized to ISO-8601), `Make`, and `Model`.
  2. Generates a lightweight cached thumbnail (`320px` width, WebP/JPEG) for lag-free rendering on the map and in exported photo tables.
  3. **Haversine Auto-Linking:** Computes great-circle distance against all geocoded records in `entities`. If distance **<= 500 meters**, automatically associates the photo with that entity's dossier.

---

## 4. Interactive "PII Shield" (`src-tauri/src/engine/pii_shield.rs`)

Two-stage local redaction pipeline:

### Stage A: High-Speed Rust Scanner (<= 15 ms per document)
Combines compiled `regex` sets and built-in dictionaries (Russian names/patronymics and legal entity prefixes) to detect and replace:
* **Personal Names & Initials** (e.g., `Иванов И.И.`, `И.И. Иванову`, `гр. Петрова А.С.`) -> `[ФИО_1]` / `[PERSON_1]`.
* **Private Legal Entities** (`ООО «...»`, `АО "..."`, `ИП ...`, `МУП ...`) -> `[ОРГ_1]` / `[ORG_1]`. *(Whitelist rule: government agencies such as Rosprirodnadzor, Prosecutor's Office, Ministry of Natural Resources, and Courts MUST NOT be masked so the LLM understands jurisdiction.)*
* **Identifiers:** INN (10/12 digits), OGRN/OGRNIP (13/15 digits), SNILS, bank accounts -> `[ИНН_1]`, `[ОГРН_1]`.
* **Location & Contacts:** Cadastral numbers (`25:28:010015:123` -> `[КАДАСТР_1]`), exact street/apartment addresses (`[АДРЕС_1]`), phone numbers, emails (`[ТЕЛ_1]`, `[EMAIL_1]`).

### Stage B: Vault Encryption & Interactive Verification (`PiiShieldPanel.tsx`)
1. Every `(token, original_value)` pair is encrypted with **AES-256-GCM** using a persistent master key stored in OS `keyring` and saved into `pii_vault`.
2. Before dispatching any text to a cloud LLM, the UI displays `PiiShieldPanel.tsx`:
   * Left pane: source text with color-coded clickable token badges.
   * Right pane: entity table with **"Unmask"** (for false positives) and manual **select-text -> "Mask as PII"** for missed rare names/entities.
3. **Deterministic Restoration:** After the pipeline finishes, pure Rust replaces all `[TOKENS]` with decrypted plaintext from `pii_vault`. System prompts explicitly instruct LLMs never to alter or inflect bracketed tokens.
