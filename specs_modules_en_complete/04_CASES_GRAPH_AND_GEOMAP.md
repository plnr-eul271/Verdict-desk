# MODULE 4: CASE REGISTRY, ENTITY DOSSIERS, EXIF GEO-MAP & CONNECTION WEB (`04_CASES_GRAPH_AND_GEOMAP.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md` and `02_PARSER_OCR_AND_PII_SHIELD.md`.
> **Objective:** Deliver full daily workflow management: 3-mode case history with instant search, supervisor feedback loop, Obsidian-style relationship graph, MapLibre geo-map with EXIF field-photo layers, and Year-in-Review analytics.

---

## 1. "My Cases" Registry (`src/components/dashboard/`)

Top bar provides **`Ctrl+K` instant full-text search** (powered by SQLite `cases_fts`, <15 ms latency across titles, summaries, and full letter bodies) plus a **3-way view mode toggle**:

1. **Categorized List:**
   * Cards grouped by status (*In Progress / Under Review / Completed*) or document category (*Complaints / Inspections / Refusals / Requests*).
   * Each card displays a color-coded **Deadline Radar** badge (Green >7d, Amber 3–7d, Red <=2d or KoAP limitation warning), a **"Completed"** checkbox, and a **`⋮` context menu**.
2. **Correspondence Tree:**
   * Recursive hierarchy via `parent_case_id`: `Organization -> Initial Complaint -> Info Request -> Inspection Protocol -> Official Response -> Repeat Appeal`.
   * Includes a quick *"Add Follow-Up in Thread"* action that automatically injects a concise summary of prior thread letters into the new draft's context.
3. **Tabular Register (Journal):**
   * Sortable, filterable Excel-style ledger with columns: *Date, Case ID/Title, Entity (INN), Triage Summary, Status, Deadline, Rating*.

### Card Context Actions (`⋮` Menu):
* **"Create by Analogy":** Spawns a new case pre-bound to the exact structure, Base #2 template, tone, and legal argumentation pattern of the selected past case; user simply drops in the new incoming document.
* **"Rate & Leave AI Feedback":**
  * User assigns 1–5 stars and optionally enters supervisor critique (e.g., *"Supervisor rejected: corporate inspections must explicitly cite the Prosecutor's Office approval number"*).
  * High ratings optionally promote the anonymized final letter to Base #2 (`is_user_approved = 1`).
  * Supervisor critiques are saved into **`lessons_learned`** scoped by category and automatically injected into future Executor and Judge prompts so the mistake never recurs.

---

## 2. "Entities & Sites" Workspace (`src/components/entities/`)

Unified analytics view for repeat violators and geographic hotspots with a top **3-mode switcher**:

### Mode A: Interactive Geo-Map & Field Photo Layer (`MapLibre GL + OpenStreetMap`)
* **Engine:** Free, API-keyless GPU-accelerated vector tiles via `MapLibre GL` with matching Dark/Light map styles.
* **Optional Geolocation:** On first visit, unobtrusively asks permission to center the map on the user's region/city; if declined, auto-fits bounds to existing entities in SQLite.
* **Cached Geocoding:** When an entity is added/updated, a Rust background task geocodes its address/cadastral reference once (e.g., via Nominatim with rate-limit compliance) and caches `lat, lon` in `entities`.
* **Custom Markers & Hover Card:**
  * Distinct vector icons per `object_type` (factory/smokestacks, landfill, water body, forest, office).
  * Hovering a pin smoothly reveals a compact card: **Entity Name, INN, Total Cases, Cumulative Fines (RUB)**, and open-order alert indicator. Clicking opens the full Entity Dossier.
* **EXIF Field-Photo Layer (Immich / Google Photos Style):**
  * Toggleable layer plotting `case_attachments` (`file_type = 'photo'`) at their exact EXIF GPS coordinates.
  * Displays photo thumbnail clusters on zoom; clicking a pin opens the full image, exact timestamp, camera model, and a chronological **"Before / After" inspection timeline** for that site.

### Mode B: "Connection Web" (`react-force-graph`, Obsidian Style)
* Interactive force-directed graph built from `entities` and `cases`.
* Color- and size-coded nodes: **Organizations/INNs**, **Cadastral Plots**, **Incoming Complaints/Protocols**, **Outgoing Responses**.
* Surfaces hidden links (e.g., multiple LLCs linked to the same landfill or repeat complainant). Clicking any node navigates straight to its dossier or case workspace.

### Mode C: Entity Ranking List
* Sortable directory of all tracked organizations ranked by case count, total fines, or latest inspection date.

---

## 3. "Period / Year in Review" (`WrappedView.tsx`)

Accessible from the sidebar (with an automatic celebratory banner in December), computed purely from local SQLite aggregates:
* Total closed cases and first-pass Blind Judge approval rate.
* Total lines, words, and characters drafted + estimated hours saved.
* Total sites/entities inspected and field photos archived.
* Top-3 most frequently cited legal articles from Base #1 and total errors caught by the Judge.
* **"Team Demo Mode" Toggle:** One-click privacy blur/redaction of specific company and personal names on the summary cards so statistics can be safely showcased to colleagues or management.
