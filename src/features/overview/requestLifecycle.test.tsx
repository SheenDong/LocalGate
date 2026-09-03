import { act, render, screen } from "@testing-library/react";
import { useEffect } from "react";
import { describe, expect, it, vi } from "vitest";
import type { ActiveRequestSnapshot, RequestLifecycleEvent } from "../../lib/contracts";
import {
  initialLifecycleState,
  requestLifecycleReducer,
  type LifecycleSource,
  useRequestLifecycle,
} from "./requestLifecycle";

function event(overrides: Partial<RequestLifecycleEvent> = {}): RequestLifecycleEvent {
  return {
    sequence: 1,
    occurredAt: "1723600000000",
    requestId: "request-1",
    phase: "request_started",
    client: "Codex",
    protocol: "openai",
    model: "gpt-5.6-sol",
    ...overrides,
  };
}

function Probe({ source }: { source: LifecycleSource }) {
  const state = useRequestLifecycle(source);
  useEffect(() => undefined, []);
  return (
    <>
      <span data-testid="connection">{state.connection}</span>
      <span data-testid="active">{Object.keys(state.active).length}</span>
      <span data-testid="exiting">{Object.keys(state.exiting).length}</span>
    </>
  );
}

describe("requestLifecycleReducer", () => {
  it("keeps the latest five latency samples and merges a later phase in place", () => {
    let state = initialLifecycleState;
    for (let index = 1; index <= 6; index += 1) {
      state = requestLifecycleReducer(state, {
        type: "event",
        event: event({
          sequence: index,
          requestId: `request-${index}`,
          phase: "route_selected",
          ingressLatencyMs: index,
        }),
        now: index,
      });
    }

    expect(state.latencySamples.map((sample) => sample.requestId)).toEqual([
      "request-2",
      "request-3",
      "request-4",
      "request-5",
      "request-6",
    ]);

    state = requestLifecycleReducer(state, {
      type: "event",
      event: event({
        sequence: 7,
        requestId: "request-4",
        phase: "upstream_responded",
        upstreamLatencyMs: 240,
      }),
      now: 7,
    });

    expect(state.latencySamples).toEqual([
      { requestId: "request-2", ingressLatencyMs: 2, upstreamLatencyMs: undefined },
      { requestId: "request-3", ingressLatencyMs: 3, upstreamLatencyMs: undefined },
      { requestId: "request-4", ingressLatencyMs: 4, upstreamLatencyMs: 240 },
      { requestId: "request-5", ingressLatencyMs: 5, upstreamLatencyMs: undefined },
      { requestId: "request-6", ingressLatencyMs: 6, upstreamLatencyMs: undefined },
    ]);
  });

  it("keeps one rolling latency sample per request across route and upstream events", () => {
    let state = requestLifecycleReducer(initialLifecycleState, {
      type: "event",
      event: event({
        sequence: 1,
        phase: "route_selected",
        providerId: "provider-a",
        ingressLatencyMs: 12,
      }),
      now: 100,
    });
    state = requestLifecycleReducer(state, {
      type: "event",
      event: event({
        sequence: 2,
        phase: "upstream_responded",
        providerId: "provider-a",
        ingressLatencyMs: 12,
        upstreamLatencyMs: 240,
      }),
      now: 340,
    });

    expect(state.active["request-1"]).toMatchObject({
      phase: "upstream_responded",
      providerId: "provider-a",
    });
    expect(state.latencySamples).toEqual([{
      requestId: "request-1",
      ingressLatencyMs: 12,
      upstreamLatencyMs: 240,
    }]);
  });

  it("ends business activity immediately while preserving a bounded visual exit", () => {
    const started = event({ sequence: 1, phase: "request_started" });
    const selected = event({ sequence: 2, phase: "route_selected", providerId: "provider-a" });
    const finished = event({
      sequence: 3,
      phase: "request_finished",
      model: undefined,
      statusCode: 200,
    });

    let state = initialLifecycleState;
    state = requestLifecycleReducer(state, { type: "event", event: started, now: 100 });
    state = requestLifecycleReducer(state, { type: "event", event: selected, now: 120 });
    state = requestLifecycleReducer(state, { type: "event", event: finished, now: 140 });

    expect(state.active["request-1"]).toBeUndefined();
    expect(state.exiting["request-1"]).toMatchObject({
      client: "Codex",
      model: "gpt-5.6-sol",
      providerId: "provider-a",
      holdUntil: 640,
      removeAt: 800,
    });
    expect(state.historyRevision).toBe(3);
  });

  it("merges a snapshot without resurrecting a request finished during the race", () => {
    let state = requestLifecycleReducer(initialLifecycleState, {
      type: "event",
      event: event({ sequence: 4, phase: "request_finished" }),
      now: 10,
    });
    state = requestLifecycleReducer(state, {
      type: "snapshot",
      snapshot: { cursor: 3, requests: [event({ sequence: 3, phase: "route_selected" })] },
      now: 20,
    });

    expect(state.active["request-1"]).toBeUndefined();
    expect(state.seenByRequest["request-1"]).toBe(4);
  });

  it("does not use the snapshot cursor to skip an unseen request", () => {
    const state = requestLifecycleReducer(initialLifecycleState, {
      type: "snapshot",
      snapshot: {
        cursor: 9,
        requests: [event({ requestId: "request-2", sequence: 5 })],
      },
      now: 20,
    });

    expect(state.active["request-2"]).toBeDefined();
  });

  it("releases completed request tombstones without accepting stale events", () => {
    let state = requestLifecycleReducer(initialLifecycleState, {
      type: "snapshot",
      snapshot: { cursor: 0, requests: [] },
      now: 0,
    });
    state = requestLifecycleReducer(state, {
      type: "event",
      event: event({ sequence: 1, phase: "request_started" }),
      now: 10,
    });
    state = requestLifecycleReducer(state, {
      type: "event",
      event: event({ sequence: 2, phase: "request_finished" }),
      now: 20,
    });
    state = requestLifecycleReducer(state, { type: "expire", requestId: "request-1" });

    expect(state.seenByRequest["request-1"]).toBeUndefined();

    state = requestLifecycleReducer(state, {
      type: "event",
      event: event({ sequence: 1, phase: "request_started" }),
      now: 30,
    });
    expect(state.active["request-1"]).toBeUndefined();
  });
});

