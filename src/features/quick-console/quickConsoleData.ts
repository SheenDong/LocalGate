import type { OverviewSnapshot, RequestEventSummary } from "../../lib/contracts";
import { buildRequestQuality, eventsInRange } from "../overview/overviewAnalytics";

export type QuickRouterStatus = "running" | "stopped" | "failed";
export type QuickProtocol = "openai" | "anthropic";

export interface QuickStat {
  label: string;
  value: string;
}

export interface QuickServiceStatus {
  protocol: QuickProtocol;
  label: string;
  address: string;
  status: "normal" | "stopped" | "failed";
  statusLabel: string;
}

export interface QuickRequestRow {
  id: string;
  protocol: QuickProtocol;
  protocolLabel: string;
  model: string;
  chain: string;
  latency: string;
  outcome: "success" | "failure";
  outcomeLabel: string;
  failureReason: string | null;
}

export const routerStatusLabel: Record<QuickRouterStatus, string> = {
  running: "运行中",
  stopped: "已停止",
  failed: "运行异常",
};

export const statusTone: Record<QuickRouterStatus, "success" | "neutral" | "danger"> = {
  running: "success",
  stopped: "neutral",
  failed: "danger",
};

export function protocolKey(protocol: string): QuickProtocol {
  return protocol.toLowerCase().includes("anthropic") ? "anthropic" : "openai";
}

export function protocolDisplay(protocol: string): string {
  return protocolKey(protocol) === "anthropic" ? "Anthropic" : "OpenAI";
}

export function routerStatus(overview: OverviewSnapshot | null): QuickRouterStatus {
  if (overview?.routerStatus) return overview.routerStatus;
  return overview?.routerRunning ? "running" : "stopped";
}

export function buildQuickStats(
  events: RequestEventSummary[],
  now = new Date(),
): QuickStat[] {
  const today = eventsInRange(events, "today", now);
  const quality = buildRequestQuality(today, "today", now);
  const successRate = quality.failureRate == null
    ? "--"
    : `${formatPercent((1 - quality.failureRate) * 100)}%`;
  const ttft = quality.ttftP50 == null ? "--" : `${quality.ttftP50} ms`;

  return [
    { label: "今日请求", value: String(quality.requestCount) },
    { label: "请求成功率", value: successRate },
    { label: "首字延迟 P50", value: ttft },
  ];
}

export function buildServiceStatus(overview: OverviewSnapshot | null): QuickServiceStatus[] {
  const status = routerStatus(overview);
  const openaiStatus = status === "running" ? "normal" : status === "failed" ? "failed" : "stopped";
  const anthropicStatus = openaiStatus;
  const statusLabels = {
    normal: "正常",
    stopped: "已停止",
    failed: "启动失败",
  } as const;

  return [
    {
      protocol: "openai",
      label: "OpenAI Compatible",
      address: overview?.openaiAddr ?? "127.0.0.1:8317",
      status: openaiStatus,
      statusLabel: statusLabels[openaiStatus],
    },
    {
      protocol: "anthropic",
      label: "Anthropic Compatible",
      address: overview?.anthropicAddr ?? "127.0.0.1:8318",
      status: anthropicStatus,
      statusLabel: statusLabels[anthropicStatus],
    },
  ];
}

export function buildRequestRows(events: RequestEventSummary[]): QuickRequestRow[] {
  return [...events]
    .sort((left, right) => eventTime(right) - eventTime(left))
    .slice(0, 3)
    .map((event) => {
      const failed = Boolean(event.failureReason) || (event.statusCode != null && event.statusCode >= 400);
      const latency = event.totalLatencyMs ?? event.firstTokenLatencyMs;
      const reason = !failed
        ? null
        : event.failureReason?.trim() || (event.statusCode != null ? `HTTP ${event.statusCode}` : "请求失败");

      return {
        id: event.requestId,
        protocol: protocolKey(event.protocol),
        protocolLabel: protocolDisplay(event.protocol),
        model: event.model || "未标记",
        chain: [event.client || "未标记客户端", event.providerName || "未分配供应商"].join(" → "),
        latency: latency == null ? "--" : `${latency} ms`,
        outcome: failed ? "failure" : "success",
        outcomeLabel: failed ? "失败" : "成功",
        failureReason: reason,
      };
    });
}

export function shortFailureReason(event: RequestEventSummary): string {
  return event.failureReason?.trim()
    || (event.statusCode != null ? `HTTP ${event.statusCode}` : "请求失败");
}

function eventTime(event: RequestEventSummary): number {
  const numeric = Number(event.startedAt);
  if (Number.isFinite(numeric) && numeric > 0) return numeric * 1000;
  const parsed = Date.parse(event.startedAt);
  return Number.isFinite(parsed) ? parsed : 0;
}

function formatPercent(value: number): string {
  const rounded = Math.round(value * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}
