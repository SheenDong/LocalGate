import type { RequestEventSummary } from "../../lib/contracts";
import {
  buildDailyHeatmap,
  buildRequestQuality,
  buildTokenDistribution,
  buildTokenTrend,
  eventsInRange,
  percentile,
  summarizeTokens,
  tokenValues,
} from "./overviewAnalytics";

const now = new Date("2026-08-23T12:00:00+08:00");

function localDate(dayOffset: number, hour = 0, minute = 0) {
  const date = new Date(now);
  date.setDate(date.getDate() + dayOffset);
  date.setHours(hour, minute, 0, 0);
  return date;
}

function epoch(date: Date) {
  return String(date.getTime() / 1000);
}

function request(overrides: Partial<RequestEventSummary> = {}): RequestEventSummary {
  return {
    requestId: "request-1",
    startedAt: epoch(localDate(0, 9)),
    client: "Codex",
    protocol: "openai",
    requestPath: "/v1/responses",
    streaming: true,
    retryCount: 0,
    failoverChain: [],
    bytes: 0,
    ...overrides,
  };
}

function requestAt(date: Date, totalTokens: number): RequestEventSummary {
  return request({ startedAt: epoch(date), totalTokens });
}

function dateKey(date: Date) {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
}

describe("overview analytics", () => {
  it("总 Token 缺失时只由输入与输出推导", () => {
    expect(tokenValues(request({ inputTokens: 12, outputTokens: 5, cacheReadTokens: 9 }))).toEqual({
      input: 12,
      output: 5,
      cacheRead: 9,
      total: 17,
    });
  });

  it("没有任何 Token 字段的请求不进入已观测覆盖数", () => {
    expect(summarizeTokens([request({}), request({ totalTokens: 20 })])).toMatchObject({
      total: 20,
      observedRequests: 1,
      totalRequests: 2,
    });
  });

  it("今日范围按本地自然日而不是最近二十四小时", () => {
    const included = localDate(0, 0, 1);
    const excluded = localDate(-1, 23, 59);
    const result = eventsInRange([
      request({ startedAt: epoch(included) }),
      request({ startedAt: epoch(excluded) }),
    ], "today", now);
    expect(result).toHaveLength(1);
  });

  it("今日趋势固定生成二十四个小时桶", () => {
    const eventDate = localDate(0, 9, 15);
    const eventHour = eventDate.getHours();
    const result = buildTokenTrend([requestAt(eventDate, 40)], "today", now);
    expect(result).toHaveLength(24);
    expect(result[eventHour]).toMatchObject({
      label: `${String(eventHour).padStart(2, "0")}:00`,
      total: 40,
      totalRequests: 1,
    });
  });

  it("七天趋势按本地自然日生成七个桶", () => {
    const result = buildTokenTrend([], "7d", now);
    expect(result).toHaveLength(7);
    expect(result.at(-1)?.dateKey).toBe(dateKey(localDate(0)));
  });

  it("按供应商和模型聚合，并保留未标记项", () => {
    expect(buildTokenDistribution([
      request({ providerName: "供应商 A", model: "model-x", totalTokens: 30 }),
      request({ totalTokens: 10 }),
    ], "provider")).toEqual([
      expect.objectContaining({ label: "供应商 A", total: 30 }),
      expect.objectContaining({ label: "未标记", total: 10 }),
    ]);
    expect(buildTokenDistribution([
      request({ providerName: "供应商 A", model: "model-x", totalTokens: 30 }),
    ], "model")[0]).toMatchObject({ label: "model-x", total: 30 });
  });

  it("供应商排名显示稳定协议说明，模型排名显示供应商", () => {
    const providerRanking = buildTokenDistribution([
      request({ providerName: "供应商 A", protocol: "openai", totalTokens: 30 }),
      request({ providerName: "供应商 A", protocol: "openai", totalTokens: 10 }),
    ], "provider");
    expect(providerRanking[0]).toMatchObject({
      label: "供应商 A",
      detail: "OpenAI Compatible",
    });

    const modelRanking = buildTokenDistribution([
      request({ providerName: "供应商 A", model: "model-x", totalTokens: 30 }),
    ], "model");
    expect(modelRanking[0]).toMatchObject({ label: "model-x", detail: "供应商 A" });
  });

  it("生成日历热力和强度等级", () => {
    const cells = buildDailyHeatmap([
      requestAt(localDate(-1, 10), 100),
      requestAt(localDate(0, 10), 400),
    ], "7d", "total", now);
    expect(cells).toHaveLength(7);
    expect(cells.at(-1)).toMatchObject({
      dateKey: dateKey(localDate(0)),
      value: 400,
      level: 4,
    });
    expect(cells.at(-2)).toMatchObject({
      dateKey: dateKey(localDate(-1)),
      value: 100,
    });
  });

  it("统计失败和 TTFT 分位数", () => {
    const quality = buildRequestQuality([
      request({ statusCode: 200, firstTokenLatencyMs: 100 }),
      request({ statusCode: 500, firstTokenLatencyMs: 400 }),
      request({ failureReason: "timeout" }),
      request({ statusCode: 200 }),
    ], "today", now);
    expect(quality).toMatchObject({
      requestCount: 4,
      successCount: 2,
      failureCount: 2,
      ttftObservedCount: 2,
    });
    expect(quality.ttftP50).toBe(250);
    expect(quality.ttftP95).toBe(385);
  });

  it("使用线性插值计算分位数并处理空数组", () => {
    expect(percentile([], 0.5)).toBeNull();
    expect(percentile([10, 20, 30, 40], 0.95)).toBe(38.5);
  });
});
