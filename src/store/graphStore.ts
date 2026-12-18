import { create } from "zustand";
import {
  extractCaseGraph,
  queryEntityGraph,
} from "../api/bridge";
import type {
  GraphExtractionResult,
  GraphNodeType,
  GraphPayload,
  GraphQueryRequest,
} from "../types";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface GraphStoreState {
  payload: GraphPayload | null;
  request: GraphQueryRequest;
  loading: boolean;
  error: string | null;
  selectedNodeId: string | null;
  setRequest: (patch: Partial<GraphQueryRequest>) => void;
  setEntityType: (nodeType: GraphNodeType | null) => void;
  resetRequest: () => void;
  loadGraph: (override?: GraphQueryRequest) => Promise<void>;
  extractCase: (caseId: string) => Promise<GraphExtractionResult>;
  selectNode: (nodeId: string | null) => void;
  clearError: () => void;
}

export const useGraphStore = create<GraphStoreState>((set, get) => ({
  payload: null,
  request: {},
  loading: false,
  error: null,
  selectedNodeId: null,

  setRequest: (patch) => set((state) => ({ request: { ...state.request, ...patch } })),

  setEntityType: (nodeType) =>
    set((state) => ({ request: { ...state.request, entityType: nodeType } })),

  resetRequest: () => set({ request: {}, selectedNodeId: null }),

  loadGraph: async (override) => {
    set({ loading: true, error: null });
    try {
      const request = override ?? get().request;
      if (override) {
        set({ request: override });
      }
      const payload = await queryEntityGraph(request);
      const selectedNodeId = get().selectedNodeId;
      const stillExists = selectedNodeId
        ? payload.nodes.some((node) => node.id === selectedNodeId)
        : false;
      set({
        payload,
        loading: false,
        selectedNodeId: stillExists ? selectedNodeId : null,
      });
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
    }
  },

  extractCase: async (caseId) => {
    set({ loading: true, error: null });
    try {
      const result = await extractCaseGraph({ caseId });
      const payload = await queryEntityGraph(get().request);
      set({ payload, loading: false });
      return result;
    } catch (error) {
      const message = errorMessage(error);
      set({ loading: false, error: message });
      throw new Error(message);
    }
  },

  selectNode: (nodeId) => set({ selectedNodeId: nodeId }),

  clearError: () => set({ error: null }),
}));
