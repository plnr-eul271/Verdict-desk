import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type {
  AiMode,
  CaseAttachmentRecord,
  CaseDetail,
  CaseDocumentRecord,
  CaseFilter,
  CaseListItem,
  CaseTimelineEvent,
  CaseTreeNode,
  CaseTreeRequest,
  ConnectionTestResult,
  CreateCaseAttachmentRequest,
  CreateCaseDocumentRequest,
  CreateCaseRequest,
  CreateTimelineEventRequest,
  DbHealth,
  DeadlineCalculationRequest,
  DeadlineCalculationResult,
  DeadlineConfig,
  ExtractCaseGraphRequest,
  FieldPhotoResult,
  GeoMapPayload,
  GeoMapQuery,
  GraphEdge,
  GraphExtractionResult,
  GraphNode,
  GraphPayload,
  GraphQueryRequest,
  IngestDocumentRequest,
  IngestDocumentResult,
  IngestFieldPhotoRequest,
  IngestProgressEvent,
  IndexFolderRequest,
  IndexFolderResult,
  LlmSettings,
  ManualPiiRequest,
  OcrStatus,
  OcrTextResult,
  OnboardingState,
  PiiScanRequest,
  PiiScanResult,
  PiiVaultEntry,
  PipelineCaseInfo,
  PipelineProgressEvent,
  PipelineResult,
  PipelineRunOptions,
  ProviderConfig,
  RagSearchRequest,
  RagSearchResponse,
  RagStats,
  RemovePiiTokenResult,
  RoleRouteConfig,
  RunOcrRequest,
  TestProviderInput,
  UnmaskRequest,
  UnmaskResult,
  UpdateCaseAttachmentRequest,
  UpdateCaseDocumentRequest,
  UpdateCaseRequest,
  UpdateTimelineEventRequest,
  UpsertGraphEdgeRequest,
  UpsertGraphNodeRequest,
  UpsertPipelineCaseRequest,
  WorkspaceFolderResult,
} from "../types";

const WEB_API_BASE = (import.meta.env.VITE_WEB_API_BASE ?? "/api").replace(/\/+$/, "");

export type BridgeCommandArgs = Record<string, unknown>;

export interface PipelineStreamHandle {
  close: () => void;
}

function toError(error: unknown): Error {
  return error instanceof Error ? error : new Error(String(error));
}

