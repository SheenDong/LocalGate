import { listen } from "@tauri-apps/api/event";
import { useEffect, useReducer } from "react";
import { commands } from "../../lib/commands";
import type { ActiveRequestSnapshot, RequestLifecycleEvent } from "../../lib/contracts";

export interface RequestFlightState extends RequestLifecycleEvent {
  exiting?: boolean;
  holdUntil?: number;
  removeAt?: number;
}

export interface RequestLatencySample {
  requestId: string;
  ingressLatencyMs?: number;
  upstreamLatencyMs?: number;
}

export interface RequestLifecycleState {
  active: Record<string, RequestFlightState>;
  exiting: Record<string, RequestFlightState>;
  seenByRequest: Record<string, number>;
  cursor: number;
  snapshotReady: boolean;
  connection: "connecting" | "live" | "disconnected";
  historyRevision: number;
  latencySamples: RequestLatencySample[];
}

export const initialLifecycleState: RequestLifecycleState = {
  active: {},
  exiting: {},
  seenByRequest: {},
  cursor: 0,
  snapshotReady: false,
  connection: "connecting",
  historyRevision: 0,
  latencySamples: [],
};

type RequestLifecycleAction =
  | { type: "event"; event: RequestLifecycleEvent; now: number }
  | { type: "snapshot"; snapshot: ActiveRequestSnapshot; now: number }
  | { type: "connection"; connection: RequestLifecycleState["connection"] }
  | { type: "expire"; requestId: string };

function withoutRequest<T>(
  flights: Record<string, T>,
  requestId: string,
): Record<string, T> {
  if (!(requestId in flights)) return flights;
  const next = { ...flights };
  delete next[requestId];
  return next;
}

function mergeFlight(
  previous: RequestFlightState | undefined,
  event: RequestLifecycleEvent,
): RequestFlightState {
  return {
    ...previous,
    ...event,
    client: event.client ?? previous?.client,
    providerId: event.providerId ?? previous?.providerId,
    model: event.model ?? previous?.model,
  };
}

function mergeLatencySample(
  samples: RequestLatencySample[],
  event: RequestLifecycleEvent,
): RequestLatencySample[] {
  if (event.ingressLatencyMs == null && event.upstreamLatencyMs == null) return samples;
  const existingIndex = samples.findIndex((sample) => sample.requestId === event.requestId);
  const existing = existingIndex >= 0 ? samples[existingIndex] : undefined;
  const next = {
    requestId: event.requestId,
    ingressLatencyMs: event.ingressLatencyMs ?? existing?.ingressLatencyMs,
    upstreamLatencyMs: event.upstreamLatencyMs ?? existing?.upstreamLatencyMs,
  };
  if (existingIndex >= 0) {
    const updated = [...samples];
    updated[existingIndex] = next;
    return updated;
  }
  return [...samples, next].slice(-5);
}

export function requestLifecycleReducer(
  state: RequestLifecycleState,
  action: RequestLifecycleAction,
): RequestLifecycleState {
  if (action.type === "connection") {
    return state.connection === action.connection
      ? state
      : { ...state, connection: action.connection };
  }

  if (action.type === "expire") {
    const exiting = withoutRequest(state.exiting, action.requestId);
    if (exiting === state.exiting) return state;
    const seenByRequest = state.snapshotReady
      ? withoutRequest(state.seenByRequest, action.requestId)
      : state.seenByRequest;
    return { ...state, exiting, seenByRequest };
  }

  if (action.type === "snapshot") {
    const merged = action.snapshot.requests.reduce((current, event) => {
      const lastSequence = current.seenByRequest[event.requestId] ?? 0;
      if (event.sequence <= lastSequence) return current;
      return {
        ...current,
        active: {
          ...current.active,
          [event.requestId]: mergeFlight(current.active[event.requestId], event),
        },
        seenByRequest: {
          ...current.seenByRequest,
          [event.requestId]: event.sequence,
        },
        latencySamples: mergeLatencySample(current.latencySamples, event),
      };
    }, state);
    const retainedRequestIds = new Set([
      ...Object.keys(merged.active),
      ...Object.keys(merged.exiting),
    ]);
    const seenByRequest = Object.fromEntries(
      Object.entries(merged.seenByRequest).filter(([requestId]) => retainedRequestIds.has(requestId)),
    );
    return {
      ...merged,
      seenByRequest,
      cursor: Math.max(merged.cursor, action.snapshot.cursor),
      snapshotReady: true,
    };
  }

  const { event, now } = action;
  if (event.sequence <= state.cursor) return state;
  const lastSequence = state.seenByRequest[event.requestId] ?? 0;
  if (event.sequence <= lastSequence) return state;

  const seenByRequest = {
    ...state.seenByRequest,
    [event.requestId]: event.sequence,
  };
  const previous = state.active[event.requestId] ?? state.exiting[event.requestId];
  const latencySamples = mergeLatencySample(state.latencySamples, event);

  if (
    event.phase === "request_started"
    || event.phase === "route_selected"
    || event.phase === "upstream_responded"
  ) {
    const flight = mergeFlight(previous, event);
    return {
      ...state,
      active: { ...state.active, [event.requestId]: flight },
      exiting: withoutRequest(state.exiting, event.requestId),
      seenByRequest,
      cursor: event.sequence,
      latencySamples,
    };
  }

  const flight: RequestFlightState = {
    ...mergeFlight(previous, event),
    exiting: true,
    holdUntil: now + 500,
    removeAt: now + 660,
  };
  return {
    ...state,
    active: withoutRequest(state.active, event.requestId),
    exiting: { ...state.exiting, [event.requestId]: flight },
    seenByRequest,
    cursor: event.sequence,
    historyRevision: Math.max(state.historyRevision, event.sequence),
    latencySamples,
  };
}

export interface LifecycleSource {
  subscribe(handler: (event: RequestLifecycleEvent) => void): Promise<() => void>;
  snapshot(): Promise<ActiveRequestSnapshot>;
}

export const tauriLifecycleSource: LifecycleSource = {
  async subscribe(handler) {
    return listen<RequestLifecycleEvent>(
      "localgate://request-lifecycle",
      ({ payload }) => handler(payload),
    );
  },
  snapshot: commands.getActiveRequests,
};

export function useRequestLifecycle(source: LifecycleSource = tauriLifecycleSource) {
  const [state, dispatch] = useReducer(requestLifecycleReducer, initialLifecycleState);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    let listening = false;

    const stopListening = () => {
      if (!listening) return;
      listening = false;
      unlisten?.();
    };

    void (async () => {
      try {
        unlisten = await source.subscribe((event) => {
          if (!cancelled) dispatch({ type: "event", event, now: Date.now() });
        });
        listening = true;
        if (cancelled) {
          stopListening();
          return;
        }
        const snapshot = await source.snapshot();
        if (cancelled) return;
        dispatch({ type: "snapshot", snapshot, now: Date.now() });
        dispatch({ type: "connection", connection: "live" });
      } catch {
        stopListening();
        if (!cancelled) {
          dispatch({ type: "connection", connection: "disconnected" });
        }
      }
    })();

    return () => {
      cancelled = true;
      stopListening();
    };
  }, [source]);

  useEffect(() => {
    const timers = Object.values(state.exiting).flatMap((flight) => {
      if (flight.removeAt === undefined) return [];
      const remaining = Math.min(660, Math.max(0, flight.removeAt - Date.now()));
      return [window.setTimeout(() => {
        dispatch({ type: "expire", requestId: flight.requestId });
      }, remaining)];
    });
    return () => timers.forEach((timer) => window.clearTimeout(timer));
  }, [state.exiting]);

  return state;
}
