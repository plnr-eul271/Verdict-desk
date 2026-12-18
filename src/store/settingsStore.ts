import { create } from "zustand";
import {
  deleteApiKey as bridgeDeleteApiKey,
  deleteProviderConfig as bridgeDeleteProviderConfig,
  getLlmSettings,
  initializeWorkspaceFolder,
  saveApiKey as bridgeSaveApiKey,
  saveOnboardingState,
  saveProviderConfig as bridgeSaveProviderConfig,
  saveRoleRoutes as bridgeSaveRoleRoutes,
  setAiMode as bridgeSetAiMode,
  setPiiShieldEnabled as bridgeSetPiiShieldEnabled,
  setSingleKeySelection as bridgeSetSingleKeySelection,
  testProviderConnection,
} from "../api/bridge";
import type {
  AiMode,
  ConnectionTestResult,
  LlmSettings,
  OnboardingState,
  ProviderConfig,
  RoleRouteConfig,
  TestProviderInput,
  WorkspaceFolderResult,
} from "../types";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface SettingsStoreState {
  settings: LlmSettings | null;
  loading: boolean;
  error: string | null;
  modelCatalogs: Record<string, string[]>;
  testResults: Record<string, ConnectionTestResult>;
  testingProviderId: string | null;
  loadSettings: () => Promise<void>;
  saveProviderConfig: (config: ProviderConfig) => Promise<LlmSettings>;
  deleteProviderConfig: (providerId: string) => Promise<LlmSettings>;
  saveApiKey: (providerId: string, apiKey: string) => Promise<LlmSettings>;
  deleteApiKey: (providerId: string) => Promise<LlmSettings>;
  saveRoleRoutes: (routes: RoleRouteConfig[]) => Promise<LlmSettings>;
  setAiMode: (mode: AiMode) => Promise<LlmSettings>;
  setSingleKeySelection: (
    providerId: string | null,
    model: string | null,
  ) => Promise<LlmSettings>;
  setPiiShieldEnabled: (enabled: boolean) => Promise<LlmSettings>;
  saveOnboarding: (onboarding: OnboardingState) => Promise<LlmSettings>;
  initializeWorkspace: (path?: string | null) => Promise<WorkspaceFolderResult>;
  testProvider: (input: TestProviderInput) => Promise<ConnectionTestResult>;
  setModelCatalog: (providerId: string, models: string[]) => void;
  clearError: () => void;
}

export const useSettingsStore = create<SettingsStoreState>((set) => {
  const applySettingsMutation = async (
    action: () => Promise<LlmSettings>,
  ): Promise<LlmSettings> => {
    try {
      const settings = await action();
      set({ settings, error: null });
      return settings;
    } catch (error) {
      const message = errorMessage(error);
      set({ error: message });
      throw new Error(message);
    }
  };

  return {
    settings: null,
    loading: false,
    error: null,
    modelCatalogs: {},
    testResults: {},
    testingProviderId: null,

    loadSettings: async () => {
      set({ loading: true, error: null });
      try {
        const settings = await getLlmSettings();
        set({ settings, loading: false });
      } catch (error) {
        set({ loading: false, error: errorMessage(error) });
      }
    },

    saveProviderConfig: (config) =>
      applySettingsMutation(() => bridgeSaveProviderConfig(config)),

    deleteProviderConfig: (providerId) =>
      applySettingsMutation(() => bridgeDeleteProviderConfig(providerId)),

    saveApiKey: (providerId, apiKey) =>
      applySettingsMutation(() => bridgeSaveApiKey(providerId, apiKey)),

    deleteApiKey: (providerId) =>
      applySettingsMutation(() => bridgeDeleteApiKey(providerId)),

    saveRoleRoutes: (routes) =>
      applySettingsMutation(() => bridgeSaveRoleRoutes(routes)),

    setAiMode: (mode) =>
      applySettingsMutation(() => bridgeSetAiMode(mode)),

    setSingleKeySelection: (providerId, model) =>
      applySettingsMutation(() => bridgeSetSingleKeySelection(providerId, model)),

    setPiiShieldEnabled: (enabled) =>
      applySettingsMutation(() => bridgeSetPiiShieldEnabled(enabled)),

    saveOnboarding: (onboarding) =>
      applySettingsMutation(() => saveOnboardingState(onboarding)),

    initializeWorkspace: async (path) => {
      try {
        const result = await initializeWorkspaceFolder(path);
        set({ error: null });
        return result;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    testProvider: async (input) => {
      set({ testingProviderId: input.providerId, error: null });
      try {
        const result = await testProviderConnection(input);
        set((state) => ({
          testingProviderId: null,
          testResults: { ...state.testResults, [result.providerId]: result },
          modelCatalogs:
            result.models.length > 0
              ? { ...state.modelCatalogs, [result.providerId]: result.models }
              : state.modelCatalogs,
        }));
        return result;
      } catch (error) {
        const message = errorMessage(error);
        set({ testingProviderId: null, error: message });
        throw new Error(message);
      }
    },

    setModelCatalog: (providerId, models) =>
      set((state) => ({
        modelCatalogs: { ...state.modelCatalogs, [providerId]: models },
      })),

    clearError: () => set({ error: null }),
  };
});
