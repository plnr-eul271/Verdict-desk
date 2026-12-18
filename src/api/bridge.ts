import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import type { DbHealth, PipelineProgressEvent } from "../types";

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

export function streamPipelineProgress(
  caseId: string,
  onEvent: (event: PipelineProgressEvent) => void,
  onError?: (error: Error) => void,
): PipelineStreamHandle {
  if (isTauri()) {
    const channel = new Channel<PipelineProgressEvent>();
    channel.onmessage = onEvent;

    void invoke<void>("run_pipeline", { caseId, onEvent: channel }).catch((error: unknown) => {
      onError?.(toError(error));
    });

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

  void webInvoke<void>("run_pipeline", { caseId }).catch((error: unknown) => {
    source.close();
    onError?.(toError(error));
  });

  return {
    close: () => {
      source.close();
    },
  };
}

export const bridge = {
  invoke: invokeCommand,
  getDbHealth,
  streamPipelineProgress,
};
