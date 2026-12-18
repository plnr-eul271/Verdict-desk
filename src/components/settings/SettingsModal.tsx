import { useEffect, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ExternalLink,
  FolderOpen,
  HelpCircle,
  KeyRound,
  Loader2,
  Lock,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  X,
} from "lucide-react";
import { useSettingsStore } from "../../store/settingsStore";
import type {
  AgentRole,
  AiMode,
  ProviderConfig,
  ProviderType,
  RoleRouteConfig,
} from "../../types";

type SettingsTab = "general" | "ai";

interface ProviderDraft {
  baseUrl: string;
  proxyUrl: string;
  defaultModel: string;
}

const AGENT_ROLE_OPTIONS: Array<{
  role: AgentRole;
  label: string;
  hint: string;
}> = [
  { role: "triage", label: "Triage", hint: "Classify incoming documents" },
  { role: "embeddings", label: "Embeddings", hint: "Semantic search index" },
  { role: "executor", label: "Executor", hint: "Drafting letters" },
  { role: "judge", label: "Judge", hint: "Blind adversarial audit" },
  { role: "stylizer", label: "Stylizer", hint: "Natural legal phrasing" },
  { role: "inline_edit", label: "Inline Edit", hint: "Co-author edits" },
  { role: "prosecutor", label: "Prosecutor", hint: "Counter-arguments" },
];

