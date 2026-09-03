import { fireEvent, render, screen } from "@testing-library/react";
import { vi } from "vitest";
import type { RequestEventSummary } from "../../lib/contracts";
import { OverviewAnalytics } from "./OverviewAnalyticsPanel";

const now = new Date("2026-08-23T12:00:00+08:00");
const events: RequestEventSummary[] = [{
  requestId: "request-1", startedAt: String(Date.parse("2026-08-23T09:00:00+08:00") / 1000), client: "Codex",
  protocol: "openai", requestPath: "/v1/responses", model: "model-x", streaming: true,
  providerName: "供应商 A", statusCode: 200, inputTokens: 20, outputTokens: 10, totalTokens: 30,
  firstTokenLatencyMs: 180, retryCount: 0, failoverChain: [], bytes: 0,
}];

describe("OverviewAnalytics", () => {
  it("切换分析视图并限制热力图范围", () => {
    render(<OverviewAnalytics error="" events={events} loading={false} onRetry={vi.fn()} now={now} />);
    expect(screen.getByRole("tab", { name: "Token 趋势" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("button", { name: "今日" })).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(screen.getByRole("tab", { name: "每日热力" }));
    expect(screen.queryByRole("button", { name: "今日" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "7 天" })).toHaveAttribute("aria-pressed", "true");
  });

  it("展示 Token 分布、模型维度和请求质量指标", () => {
    const view = render(<OverviewAnalytics error="" events={events} loading={false} onRetry={vi.fn()} now={now} />);
    expect(screen.getByRole("heading", { name: "Token 用量" })).toBeVisible();
    expect(screen.getByRole("region", { name: "Token 构成" })).toBeVisible();
    expect(screen.getByRole("region", { name: "Token 用量排名" })).toBeVisible();
    expect(screen.queryByText("按当前系统时区聚合 · 数据来自请求记录")).not.toBeInTheDocument();
    expect(screen.queryByText(/口径为请求记录 total_tokens/)).not.toBeInTheDocument();
    expect(screen.queryByText("输入与输出堆叠 · 缓存独立展示")).not.toBeInTheDocument();
    expect(screen.queryByText("供应商与模型共用同一稳定列宽")).not.toBeInTheDocument();
    expect(screen.queryByText(/上图表达总 Token/)).not.toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: "缓存" })).toBeVisible();
    expect(screen.getByText("OpenAI Compatible")).toBeVisible();
    expect(view.container.querySelectorAll(".overview-analytics__composition-bars i")).toHaveLength(2);
    expect(view.container.querySelectorAll(".overview-analytics__trend-interactions button")).toHaveLength(24);
    expect(screen.getAllByText("输入 Token").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "模型" }));
    expect(screen.getByText("model-x")).toBeVisible();
    fireEvent.click(screen.getByRole("tab", { name: "请求质量" }));
    expect(screen.getByText("失败请求")).toBeVisible();
    expect(screen.getByText("TTFT P50")).toBeVisible();
    expect(screen.getByText("TTFT P95")).toBeVisible();
  });

  it("区分空数据、加载和错误状态", () => {
    const onRetry = vi.fn();
    const view = render(<OverviewAnalytics error="" events={[]} loading={false} onRetry={onRetry} now={now} />);
    expect(screen.getByText("当前范围暂无 Token 记录")).toBeVisible();
    expect(screen.getByText("请求通过 LocalGate 后，这里会显示用量、构成、排名和趋势")).toBeVisible();
    expect(screen.queryByRole("region", { name: "Token 用量排名" })).not.toBeInTheDocument();
    view.rerender(<OverviewAnalytics error="读取失败" events={[]} loading={false} onRetry={onRetry} now={now} />);
    expect(screen.getByRole("alert")).toHaveTextContent("读取失败");
    fireEvent.click(screen.getByRole("button", { name: "重新加载分析数据" }));
    expect(onRetry).toHaveBeenCalledTimes(1);
  });
});
