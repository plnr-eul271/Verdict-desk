import { useState } from "react";
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Cpu,
  FlaskConical,
  FolderOpen,
  KeyRound,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { useSettingsStore } from "../../store/settingsStore";
import type { AiMode, ProviderType } from "../../types";

type OnboardingSelection = "free_start" | "single_key" | "offline_demo";

interface QuickProviderOption {
  id: string;
  label: string;
  providerType: ProviderType;
  requiresKey: boolean;
  defaultBaseUrl: string;
  defaultModel: string;
}

const DEFAULT_QUICK_PROVIDER: QuickProviderOption = {
  id: "gemini",
  label: "Google Gemini",
  providerType: "gemini",
  requiresKey: true,
  defaultBaseUrl: "https://generativelanguage.googleapis.com",
  defaultModel: "gemini-2.0-flash",
};

const QUICK_PROVIDERS: QuickProviderOption[] = [
  DEFAULT_QUICK_PROVIDER,
  {
    id: "openrouter",
    label: "OpenRouter",
    providerType: "openai_compat",
    requiresKey: true,
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    defaultModel: "deepseek/deepseek-chat-v3-0324:free",
  },
  {
    id: "openai",
    label: "OpenAI",
    providerType: "openai_compat",
    requiresKey: true,
    defaultBaseUrl: "https://api.openai.com/v1",
    defaultModel: "gpt-4o-mini",
  },
  {
    id: "anthropic",
    label: "Anthropic Claude",
    providerType: "anthropic",
    requiresKey: true,
    defaultBaseUrl: "https://api.anthropic.com",
    defaultModel: "claude-3-5-haiku-latest",
  },
  {
    id: "deepseek",
    label: "DeepSeek",
    providerType: "openai_compat",
    requiresKey: true,
    defaultBaseUrl: "https://api.deepseek.com/v1",
    defaultModel: "deepseek-chat",
  },
  {
    id: "ollama",
    label: "Ollama (Local)",
    providerType: "ollama",
    requiresKey: false,
    defaultBaseUrl: "http://localhost:11434/v1",
    defaultModel: "llama3.1:8b",
  },
  {
    id: "lmstudio",
    label: "LM Studio (Local)",
    providerType: "openai_compat",
    requiresKey: false,
    defaultBaseUrl: "http://localhost:1234/v1",
    defaultModel: "local-model",
  },
];