describe("useRequestLifecycle", () => {
  it("subscribes before taking the recovery snapshot and cleans up on unmount", async () => {
    const callOrder: string[] = [];
    const unlisten = vi.fn();
    const source: LifecycleSource = {
      subscribe: vi.fn(async () => {
        callOrder.push("subscribe");
        return unlisten;
      }),
      snapshot: vi.fn(async (): Promise<ActiveRequestSnapshot> => {
        callOrder.push("snapshot");
        return { cursor: 0, requests: [] };
      }),
    };

    const view = render(<Probe source={source} />);
    expect(await screen.findByText("live")).toBeInTheDocument();
    expect(callOrder).toEqual(["subscribe", "snapshot"]);

    view.unmount();
    expect(unlisten).toHaveBeenCalledOnce();
  });

  it("marks the connection disconnected when subscription fails", async () => {
    const source: LifecycleSource = {
      subscribe: vi.fn(async () => { throw new Error("offline"); }),
      snapshot: vi.fn(async () => ({ cursor: 0, requests: [] })),
    };

    render(<Probe source={source} />);
    expect(await screen.findByText("disconnected")).toBeInTheDocument();
    expect(screen.getByTestId("active")).toHaveTextContent("0");
    expect(source.snapshot).not.toHaveBeenCalled();
  });

  it("removes visual exits after the bounded hold and fade window", async () => {
    vi.useFakeTimers();
    let handler: ((next: RequestLifecycleEvent) => void) | undefined;
    const source: LifecycleSource = {
      subscribe: vi.fn(async (next) => {
        handler = next;
        return vi.fn();
      }),
      snapshot: vi.fn(async () => ({ cursor: 0, requests: [] })),
    };

    render(<Probe source={source} />);
    await act(async () => { await Promise.resolve(); });
    act(() => {
      handler?.(event({ sequence: 1 }));
      handler?.(event({ sequence: 2, phase: "request_finished" }));
    });
    expect(screen.getByTestId("active")).toHaveTextContent("0");
    expect(screen.getByTestId("exiting")).toHaveTextContent("1");

    act(() => { vi.advanceTimersByTime(659); });
    expect(screen.getByTestId("exiting")).toHaveTextContent("1");
    act(() => { vi.advanceTimersByTime(1); });
    expect(screen.getByTestId("exiting")).toHaveTextContent("0");
    vi.useRealTimers();
  });
});
