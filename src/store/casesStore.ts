import { create } from "zustand";
import {
  createCase as bridgeCreateCase,
  createCaseAttachment as bridgeCreateCaseAttachment,
  createCaseDocument as bridgeCreateCaseDocument,
  createTimelineEvent as bridgeCreateTimelineEvent,
  deleteCase as bridgeDeleteCase,
  deleteCaseAttachment as bridgeDeleteCaseAttachment,
  deleteCaseDocument as bridgeDeleteCaseDocument,
  deleteTimelineEvent as bridgeDeleteTimelineEvent,
  getCaseDetail,
  getCaseTree,
  listCases,
  updateCase as bridgeUpdateCase,
  updateCaseAttachment as bridgeUpdateCaseAttachment,
  updateCaseDocument as bridgeUpdateCaseDocument,
  updateTimelineEvent as bridgeUpdateTimelineEvent,
} from "../api/bridge";
import type {
  CaseAttachmentRecord,
  CaseDetail,
  CaseDocumentRecord,
  CaseFilter,
  CaseListItem,
  CaseTimelineEvent,
  CaseTreeNode,
  CaseTreeRequest,
  CreateCaseAttachmentRequest,
  CreateCaseDocumentRequest,
  CreateCaseRequest,
  CreateTimelineEventRequest,
  UpdateCaseAttachmentRequest,
  UpdateCaseDocumentRequest,
  UpdateCaseRequest,
  UpdateTimelineEventRequest,
} from "../types";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface CasesStoreState {
  cases: CaseListItem[];
  filter: CaseFilter;
  loading: boolean;
  error: string | null;
  selectedCaseId: string | null;
  detail: CaseDetail | null;
  detailLoading: boolean;
  tree: CaseTreeNode[];
  treeLoading: boolean;
  setFilter: (patch: Partial<CaseFilter>) => void;
  resetFilter: () => void;
  loadCases: (override?: CaseFilter) => Promise<void>;
  loadTree: (request?: CaseTreeRequest) => Promise<void>;
  createCase: (request: CreateCaseRequest) => Promise<CaseDetail>;
  openCase: (caseId: string, today?: string | null) => Promise<void>;
  closeCase: () => void;
  refreshDetail: (today?: string | null) => Promise<void>;
  updateCase: (request: UpdateCaseRequest) => Promise<CaseDetail>;
  deleteCase: (caseId: string) => Promise<void>;
  createDocument: (request: CreateCaseDocumentRequest) => Promise<CaseDocumentRecord>;
  updateDocument: (request: UpdateCaseDocumentRequest) => Promise<CaseDocumentRecord>;
  deleteDocument: (documentId: string) => Promise<void>;
  createAttachment: (
    request: CreateCaseAttachmentRequest,
  ) => Promise<CaseAttachmentRecord>;
  updateAttachment: (
    request: UpdateCaseAttachmentRequest,
  ) => Promise<CaseAttachmentRecord>;
  deleteAttachment: (attachmentId: string) => Promise<void>;
  createTimelineEvent: (request: CreateTimelineEventRequest) => Promise<CaseTimelineEvent>;
  updateTimelineEvent: (request: UpdateTimelineEventRequest) => Promise<CaseTimelineEvent>;
  deleteTimelineEvent: (eventId: string) => Promise<void>;
  clearError: () => void;
}

