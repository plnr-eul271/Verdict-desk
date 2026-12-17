# MODULE 1: UNIVERSAL LLM LAYER, PROXIES & FREE MODEL ROTATOR (`01_LLM_ROUTER_AND_PROVIDERS.md`)

> **Dependencies:** Read together with `00_MASTER_CONTRACT_AND_DB.md`.
> **Objective:** Provide a fault-tolerant, provider-agnostic LLM abstraction supporting paid APIs, local Ollama/LM Studio, custom proxies, and a zero-key "Free Start" rotating pool with automatic failover.

---

## 1. Unified Provider Interface (`src-tauri/src/llm/mod.rs`)

Define an async trait `LlmProvider` so pipeline agents are completely decoupled from vendor specifics:

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError>;
    async fn generate_json(&self, req: LlmRequest, json_schema: serde_json::Value) -> Result<serde_json::Value, LlmError>;
    async fn stream_text(&self, req: LlmRequest, on_chunk: Box<dyn Fn(String) + Send>) -> Result<LlmResponse, LlmError>;
    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError>;
    async fn health_check(&self) -> Result<HealthStatus, LlmError>; // Returns latency (ms) and model catalog
}
```

### Mandatory HTTP Client (`reqwest`) Requirements:
* Each provider instance builds its `reqwest::Client` with optional custom `base_url` and `proxy_url` (`http://...` or `socks5h://...`), allowing per-app proxy routing without a system-wide VPN.
* Automatically extract token usage (`prompt_tokens`, `completion_tokens`) from every response, compute estimated USD/RUB cost via an embedded pricing map, and accumulate totals into `cases.tokens_used` and `cases.estimated_cost_usd`.
* API keys MUST be read/written exclusively via the `keyring` crate (OS Credential Manager / Secret Service / Keychain), never persisted in plaintext SQLite or JSON.

---

## 2. Three Native Adapters

1. **`gemini.rs` (Google Gemini API):**
   * Supports `generationConfig.responseMimeType = "application/json"` with strict `responseSchema`.
   * Supports the **`googleSearch` (Search Grounding)** tool — enabled exclusively for the `judge` role when verifying statutory currency online.
   * Supports embeddings via `text-embedding-004`.
2. **`anthropic.rs` (Anthropic Claude API):**
   * Calls `/v1/messages` with dedicated `system` prompt blocks and enforces valid JSON via `tool_use` schema enforcement (or assistant `{` prefill fallback).
3. **`openai_compat.rs` (Universal OpenAI-Compatible Adapter):**
   * Covers OpenAI, OpenRouter, DeepSeek, Groq, and local servers (**Ollama** `http://localhost:11434/v1`, **LM Studio**).
   * `health_check()` calls `GET /v1/models` to dynamically populate model dropdowns in the Settings UI.

---

## 3. Killer Feature: "Free Start" & Smart Model Rotator (`router.rs`)

Eliminates onboarding friction for non-technical users who do not yet have paid API keys via **`ProviderType::FreeRotator`**:

### Rotator Architecture:
1. **Strength-Based Free Model Pool:**
   * Maintains a configurable list of public `:free` OpenAI-compatible endpoints (e.g., OpenRouter Free Tier or user-supplied aggregator URL) mapped by capability:
     * *Reasoning & Structure (`triage`, `executor`, `judge`, `prosecutor`):* **DeepSeek** free-tier models (e.g., R1/V3) prioritized for logical consistency and structured drafting.
     * *Natural Phrasing & Russian Style (`stylizer`, `inline_edit`):* **GLM / Qwen** free-tier models prioritized for fluent language refinement.
     * *Local Zero-Key Embeddings (Default):* Embedded CPU ONNX embedder (`multilingual-e5-small` via `fastembed` / `ort`) so Base #1 and Base #2 indexing works 100% offline with zero API calls or keys.
2. **Circuit Breaker & Seamless Failover:**
   * If the active model returns HTTP `429` (Rate Limit), `502`/`503`, or fails to emit the first token within **12 seconds**, `router.rs` transparently retries with the next healthy model in the pool without surfacing an error to the user.
   * Failed models are placed on a **5-minute cooldown** inside an in-memory `DashMap` to avoid repeated latency hits on subsequent pipeline stages.
3. **Mandatory Privacy Lock:**
   * Whenever `free_rotator` is active, the **PII Shield** toggle is hard-locked to `ON` (non-disableable) because free cloud endpoints may log prompts.

---

## 4. First-Run Onboarding & Plain-Language API Key Guide

### Onboarding Modal (3 Steps):
1. **Step 1 — Workspace Folder:** Offers to create/select a default `My Cases` directory (created directly by Rust on desktop; browser File System Access API or auto-download on Web).
2. **Step 2 — AI Mode Selection (3 Cards):**
   * *Card 1: "Free Start (No Key Needed)"* — activates `free_rotator` + local ONNX embeddings.
   * *Card 2: "Own API Key or Local Ollama"* — opens quick key/URL input.
   * *Card 3: "Offline Demo Sandbox"* — loads a pre-populated sample database (demo case, laws, map entities, and simulated telemetry) requiring zero internet access (ideal for GitHub evaluators).
3. **Step 3 — Session Memory:** Unobtrusive checkbox: *"Remember my active case, theme, and layout between restarts (local session / cookies)"*.

### Inline Help Card: `? What is an API key and where do I get one?` (Settings Tab 2)
* Plain-language, jargon-free 2-sentence explanation (strictly NO third-party key-reseller ads):
  > *"An API key is your personal password connecting this app directly to an AI provider with no monthly subscription: you pay only for the documents you actually process (typically a few cents per letter)."*
* Direct official links only:
  * **Google AI Studio (Gemini)** — `https://aistudio.google.com` (includes a free starter tier).
  * **OpenRouter** — `https://openrouter.ai` (single key for DeepSeek, Claude, GPT, GLM + free models).
  * **Anthropic Console** — `https://console.anthropic.com` & **OpenAI Platform** — `https://platform.openai.com`.
  * **Ollama** — `https://ollama.com` (free offline execution on your own computer; no key required).
