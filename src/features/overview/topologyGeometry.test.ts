import { describe, expect, it } from "vitest";
import { measureFlightGeometry, measureSegment, sampleCubicPath } from "./topologyGeometry";

function rect(left: number, top: number, width: number, height: number): DOMRect {
  return {
    x: left,
    y: top,
    left,
    top,
    width,
    height,
    right: left + width,
    bottom: top + height,
    toJSON: () => ({}),
  } as DOMRect;
}

describe("topologyGeometry", () => {
  it("anchors ingress at the client right edge and protocol circle center", () => {
    const container = rect(100, 50, 1000, 400);
    const client = rect(140, 140, 200, 80);
    const inlet = rect(520, 160, 46, 46);
    const geometry = measureSegment(container, client, "right", inlet, "center");

    expect(geometry.start).toEqual({ x: 240, y: 130 });
    expect(geometry.end).toEqual({ x: 443, y: 133 });
    expect(geometry.path).toMatch(/^M 240 130 C /);
  });

  it("samples the same cubic endpoints used by the rendered path", () => {
    const points = sampleCubicPath({ x: 12, y: 20 }, { x: 300, y: 84 }, 5);

    expect(points).toHaveLength(5);
    expect(points[0]).toEqual({ x: 12, y: 20 });
    expect(points.at(-1)).toEqual({ x: 300, y: 84 });
  });

  it("measures request ingress to the protocol circle center", () => {
    const container = document.createElement("div");
    const client = document.createElement("div");
    const inlet = document.createElement("div");
    container.getBoundingClientRect = () => rect(100, 50, 1000, 400);
    client.getBoundingClientRect = () => rect(140, 140, 200, 80);
    inlet.getBoundingClientRect = () => rect(520, 160, 46, 46);

    const geometry = measureFlightGeometry({
      container,
      clients: new Map([["Codex", client]]),
      protocols: { openai: inlet, anthropic: null },
      egress: null,
      providers: new Map(),
    }, {
      sequence: 1,
      occurredAt: "1723600000000",
      requestId: "request-1",
      phase: "request_started",
      client: "Codex",
      protocol: "openai",
    });

    expect(geometry.ingress?.end).toEqual({ x: 443, y: 133 });
  });

  it("recomputes the LocalGate egress and provider anchors after resize", () => {
    const first = measureSegment(
      rect(0, 0, 1000, 400),
      rect(500, 150, 20, 20),
      "center",
      rect(800, 100, 180, 80),
      "left",
    );
    const resized = measureSegment(
      rect(0, 0, 800, 400),
      rect(400, 150, 20, 20),
      "center",
      rect(620, 100, 160, 80),
      "left",
    );

    expect(first.start.x).not.toBe(resized.start.x);
    expect(resized.end.x).toBe(620);
  });
});
