# MODULE 5: UNIFIED WORD-GRADE EDITOR, AI TOGGLE, RING-BUFFER AUTOSAVE & EXPORT (`05_EDITOR_COAUTHOR_AND_EXPORT.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md` and `02_PARSER_OCR_AND_PII_SHIELD.md`.
> **Objective:** Build ONE unified, ultra-lightweight document editor capable of replacing MS Word / LibreOffice for daily writing while seamlessly toggling AI assistance ON or OFF in one click, paired with 10-slot game-style autosaves and deterministic DOCX/PDF export.

---

## 1. ONE Unified Editor with Master AI Toggle (`src/components/workspace/`)

**Design Rule:** NEVER build two separate editors. A single **Document Editor** (accessible directly from the left sidebar, via `Ctrl+O` / drag-and-drop of any `.docx`, or by opening any Case) serves both standalone editing and full AI-assisted casework.

### Top-Bar Master AI Switch (`AI Assistant: ON / OFF`):
* Located prominently in the top-right of the editor toolbar.
* **When `ON` (Semi-Autonomous Co-Author / Autopilot Mode):**
  * Enables Live RAG law suggestions while typing, `BubbleAiMenu` Google-Docs inline edits, Ghost Text (`Alt + Space`), X-Ray citation pills, Blind Judge audit, and Prosecutor stress-test.
  * Displays the resizable 3-pane Split-Screen (Source Document & Checklist | A4 Paper Editor | X-Ray, Judge Diff & Snippets).
* **When `OFF` (Pure Word-Grade Editor Mode — Zero Token Spend):**
  * Immediately hides all AI sidebars, inline popups, and ghost suggestions, and blocks all LLM API calls (0 tokens spent).
  * Expands the A4 paper sheet cleanly to center focus while keeping 100% of offline tools active (GOST typography, Hunspell spellcheck, tables, pagination, ring-buffer autosaves, snippets, and `.docx`/`.pdf` export).

---

## 2. Modern Word Ribbon + Open-Source LibreOffice Linguistic Mechanics

To avoid reinventing text editing or introducing bugs — while keeping the app under ~25 MB and 60 FPS (NO heavy 500 MB LibreOfficeKit C++ runtime):

### Visual Toolbar (Modern MS Word Aesthetic):
* Built with **TipTap (ProseMirror)** and styled with Microsoft's official open-source **Fluent UI System Icons (`@fluentui/react-icons`, MIT)** for crisp, familiar Word-like buttons.
* **GOST R 7.0.97-2016 Defaults on Every New Document:** Automatically initializes to **Times New Roman, 14 pt**, justified alignment, `1.25 cm` first-line indent, `1.15`–`1.5` line spacing, and standard A4 margins.
* **Complete Formatting Controls:** Font family & size picker, bold/italic/underline/strikethrough, alignment, line spacing, numbered/bulleted lists, undo/redo, **rich tables** (insert/delete rows & columns, merge/split cells for damage calculations and schedules), headers/footers, live **page / word / character counter**, and **`Ctrl+F` / `Ctrl+H` Find & Replace**.
* **True A4 Pagination & Orphan-Signature Guard:** Renders real A4 page sheets with visible page breaks, automatic page numbering starting from page 2, and `break-inside: avoid` protection so the signature block never detaches alone onto an empty trailing page.
* **"Format to GOST" Magic Broom Button & Smart Paste:** Smart-paste normalizes incoming clipboard HTML (from browsers, PDFs, or ConsultantPlus) by default; clicking the broom button cleans the entire document back to Times New Roman 14 pt in <5 ms.
* **Slash Commands (`/`):** Typing `/` on a blank line opens a fast command palette: `/table`, `/pagebreak`, `/date` (inserts current Russian official date e.g. `17 декабря 2026 г.`), `/header`, `/signature`, or any saved snippet.
* **Direct Clean Print (`Ctrl+P`):** Prints strictly the A4 paper content via dedicated `@media print` CSS, automatically stripping UI chrome, X-Ray badges, and sidebars.

### Borrowed Open-Source LibreOffice Linguistic Engine (`src-tauri/src/engine/spellcheck.rs`):
1. **Offline Hunspell Spellcheck:** Bundles LibreOffice's official open-source **Hunspell `ru_RU` and `en_US`** dictionaries directly inside the Rust engine (`spellbook` / `hunspell-rs`). Runs asynchronously on debounced paragraphs to render red squiggly underlines with right-click spelling suggestions 100% offline.
2. **Smart Auto-Capitalization with Legal Whitelist (`acor_ru-RU`):** Reuses LibreOffice's Russian AutoCorrect abbreviation list (`ст.`, `ч.`, `п.`, `пп.`, `г.`, `ул.`, `д.`, `кв.`, `руб.`, `коп.`, `т.д.`, `т.п.`, `др.`, `см.`, `им.`, `обл.`, `р-н`) so letters after legal/address abbreviations are NEVER falsely capitalized.
3. **Smart Quotes (`«...»`), Highlighting & Non-Breaking Spaces (Two Modes):**
   * **Semi-Automatic (`Tab`-Confirm Mode):** Typing straight quotes `"..."`, `--`, or highlighting a legal citation displays a subtle inline suggestion pill; pressing **`Tab`** applies the formatting/guillemets, while continuing to type dismisses it.
   * **Full Automatic Mode (Settings Toggle):** Converts straight quotes to Russian guillemets `«...»`, inserts non-breaking spaces before `№`, `%`, and between initials (`И. И. Иванов`) automatically on spacebar.

