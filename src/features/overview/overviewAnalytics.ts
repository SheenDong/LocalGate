import type { RequestEventSummary } from "../../lib/contracts";

export type AnalyticsRange = "today" | "7d" | "30d";
export type GatewayHudRange = "12h" | "24h" | "3d" | "7d" | "30d" | "all";
export type AnalyticsView = "token" | "heatmap" | "quality";
export type TokenMetric = "total" | "input" | "output" | "cacheRead";
export type AnalyticsGranularity = "hour" | "day";

export interface TokenTotals {
  input: number;
  output: number;
  cacheRead: number;
  total: number;
  observedRequests: number;
  totalRequests: number;
}

export interface TokenTrendBucket extends TokenTotals {
  key: string;
  label: string;
  dateKey?: string;
}

export interface TokenDistributionItem extends TokenTotals {
  label: string;
  detail?: string;
}

export interface DailyTokenCell extends TokenTotals {
  dateKey: string;
  value: number;
  level: 0 | 1 | 2 | 3 | 4;
}

export interface RequestQualitySummary {
  requestCount: number;
  successCount: number;
  failureCount: number;
  failureRate: number | null;
  ttftObservedCount: number;
  ttftP50: number | null;
  ttftP95: number | null;
}

export interface QualityTrendBucket {
  key: string;
  label: string;
  requestCount: number;
  failureCount: number;
  ttftObservedCount: number;
  ttftP50: number | null;
  ttftP95: number | null;
}

export function finite(value: number | undefined): number | undefined {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : undefined;
}

function eventDate(value: string): Date | null {
  const numeric = Number(value);
  if (Number.isFinite(numeric) && numeric > 0) return new Date(numeric * 1000);
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? new Date(parsed) : null;
}

function dateKey(date: Date) {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function startOfDay(date: Date) {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

function rangeStart(range: AnalyticsRange, now: Date) {
  const start = startOfDay(now);
  if (range === "today") return start;
  const days = range === "7d" ? 6 : 29;
  start.setDate(start.getDate() - days);
  return start;
}

export function tokenValues(event: RequestEventSummary) {
  const input = finite(event.inputTokens);
  const output = finite(event.outputTokens);
  const cacheRead = finite(event.cacheReadTokens);
  const explicitTotal = finite(event.totalTokens);
  const inferredTotal = input != null || output != null ? (input ?? 0) + (output ?? 0) : undefined;
  return { input, output, cacheRead, total: explicitTotal ?? inferredTotal };
}

export function summarizeTokens(events: RequestEventSummary[]): TokenTotals {
  const totals: TokenTotals = { input: 0, output: 0, cacheRead: 0, total: 0, observedRequests: 0, totalRequests: events.length };
  for (const event of events) {
    const values = tokenValues(event);
    if (values.input == null && values.output == null && values.cacheRead == null && values.total == null) continue;
    totals.observedRequests += 1;
    totals.input += values.input ?? 0;
    totals.output += values.output ?? 0;
    totals.cacheRead += values.cacheRead ?? 0;
    totals.total += values.total ?? 0;
  }
  return totals;
}

export function eventsInRange(events: RequestEventSummary[], range: AnalyticsRange, now = new Date()) {
  const start = rangeStart(range, now).getTime();
  const end = range === "today"
    ? new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime()
    : new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime();
  return events.filter((event) => {
    const date = eventDate(event.startedAt);
    if (!date) return false;
    const time = date.getTime();
    return time >= start && time < end;
  });
}

export function eventsInGatewayHudRange(events: RequestEventSummary[], range: GatewayHudRange, now = new Date()) {
  if (range === "all") return events.filter((event) => eventDate(event.startedAt) != null);
  const durations: Record<Exclude<GatewayHudRange, "all">, number> = {
    "12h": 12 * 60 * 60 * 1000,
    "24h": 24 * 60 * 60 * 1000,
    "3d": 3 * 24 * 60 * 60 * 1000,
    "7d": 7 * 24 * 60 * 60 * 1000,
    "30d": 30 * 24 * 60 * 60 * 1000,
  };
  const start = now.getTime() - durations[range];
  return events.filter((event) => {
    const date = eventDate(event.startedAt);
    return date != null && date.getTime() >= start && date.getTime() <= now.getTime();
  });
}

function emptyBucket(key: string, label: string, date?: string): TokenTrendBucket {
  return { key, label, dateKey: date, input: 0, output: 0, cacheRead: 0, total: 0, observedRequests: 0, totalRequests: 0 };
}

function addTokens(target: TokenTotals, event: RequestEventSummary) {
  const values = tokenValues(event);
  if (values.input == null && values.output == null && values.cacheRead == null && values.total == null) return;
  target.observedRequests += 1;
  target.input += values.input ?? 0;
  target.output += values.output ?? 0;
  target.cacheRead += values.cacheRead ?? 0;
  target.total += values.total ?? 0;
}

export function buildTokenTrend(
  events: RequestEventSummary[],
  range: AnalyticsRange,
  now = new Date(),
  requestedGranularity: AnalyticsGranularity = "day",
): TokenTrendBucket[] {
  const filtered = eventsInRange(events, range, now);
  const hourly = range === "today" || (range === "7d" && requestedGranularity === "hour");
  const count = range === "today" ? 24 : range === "7d" ? (hourly ? 168 : 7) : 30;
  const first = range === "today" ? startOfDay(now) : rangeStart(range, now);
  const buckets = Array.from({ length: count }, (_, index) => {
    const date = new Date(first);
    if (hourly) date.setHours(first.getHours() + index);
    else date.setDate(first.getDate() + index);
    const day = dateKey(date);
    const key = hourly ? `${day}-${String(date.getHours()).padStart(2, "0")}` : day;
    const label = hourly
      ? range === "today" ? `${String(date.getHours()).padStart(2, "0")}:00` : `${date.getMonth() + 1}/${date.getDate()} ${String(date.getHours()).padStart(2, "0")}:00`
      : `${date.getMonth() + 1}/${date.getDate()}`;
    return emptyBucket(key, label, day);
  });
  const indexByKey = new Map(buckets.map((bucket, index) => [bucket.key, index]));
  filtered.forEach((event) => {
    const date = eventDate(event.startedAt);
    if (!date) return;
    const key = hourly ? `${dateKey(date)}-${String(date.getHours()).padStart(2, "0")}` : dateKey(date);
    const index = indexByKey.get(key);
    if (index == null) return;
    const bucket = buckets[index];
    bucket.totalRequests += 1;
    addTokens(bucket, event);
  });
  return buckets;
}

export function buildTokenDistribution(events: RequestEventSummary[], groupBy: "provider" | "model"): TokenDistributionItem[] {
  const groups = new Map<string, TokenDistributionItem>();
  const identityCounts = new Map<string, Map<string, number>>();
  for (const event of events) {
    const label = (groupBy === "provider" ? event.providerName : event.model) || "未标记";
    const detail = groupBy === "provider"
      ? formatRequestProtocol(event.protocol)
      : event.providerName || "未标记";
    const details = identityCounts.get(label) ?? new Map<string, number>();
    details.set(detail, (details.get(detail) ?? 0) + 1);
    identityCounts.set(label, details);
    const current = groups.get(label) ?? { label, input: 0, output: 0, cacheRead: 0, total: 0, observedRequests: 0, totalRequests: 0 };
    current.totalRequests += 1;
    addTokens(current, event);
    groups.set(label, current);
  }
  return [...groups.values()]
    .sort((a, b) => b.total - a.total || a.label.localeCompare(b.label, "zh-CN"))
    .map((item) => {
      const details = identityCounts.get(item.label);
      const detail = [...details?.entries() ?? []]
        .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], "zh-CN"))[0]?.[0];
      return { ...item, detail };
    });
}

