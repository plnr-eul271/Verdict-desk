# LexDesk (WIP)

A fast, local-first desktop & web workbench for drafting, auditing, and managing official and legal correspondence — powered by **Rust (Tauri v2)**, **React**, and **SQLite (`FTS5` + `sqlite-vec`)**.

Built to adapt to any regulatory agency, legal team, or office by plugging in two local folders: **Base #1 (Laws & Regulations)** and **Base #2 (Reference Letters)**.

## Key Features
- **Unified Word-Grade Editor + Master AI Toggle:** Full GOST-ready A4 editor (Times New Roman 14pt, tables, offline Hunspell spellcheck, 10-slot FIFO ring-buffer autosave) with a single `AI ON/OFF` switch for zero-token offline writing.
- **Strict Local Privacy (PII Shield):** Offline OCR for image-only scans and local AES-256-GCM redaction of names, Tax IDs (INN/OGRN), cadastral numbers, and addresses before any cloud LLM call.
- **Adversarial Blind Judge Pipeline:** Hybrid RAG (`FTS5` + `sqlite-vec` + RRF) drafts responses, followed by a deterministic Rust fact-checker and an independent Blind Judge with web-search verification.
- **Zero-Key Free Start & Role Matrix:** Built-in rotating free-tier model pool with automatic failover, or per-role routing across Gemini, Anthropic, OpenAI-compatible APIs, proxies, and local Ollama.
- **Cases, Geo-Map & Connection Web:** Manage cases as a Categorized List, Correspondence Tree, or Table (`Ctrl+K`), visualize repeat entities on a MapLibre geo-map (with EXIF field-photo pins) or an Obsidian-style force graph.

## Architecture & Build Roadmap
All modular engineering specifications live in `/specs` (`00` through `06`).
- [ ] **Step 1:** Tauri v2 core, SQLite schema (`FTS5` + `sqlite-vec`), shared Rust/TS contracts
- [ ] **Step 2:** Universal LLM layer, proxy support, Free Rotator & Onboarding
- [ ] **Step 3:** Document parser, lazy offline OCR, EXIF geo-linker & PII Shield
- [ ] **Step 4:** Hybrid RAG, statutory deadline engine, Anti-Slop Stylizer & Blind Judge
- [ ] **Step 5:** Unified TipTap A4 editor, AI toggle, ring-buffer autosave & DOCX/PDF export
- [ ] **Step 6:** Case Registry (3 views), Entity Geo-Map, Connection Web & Year Wrapped
- [ ] **Step 7:** Design system, Ambient Canvas, Cookie-Teleport & encrypted `.vault` backup

## Tech Stack
- **Core:** Rust, Tauri v2, Tokio, Rusqlite (`FTS5` + `sqlite-vec`)
- **UI:** React 19, TypeScript, Tailwind CSS v4, TipTap, Fluent UI Icons, MapLibre GL

## License
MIT