---

## 3. Game-Style 10-Slot Ring-Buffer Autosaves (`src-tauri/src/engine/snapshots.rs`)

Prevents losing work during crashes, power outages, or bad edits without bloating disk space:
1. **Timer & Pre-AI Checkpoints:** Automatically writes a snapshot to SQLite `draft_snapshots` every **5 minutes** (configurable: `1 / 3 / 5 / 10 min`) ONLY if the document is dirty (`hasUnsavedChanges === true`), plus an automatic checkpoint immediately before any major AI rewrite.
2. **Strict 10-Slot FIFO Ring Buffer:** Inside a single SQLite transaction, after inserting a new snapshot for `case_id`, Rust executes:
   ```sql
   DELETE FROM draft_snapshots
   WHERE case_id = ?1 AND id NOT IN (
       SELECT id FROM draft_snapshots WHERE case_id = ?1 ORDER BY id DESC LIMIT ?2
   );
   ```
   When snapshot #11 is saved, snapshot #1 is atomically purged (configurable `maxSlots`, default `10`).
3. **Auto-Cleanup on Explicit Save (`Ctrl+S`):** When the user manually saves/exports the document, Rust automatically deletes all temporary timer snapshots for that document (`clearOnManualSave = true`, with an optional setting to keep the single latest slot).
4. **Time-Travel UI:** A compact clock icon in the editor header opens a lightweight drawer listing the up-to-10 snapshots with timestamps, trigger badges (*Auto / Pre-AI*), word counts, and one-click preview/restore.

---

## 4. AI-Assisted Features (Active When Master AI Toggle is `ON`)

### A. Split-Screen Source & Inspector Panes:
* **Left Pane:** Source document indexed by paragraph (`0..N`), **"Plain-Language Summary"** button (4–5 non-legalese bullets), **"Anti-Form-Letter"** checklist of `HiddenQuestion`s, and **Evidence Map** (hovering a draft paragraph scrolls & highlights its linked `[src_para:N]` source paragraph).
* **Right Pane:** **X-Ray & Audit** (click `[ref:chunk_id]` pill to inspect exact Base #1 quote + Blind Judge report with web links + Prosecutor stress-test + `diff-match-patch` **"Before / After Judge Edits"** toggle) and **Snippets Shelf**.

### B. Google-Docs / Cursor Inline AI Edits (`BubbleAiMenu.tsx` + `inline_edit.rs`):
* Highlighting any text opens a floating `BubbleMenu` with quick chips (*Stricter / Shorter / Cite Law / Simplify*) and a free-form input (*"Tell AI what to fix..."*).
* **Privacy-Safe Execution:** Rust dynamically re-masks `before`, `target`, `after`, and `instruction` using `pii_vault`, retrieves relevant Base #1 statutes if requested, streams rewritten `target` while de-masking PII back live, and renders an **inline-diff** (red old / green new) accepted via **`Tab`** or rejected via **`Esc`**.

### C. Live RAG Co-Author Helpers:
* **One-Click Header & Sign-Off:** Populates recipient details extracted from the incoming document and the configured official signature.
* **Live Law Sidebar:** Debounced (`1.5s`, anonymized) queries to `hybrid_rag.rs` surface matching Base #1 articles and Base #2 phrasings as the user types; one click inserts the citation.
* **Unobtrusive Ghost Text:** `Alt + Space` previews a gray continuation matching official tone (`Tab` to accept).

---

## 5. Deterministic Export Engine (`src-tauri/src/engine/exporter.rs`)

Pure Rust implementation with zero LLM involvement:
1. **"Attachments:" Consistency Check:** Verifies attachment references in the letter footer against actual files and page counts in `case_attachments` (plus generated photo-table pages), offering one-click auto-correction.
2. **Official `.docx` Letterhead & Standalone `.docx` Export:**
   * For Case letters: injects rich TipTap paragraphs, tables, and formatting into the user's `.docx` letterhead placeholders (`{{header}}`, `{{out_number}}`, `{{out_date}}`, `{{body}}`, `{{attachments}}`, `{{executor_sign}}`) preserving crests, margins, and Times New Roman 14 pt.
   * For Standalone documents: exports directly to standard OOXML `.docx` preserving all fonts, tables, alignments, and headers/footers.
3. **Automatic EXIF "Photo Table" (Optional Checkbox):** Appends a Word table (2 photos per A4 page) auto-captioned with EXIF `DateTimeOriginal` and GPS coordinates.
4. **Multi-Format Export & "Merge Case Packet to Single PDF":** Exports `.docx`, `.pdf`, `.txt`, `.md`, or merges letter + photo table + source scans into one continuously numbered PDF via `lopdf`.
5. **Auto-Naming & Direct Save:** Saves into the configured Workspace Folder using the user's filename mask without repetitive Save-As dialogs.