export const useCasesStore = create<CasesStoreState>((set, get) => {
  const refreshAfterMutation = async () => {
    const selectedCaseId = get().selectedCaseId;
    if (selectedCaseId) {
      try {
        const detail = await getCaseDetail(selectedCaseId);
        if (get().selectedCaseId === selectedCaseId) {
          set({ detail, detailLoading: false });
        }
      } catch (error) {
        set({ error: errorMessage(error), detailLoading: false });
      }
    }
    try {
      const cases = await listCases(get().filter);
      set({ cases });
    } catch (error) {
      set({ error: errorMessage(error) });
    }
  };

  return {
    cases: [],
    filter: {},
    loading: false,
    error: null,
    selectedCaseId: null,
    detail: null,
    detailLoading: false,
    tree: [],
    treeLoading: false,

    setFilter: (patch) => set((state) => ({ filter: { ...state.filter, ...patch } })),

    resetFilter: () => set({ filter: {} }),

    loadCases: async (override) => {
      set({ loading: true, error: null });
      try {
        const filter = override ?? get().filter;
        if (override) {
          set({ filter: override });
        }
        const cases = await listCases(filter);
        set({ cases, loading: false });
      } catch (error) {
        set({ loading: false, error: errorMessage(error) });
      }
    },

    loadTree: async (request) => {
      set({ treeLoading: true, error: null });
      try {
        const tree = await getCaseTree(request);
        set({ tree, treeLoading: false });
      } catch (error) {
        set({ treeLoading: false, error: errorMessage(error) });
      }
    },

    createCase: async (request) => {
      try {
        const detail = await bridgeCreateCase(request);
        set({ error: null });
        await refreshAfterMutation();
        return detail;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    openCase: async (caseId, today) => {
      set({ selectedCaseId: caseId, detailLoading: true, error: null });
      try {
        const detail = await getCaseDetail(caseId, today ?? null);
        if (get().selectedCaseId === caseId) {
          set({ detail, detailLoading: false });
        }
      } catch (error) {
        set({ detailLoading: false, error: errorMessage(error) });
      }
    },

    closeCase: () => set({ selectedCaseId: null, detail: null, detailLoading: false }),

    refreshDetail: async (today) => {
      const selectedCaseId = get().selectedCaseId;
      if (!selectedCaseId) {
        return;
      }
      set({ detailLoading: true, error: null });
      try {
        const detail = await getCaseDetail(selectedCaseId, today ?? null);
        if (get().selectedCaseId === selectedCaseId) {
          set({ detail, detailLoading: false });
        }
      } catch (error) {
        set({ detailLoading: false, error: errorMessage(error) });
      }
    },

    updateCase: async (request) => {
      try {
        const selectedCaseId = get().selectedCaseId;
        const detail = await bridgeUpdateCase(request);
        if (selectedCaseId === detail.case.id) {
          set({ detail, selectedCaseId });
        }
        set({ error: null });
        await refreshAfterMutation();
        return detail;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    deleteCase: async (caseId) => {
      try {
        await bridgeDeleteCase(caseId);
        if (get().selectedCaseId === caseId) {
          set({ selectedCaseId: null, detail: null });
        }
        set({ error: null });
        await refreshAfterMutation();
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    createDocument: async (request) => {
      try {
        const document = await bridgeCreateCaseDocument(request);
        set({ error: null });
        await refreshAfterMutation();
        return document;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    updateDocument: async (request) => {
      try {
        const document = await bridgeUpdateCaseDocument(request);
        set({ error: null });
        await refreshAfterMutation();
        return document;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    deleteDocument: async (documentId) => {
      try {
        await bridgeDeleteCaseDocument(documentId);
        set({ error: null });
        await refreshAfterMutation();
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    createAttachment: async (request) => {
      try {
        const attachment = await bridgeCreateCaseAttachment(request);
        set({ error: null });
        await refreshAfterMutation();
        return attachment;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    updateAttachment: async (request) => {
      try {
        const attachment = await bridgeUpdateCaseAttachment(request);
        set({ error: null });
        await refreshAfterMutation();
        return attachment;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    deleteAttachment: async (attachmentId) => {
      try {
        await bridgeDeleteCaseAttachment(attachmentId);
        set({ error: null });
        await refreshAfterMutation();
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    createTimelineEvent: async (request) => {
      try {
        const event = await bridgeCreateTimelineEvent(request);
        set({ error: null });
        await refreshAfterMutation();
        return event;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    updateTimelineEvent: async (request) => {
      try {
        const event = await bridgeUpdateTimelineEvent(request);
        set({ error: null });
        await refreshAfterMutation();
        return event;
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    deleteTimelineEvent: async (eventId) => {
      try {
        await bridgeDeleteTimelineEvent(eventId);
        set({ error: null });
        await refreshAfterMutation();
      } catch (error) {
        const message = errorMessage(error);
        set({ error: message });
        throw new Error(message);
      }
    },

    clearError: () => set({ error: null }),
  };
});