function messageFromError(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function providerTypeLabel(type: ProviderType): string {
  switch (type) {
    case "free_rotator":
      return "Free Rotator";
    case "gemini":
      return "Google Gemini";
    case "anthropic":
      return "Anthropic";
    case "openai_compat":
      return "OpenAI-compatible";
    case "ollama":
      return "Ollama";
  }
}

function defaultBaseUrlHint(providerId: string): string {
  switch (providerId) {
    case "free_rotator":
      return "https://openrouter.ai/api/v1 (optional free pool override)";
    case "gemini":
      return "https://generativelanguage.googleapis.com";
    case "anthropic":
      return "https://api.anthropic.com";
    case "openai":
      return "https://api.openai.com/v1";
    case "openrouter":
      return "https://openrouter.ai/api/v1";
    case "deepseek":
      return "https://api.deepseek.com/v1";
    case "glm":
      return "https://open.bigmodel.cn/api/paas/v4";
    case "groq":
      return "https://api.groq.com/openai/v1";
    case "ollama":
      return "http://localhost:11434/v1";
    case "lmstudio":
      return "http://localhost:1234/v1";
    default:
      return "https://api.example.com/v1";
  }
}

function providerNeedsNoKey(provider: ProviderConfig): boolean {
  return (
    provider.providerType === "ollama" ||
    provider.id === "ollama" ||
    provider.id === "lmstudio"
  );
}

function fallbackRoute(role: AgentRole): RoleRouteConfig {
  if (role === "embeddings") {
    return {
      role,
      providerId: "local",
      modelName: "multilingual-e5-small-local",
      temperature: 0,
    };
  }
  return { role, providerId: "free_rotator", modelName: "", temperature: 0.3 };
}

function modeLabel(mode: AiMode): string {
  switch (mode) {
    case "free_start":
      return "Free Start (No Key Needed)";
    case "single_key":
      return "Single Key";
    case "role_matrix":
      return "Role Matrix";
    case "offline_demo":
      return "Offline Demo Sandbox";
  }
}

function providerModelOptions(
  provider: ProviderConfig,
  current: string,
  catalog: string[] | undefined,
): string[] {
  const options = new Set<string>();
  if (current.trim().length > 0) options.add(current.trim());
  if (provider.defaultModel) options.add(provider.defaultModel);
  for (const model of catalog ?? []) {
    if (model.trim().length > 0) options.add(model);
  }
  return Array.from(options);
}

interface SettingsModalProps {
  open: boolean;
  onClose: () => void;
}

export function SettingsModal({ open, onClose }: SettingsModalProps) {
  const settings = useSettingsStore((state) => state.settings);
  const modelCatalogs = useSettingsStore((state) => state.modelCatalogs);
  const testResults = useSettingsStore((state) => state.testResults);
  const testingProviderId = useSettingsStore((state) => state.testingProviderId);
  const saveProviderConfig = useSettingsStore((state) => state.saveProviderConfig);
  const saveApiKey = useSettingsStore((state) => state.saveApiKey);
  const deleteApiKey = useSettingsStore((state) => state.deleteApiKey);
  const saveRoleRoutes = useSettingsStore((state) => state.saveRoleRoutes);
  const setAiMode = useSettingsStore((state) => state.setAiMode);
  const setSingleKeySelection = useSettingsStore(
    (state) => state.setSingleKeySelection,
  );
  const setPiiShieldEnabled = useSettingsStore(
    (state) => state.setPiiShieldEnabled,
  );
  const saveOnboarding = useSettingsStore((state) => state.saveOnboarding);
  const testProvider = useSettingsStore((state) => state.testProvider);

  const [activeTab, setActiveTab] = useState<SettingsTab>("ai");
  const [selectedProviderId, setSelectedProviderId] = useState<string>("gemini");
  const [draft, setDraft] = useState<ProviderDraft>({
    baseUrl: "",
    proxyUrl: "",
    defaultModel: "",
  });
  const [apiKeyInput, setApiKeyInput] = useState("");
  const [routesDraft, setRoutesDraft] = useState<RoleRouteConfig[]>([]);
  const [modeSaving, setModeSaving] = useState(false);
  const [savingProvider, setSavingProvider] = useState(false);
  const [savingKey, setSavingKey] = useState(false);
  const [savingRoutes, setSavingRoutes] = useState(false);
  const [piiSaving, setPiiSaving] = useState(false);
  const [sessionSaving, setSessionSaving] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const [localNotice, setLocalNotice] = useState<string | null>(null);

  const hasSettings = settings !== null;

  useEffect(() => {
    if (!open || !settings) return;
    const preferred =
      settings.providers.find((provider) => provider.id === selectedProviderId) ??
      settings.providers.find((provider) => provider.id === "gemini") ??
      settings.providers[0];
    if (!preferred) return;
    if (preferred.id !== selectedProviderId) {
      setSelectedProviderId(preferred.id);
      return;
    }
    setDraft({
      baseUrl: preferred.baseUrl ?? "",
      proxyUrl: preferred.proxyUrl ?? "",
      defaultModel: preferred.defaultModel ?? "",
    });
  }, [open, selectedProviderId, hasSettings]);

  useEffect(() => {
    if (!open || !settings) return;
    setRoutesDraft(settings.roleRoutes.map((route) => ({ ...route })));
  }, [open, hasSettings, settings?.roleRoutes]);

  useEffect(() => {
    if (!open) {
      setApiKeyInput("");
      setLocalError(null);
      setLocalNotice(null);
    }
  }, [open]);

  if (!open) return null;

  if (!settings) {
    return (
      <div className="fixed inset-0 z-40 flex items-center justify-center bg-slate-950/55 p-4 backdrop-blur-sm">
        <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 text-center shadow-2xl">
          <Loader2 className="mx-auto h-6 w-6 animate-spin text-indigo-600" />
          <p className="mt-3 text-sm text-slate-600">Loading settings…</p>
        </div>
      </div>
    );
  }

  const selectedProvider =
    settings.providers.find((provider) => provider.id === selectedProviderId) ??
    settings.providers[0];

  const selectedCatalog = selectedProvider
    ? modelCatalogs[selectedProvider.id]
    : undefined;
  const selectedTestResult = selectedProvider
    ? testResults[selectedProvider.id]
    : undefined;
  const selectedModelOptions = selectedProvider
    ? providerModelOptions(selectedProvider, draft.defaultModel, selectedCatalog)
    : [];

  const singleProvider = settings.providers.find(
    (provider) => provider.id === settings.singleProviderId,
  );
  const singleModelValue = settings.singleModel ?? singleProvider?.defaultModel ?? "";
  const singleModelOptions = settings.singleProviderId
    ? settings.singleProviderId === "free_rotator"
      ? [""]
      : singleProvider
        ? providerModelOptions(
            singleProvider,
            singleModelValue,
            modelCatalogs[singleProvider.id],
          )
        : []
    : [];

  const selectProvider = (providerId: string) => {
    setSelectedProviderId(providerId);
    setApiKeyInput("");
    setLocalError(null);
    setLocalNotice(null);
    const provider = settings.providers.find((item) => item.id === providerId);
    if (provider) {
      setDraft({
        baseUrl: provider.baseUrl ?? "",
        proxyUrl: provider.proxyUrl ?? "",
        defaultModel: provider.defaultModel ?? "",
      });
    }
  };

  const handleSingleProviderChange = async (providerId: string) => {
    setLocalError(null);
    setLocalNotice(null);
    try {
      const nextId = providerId.trim().length > 0 ? providerId : null;
      const provider = nextId
        ? settings.providers.find((item) => item.id === nextId)
        : undefined;
      await setSingleKeySelection(nextId, provider?.defaultModel ?? null);
    } catch (error) {
      setLocalError(messageFromError(error));
    }
  };

  const handleSingleModelChange = async (modelName: string) => {
    setLocalError(null);
    setLocalNotice(null);
    try {
      await setSingleKeySelection(
        settings.singleProviderId,
        modelName.trim().length > 0 ? modelName.trim() : null,
      );
    } catch (error) {
      setLocalError(messageFromError(error));
    }
  };

  const handleModeChange = async (mode: AiMode) => {
    setModeSaving(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      const updated = await setAiMode(mode);
      if (mode === "single_key" && !updated.singleProviderId) {
        const fallback =
          updated.providers.find(
            (provider) => provider.enabled && provider.id !== "free_rotator",
          ) ?? updated.providers[0];
        if (fallback) {
          await setSingleKeySelection(fallback.id, fallback.defaultModel ?? null);
        }
      }
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setModeSaving(false);
    }
  };

  const handleSaveProvider = async () => {
    if (!selectedProvider) return;
    setSavingProvider(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await saveProviderConfig({
        ...selectedProvider,
        baseUrl: draft.baseUrl.trim().length > 0 ? draft.baseUrl.trim() : null,
        proxyUrl: draft.proxyUrl.trim().length > 0 ? draft.proxyUrl.trim() : null,
        defaultModel:
          selectedProvider.id === "free_rotator"
            ? null
            : draft.defaultModel.trim().length > 0
              ? draft.defaultModel.trim()
              : null,
      });
      setLocalNotice("Provider configuration saved.");
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setSavingProvider(false);
    }
  };

  const handleSaveKey = async () => {
    if (!selectedProvider || apiKeyInput.trim().length === 0) return;
    setSavingKey(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await saveApiKey(selectedProvider.id, apiKeyInput.trim());
      setApiKeyInput("");
      setLocalNotice("API key saved to the OS credential store.");
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setSavingKey(false);
    }
  };

  const handleDeleteKey = async () => {
    if (!selectedProvider) return;
    setSavingKey(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await deleteApiKey(selectedProvider.id);
      setLocalNotice("API key deleted from the OS credential store.");
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setSavingKey(false);
    }
  };

  const handleTestConnection = async () => {
    if (!selectedProvider) return;
    setLocalError(null);
    setLocalNotice(null);
    try {
      const result = await testProvider({
        providerId: selectedProvider.id,
        baseUrl: draft.baseUrl.trim().length > 0 ? draft.baseUrl.trim() : null,
        proxyUrl: draft.proxyUrl.trim().length > 0 ? draft.proxyUrl.trim() : null,
        apiKey: apiKeyInput.trim().length > 0 ? apiKeyInput.trim() : null,
        model:
          selectedProvider.id === "free_rotator"
            ? null
            : draft.defaultModel.trim().length > 0
              ? draft.defaultModel.trim()
              : null,
        providerType: selectedProvider.providerType,
      });
      if (
        result.ok &&
        result.models.length > 0 &&
        selectedProvider.id !== "free_rotator"
      ) {
        const current = draft.defaultModel.trim();
        if (current.length === 0 || !result.models.includes(current)) {
          const firstModel = result.models[0];
          if (firstModel) {
            setDraft((previous) => ({ ...previous, defaultModel: firstModel }));
          }
        }
      }
    } catch (error) {
      setLocalError(messageFromError(error));
    }
  };

  const handleSaveRoutes = async () => {
    setSavingRoutes(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await saveRoleRoutes(routesDraft);
      setLocalNotice("Role routing matrix saved.");
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setSavingRoutes(false);
    }
  };

  const handlePiiToggle = async (enabled: boolean) => {
    setPiiSaving(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await setPiiShieldEnabled(enabled);
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setPiiSaving(false);
    }
  };

  const handleSessionMemoryToggle = async (enabled: boolean) => {
    setSessionSaving(true);
    setLocalError(null);
    setLocalNotice(null);
    try {
      await saveOnboarding({ ...settings.onboarding, sessionMemory: enabled });
    } catch (error) {
      setLocalError(messageFromError(error));
    } finally {
      setSessionSaving(false);
    }
  };

  const updateRoute = (role: AgentRole, patch: Partial<RoleRouteConfig>) => {
    setRoutesDraft((current) => {
      if (current.some((route) => route.role === role)) {
        return current.map((route) =>
          route.role === role ? { ...route, ...patch } : route,
        );
      }
      return [...current, { ...fallbackRoute(role), ...patch }];
    });
  };

  const routeProviderOptions = (role: AgentRole, current: string) => {
    const options: Array<{ id: string; label: string }> = settings.providers
      .filter((provider) => provider.enabled)
      .map((provider) => ({ id: provider.id, label: provider.name }));
    if (current && !options.some((option) => option.id === current)) {
      options.push({ id: current, label: current });
    }
    if (
      role === "embeddings" &&
      !options.some((option) => option.id === "local")
    ) {
      options.push({ id: "local", label: "Local Embeddings (Offline)" });
    }
    return options;
  };

  const routeModelOptions = (providerId: string, currentModel: string) => {
    if (providerId === "free_rotator") return [""];
    if (providerId === "local") {
      return Array.from(
        new Set([currentModel, "multilingual-e5-small-local"].filter(Boolean)),
      );
    }
    const provider = settings.providers.find((item) => item.id === providerId);
    const options = new Set<string>();
    if (currentModel.trim().length > 0) options.add(currentModel.trim());
    if (provider?.defaultModel) options.add(provider.defaultModel);
    for (const model of modelCatalogs[providerId] ?? []) {
      if (model.trim().length > 0) options.add(model);
    }
    if (options.size === 0) options.add("");
    return Array.from(options);
  };

  const handleRouteProviderChange = (
    role: AgentRole,
    providerId: string,
  ) => {
    const provider = settings.providers.find((item) => item.id === providerId);
    let modelName = "";
    if (providerId === "free_rotator") {
      modelName = "";
    } else if (providerId === "local") {
      modelName = "multilingual-e5-small-local";
    } else {
      modelName = provider?.defaultModel ?? "";
    }
    updateRoute(role, { providerId, modelName });
  };

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-slate-950/55 p-4 backdrop-blur-sm">
      <div className="flex max-h-[92vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 bg-slate-50 px-6 py-4">
          <div>
            <h2 className="text-lg font-semibold text-slate-900">Settings</h2>
            <p className="text-xs text-slate-500">
              Local-first configuration · secrets stay in the OS credential store
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close settings"
            className="rounded-lg p-2 text-slate-500 transition hover:bg-slate-200 hover:text-slate-800"
          >
            <X className="h-5 w-5" />
          </button>
        </div>

        <div className="flex min-h-0 flex-1">
          <nav className="w-52 shrink-0 border-r border-slate-200 bg-slate-50/70 p-3">
            <button
              type="button"
              onClick={() => setActiveTab("general")}
              className={`flex w-full items-center gap-2 rounded-lg px-3 py-2 text-left text-sm font-medium transition ${
                activeTab === "general"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-700 hover:bg-slate-200/70"
              }`}
            >
              <FolderOpen className="h-4 w-4" />
              1. General
            </button>
            <button
              type="button"
              onClick={() => setActiveTab("ai")}
              className={`mt-1 flex w-full items-center gap-2 rounded-lg px-3 py-2 text-left text-sm font-medium transition ${
                activeTab === "ai"
                  ? "bg-indigo-600 text-white"
                  : "text-slate-700 hover:bg-slate-200/70"
              }`}
            >
              <KeyRound className="h-4 w-4" />
              2. AI &amp; API Keys
            </button>
          </nav>

          <div className="min-w-0 flex-1 overflow-y-auto p-6">
            {localError && (
              <div className="mb-4 flex items-start gap-2 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                <span className="break-words">{localError}</span>
              </div>
            )}
            {localNotice && (
              <div className="mb-4 flex items-start gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-sm text-emerald-800">
                <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
                <span>{localNotice}</span>
              </div>
            )}

            {activeTab === "general" && (
              <div className="space-y-5">
                <section>
                  <h3 className="text-base font-semibold text-slate-900">
                    Workspace &amp; Session
                  </h3>
                  <p className="mt-1 text-sm text-slate-500">
                    This is the local folder selected during onboarding.
                  </p>
                  <div className="mt-3 rounded-xl border border-slate-200 bg-slate-50 p-4">
                    <p className="text-xs font-medium uppercase tracking-wide text-slate-400">
                      Workspace folder
                    </p>
                    <p className="mt-1 break-all font-mono text-sm text-slate-800">
                      {settings.onboarding.workspacePath ?? "Not selected yet"}
                    </p>
                    <div className="mt-4 grid gap-2 text-sm sm:grid-cols-2">
                      <div>
                        <span className="text-slate-500">Onboarding</span>
                        <p className="font-medium text-slate-800">
                          {settings.onboarding.completed ? "Completed" : "Pending"}
                        </p>
                      </div>
                      <div>
                        <span className="text-slate-500">Active AI mode</span>
                        <p className="font-medium text-slate-800">
                          {modeLabel(settings.aiMode)}
                        </p>
                      </div>
                    </div>
                  </div>
                </section>

                <section className="rounded-xl border border-slate-200 bg-white p-4">
                  <label className="flex cursor-pointer items-start gap-3">
                    <input
                      type="checkbox"
                      checked={settings.onboarding.sessionMemory}
                      disabled={sessionSaving}
                      onChange={(event) =>
                        void handleSessionMemoryToggle(event.target.checked)
                      }
                      className="mt-0.5 h-4 w-4 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
                    />
                    <span className="text-sm text-slate-700">
                      <span className="block font-medium text-slate-900">
                        Remember my active case, theme, and layout between restarts
                      </span>
                      <span className="mt-1 block text-slate-500">
                        Stored locally as a local session / cookie.
                      </span>
                    </span>
                  </label>
                </section>
              </div>
            )}

            {activeTab === "ai" && (
              <div className="space-y-7">
                <section>
                  <div className="flex items-start justify-between gap-4">
                    <div>
                      <h3 className="text-base font-semibold text-slate-900">
                        AI Mode
                      </h3>
                      <p className="mt-1 text-sm text-slate-500">
                        Choose how agent roles reach language models.
                      </p>
                    </div>
                  </div>

                  {settings.aiMode === "offline_demo" && (
                    <div className="mt-3 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-700">
                      Offline Demo Sandbox is active. Select one of the live modes
                      below to enable AI providers.
                    </div>
                  )}

                  <div className="mt-3 grid gap-3 sm:grid-cols-3">
                    {(
                      [
                        {
                          mode: "free_start" as const,
                          title: "Free Start",
                          description:
                            "Capability-grouped free model pool with 429/502/503 failover, 12s first-token timeout and 5-minute cooldowns.",
                          icon: Sparkles,
                        },
                        {
                          mode: "single_key" as const,
                          title: "Single Key",
                          description:
                            "One provider and model for every agent role, with local offline embeddings.",
                          icon: KeyRound,
                        },
                        {
                          mode: "role_matrix" as const,
                          title: "Role Matrix",
                          description:
                            "Assign provider, model and temperature separately for each agent role.",
                          icon: SlidersHorizontal,
                        },
                      ] as const
                    ).map((option) => {
                      const Icon = option.icon;
                      const active = settings.aiMode === option.mode;
                      return (
                        <button
                          key={option.mode}
                          type="button"
                          disabled={modeSaving}
                          onClick={() => void handleModeChange(option.mode)}
                          className={`rounded-xl border p-4 text-left transition disabled:cursor-not-allowed disabled:opacity-60 ${
                            active
                              ? "border-indigo-500 bg-indigo-50 ring-2 ring-indigo-100"
                              : "border-slate-200 bg-white hover:border-slate-300"
                          }`}
                        >
                          <Icon
                            className={`h-5 w-5 ${
                              active ? "text-indigo-600" : "text-slate-500"
                            }`}
                          />
                          <p className="mt-2 text-sm font-semibold text-slate-900">
                            {option.title}
                          </p>
                          <p className="mt-1 text-xs leading-relaxed text-slate-600">
                            {option.description}
                          </p>
                        </button>
                      );
                    })}
                  </div>

                  <div className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200 bg-slate-50 px-4 py-3">
                    <div className="flex items-start gap-2">
                      {settings.piiShieldLocked ? (
                        <Lock className="mt-0.5 h-4 w-4 text-amber-600" />
                      ) : (
                        <ShieldCheck className="mt-0.5 h-4 w-4 text-emerald-600" />
                      )}
                      <div>
                        <p className="text-sm font-medium text-slate-800">
                          PII Shield (152-FZ local masking)
                        </p>
                        <p className="text-xs text-slate-500">
                          {settings.piiShieldLocked
                            ? "Locked ON — mandatory while the Free Rotator is active because free cloud endpoints may log prompts."
                            : "Real names, INN/OGRN, addresses and phone numbers are masked before any outbound request."}
                        </p>
                      </div>
                    </div>
                    <label className="flex items-center gap-2 text-sm text-slate-700">
                      <input
                        type="checkbox"
                        checked={settings.piiShieldEnabled}
                        disabled={settings.piiShieldLocked || piiSaving}
                        onChange={(event) =>
                          void handlePiiToggle(event.target.checked)
                        }
                        className="h-4 w-4 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500 disabled:opacity-60"
                      />
                      {settings.piiShieldEnabled ? "ON" : "OFF"}
                    </label>
                  </div>
                </section>

                {settings.aiMode === "single_key" && (
                  <section className="rounded-xl border border-slate-200 bg-white p-4">
                    <h3 className="text-sm font-semibold text-slate-900">
                      Single Key routing
                    </h3>
                    <p className="mt-1 text-xs text-slate-500">
                      All text roles use this provider/model. Embeddings stay in the
                      offline local embedder.
                    </p>
                    <div className="mt-3 grid gap-3 sm:grid-cols-2">
                      <label className="block text-sm">
                        <span className="font-medium text-slate-700">Provider</span>
                        <select
                          value={settings.singleProviderId ?? ""}
                          onChange={(event) =>
                            void handleSingleProviderChange(event.target.value)
                          }
                          className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                        >
                          <option value="">Select a provider…</option>
                          {settings.providers
                            .filter((provider) => provider.enabled)
                            .map((provider) => (
                              <option key={provider.id} value={provider.id}>
                                {provider.name}
                              </option>
                            ))}
                        </select>
                      </label>
                      <label className="block text-sm">
                        <span className="font-medium text-slate-700">Model</span>
                        <select
                          value={singleModelValue}
                          disabled={
                            !settings.singleProviderId ||
                            settings.singleProviderId === "free_rotator"
                          }
                          onChange={(event) =>
                            void handleSingleModelChange(event.target.value)
                          }
                          className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 disabled:bg-slate-100 disabled:text-slate-500"
                        >
                          {singleModelOptions.map((model) => (
                            <option key={model || "auto"} value={model}>
                              {model ||
                                (settings.singleProviderId === "free_rotator"
                                  ? "Auto (free pool by capability)"
                                  : "Select a model")}
                            </option>
                          ))}
                        </select>
                      </label>
                    </div>
                    <p className="mt-2 text-xs text-slate-500">
                      Configure the API key, base URL or proxy for this provider in the
                      provider panel below.
                    </p>
                  </section>
                )}

                {settings.aiMode === "role_matrix" && (
                  <section className="rounded-xl border border-slate-200 bg-white p-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div>
                        <h3 className="text-sm font-semibold text-slate-900">
                          Role Routing Matrix
                        </h3>
                        <p className="mt-1 text-xs text-slate-500">
                          Each agent role can use its own provider, model and
                          temperature.
                        </p>
                      </div>
                      <button
                        type="button"
                        disabled={savingRoutes}
                        onClick={() => void handleSaveRoutes()}
                        className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
                      >
                        {savingRoutes && (
                          <Loader2 className="h-4 w-4 animate-spin" />
                        )}
                        Save Matrix
                      </button>
                    </div>

                    <div className="mt-4 space-y-3">
                      {AGENT_ROLE_OPTIONS.map((option) => {
                        const route =
                          routesDraft.find((item) => item.role === option.role) ??
                          fallbackRoute(option.role);
                        const providerOptions = routeProviderOptions(
                          option.role,
                          route.providerId,
                        );
                        const modelOptions = routeModelOptions(
                          route.providerId,
                          route.modelName,
                        );
                        return (
                          <div
                            key={option.role}
                            className="grid gap-2 rounded-xl border border-slate-200 bg-slate-50/70 p-3 sm:grid-cols-[150px_minmax(0,1fr)_minmax(0,1fr)_90px] sm:items-center"
                          >
                            <div>
                              <p className="text-sm font-medium text-slate-800">
                                {option.label}
                              </p>
                              <p className="text-[11px] text-slate-500">
                                {option.hint}
                              </p>
                            </div>
                            <select
                              aria-label={`${option.label} provider`}
                              value={route.providerId}
                              onChange={(event) =>
                                handleRouteProviderChange(
                                  option.role,
                                  event.target.value,
                                )
                              }
                              className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900 outline-none focus:border-indigo-500"
                            >
                              {providerOptions.map((providerOption) => (
                                <option
                                  key={providerOption.id}
                                  value={providerOption.id}
                                >
                                  {providerOption.label}
                                </option>
                              ))}
                            </select>
                            <select
                              aria-label={`${option.label} model`}
                              value={route.modelName}
                              onChange={(event) =>
                                updateRoute(option.role, {
                                  modelName: event.target.value,
                                })
                              }
                              className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900 outline-none focus:border-indigo-500"
                            >
                              {modelOptions.map((model) => (
                                <option key={model || "auto"} value={model}>
                                  {model.length > 0
                                    ? model
                                    : route.providerId === "free_rotator"
                                      ? "Auto (free pool)"
                                      : "Select a model"}
                                </option>
                              ))}
                            </select>
                            <input
                              aria-label={`${option.label} temperature`}
                              type="number"
                              min={0}
                              max={2}
                              step={0.1}
                              value={route.temperature}
                              onChange={(event) => {
                                const parsed = Number(event.target.value);
                                if (Number.isFinite(parsed)) {
                                  updateRoute(option.role, {
                                    temperature: parsed,
                                  });
                                }
                              }}
                              className="w-full rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900 outline-none focus:border-indigo-500"
                            />
                          </div>
                        );
                      })}
                    </div>
                  </section>
                )}

                <section>
                  <h3 className="text-base font-semibold text-slate-900">
                    Providers, Base URLs, Proxies &amp; API Keys
                  </h3>
                  <p className="mt-1 text-sm text-slate-500">
                    Edit connection settings and test each provider. Model dropdowns are
                    filled from a live <code className="rounded bg-slate-100 px-1">GET /v1/models</code> catalog check.
                  </p>

                  <div className="mt-3 grid gap-4 lg:grid-cols-[220px_minmax(0,1fr)]">
                    <div className="space-y-1.5 rounded-xl border border-slate-200 bg-slate-50/70 p-2">
                      {settings.providers.map((provider) => {
                        const active = provider.id === selectedProvider?.id;
                        const keyLabel = providerNeedsNoKey(provider)
                          ? "No key required"
                          : provider.hasApiKey
                            ? "Key saved"
                            : provider.id === "free_rotator"
                              ? "Key optional"
                              : "No key";
                        return (
                          <button
                            key={provider.id}
                            type="button"
                            onClick={() => selectProvider(provider.id)}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-3 py-2 text-left text-sm transition ${
                              active
                                ? "bg-white text-slate-900 shadow-sm ring-1 ring-indigo-200"
                                : "text-slate-700 hover:bg-white/70"
                            }`}
                          >
                            <span className="min-w-0">
                              <span className="block truncate font-medium">
                                {provider.name}
                              </span>
                              <span className="block truncate text-[11px] text-slate-500">
                                {providerTypeLabel(provider.providerType)}
                              </span>
                            </span>
                            <span
                              className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-medium ${
                                provider.hasApiKey
                                  ? "bg-emerald-100 text-emerald-700"
                                  : "bg-slate-200 text-slate-600"
                              }`}
                            >
                              {keyLabel}
                            </span>
                          </button>
                        );
                      })}
                    </div>

                    {selectedProvider && (
                      <div className="rounded-xl border border-slate-200 bg-white p-4">
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div>
                            <h4 className="text-sm font-semibold text-slate-900">
                              {selectedProvider.name}
                            </h4>
                            <p className="text-xs text-slate-500">
                              {providerTypeLabel(selectedProvider.providerType)} ·{" "}
                              {selectedProvider.id}
                            </p>
                          </div>
                          <span
                            className={`rounded-full px-2.5 py-1 text-xs font-medium ${
                              providerNeedsNoKey(selectedProvider)
                                ? "bg-emerald-50 text-emerald-700"
                                : selectedProvider.hasApiKey
                                  ? "bg-emerald-50 text-emerald-700"
                                  : "bg-slate-100 text-slate-600"
                            }`}
                          >
                            {providerNeedsNoKey(selectedProvider)
                              ? "Local · no key required"
                              : selectedProvider.hasApiKey
                                ? "API key saved in OS keyring"
                                : "API key not saved"}
                          </span>
                        </div>

                        <div className="mt-4 grid gap-3 sm:grid-cols-2">
                          <label className="block text-sm sm:col-span-2">
                            <span className="font-medium text-slate-700">
                              Base URL (custom endpoint)
                            </span>
                            <input
                              type="text"
                              value={draft.baseUrl}
                              onChange={(event) =>
                                setDraft((previous) => ({
                                  ...previous,
                                  baseUrl: event.target.value,
                                }))
                              }
                              placeholder={defaultBaseUrlHint(selectedProvider.id)}
                              className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-100"
                            />
                          </label>

                          <label className="block text-sm sm:col-span-2">
                            <span className="font-medium text-slate-700">
                              Proxy URL (HTTP or SOCKS5, optional)
                            </span>
                            <input
                              type="text"
                              value={draft.proxyUrl}
                              onChange={(event) =>
                                setDraft((previous) => ({
                                  ...previous,
                                  proxyUrl: event.target.value,
                                }))
                              }
                              placeholder="http://127.0.0.1:7890 or socks5h://127.0.0.1:1080"
                              className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-100"
                            />
                          </label>

                          {selectedProvider.id === "free_rotator" ? (
                            <div className="sm:col-span-2 rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-600">
                              Free Start selects models automatically by capability:
                              DeepSeek reasoning models for triage/executor/judge/prosecutor,
                              and GLM/Qwen for stylizer/inline edit. Leave Base URL empty to
                              use the default OpenRouter free pool, or enter your aggregator
                              URL.
                            </div>
                          ) : (
                            <label className="block text-sm sm:col-span-2">
                              <span className="font-medium text-slate-700">
                                Model (auto-populated by Test Connection)
                              </span>
                              <select
                                value={draft.defaultModel}
                                onChange={(event) =>
                                  setDraft((previous) => ({
                                    ...previous,
                                    defaultModel: event.target.value,
                                  }))
                                }
                                className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500"
                              >
                                {selectedModelOptions.length === 0 && (
                                  <option value="">
                                    Run Test Connection to load available models
                                  </option>
                                )}
                                {selectedModelOptions.map((model) => (
                                  <option key={model} value={model}>
                                    {model}
                                  </option>
                                ))}
                              </select>
                            </label>
                          )}
                        </div>

                        {!providerNeedsNoKey(selectedProvider) && (
                          <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50 p-3">
                            <label className="block text-sm">
                              <span className="font-medium text-slate-700">
                                API key{" "}
                                {selectedProvider.id === "free_rotator"
                                  ? "(optional for free aggregator tiers)"
                                  : ""}
                              </span>
                              <input
                                type="password"
                                autoComplete="off"
                                value={apiKeyInput}
                                onChange={(event) =>
                                  setApiKeyInput(event.target.value)
                                }
                                placeholder={
                                  selectedProvider.hasApiKey
                                    ? "Saved in OS credential store — enter a new key to replace"
                                    : "Paste API key here"
                                }
                                className="mt-1.5 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 focus:ring-2 focus:ring-indigo-100"
                              />
                            </label>
                            <div className="mt-2 flex flex-wrap items-center gap-2">
                              <button
                                type="button"
                                disabled={
                                  savingKey || apiKeyInput.trim().length === 0
                                }
                                onClick={() => void handleSaveKey()}
                                className="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-slate-700 disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                {savingKey ? "Saving…" : "Save key"}
                              </button>
                              <button
                                type="button"
                                disabled={
                                  savingKey || !selectedProvider.hasApiKey
                                }
                                onClick={() => void handleDeleteKey()}
                                className="rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                Delete key
                              </button>
                              <span className="text-[11px] text-slate-500">
                                Stored only in the OS credential store (Keychain /
                                Credential Manager / Secret Service) — never in SQLite
                                or JSON.
                              </span>
                            </div>
                          </div>
                        )}

                        <div className="mt-4 flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            disabled={savingProvider}
                            onClick={() => void handleSaveProvider()}
                            className="rounded-lg border border-slate-300 bg-white px-3.5 py-2 text-sm font-medium text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:opacity-60"
                          >
                            {savingProvider ? "Saving…" : "Save provider"}
                          </button>
                          <button
                            type="button"
                            disabled={testingProviderId === selectedProvider.id}
                            onClick={() => void handleTestConnection()}
                            className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-60"
                          >
                            {testingProviderId === selectedProvider.id && (
                              <Loader2 className="h-4 w-4 animate-spin" />
                            )}
                            Test Connection
                          </button>
                          <span className="text-[11px] text-slate-500">
                            Save provider settings before using them in routing.
                          </span>
                        </div>

                        {selectedTestResult && (
                          <div
                            className={`mt-3 flex items-start gap-2 rounded-lg border px-3 py-2 text-sm ${
                              selectedTestResult.ok
                                ? "border-emerald-200 bg-emerald-50 text-emerald-800"
                                : "border-rose-200 bg-rose-50 text-rose-700"
                            }`}
                          >
                            {selectedTestResult.ok ? (
                              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0" />
                            ) : (
                              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                            )}
                            <div className="min-w-0">
                              <p className="font-medium">
                                {selectedTestResult.ok ? "Connected" : "Connection failed"}{" "}
                                · {selectedTestResult.latencyMs} ms
                              </p>
                              <p className="break-words text-xs opacity-90">
                                {selectedTestResult.message}
                              </p>
                              {selectedTestResult.ok &&
                                selectedTestResult.models.length > 0 && (
                                  <p className="mt-1 text-xs opacity-80">
                                    {selectedTestResult.models.length} models loaded into
                                    the dropdown.
                                  </p>
                                )}
                            </div>
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                </section>

                <details className="group rounded-xl border border-indigo-200 bg-indigo-50/50 p-4">
                  <summary className="flex cursor-pointer list-none items-center gap-2 text-sm font-semibold text-indigo-900">
                    <HelpCircle className="h-4 w-4 shrink-0" />
                    What is an API key and where do I get one?
                    <span className="ml-auto text-xs font-normal text-indigo-600 group-open:hidden">
                      Expand
                    </span>
                  </summary>
                  <div className="mt-3 space-y-3 text-sm text-slate-700">
                    <p>
                      An API key is your personal password connecting this app directly to
                      an AI provider with no monthly subscription: you pay only for the
                      documents you actually process (typically a few cents per letter).
                    </p>
                    <ul className="space-y-2">
                      <li className="flex items-start gap-2">
                        <ExternalLink className="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-600" />
                        <span>
                          <a
                            href="https://aistudio.google.com"
                            target="_blank"
                            rel="noreferrer noopener"
                            className="font-medium text-indigo-700 underline decoration-indigo-300 underline-offset-2 hover:text-indigo-900"
                          >
                            Google AI Studio (Gemini)
                          </a>{" "}
                          — includes a free starter tier.
                        </span>
                      </li>
                      <li className="flex items-start gap-2">
                        <ExternalLink className="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-600" />
                        <span>
                          <a
                            href="https://openrouter.ai"
                            target="_blank"
                            rel="noreferrer noopener"
                            className="font-medium text-indigo-700 underline decoration-indigo-300 underline-offset-2 hover:text-indigo-900"
                          >
                            OpenRouter
                          </a>{" "}
                          — one key for DeepSeek, Claude, GPT, GLM and free models.
                        </span>
                      </li>
                      <li className="flex items-start gap-2">
                        <ExternalLink className="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-600" />
                        <span>
                          <a
                            href="https://console.anthropic.com"
                            target="_blank"
                            rel="noreferrer noopener"
                            className="font-medium text-indigo-700 underline decoration-indigo-300 underline-offset-2 hover:text-indigo-900"
                          >
                            Anthropic Console
                          </a>{" "}
                          ·{" "}
                          <a
                            href="https://platform.openai.com"
                            target="_blank"
                            rel="noreferrer noopener"
                            className="font-medium text-indigo-700 underline decoration-indigo-300 underline-offset-2 hover:text-indigo-900"
                          >
                            OpenAI Platform
                          </a>
                        </span>
                      </li>
                      <li className="flex items-start gap-2">
                        <ExternalLink className="mt-0.5 h-3.5 w-3.5 shrink-0 text-indigo-600" />
                        <span>
                          <a
                            href="https://ollama.com"
                            target="_blank"
                            rel="noreferrer noopener"
                            className="font-medium text-indigo-700 underline decoration-indigo-300 underline-offset-2 hover:text-indigo-900"
                          >
                            Ollama
                          </a>{" "}
                          — free offline execution on your own computer; no key required.
                        </span>
                      </li>
                    </ul>
                  </div>
                </details>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