async function webInvoke<T>(command: string, args?: BridgeCommandArgs): Promise<T> {
  const response = await fetch(`${WEB_API_BASE}/${encodeURIComponent(command)}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Accept: "application/json",
    },
    body: JSON.stringify(args ?? {}),
  });

  if (!response.ok) {
    const details = await response.text();
    throw new Error(
      details || `Web bridge request '${command}' failed with status ${response.status}`,
    );
  }

  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    return (await response.json()) as T;
  }

  return (await response.text()) as unknown as T;
}

export async function invokeCommand<T>(
  command: string,
  args?: BridgeCommandArgs,
): Promise<T> {
  if (isTauri()) {
    return invoke<T>(command, args);
  }

  return webInvoke<T>(command, args);
}

export async function getDbHealth(): Promise<DbHealth> {
  return invokeCommand<DbHealth>("get_db_health");
}

export async function getLlmSettings(): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("get_llm_settings");
}

export async function saveProviderConfig(config: ProviderConfig): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("save_provider_config", { config });
}

export async function deleteProviderConfig(providerId: string): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("delete_provider_config", { providerId });
}

export async function saveApiKey(
  providerId: string,
  apiKey: string,
): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("save_api_key", { providerId, apiKey });
}

export async function deleteApiKey(providerId: string): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("delete_api_key", { providerId });
}

export async function saveRoleRoutes(
  routes: RoleRouteConfig[],
): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("save_role_routes", { routes });
}

export async function setAiMode(mode: AiMode): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("set_ai_mode", { mode });
}

export async function setSingleKeySelection(
  providerId: string | null,
  model: string | null,
): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("set_single_key_selection", {
    providerId,
    model,
  });
}

export async function setPiiShieldEnabled(enabled: boolean): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("set_pii_shield_enabled", { enabled });
}

export async function saveOnboardingState(
  onboarding: OnboardingState,
): Promise<LlmSettings> {
  return invokeCommand<LlmSettings>("save_onboarding_state", { onboarding });
}

export async function initializeWorkspaceFolder(
  requestedPath?: string | null,
): Promise<WorkspaceFolderResult> {
  return invokeCommand<WorkspaceFolderResult>("initialize_workspace_folder", {
    requestedPath: requestedPath ?? null,
  });
}

export async function testProviderConnection(
  input: TestProviderInput,
): Promise<ConnectionTestResult> {
  return invokeCommand<ConnectionTestResult>("test_provider_connection", {
    providerId: input.providerId,
    baseUrl: input.baseUrl ?? null,
    proxyUrl: input.proxyUrl ?? null,
    apiKey: input.apiKey ?? null,
    model: input.model ?? null,
    providerType: input.providerType ?? null,
  });
}

export async function ingestDocument(
  request: IngestDocumentRequest,
  onEvent?: (event: IngestProgressEvent) => void,
): Promise<IngestDocumentResult> {
  if (isTauri()) {
    const channel = new Channel<IngestProgressEvent>();
    if (onEvent) {
      channel.onmessage = onEvent;
    }
    return invoke<IngestDocumentResult>("ingest_document", {
      request,
      onEvent: channel,
    });
  }
  return webInvoke<IngestDocumentResult>("ingest_document", { request });
}

export async function ingestFieldPhoto(
  request: IngestFieldPhotoRequest,
  onEvent?: (event: IngestProgressEvent) => void,
): Promise<FieldPhotoResult> {
  if (isTauri()) {
    const channel = new Channel<IngestProgressEvent>();
    if (onEvent) {
      channel.onmessage = onEvent;
    }
    return invoke<FieldPhotoResult>("ingest_field_photo", {
      request,
      onEvent: channel,
    });
  }
  return webInvoke<FieldPhotoResult>("ingest_field_photo", { request });
}

export async function indexKnowledgeFolder(
  request: IndexFolderRequest,
  onEvent?: (event: IngestProgressEvent) => void,
): Promise<IndexFolderResult> {
  if (isTauri()) {
    const channel = new Channel<IngestProgressEvent>();
    if (onEvent) {
      channel.onmessage = onEvent;
    }
    return invoke<IndexFolderResult>("index_knowledge_folder", {
      request,
      onEvent: channel,
    });
  }
  return webInvoke<IndexFolderResult>("index_knowledge_folder", { request });
}

export async function runOcr(request: RunOcrRequest): Promise<OcrTextResult> {
  return invokeCommand<OcrTextResult>("run_ocr", { request });
}

export async function getOcrStatus(): Promise<OcrStatus> {
  return invokeCommand<OcrStatus>("get_ocr_status");
}

export async function scanPii(request: PiiScanRequest): Promise<PiiScanResult> {
  return invokeCommand<PiiScanResult>("scan_pii", { request });
}

export async function addManualPii(request: ManualPiiRequest): Promise<PiiScanResult> {
  return invokeCommand<PiiScanResult>("add_manual_pii", { request });
}

export async function removePiiToken(
  caseId: string,
  token: string,
): Promise<RemovePiiTokenResult> {
  return invokeCommand<RemovePiiTokenResult>("remove_pii_token", {
    caseId,
    token,
  });
}

export async function unmaskPii(request: UnmaskRequest): Promise<UnmaskResult> {
  return invokeCommand<UnmaskResult>("unmask_pii", { request });
}

export async function getPiiVault(caseId: string): Promise<PiiVaultEntry[]> {
  return invokeCommand<PiiVaultEntry[]>("get_pii_vault", { caseId });
}

export async function prepareOutboundText(
  request: PiiScanRequest,
): Promise<PiiScanResult> {
  return invokeCommand<PiiScanResult>("prepare_outbound_text", { request });
}

export function streamPipelineProgress(
  caseId: string,
  onEvent: (event: PipelineProgressEvent) => void,
  onError?: (error: Error) => void,
): PipelineStreamHandle {
  if (isTauri()) {
    const channel = new Channel<PipelineProgressEvent>();
    channel.onmessage = onEvent;

    void invoke<void>("run_pipeline", { caseId, options: null, onEvent: channel }).catch(
      (error: unknown) => {
        onError?.(toError(error));
      },
    );

    return {
      close: () => {
        channel.onmessage = () => undefined;
      },
    };
  }

  const source = new EventSource(
    `${WEB_API_BASE}/pipeline/${encodeURIComponent(caseId)}/events`,
  );

  const handleMessage = (event: MessageEvent<string>) => {
    try {
      onEvent(JSON.parse(event.data) as PipelineProgressEvent);
    } catch (error) {
      onError?.(toError(error));
    }
  };

  source.onmessage = handleMessage;
  source.addEventListener("progress", handleMessage as EventListener);
  source.onerror = () => {
    onError?.(new Error("Pipeline progress SSE connection failed"));
  };

  void webInvoke<void>("run_pipeline", { caseId, options: null }).catch((error: unknown) => {
    source.close();
    onError?.(toError(error));
  });

  return {
    close: () => {
      source.close();
    },
  };
}

export async function hybridRagSearch(
  request: RagSearchRequest,
): Promise<RagSearchResponse> {
  return invokeCommand<RagSearchResponse>("hybrid_rag_search", { request });
}

export async function searchPipelineRag(
  request: RagSearchRequest,
): Promise<RagSearchResponse> {
  return invokeCommand<RagSearchResponse>("search_pipeline_rag", { request });
}

export async function getRagStats(): Promise<RagStats> {
  return invokeCommand<RagStats>("get_rag_stats");
}

export async function calculateDeadline(
  request: DeadlineCalculationRequest,
): Promise<DeadlineCalculationResult> {
  return invokeCommand<DeadlineCalculationResult>("calculate_deadline", { request });
}

export async function saveCaseDeadline(
  request: DeadlineCalculationRequest,
): Promise<DeadlineCalculationResult> {
  return invokeCommand<DeadlineCalculationResult>("save_case_deadline", { request });
}

export async function getCaseDeadline(
  caseId: string,
  today?: string | null,
): Promise<DeadlineCalculationResult | null> {
  return invokeCommand<DeadlineCalculationResult | null>("get_case_deadline", {
    caseId,
    today: today ?? null,
  });
}

export async function getDeadlineConfig(): Promise<DeadlineConfig> {
  return invokeCommand<DeadlineConfig>("get_deadline_config");
}

export async function saveDeadlineConfig(
  config: DeadlineConfig,
): Promise<DeadlineConfig> {
  return invokeCommand<DeadlineConfig>("save_deadline_config", { config });
}

export async function upsertPipelineCase(
  request: UpsertPipelineCaseRequest,
): Promise<PipelineCaseInfo> {
  return invokeCommand<PipelineCaseInfo>("upsert_pipeline_case", { request });
}

export async function runPipeline(
  caseId: string,
  options: PipelineRunOptions | null,
  onEvent?: (event: PipelineProgressEvent) => void,
): Promise<PipelineResult> {
  if (isTauri()) {
    const channel = new Channel<PipelineProgressEvent>();
    if (onEvent) {
      channel.onmessage = onEvent;
    }
    return invoke<PipelineResult>("run_pipeline", {
      caseId,
      options,
      onEvent: channel,
    });
  }
  return webInvoke<PipelineResult>("run_pipeline", { caseId, options });
}

export async function listCases(filter?: CaseFilter): Promise<CaseListItem[]> {
  return invokeCommand<CaseListItem[]>("list_cases", { filter: filter ?? null });
}

export async function createCase(request: CreateCaseRequest): Promise<CaseDetail> {
  return invokeCommand<CaseDetail>("create_case", { request });
}

export async function getCaseDetail(
  caseId: string,
  today?: string | null,
): Promise<CaseDetail> {
  return invokeCommand<CaseDetail>("get_case_detail", {
    caseId,
    today: today ?? null,
  });
}

export async function updateCase(request: UpdateCaseRequest): Promise<CaseDetail> {
  return invokeCommand<CaseDetail>("update_case", { request });
}

export async function deleteCase(caseId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_case", { caseId });
}

export async function getCaseTree(
  request?: CaseTreeRequest,
): Promise<CaseTreeNode[]> {
  return invokeCommand<CaseTreeNode[]>("get_case_tree", {
    request: request ?? null,
  });
}

export async function listCaseAttachments(
  caseId: string,
): Promise<CaseAttachmentRecord[]> {
  return invokeCommand<CaseAttachmentRecord[]>("list_case_attachments", { caseId });
}

export async function createCaseAttachment(
  request: CreateCaseAttachmentRequest,
): Promise<CaseAttachmentRecord> {
  return invokeCommand<CaseAttachmentRecord>("create_case_attachment", { request });
}

export async function updateCaseAttachment(
  request: UpdateCaseAttachmentRequest,
): Promise<CaseAttachmentRecord> {
  return invokeCommand<CaseAttachmentRecord>("update_case_attachment", { request });
}

export async function deleteCaseAttachment(attachmentId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_case_attachment", { attachmentId });
}

export async function listCaseDocuments(
  caseId: string,
): Promise<CaseDocumentRecord[]> {
  return invokeCommand<CaseDocumentRecord[]>("list_case_documents", { caseId });
}

export async function createCaseDocument(
  request: CreateCaseDocumentRequest,
): Promise<CaseDocumentRecord> {
  return invokeCommand<CaseDocumentRecord>("create_case_document", { request });
}

export async function updateCaseDocument(
  request: UpdateCaseDocumentRequest,
): Promise<CaseDocumentRecord> {
  return invokeCommand<CaseDocumentRecord>("update_case_document", { request });
}

export async function deleteCaseDocument(documentId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_case_document", { documentId });
}

export async function listCaseTimeline(
  caseId: string,
): Promise<CaseTimelineEvent[]> {
  return invokeCommand<CaseTimelineEvent[]>("list_case_timeline", { caseId });
}

export async function createTimelineEvent(
  request: CreateTimelineEventRequest,
): Promise<CaseTimelineEvent> {
  return invokeCommand<CaseTimelineEvent>("create_timeline_event", { request });
}

export async function updateTimelineEvent(
  request: UpdateTimelineEventRequest,
): Promise<CaseTimelineEvent> {
  return invokeCommand<CaseTimelineEvent>("update_timeline_event", { request });
}

export async function deleteTimelineEvent(eventId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_timeline_event", { eventId });
}

export async function extractCaseGraph(
  request: ExtractCaseGraphRequest,
): Promise<GraphExtractionResult> {
  return invokeCommand<GraphExtractionResult>("extract_case_graph", { request });
}

export async function queryEntityGraph(
  request?: GraphQueryRequest,
): Promise<GraphPayload> {
  return invokeCommand<GraphPayload>("query_entity_graph", {
    request: request ?? null,
  });
}

export async function upsertGraphNode(
  request: UpsertGraphNodeRequest,
): Promise<GraphNode> {
  return invokeCommand<GraphNode>("upsert_graph_node", { request });
}

export async function upsertGraphEdge(
  request: UpsertGraphEdgeRequest,
): Promise<GraphEdge> {
  return invokeCommand<GraphEdge>("upsert_graph_edge", { request });
}

export async function deleteGraphNode(nodeId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_graph_node", { nodeId });
}

export async function deleteGraphEdge(edgeId: string): Promise<boolean> {
  return invokeCommand<boolean>("delete_graph_edge", { edgeId });
}

export async function queryGeoMap(
  request?: GeoMapQuery,
): Promise<GeoMapPayload> {
  return invokeCommand<GeoMapPayload>("query_geo_map", {
    request: request ?? null,
  });
}

export const bridge = {
  invoke: invokeCommand,
  getDbHealth,
  getLlmSettings,
  saveProviderConfig,
  deleteProviderConfig,
  saveApiKey,
  deleteApiKey,
  saveRoleRoutes,
  setAiMode,
  setSingleKeySelection,
  setPiiShieldEnabled,
  saveOnboardingState,
  initializeWorkspaceFolder,
  testProviderConnection,
  ingestDocument,
  ingestFieldPhoto,
  indexKnowledgeFolder,
  runOcr,
  getOcrStatus,
  scanPii,
  addManualPii,
  removePiiToken,
  unmaskPii,
  getPiiVault,
  prepareOutboundText,
  streamPipelineProgress,
  hybridRagSearch,
  searchPipelineRag,
  getRagStats,
  calculateDeadline,
  saveCaseDeadline,
  getCaseDeadline,
  getDeadlineConfig,
  saveDeadlineConfig,
  upsertPipelineCase,
  runPipeline,
  listCases,
  createCase,
  getCaseDetail,
  updateCase,
  deleteCase,
  getCaseTree,
  listCaseAttachments,
  createCaseAttachment,
  updateCaseAttachment,
  deleteCaseAttachment,
  listCaseDocuments,
  createCaseDocument,
  updateCaseDocument,
  deleteCaseDocument,
  listCaseTimeline,
  createTimelineEvent,
  updateTimelineEvent,
  deleteTimelineEvent,
  extractCaseGraph,
  queryEntityGraph,
  upsertGraphNode,
  upsertGraphEdge,
  deleteGraphNode,
  deleteGraphEdge,
  queryGeoMap,
};