function messageFromError(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function OnboardingModal() {
  const settings = useSettingsStore((state) => state.settings);
  const initializeWorkspace = useSettingsStore((state) => state.initializeWorkspace);
  const saveOnboarding = useSettingsStore((state) => state.saveOnboarding);
  const saveProviderConfig = useSettingsStore((state) => state.saveProviderConfig);
  const saveApiKey = useSettingsStore((state) => state.saveApiKey);
  const setSingleKeySelection = useSettingsStore(
    (state) => state.setSingleKeySelection,
  );

  const [step, setStep] = useState(0);
  const [workspacePath, setWorkspacePath] = useState(
    settings?.onboarding.workspacePath ?? "",
  );
  const [workspaceMessage, setWorkspaceMessage] = useState<string | null>(null);
  const [selection, setSelection] = useState<OnboardingSelection>(() => {
    if (settings?.onboarding.offlineDemo) return "offline_demo";
    if (settings?.onboarding.aiMode === "single_key") return "single_key";
    return "free_start";
  });
  const [sessionMemory, setSessionMemory] = useState(
    settings?.onboarding.sessionMemory ?? true,
  );
  const [quickProviderId, setQuickProviderId] = useState(DEFAULT_QUICK_PROVIDER.id);
  const [quickBaseUrl, setQuickBaseUrl] = useState("");
  const [quickApiKey, setQuickApiKey] = useState("");
  const [quickModel, setQuickModel] = useState("");
  const [working, setWorking] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const quickProvider =
    QUICK_PROVIDERS.find((option) => option.id === quickProviderId) ??
    DEFAULT_QUICK_PROVIDER;
  const existingQuickConfig = settings?.providers.find(
    (provider) => provider.id === quickProvider.id,
  );

  const createWorkspace = async () => {
    setWorking(true);
    setLocalError(null);
    try {
      const requested = workspacePath.trim();
      const result = await initializeWorkspace(requested.length > 0 ? requested : null);
      setWorkspacePath(result.path);
      setWorkspaceMessage(
        result.created
          ? `Created workspace folder at ${result.path}`
          : `Workspace folder is ready at ${result.path}`,
      );
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setWorking(false);
    }
  };

  const goNext = () => {
    setLocalError(null);
    if (step === 0 && workspacePath.trim().length === 0) {
      setLocalError("Create or select a workspace folder before continuing.");
      return;
    }
    setStep((current) => Math.min(current + 1, 2));
  };

  const goBack = () => {
    setLocalError(null);
    setStep((current) => Math.max(current - 1, 0));
  };

  const finishOnboarding = async () => {
    setWorking(true);
    setLocalError(null);
    try {
      let aiMode: AiMode;
      if (selection === "offline_demo") {
        aiMode = "offline_demo";
      } else if (selection === "single_key") {
        aiMode = "single_key";
        const baseUrl =
          quickBaseUrl.trim().length > 0
            ? quickBaseUrl.trim()
            : existingQuickConfig?.baseUrl ?? null;
        const defaultModel =
          quickModel.trim().length > 0
            ? quickModel.trim()
            : existingQuickConfig?.defaultModel ?? null;
        const config = existingQuickConfig
          ? { ...existingQuickConfig, baseUrl, defaultModel }
          : {
              id: quickProvider.id,
              name: quickProvider.label,
              providerType: quickProvider.providerType,
              baseUrl,
              proxyUrl: null,
              defaultModel,
              embeddingModel: null,
              enabled: true,
              hasApiKey: false,
            };
        await saveProviderConfig(config);
        if (quickApiKey.trim().length > 0) {
          await saveApiKey(quickProvider.id, quickApiKey.trim());
        }
        await setSingleKeySelection(quickProvider.id, defaultModel);
      } else {
        aiMode = "free_start";
      }

      await saveOnboarding({
        completed: true,
        workspacePath: workspacePath.trim(),
        aiMode,
        offlineDemo: selection === "offline_demo",
        sessionMemory,
        completedAt: null,
      });
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setWorking(false);
    }
  };

  const stepTitles = ["Workspace Folder", "AI Mode", "Session Memory"];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/55 p-4 backdrop-blur-sm">
      <div className="flex max-h-[92vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl">
        <div className="border-b border-slate-200 bg-slate-50 px-6 py-5">
          <div className="flex items-center justify-between gap-4">
            <div>
              <p className="text-xs font-semibold uppercase tracking-wider text-indigo-600">
                Welcome to LexDesk
              </p>
              <h2 className="mt-1 text-xl font-semibold text-slate-900">
                Step {step + 1} of 3 · {stepTitles[step]}
              </h2>
            </div>
            <div className="flex items-center gap-2">
              {stepTitles.map((title, index) => (
                <span
                  key={title}
                  className={`flex h-7 w-7 items-center justify-center rounded-full text-xs font-semibold ${
                    index < step
                      ? "bg-emerald-100 text-emerald-700"
                      : index === step
                        ? "bg-indigo-600 text-white"
                        : "bg-slate-200 text-slate-500"
                  }`}
                >
                  {index < step ? <Check className="h-4 w-4" /> : index + 1}
                </span>
              ))}
            </div>
          </div>
        </div>

        <div className="flex-1 overflow-y-auto px-6 py-5">
          {step === 0 && (
            <div className="space-y-4">
              <div className="flex items-start gap-3 rounded-xl border border-indigo-100 bg-indigo-50/60 p-4">
                <FolderOpen className="mt-0.5 h-5 w-5 shrink-0 text-indigo-600" />
                <div className="text-sm text-slate-700">
                  <p className="font-medium text-slate-900">
                    Choose where your cases and documents live
                  </p>
                  <p className="mt-1 text-slate-600">
                    Everything stays on this computer. You can type a folder path or let
                    LexDesk create a default <span className="font-medium">My Cases</span>{" "}
                    directory for you.
                  </p>
                </div>
              </div>

              <label className="block">
                <span className="text-sm font-medium text-slate-700">
                  Workspace folder
                </span>
                <div className="mt-1.5 flex gap-2">
                  <input
                    type="text"
                    value={workspacePath}
                    onChange={(event) => {
                      setWorkspacePath(event.target.value);
                      setWorkspaceMessage(null);
                    }}
                    placeholder="Leave blank to use your Documents/Verdict Desk/My Cases folder"
                    className="min-w-0 flex-1 rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-100"
                  />
                  <button
                    type="button"
                    onClick={() => void createWorkspace()}
                    disabled={working}
                    className="inline-flex shrink-0 items-center gap-2 rounded-lg bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
                  >
                    <FolderOpen className="h-4 w-4" />
                    {working ? "Working…" : "Create / Check"}
                  </button>
                </div>
              </label>

              {workspaceMessage && (
                <p className="rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800">
                  {workspaceMessage}
                </p>
              )}
            </div>
          )}

          {step === 1 && (
            <div className="space-y-4">
              <div className="grid gap-3 sm:grid-cols-3">
                <button
                  type="button"
                  onClick={() => setSelection("free_start")}
                  className={`rounded-xl border p-4 text-left transition ${
                    selection === "free_start"
                      ? "border-indigo-500 bg-indigo-50 ring-2 ring-indigo-100"
                      : "border-slate-200 bg-white hover:border-slate-300"
                  }`}
                >
                  <Sparkles className="h-5 w-5 text-indigo-600" />
                  <p className="mt-2 text-sm font-semibold text-slate-900">
                    Free Start (No Key Needed)
                  </p>
                  <p className="mt-1 text-xs leading-relaxed text-slate-600">
                    Automatic failover across free reasoning and style models with local
                    offline embeddings. PII Shield is locked ON.
                  </p>
                </button>

                <button
                  type="button"
                  onClick={() => setSelection("single_key")}
                  className={`rounded-xl border p-4 text-left transition ${
                    selection === "single_key"
                      ? "border-indigo-500 bg-indigo-50 ring-2 ring-indigo-100"
                      : "border-slate-200 bg-white hover:border-slate-300"
                  }`}
                >
                  <KeyRound className="h-5 w-5 text-indigo-600" />
                  <p className="mt-2 text-sm font-semibold text-slate-900">
                    Own API Key or Local Ollama
                  </p>
                  <p className="mt-1 text-xs leading-relaxed text-slate-600">
                    Bring a Gemini, Claude, OpenRouter, OpenAI, DeepSeek, GLM, Groq key or
                    connect a local Ollama / LM Studio server.
                  </p>
                </button>

                <button
                  type="button"
                  onClick={() => setSelection("offline_demo")}
                  className={`rounded-xl border p-4 text-left transition ${
                    selection === "offline_demo"
                      ? "border-indigo-500 bg-indigo-50 ring-2 ring-indigo-100"
                      : "border-slate-200 bg-white hover:border-slate-300"
                  }`}
                >
                  <FlaskConical className="h-5 w-5 text-indigo-600" />
                  <p className="mt-2 text-sm font-semibold text-slate-900">
                    Offline Demo Sandbox
                  </p>
                  <p className="mt-1 text-xs leading-relaxed text-slate-600">
                    Sample case, laws, map entities and simulated telemetry. Zero
                    internet access required.
                  </p>
                </button>
              </div>

              {selection === "single_key" && (
                <div className="grid gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4 sm:grid-cols-2">
                  <label className="block text-sm">
                    <span className="font-medium text-slate-700">Provider</span>
                    <select
                      value={quickProvider.id}
                      onChange={(event) => {
                        setQuickProviderId(event.target.value);
                        setQuickApiKey("");
                        setQuickBaseUrl("");
                        setQuickModel("");
                      }}
                      className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                    >
                      {QUICK_PROVIDERS.map((option) => (
                        <option key={option.id} value={option.id}>
                          {option.label}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="block text-sm">
                    <span className="font-medium text-slate-700">Model (optional)</span>
                    <input
                      type="text"
                      value={quickModel}
                      onChange={(event) => setQuickModel(event.target.value)}
                      placeholder={
                        existingQuickConfig?.defaultModel ?? quickProvider.defaultModel
                      }
                      className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                    />
                  </label>
                  <label className="block text-sm sm:col-span-2">
                    <span className="font-medium text-slate-700">
                      Base URL (optional)
                    </span>
                    <input
                      type="text"
                      value={quickBaseUrl}
                      onChange={(event) => setQuickBaseUrl(event.target.value)}
                      placeholder={
                        existingQuickConfig?.baseUrl ?? quickProvider.defaultBaseUrl
                      }
                      className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                    />
                  </label>
                  {quickProvider.requiresKey ? (
                    <label className="block text-sm sm:col-span-2">
                      <span className="font-medium text-slate-700">API key</span>
                      <input
                        type="password"
                        autoComplete="off"
                        value={quickApiKey}
                        onChange={(event) => setQuickApiKey(event.target.value)}
                        placeholder="Stored only in your operating system credential store"
                        className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                      />
                      <span className="mt-1 block text-xs text-slate-500">
                        Leave blank to add it later in Settings → AI &amp; API Keys.
                      </span>
                    </label>
                  ) : (
                    <div className="sm:col-span-2 flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800">
                      <Cpu className="h-4 w-4" />
                      {quickProvider.label} runs on your own machine — no API key needed.
                    </div>
                  )}
                </div>
              )}

              {selection === "free_start" && (
                <div className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800">
                  <ShieldCheck className="h-4 w-4 shrink-0" />
                  Privacy lock: PII Shield is forced ON while the Free Rotator is active.
                </div>
              )}

              {selection === "offline_demo" && (
                <div className="flex items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-700">
                  <FlaskConical className="h-4 w-4 shrink-0" />
                  No network requests, no keys, no spend. Switch modes anytime in Settings.
                </div>
              )}
            </div>
          )}

          {step === 2 && (
            <div className="space-y-4">
              <label className="flex cursor-pointer items-start gap-3 rounded-xl border border-slate-200 bg-white p-4">
                <input
                  type="checkbox"
                  checked={sessionMemory}
                  onChange={(event) => setSessionMemory(event.target.checked)}
                  className="mt-0.5 h-4 w-4 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
                />
                <span className="text-sm text-slate-700">
                  <span className="block font-medium text-slate-900">
                    Remember my active case, theme, and layout between restarts
                  </span>
                  <span className="mt-1 block text-slate-500">
                    Stored locally as a session / cookie. Nothing leaves this device.
                  </span>
                </span>
              </label>

              <dl className="grid gap-3 rounded-xl border border-slate-200 bg-slate-50 p-4 text-sm sm:grid-cols-2">
                <div>
                  <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                    Workspace
                  </dt>
                  <dd className="mt-1 break-all text-slate-700">
                    {workspacePath || "Not selected"}
                  </dd>
                </div>
                <div>
                  <dt className="text-xs font-medium uppercase tracking-wide text-slate-400">
                    AI Mode
                  </dt>
                  <dd className="mt-1 font-medium text-slate-800">
                    {selection === "free_start" &&
                      "Free Start (No Key Needed)"}
                    {selection === "single_key" &&
                      `Single Key · ${quickProvider.label}`}
                    {selection === "offline_demo" && "Offline Demo Sandbox"}
                  </dd>
                </div>
              </dl>
            </div>
          )}

          {localError && (
            <p className="mt-4 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
              {localError}
            </p>
          )}
        </div>

        <div className="flex items-center justify-between border-t border-slate-200 bg-slate-50 px-6 py-4">
          <button
            type="button"
            onClick={goBack}
            disabled={step === 0 || working}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3.5 py-2 text-sm font-medium text-slate-700 transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-40"
          >
            <ChevronLeft className="h-4 w-4" />
            Back
          </button>

          {step < 2 ? (
            <button
              type="button"
              onClick={goNext}
              disabled={working}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
            >
              Next
              <ChevronRight className="h-4 w-4" />
            </button>
          ) : (
            <button
              type="button"
              onClick={() => void finishOnboarding()}
              disabled={working || workspacePath.trim().length === 0}
              className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
            >
              <Check className="h-4 w-4" />
              {working ? "Saving…" : "Finish Setup"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
