import type { RequestEventSummary } from "../../lib/contracts";
import type { RequestLatencySample } from "./requestLifecycle";

export interface LatencyHudMetric {
  value?: number;
  display: string;
  unit: "ms" | "s";
  fillRatio: number;
}

const INGRESS_MAX_MS = 100_000;
const UPSTREAM_MAX_MS = 60_000;
const INGRESS_SEGMENT_COUNT = 6;

function average(values: number[]): number | undefined {
  if (values.length === 0) return undefined;
  return values.reduce((total, value) => total + value, 0) / values.length;
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(Math.max(value, minimum), maximum);
}

function segmentedIngressRatio(value: number): number {
  if (value <= 0) return 0;
  const clamped = Math.min(value, INGRESS_MAX_MS);
  if (clamped >= INGRESS_MAX_MS) return 1;
  if (clamped < 1) return clamp(clamped / INGRESS_SEGMENT_COUNT, 0, 1);

  const magnitude = Math.log10(clamped);
  const segmentIndex = Math.floor(magnitude) + 1;
  const segmentPosition = magnitude - Math.floor(magnitude);
  return clamp((segmentIndex + segmentPosition) / INGRESS_SEGMENT_COUNT, 0, 1);
}

function metric(
  value: number | undefined,
  maximum: number,
  unit: LatencyHudMetric["unit"],
  ratioForValue: (value: number) => number = (measured) => measured / maximum,
): LatencyHudMetric {
  if (value === undefined) return { display: "--", unit, fillRatio: 0 };
  return {
    value,
    display: unit === "ms" ? value.toFixed(1) : (value / 1000).toFixed(1),
    unit,
    fillRatio: clamp(ratioForValue(value), 0, 1),
  };
}

export function buildLatencyHudMetrics(samples: RequestLatencySample[]): {
  ingress: LatencyHudMetric;
  upstream: LatencyHudMetric;
} {
  const ingress = average(samples.flatMap((sample) => (
    sample.ingressLatencyMs === undefined ? [] : [sample.ingressLatencyMs]
  )));
  const upstream = average(samples.flatMap((sample) => (
    sample.upstreamLatencyMs === undefined ? [] : [sample.upstreamLatencyMs]
  )));

  return {
    ingress: metric(ingress, INGRESS_MAX_MS, "ms", segmentedIngressRatio),
    upstream: metric(upstream, UPSTREAM_MAX_MS, "s"),
  };
}

export function idleLatencyHudMetrics(): {
  ingress: LatencyHudMetric;
  upstream: LatencyHudMetric;
} {
  return {
    ingress: metric(0, INGRESS_MAX_MS, "ms", segmentedIngressRatio),
    upstream: metric(undefined, UPSTREAM_MAX_MS, "s"),
  };
}

export function buildHistoricalGatewayHudMetrics(events: RequestEventSummary[]): {
  ingress: LatencyHudMetric;
  upstream: LatencyHudMetric;
} {
  const ingress = average(events.flatMap((event) => (
    event.ingressLatencyMs === undefined ? [] : [event.ingressLatencyMs]
  )));
  const upstream = average(events.flatMap((event) => (
    event.firstTokenLatencyMs === undefined ? [] : [event.firstTokenLatencyMs]
  )));

  return {
    ingress: metric(ingress, INGRESS_MAX_MS, "ms", segmentedIngressRatio),
    upstream: metric(upstream, UPSTREAM_MAX_MS, "s"),
  };
}
