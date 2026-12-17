# MODULE 6: DESIGN SYSTEM, PERFORMANCE BUDGET, COOKIE-TELEPORT & BUILD ROADMAP (`06_UI_DESIGN_COOKIES_AND_ROADMAP.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md`.
> **Objective:** Define the Gemini-Desktop-inspired visual system, modern-Word editor polish, Comet-style ambient customization, strict lightweight performance rules, unobtrusive session restoration ("Cookie-Teleport"), email/OS deadline reminders, encrypted backups, and the 7-step vibecoding execution order.

---

## 1. Layout Architecture (Gemini Desktop Style)

* **Collapsible Left Sidebar (`260px`):**
  * Top: **"+ New Case"** primary button, **`Ctrl+K`** quick search trigger, and recent cases/documents list.
  * Middle: Navigation to 5 core views:
    1. **Document Editor** (opens the single unified semi-autonomous editor directly — works with standalone `.docx` or active cases, with top-bar **AI ON/OFF** toggle).
    2. **My Cases** (List / Tree / Table).
    3. **Entities** (Map / Connection Web / List — lazy-loaded).
    4. **Knowledge Bases** (Base #1 Laws + Base #2 Templates).
    5. **Year Wrapped** (Statistics).
  * Bottom (Pinned): Instant **Light / Dark Theme** toggle and **Settings** button.
* **Empty "New Case" Landing Screen (Gemini Chat-Style Input):**
  * Centered, spacious prompt composer:
    * **`+` Button & Drag-and-Drop Zone:** Attach incoming documents, scans, and field photos.
    * **Inline Format & Template Chips:** Direct output format selector (**`DOCX` / `PDF` / `TXT` / `MD`**) and Base #2 template dropdown right inside the input bar.
    * **Prompt Input & Mode Switch:** Free-text instruction box + toggle to open straight in **Unified Editor** (AI ON or OFF) vs **Full Autopilot**.
* **Live Telemetry Footer (`TelemetryFooter.tsx`):**
  * Displays real-time pipeline nodes (`Parse -> PII Shield -> Triage -> Executor -> Judge`) with active stage glow, elapsed milliseconds, and token counter (hidden automatically when Editor AI Toggle is `OFF`).
  * Upon `JudgeVerdict.status === "APPROVE"` and `deterministicChecksPassed === true`, animates a crisp minimalist **"VERIFIED • 100% FACT MATCH"** stamp in the corner of the A4 paper sheet.

---

## 2. "Design & Atmosphere" Panel (Settings Tab 1)

* **Color Themes:**
  * *Light ("Paper"):* crisp paper sheet (`#FFFFFF`), soft neutral canvas (`#F4F5F7`), high legibility under bright office lighting.
  * *Dark ("Graphite"):* deep matte graphite (`#121316`), elevated surfaces (`#1A1C21`), crisp `1px solid rgba(255,255,255,0.08)` borders (Linear/Raycast aesthetic; NO generic neon/purple AI gradients).
  * *Auto:* follows OS system preference.
* **Workspace Backgrounds & Ambient Canvas (`AmbientCanvas.tsx`):**
  * Built-in presets: *Matte Graphite, Warm Wood, Minimal Grid, Soft Gradient*.
  * Custom wallpaper upload with **Blur (`0–20px`)** and **Dim (`0–80%`)** sliders.
  * **60 FPS Ambient Effects (`requestAnimationFrame`):** *Off*, *Soft Falling Snow*, or *Audio-Style Equalizer Waves*.
  * **Zero-Lag Office PC Optimization:** Automatically pauses the Canvas render loop when `document.hidden === true` OR when a low-power mode toggle is active. Applies high-opacity frosted glass (`backdrop-blur`) behind text panels so legal prose always stays sharp.

---

## 3. Clean 4-Tab Settings Modal (`src/components/settings/`)

Centered modal with dimmed backdrop (`Esc` or outside click closes):

1. **Appearance:** Theme, wallpaper/textures, ambient effects (snow/waves), Low-Power Mode (disables blur/animations for older office PCs), and **"Remember Session (Cookie-Teleport)"** toggle.
2. **AI & API Keys:**
   * **`? What is an API key and where to get one`** expandable plain-language guide (official links only, zero reseller ads).
   * Mode switch: *Free Start (Rotator)* / *Single Key for All* / *Role Matrix (Pro)* — per-role provider & model dropdowns (`triage`, `embeddings`, `executor`, `judge`, `stylizer`, `inline_edit`, `prosecutor`).
   * Custom `Base URL`, `HTTP/SOCKS5 Proxy`, and **"Test Connection"** button (returns ping ms + auto-loads model list).
3. **Editor, Documents & Autosave:**
   * Default Workspace save directory, official `.docx` letterhead uploader, signer name/title fields, filename mask template.
   * **Editor Defaults:** Default font (`Times New Roman`), default size (`14 pt`), GOST auto-format on paste.
   * **Smart Typography & Spellcheck:** Offline Hunspell spellcheck toggle, auto-capitalization (with `acor_ru-RU` legal whitelist), and **Quotes/Highlighting Mode (`Tab`-Confirm Semi-Auto / Full Auto / Off)**.
   * **Ring-Buffer Autosave:** Interval (`1 / 3 / 5 / 10 min`, default `5`), max FIFO slots (`10`), and **"Auto-clear temporary snapshots on `Ctrl+S`"** toggle.
4. **Privacy, Reminders & Backup:**
   * **PII Shield** toggle, **Anti-Slop Mode** selector (`Off` / `Rust Filter Only` / `Full with Base #2 Rhythm`).
   * Optional email registration / SMTP notification settings for **Deadline Reminders** (automated gentle alerts **7 days**, **2 days**, and **1 day** prior to `deadline_date`, paired with native OS desktop notifications).
   * **"Export Encrypted Backup (`.vault`)"** and **"Restore Backup"** (bundles SQLite DB, letterheads, and snippets into one encrypted archive for machine migration).

---

## 4. Performance & Lightweight Enforcement Checklist

Every generated module MUST obey these lightweight constraints to guarantee zero lag on modest office hardware (e.g., Red OS / Windows laptops with 4–8 GB RAM):
1. **Strict Route-Level `React.lazy`:** `MapLibre GL`, `react-force-graph`, and `WrappedView` are never included in the main JS chunk; they load only when clicked and release WebGL contexts immediately on unmount.
2. **Virtualized Case Lists:** Case tables and lists with >50 rows use lightweight list virtualization (`@tanstack/react-virtual`) so scrolling 5,000 cases stays at 60 FPS.
3. **Idle Unload of Local AI/OCR Models:** Rust wraps `ocrs` and `fastembed` ONNX sessions in an `Arc<Mutex<Option<LazySession>>>` with a background timer that drops the model from RAM after 5 minutes of idle time.
4. **Debounced Persistence:** Editor changes debounce `500ms` for Cookie-Teleport state and `5 min` for SQLite ring-buffer snapshots — zero disk I/O per keystroke.

---

## 5. "Cookie-Teleport" Session Restoration

* Controlled by an unobtrusive opt-in toggle (never a giant cookie banner).
* Debounces (`500ms`) a lightweight UI state snapshot (`activeRoute`, `activeCaseId`, `aiToggleState`, `dashboardViewMode`, `editorScrollTop`, `unsavedDraftBuffer`, `theme`, `ambientEffect`) to local session storage / `HttpOnly` cookie (Web) or local state file (Desktop).
* Reopening after an accidental tab close, reboot, or crash instantly teleports the user back to the exact open document, AI toggle state, scroll position, and unsaved edits.

---

## 6. Step-by-Step Vibecoding Roadmap (Execution Order)

To minimize token burn and avoid integration regressions, start a fresh AI coding session for each step, attaching **`00_MASTER_CONTRACT_AND_DB.md`** + **ONE target module**:

| Step | Files to Attach in AI Editor | Exact Generation Scope | Verification Gate |
| :--- | :--- | :--- | :--- |
| **Step 1** | `00_MASTER_CONTRACT_AND_DB.md` | Bootstrap Tauri v2 (Rust + React + Tailwind + Fluent Icons), `Cargo.toml`, `migrations.sql` (including `draft_snapshots`), `db/mod.rs` (SQLite + FTS5 + `sqlite-vec`), `models.rs`, `src/types/index.ts`, `api/bridge.ts`. | `cargo check` passes; `app_data.db` initializes all 10 tables + FTS5/vec indexes. |
| **Step 2** | `00` + `01_LLM_ROUTER_AND_PROVIDERS.md` | `src-tauri/src/llm/` (`gemini.rs`, `anthropic.rs`, `openai_compat.rs`, `router.rs` with circuit breaker, proxy, `keyring`), Onboarding modal, Settings Tab 2 + API Key Guide. | Health check returns latency; free rotator fails over cleanly on simulated 429. |
| **Step 3** | `00` + `02_PARSER_OCR_AND_PII_SHIELD.md` | `parser.rs` (DOCX/PDF/MD), lazy-loaded `ocr.rs` (offline OCR with 5-min idle unload), `exif_geo.rs`, `pii_shield.rs` (AES-256-GCM vault) + `PiiShieldPanel.tsx` preview UI. | Image-only PDF OCRs offline; PII masks, encrypts, and restores deterministically. |
| **Step 4** | `00` + `03_RAG_AND_AGENT_PIPELINE.md` | `hybrid_rag.rs` (FTS5 + vec + RRF), Base #1 updater, Base #2 auto-templates, `deadlines.rs`, `state_machine.rs`, `stylizer.rs` (`[[LOCK_n]]`), `fact_checker.rs`, Blind Judge & Prosecutor. | Uploaded file runs full pipeline and returns structured `JudgeVerdict` JSON. |
| **Step 5** | `00` + `05_EDITOR_COAUTHOR_AND_EXPORT.md` | Unified TipTap A4 Editor with **Master AI ON/OFF Toggle**, Fluent Word ribbon, GOST defaults, Hunspell + `acor_ru-RU` typography (`Tab`/Auto), 10-slot FIFO `snapshots.rs`, `BubbleAiMenu.tsx`, Live RAG, X-Ray/Diff, and `exporter.rs`. | AI Toggle mutes LLM cleanly; 11th autosave drops 1st; `Ctrl+S` clears temp slots; DOCX exports cleanly. |
| **Step 6** | `00` + `04_CASES_GRAPH_AND_GEOMAP.md` | Virtualized My Cases (List / Tree / Table + `Ctrl+K`), Analogy clone, Supervisor feedback (`lessons_learned`), lazy-loaded Entities (`MapLibre` map + EXIF photos + `react-force-graph` web), and `WrappedView.tsx`. | Map & graph load lazily and release RAM on exit; FTS5 search <15ms. |
| **Step 7** | `00` + `06_UI_DESIGN_COOKIES_AND_ROADMAP.md` | Gemini-style layout polish, Appearance tab (themes, wallpapers, Low-Power Mode, Snow/Waves Canvas with `document.hidden` pause), Cookie-Teleport, email/OS reminders, and `.vault` backup. | `npm run build` + `cargo tauri build` succeed cleanly for v1.0 release. |