function formatRequestProtocol(protocol: string) {
  const value = protocol.toLowerCase();
  if (value === "openai") return "OpenAI Compatible";
  if (value === "anthropic") return "Anthropic Compatible";
  return protocol || "未标记";
}

function metricValue(values: TokenTotals, metric: TokenMetric) {
  return values[metric === "cacheRead" ? "cacheRead" : metric];
}

export function buildDailyHeatmap(events: RequestEventSummary[], range: "7d" | "30d", metric: TokenMetric, now = new Date()): DailyTokenCell[] {
  const buckets = buildTokenTrend(events, range, now);
  const max = Math.max(0, ...buckets.map((bucket) => metricValue(bucket, metric)));
  return buckets.map((bucket) => {
    const value = metricValue(bucket, metric);
    const level: 0 | 1 | 2 | 3 | 4 = value <= 0 || max <= 0 ? 0 : Math.min(4, Math.ceil((value / max) * 4)) as 1 | 2 | 3 | 4;
    return { ...bucket, dateKey: bucket.dateKey ?? bucket.key, value, level };
  });
}

export function percentile(values: number[], quantile: 0.5 | 0.95): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const position = (sorted.length - 1) * quantile;
  const lower = Math.floor(position);
  const upper = Math.ceil(position);
  if (lower === upper) return sorted[lower];
  return sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower);
}

function isFailure(event: RequestEventSummary) {
  return Boolean(event.failureReason) || (event.statusCode != null && event.statusCode >= 400);
}

export function buildRequestQuality(events: RequestEventSummary[], range: AnalyticsRange, now = new Date()): RequestQualitySummary {
  const filtered = eventsInRange(events, range, now);
  const ttft = filtered.flatMap((event) => {
    const value = finite(event.firstTokenLatencyMs);
    return value == null ? [] : [value];
  });
  const failureCount = filtered.filter(isFailure).length;
  return {
    requestCount: filtered.length,
    successCount: filtered.length - failureCount,
    failureCount,
    failureRate: filtered.length === 0 ? null : failureCount / filtered.length,
    ttftObservedCount: ttft.length,
    ttftP50: percentile(ttft, 0.5),
    ttftP95: percentile(ttft, 0.95),
  };
}

export function buildQualityTrend(events: RequestEventSummary[], range: AnalyticsRange, now = new Date()): QualityTrendBucket[] {
  const tokenBuckets = buildTokenTrend(events, range, now, range === "today" ? "hour" : "day");
  const buckets = tokenBuckets.map((bucket) => ({
    key: bucket.key,
    label: bucket.label,
    requestCount: 0,
    failureCount: 0,
    ttftObservedCount: 0,
    ttftP50: null,
    ttftP95: null,
    ttftValues: [] as number[],
  }));
  const indexByKey = new Map(buckets.map((bucket, index) => [bucket.key, index]));
  for (const event of eventsInRange(events, range, now)) {
    const date = eventDate(event.startedAt);
    if (!date) continue;
    const key = range === "today"
      ? `${dateKey(date)}-${String(date.getHours()).padStart(2, "0")}`
      : dateKey(date);
    const index = indexByKey.get(key);
    if (index == null) continue;
    const bucket = buckets[index];
    bucket.requestCount += 1;
    if (isFailure(event)) bucket.failureCount += 1;
    const ttft = finite(event.firstTokenLatencyMs);
    if (ttft != null) {
      bucket.ttftObservedCount += 1;
      bucket.ttftValues.push(ttft);
    }
  }
  return buckets.map(({ ttftValues, ...bucket }) => ({
    ...bucket,
    ttftP50: percentile(ttftValues, 0.5),
    ttftP95: percentile(ttftValues, 0.95),
  }));
}
