import { describe, expect, it } from "vitest";
import type { OverviewSnapshot, RequestEventSummary } from "../../lib/contracts";
import {
  buildQuickStats,
  buildRequestRows,
  buildServiceStatus,
  protocolKey,
  routerStatus,
  shortFailureReason,
} from "./quickConsoleData";

const now = new Date("2026-09-03T12:00:00+08:00");
const todaySeconds = Math.floor(now.getTime() / 1000);

function request(overrides: Partial<RequestEventSummary> = {}): RequestEventSummary {
  return {
    requestId: "request-1",
    startedAt: String(todaySeconds),
    client: "Codex",
    protocol: "openai",
    requestPath: "/v1/responses",
    model: "gpt-test",
    streaming: true,
    providerName: "Primary",
    statusCode: 200,
    totalLatencyMs: 420,
    firstTokenLatencyMs: 180,
    retryCount: 0,
    failoverChain: [],
    bytes: 128,
    ...overrides,
  };
}

const overview: OverviewSnapshot = {
  routerRunning: true,
  routerStatus: "running",
  openaiAddr: "127.0.0.1:8317",
  anthropicAddr: "127.0.0.1:8318",
  availableEndpoints: 2,
  totalEndpoints: 2,
};

describe("quick console data", () => {
  it("normalizes protocol labels", () => {
    expect(protocolKey("OpenAi")).toBe("openai");
    expect(protocolKey("anthropic_messages")).toBe("anthropic");
  });

  it("falls back to running state for legacy overview snapshots", () => {
    expect(routerStatus(overview)).toBe("running");
    expect(routerStatus({ ...overview, routerRunning: false, routerStatus: undefined })).toBe("stopped");
    expect(routerStatus(null)).toBe("stopped");
  });

  it("builds today statistics from persisted events", () => {
    const events = [
      request(),
      request({ requestId: "request-2", firstTokenLatencyMs: 220 }),
      request({ requestId: "request-3", statusCode: 500 }),
      request({ requestId: "old", startedAt: "1723600000" }),
    ];
    expect(buildQuickStats(events, now)).toEqual([
      { label: "今日请求", value: "3" },
      { label: "请求成功率", value: "66.7%" },
      { label: "首字延迟 P50", value: "180 ms" },
    ]);
    expect(buildQuickStats([], now)).toEqual([
      { label: "今日请求", value: "0" },
      { label: "请求成功率", value: "--" },
      { label: "首字延迟 P50", value: "--" },
    ]);
  });

  it("maps service listening status without changing global state for request errors", () => {
    expect(buildServiceStatus(overview)).toEqual([
      expect.objectContaining({ status: "normal", statusLabel: "正常" }),
      expect.objectContaining({ status: "normal", statusLabel: "正常" }),
    ]);
    expect(buildServiceStatus({ ...overview, routerStatus: "failed", routerRunning: false })[0].statusLabel).toBe("启动失败");
  });

  it("keeps the latest three requests and explains failures", () => {
    const rows = buildRequestRows([
      request({ requestId: "a", client: "Claude CLI", protocol: "Anthropic", model: "claude-sonnet" }),
      request({ requestId: "b", statusCode: 502, providerName: "Backup" }),
      request({ requestId: "c", model: undefined }),
      request({ requestId: "d" }),
      request({ requestId: "old", startedAt: "1723600000" }),
    ]);

    expect(rows.map((row) => row.id)).toEqual(["a", "b", "c"]);
    expect(rows[0]).toMatchObject({ protocol: "anthropic", outcomeLabel: "成功" });
    expect(rows[1]).toMatchObject({ outcomeLabel: "失败", failureReason: "HTTP 502" });
    expect(rows[2].model).toBe("未标记");
    expect(shortFailureReason(request({ failureReason: "  上游超时  " }))).toBe("上游超时");
  });
});
