import { create } from "zustand";
import { queryGeoMap } from "../api/bridge";
import type { GeoMapPayload, GeoMapQuery } from "../types";

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

interface GeoMapStoreState {
  payload: GeoMapPayload | null;
  query: GeoMapQuery;
  loading: boolean;
  error: string | null;
  selectedMarkerId: string | null;
  setQuery: (patch: Partial<GeoMapQuery>) => void;
  resetQuery: () => void;
  loadMap: (override?: GeoMapQuery) => Promise<void>;
  selectMarker: (markerId: string | null) => void;
  clearError: () => void;
}

export const useGeoMapStore = create<GeoMapStoreState>((set, get) => ({
  payload: null,
  query: {},
  loading: false,
  error: null,
  selectedMarkerId: null,

  setQuery: (patch) => set((state) => ({ query: { ...state.query, ...patch } })),

  resetQuery: () => set({ query: {}, selectedMarkerId: null }),

  loadMap: async (override) => {
    set({ loading: true, error: null });
    try {
      const query = override ?? get().query;
      if (override) {
        set({ query: override });
      }
      const payload = await queryGeoMap(query);
      const selectedMarkerId = get().selectedMarkerId;
      const stillExists = selectedMarkerId
        ? payload.markers.some((marker) => marker.id === selectedMarkerId)
        : false;
      set({
        payload,
        loading: false,
        selectedMarkerId: stillExists ? selectedMarkerId : null,
      });
    } catch (error) {
      set({ loading: false, error: errorMessage(error) });
    }
  },

  selectMarker: (markerId) => set({ selectedMarkerId: markerId }),

  clearError: () => set({ error: null }),
}));
