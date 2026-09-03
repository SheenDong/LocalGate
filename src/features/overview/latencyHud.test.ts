import { describe, expect, it } from "vitest";
import type { RequestEventSummary } from "../../lib/contracts";
import { buildHistoricalGatewayHudMetrics, buildLatencyHudMetrics, idleLatencyHudMetrics } from "./latencyHud";

describe("buildLatencyHudMetrics", () => {
  it("averages each available latency field without treating missing samples as zero", () => {
    const samples = [
      { requestId: "one", ingressLatencyMs: 2, upstreamLatencyMs: 6000 },
      { requestId: "two", ingressLatencyMs: 10 },
      { requestId: "three", upstreamLatencyMs: 30000 },
    ];

    expect(buildLatencyHudMetrics(samples)).toEqual({
      ingress: { value: 6, display: "6.0", unit: "ms", fillRatio: (1 + Math.log10(6)) / 6 },
      upstream: { value: 18000, display: "18.0", unit: "s", fillRatio: 0.3 },
    });
  });

  it("uses the segmented 100 second ingress scale", () => {
    expect(buildLatencyHudMetrics([{ requestId: "below", ingressLatencyMs: 0.5 }]))
      .toMatchObject({ ingress: { fillRatio: 0.5 / 6 } });
    expect(buildLatencyHudMetrics([{ requestId: "one", ingressLatencyMs: 1 }]))
      .toMatchObject({ ingress: { fillRatio: 1 / 6 } });
    expect(buildLatencyHudMetrics([{ requestId: "ten", ingressLatencyMs: 10 }]))
      .toMatchObject({ ingress: { fillRatio: 2 / 6 } });
    expect(buildLatencyHudMetrics([{ requestId: "hundred", ingressLatencyMs: 100 }]))
      .toMatchObject({ ingress: { fillRatio: 3 / 6 } });
    expect(buildLatencyHudMetrics([{ requestId: "thousand", ingressLatencyMs: 1000 }]))
      .toMatchObject({ ingress: { fillRatio: 4 / 6 } });
    expect(buildLatencyHudMetrics([{ requestId: "maximum", ingressLatencyMs: 100000 }]))
      .toMatchObject({ ingress: { fillRatio: 1 } });
    expect(buildLatencyHudMetrics([{ requestId: "beyond", ingressLatencyMs: 150000 }]))
      .toMatchObject({ ingress: { fillRatio: 1 } });
  });

  it("renders missing data and clamps the fixed upstream latency scale", () => {
    expect(buildLatencyHudMetrics([])).toEqual({
      ingress: { display: "--", unit: "ms", fillRatio: 0 },
      upstream: { display: "--", unit: "s", fillRatio: 0 },
    });

    expect(buildLatencyHudMetrics([
      { requestId: "maximum", upstreamLatencyMs: 60000 },
    ])).toMatchObject({
      upstream: { value: 60000, display: "60.0", unit: "s", fillRatio: 1 },
    });

    expect(buildLatencyHudMetrics([
      { requestId: "beyond", upstreamLatencyMs: 90000 },
    ])).toMatchObject({
      upstream: { value: 90000, display: "90.0", unit: "s", fillRatio: 1 },
    });
  });
});

describe("buildHistoricalGatewayHudMetrics", () => {
  it("averages ingress and first-response metrics from the selected event range", () => {
    const events = [
      { requestId: "one", ingressLatencyMs: 1000, firstTokenLatencyMs: 2000 },
      { requestId: "two", ingressLatencyMs: 3000 },
      { requestId: "three", firstTokenLatencyMs: 4000 },
    ] as unknown as RequestEventSummary[];

    expect(buildHistoricalGatewayHudMetrics(events)).toEqual({
      ingress: { value: 2000, display: "2000.0", unit: "ms", fillRatio: (4 + Math.log10(2)) / 6 },
      upstream: { value: 3000, display: "3.0", unit: "s", fillRatio: 0.05 },
    });
  });

  it("renders missing historical metrics as unavailable", () => {
    expect(buildHistoricalGatewayHudMetrics([])).toEqual({
      ingress: { display: "--", unit: "ms", fillRatio: 0 },
      upstream: { display: "--", unit: "s", fillRatio: 0 },
    });
  });
});

describe("idleLatencyHudMetrics", () => {
  it("returns zero ingress and missing upstream data for an idle HUD", () => {
    expect(idleLatencyHudMetrics()).toEqual({
      ingress: { value: 0, display: "0.0", unit: "ms", fillRatio: 0 },
      upstream: { display: "--", unit: "s", fillRatio: 0 },
    });
  });
});
